use std::sync::Arc;
use std::time::Duration;

use simpleharness_link::chat::Now;
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::signals::{set, until};

use crate::chat::attached::queue::{Message, Queue, change};
use crate::chat::attached::{LeftOut, NoLongerKept};
use crate::chat::going_back::StayAfterAll;
use crate::desk::Desk;
use crate::known::{Draft, OpenChat};
use crate::story::Key;

const AT_MOST: Duration = Duration::from_secs(1);

/// It stays marked when what the runner said of it is closed.
#[derive(Clone, Default)]
pub struct RefusedPicture(Option<Arc<[u8]>>);

impl RefusedPicture {
  pub fn is(&self, bytes: &Arc<[u8]>) -> bool {
    self.0.as_ref().is_some_and(|refused| Arc::ptr_eq(refused, bytes))
  }
}

pub fn forget_refused(chat: &OpenChat, picture: &Arc<[u8]>) {
  let refused = chat.own::<RefusedPicture>(Key::Entry(0));
  if !refused.with_untracked(|refused| refused.is(picture)) {
    return;
  }
  refused.set(RefusedPicture::default());
  let is_said = chat.refused.with_untracked(|refused| {
    let kind = refused.as_ref().map(|refused| &refused.refusal.kind);
    matches!(kind, Some(FailureKind::Picture(_)))
  });
  if is_said {
    chat.refused.set(None);
  }
}

pub fn send(desk: &Desk, chat: &OpenChat) {
  let queue = Queue::of(chat);
  if queue.with_untracked(Queue::message) != Message::Written {
    return;
  }
  chat.own::<RefusedPicture>(Key::Entry(0)).set(RefusedPicture::default());
  set(&chat.refused, None);
  // What is left out after this has been read by nobody when the message goes, so it stands there until the next one.
  set(&chat.own(Key::Entry(0)), LeftOut::default());
  set(&chat.own(Key::Entry(0)), NoLongerKept::default());
  set(&chat.own(Key::Entry(0)), StayAfterAll::default());
  // Also while it only waits, for the project of a new chat may not change any more. It comes first: after `sends` the thread that
  // reads the last picture can let the message go.
  chat.waits();
  let draft = chat.in_box_untracked();
  if change(&queue, |queue| queue.sends(draft)) {
    goes(desk, chat);
  }
}

pub fn goes(desk: &Desk, chat: &OpenChat) {
  let queue = Queue::of(chat);
  let draft = chat.in_box_untracked();
  let pictures = draft.pictures.get_untracked();
  let is_empty = pictures.is_empty() && draft.text.with_untracked(|text| text.trim().is_empty());
  // What it has waited for can have been no picture, and its account can have gone meanwhile.
  if is_empty || chat.goes_with().is_none() {
    change(&queue, |queue| queue.becomes(Message::Written));
    chat.waits_no_more();
    return;
  }
  chat.send();
  let (chat, clock) = (chat.clone(), desk.clock.clone());
  desk.runtime().spawn(async move {
    until(&chat.sending, |is_sending| !is_sending).await;
    let kind = chat
      .refused
      .with_untracked(|refused| Some(refused.as_ref()?.refusal.kind.clone()));
    if let Some(FailureKind::Picture(at)) = kind {
      let refused = pictures.get(at).map(|picture| picture.image.bytes.clone());
      chat.own(Key::Entry(0)).set(RefusedPicture(refused));
    }
    if is_taken(&chat, &draft) {
      change(&queue, |queue| {
        queue.moves(&draft, &chat.draft);
        queue.becomes(Message::Taken);
      });
      let works = until(&chat.listed, |listed| {
        listed.as_ref().is_some_and(|listed| listed.chat.now != Now::Idle)
      });
      tokio::select! {
        () = works => {}
        () = clock.after(AT_MOST) => {}
      }
    }
    change(&queue, |queue| queue.becomes(Message::Written));
  });
}

pub fn stop(chat: &OpenChat) {
  if change(&Queue::of(chat), Queue::takes_back) {
    chat.waits_no_more();
  } else {
    chat.stop();
  }
}

fn is_taken(chat: &OpenChat, sent: &Draft) -> bool {
  let is_over = match chat.draft == *sent {
    true => sent.is_empty(),
    false => chat.in_box_untracked() != *sent,
  };
  is_over && chat.refused.with_untracked(Option::is_none)
}
