use std::sync::{Arc, Weak};
use std::time::Duration;

use lurq::app::window::WindowHandle;
use lurq::core::Effect;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Ask;
use simpleharness_ui::clock::Clock;
use tokio::sync::Notify;
use tokio_util::task::AbortOnDropHandle;

use crate::known::connection::{self, asking};
use crate::known::{Inner, Known, lock};
use crate::place::Place;

/// That a window is no longer in front lurq says only to what it draws, and of one that is minimized it may draw nothing.
const LOOKS_AGAIN: Duration = Duration::from_millis(500);

pub fn begin(known: &Known, window: WindowHandle) {
  let changed = Arc::new(Notify::new());
  let rule = {
    let (known, changed) = (Arc::downgrade(&known.0), changed.clone());
    Effect::new(move || {
      if let Some(known) = known.upgrade() {
        known.connection.with(|_| ());
        known.places.now().with(|_| ());
        known.places.in_front().get();
        changed.notify_one();
      }
    })
  };
  lock(&known.0.rules).push(rule);
  let clock = known.0.clock.clone();
  let telling = keep_telling(Arc::downgrade(&known.0), window, changed, clock);
  *lock(&known.0.looking) = Some(AbortOnDropHandle::new(known.0.runtime.spawn(telling)));
}

async fn keep_telling(known: Weak<Inner>, window: WindowHandle, changed: Arc<Notify>, clock: Clock) {
  let mut told = (None, None);
  loop {
    let (shows, looks_at, asked) = {
      let Some(known) = known.upgrade().map(Known) else {
        return;
      };
      let shows = shows(&known);
      let looks_at = shows.filter(|_| known.0.outside.is_in_front(&window));
      let runner = connection::number(&known);
      // One that is new takes it that nobody looks at anything.
      if told.0 != runner {
        told = (runner, None);
      }
      let is_news = runner.is_some() && told.1 != looks_at;
      let asked = is_news.then(|| asking(&known, Ask::LooksAt(looks_at)));
      (shows, looks_at, asked)
    };
    if let Some(asked) = asked
      && asked.await.is_ok()
    {
      told.1 = looks_at;
      if let Some((chat, known)) = looks_at.zip(known.upgrade().map(Known)) {
        // The other computer takes it away as well, but not if the window has been closed since it came.
        known.shows_notice(chat, None, 0);
      }
      continue;
    }
    tokio::select! {
      () = changed.notified() => {}
      () = clock.after(LOOKS_AGAIN), if shows.is_some() => {}
    }
  }
}

fn shows(known: &Known) -> Option<ChatId> {
  match known.0.places.now().get_untracked() {
    Place::Chat(chat) if known.0.places.in_front().get_untracked() => Some(chat),
    _ => None,
  }
}
