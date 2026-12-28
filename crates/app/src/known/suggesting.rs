use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use lurq::app::window::WindowHandle;
use lurq::core::Effect;
use simpleharness_link::chat::{ChatId, Suggestion, SuggestionStage};
use simpleharness_link::messages::Ask;
use simpleharness_ui::clock::Clock;
use tokio::sync::Notify;
use tokio_util::task::AbortOnDropHandle;

use crate::known::connection::{self, asking};
use crate::known::{Inner, Known, lock};
use crate::place::Place;

const NOTHING_WRITTEN_FOR: Duration = Duration::from_secs(5);
/// As in [`looks`](super::looks): a window that is no longer in front need not say so.
const LOOKS_AGAIN: Duration = Duration::from_millis(500);

pub fn begin(known: &Known, window: WindowHandle) {
  let changed = Arc::new(Changed::default());
  let rule = {
    let (known, changed) = (Arc::downgrade(&known.0), changed.clone());
    Effect::new(move || {
      if let Some(known) = known.upgrade() {
        known.connection.with(|_| ());
        known.places.now().with(|_| ());
        known.places.in_front().get();
        known.settings.with(|_| ());
        let chat = known.shown.get();
        chat.suggestion.with(|_| ());
        let draft = chat.in_box();
        draft.text.with(|_| ());
        draft.pictures.with(|_| ());
        changed.times.fetch_add(1, Ordering::Relaxed);
        changed.heard.notify_one();
      }
    })
  };
  lock(&known.0.rules).push(rule);
  let clock = known.0.clock.clone();
  let suggesting = keep_suggesting(Arc::downgrade(&known.0), window, changed, clock);
  *lock(&known.0.suggesting) = Some(AbortOnDropHandle::new(known.0.runtime.spawn(suggesting)));
}

#[derive(Default)]
struct Changed {
  times: AtomicU64,
  heard: Notify,
}

/// Each change begins the time anew, and is asked for once.
struct Rests {
  since_change: u64,
  from: Duration,
  has_asked: bool,
}

async fn keep_suggesting(known: Weak<Inner>, window: WindowHandle, changed: Arc<Changed>, clock: Clock) {
  let mut rests: Option<Rests> = None;
  let mut was_empty_for = None;
  loop {
    let mut waits = false;
    let ask = {
      let Some(known) = known.upgrade().map(Known) else {
        return;
      };
      let change = changed.times.load(Ordering::Relaxed);
      let shown = shown(&known);
      let mut ask = None;
      if let Some(Shown {
        chat,
        reply,
        is_wanted,
        is_empty,
      }) = shown
      {
        if is_empty {
          was_empty_for = Some((chat, reply));
        }
        if is_wanted && is_empty {
          waits = true;
          if !known.0.outside.is_in_front(&window) {
            rests = None;
          } else {
            let rests = match &mut rests {
              Some(rests) if rests.since_change == change => rests,
              rests => rests.insert(Rests {
                since_change: change,
                from: clock.passed(),
                has_asked: false,
              }),
            };
            if !rests.has_asked && clock.passed().saturating_sub(rests.from) >= NOTHING_WRITTEN_FOR {
              rests.has_asked = true;
              ask = Some(Ask::Suggest { chat, reply });
            }
          }
        }
        if !is_wanted && !is_empty && was_empty_for.take_if(|it| *it == (chat, reply)).is_some() {
          ask = Some(Ask::StopSuggesting(chat));
        }
      }
      ask.map(|ask| asking(&known, ask))
    };
    if let Some(ask) = ask {
      // Why there is none is for nobody to read, and it is asked for only once.
      let _ = ask.await;
      continue;
    }
    tokio::select! {
      () = changed.heard.notified() => {}
      () = clock.after(LOOKS_AGAIN), if waits => {}
    }
  }
}

struct Shown {
  chat: ChatId,
  reply: u64,
  /// Else it is on its way.
  is_wanted: bool,
  is_empty: bool,
}

fn shown(known: &Known) -> Option<Shown> {
  connection::number(known)?;
  let is_on = known
    .0
    .settings
    .with_untracked(|settings| settings.general.suggest_next);
  let chat = known.0.shown.get_untracked();
  let number = chat.number.get_untracked()?;
  let is_there = known.0.places.now().get_untracked() == Place::Chat(number);
  let is_in_front = known.0.places.in_front().get_untracked();
  let Suggestion { reply, stage } = chat.suggestion.get_untracked()?;
  let is_wanted = match stage {
    SuggestionStage::Wanted if !is_on || !is_there || !is_in_front => return None,
    SuggestionStage::Wanted => true,
    SuggestionStage::OnItsWay => false,
    SuggestionStage::Words(_) => return None,
  };
  let is_empty = chat.editing.with_untracked(Option::is_none) && chat.draft.is_empty();
  Some(Shown {
    chat: number,
    reply,
    is_wanted,
    is_empty,
  })
}
