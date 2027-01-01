use std::sync::Arc;
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::chat::Now;
use simpleharness_link::commands::Command;
use simpleharness_link::later::When;
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::message_box::TypedSince;
use simpleharness_ui::signals::{set, until};
use simpleharness_ui::words::slash;

use super::just_put::comes_back;
use super::through::forgets_presses;
use crate::chat::attached::queue::{Message, Queue, change};
use crate::chat::attached::{Attaching, Read};
use crate::chat::goal::changes;
use crate::chat::refused::forget_all_refused;
use crate::chat::slash::{asks_for_the_goal, cannot_go, is_unsure};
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

/// Of the message that went last, and not while it is on its way.
#[derive(Clone, Copy, Default)]
struct WasTaken(bool);

pub fn typed_since(chat: &OpenChat) -> TypedSince {
  chat.own::<TypedSince>(Key::Entry(0)).get_untracked()
}

/// What is typed while the message is on its way changes the one of the draft.
#[derive(Clone, Default)]
struct PickedWhenSent(Option<Command>);

pub fn begins(chat: &OpenChat) {
  let draft = chat.in_box_untracked();
  chat.own(Key::Entry(0)).set(WasTaken(false));
  chat
    .own(Key::Entry(0))
    .set(PickedWhenSent(draft.picked.get_untracked()));
  typed_since(chat).begins(&draft.text);
}

pub fn as_it_was_sent(chat: &OpenChat) -> Draft {
  let draft = chat.in_box_untracked();
  let Some(text) = typed_since(chat).sent() else {
    return draft;
  };
  let PickedWhenSent(picked) = chat.own(Key::Entry(0)).get_untracked();
  Draft {
    text: Signal::new(text),
    picked: Signal::new(picked),
    ..draft
  }
}

pub fn forgets_picked_when_sent(chat: &OpenChat, stays: impl Fn(&Command) -> bool) {
  let picked = chat.own::<PickedWhenSent>(Key::Entry(0));
  picked.update(|PickedWhenSent(picked)| _ = picked.take_if(|picked| !stays(picked)));
}

/// Only between two inputs.
pub fn leaves_the_box(chat: &OpenChat, edited: bool) {
  let (since, sent) = (typed_since(chat), chat.in_box_untracked());
  let is_typed = |picked: &Command| {
    let at = sent.text.with_untracked(|text| slash::written(text, picked.name()));
    at.is_some_and(|at| since.is_new(&at))
  };
  let picked = sent.picked.get_untracked().filter(is_typed);
  let rest = since.ends();
  chat.own(Key::Entry(0)).set(WasTaken(true));
  if !edited {
    sent.is_emptied();
    if !rest.text.is_empty() {
      set(&sent.text, rest.text.clone());
      set(&sent.picked, picked);
      since.selects(&rest);
    }
    return;
  }
  chat.stops_editing();
  forgets_presses(chat);
  chat.caret_goes_where_the_up_key_left_it();
  if rest.text.is_empty() {
    return;
  }
  let below = chat.in_box_untracked();
  let is_blank = rest.text.trim().is_empty();
  below.text.update(|below| {
    let between = match is_blank || below.trim().is_empty() {
      true => "",
      false => "\n\n",
    };
    *below = format!("{}{between}{below}", rest.text);
  });
  if !is_blank {
    set(&below.picked, picked);
  }
  chat.caret.set(Some(rest.caret));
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

pub fn send(desk: &Desk, chat: &OpenChat, when: Option<When>, steer: bool) {
  let queue = Queue::of(chat);
  if !matches!(queue.with_untracked(Queue::message), Message::Written | Message::Taken) {
    return;
  }
  if asks_for_the_goal(chat) {
    return changes(desk, chat);
  }
  chat.own::<RefusedPicture>(Key::Entry(0)).set(RefusedPicture::default());
  // What is left out after this has been read by nobody when the message goes, so it stands there until the next one.
  forget_all_refused(chat);
  if let Some(told) = is_unsure(desk, chat) {
    let attaching = Attaching {
      desk: desk.clone(),
      chat: chat.clone(),
    };
    attaching.looks_up_first(0, async move {
      told.await;
      Read::default()
    });
  }
  // Also while it only waits, for the project of a new chat may not change any more. It comes first: after `sends` the thread that
  // reads the last picture can let the message go.
  if !chat.waits(when, steer) {
    return;
  }
  let draft = chat.in_box_untracked();
  if change(&queue, |queue| queue.sends(draft)) {
    goes(desk, chat);
  }
}

pub fn goes(desk: &Desk, chat: &OpenChat) {
  let queue = Queue::of(chat);
  let draft = chat.in_box_untracked();
  let pictures = draft.pictures.get_untracked();
  let sent = as_it_was_sent(chat);
  let is_empty = pictures.is_empty() && sent.text.with_untracked(|text| text.trim().is_empty());
  let refusal = cannot_go(chat, &sent);
  if is_empty || refusal.is_some() {
    change(&queue, |queue| queue.becomes(Message::Written));
    chat.waits_no_more();
    if let Some(refusal) = refusal {
      chat.refused.set(Some(refusal.into()));
    }
    return;
  }
  let lies_over_another = chat.editing.with_untracked(Option::is_some);
  let begins_no_turn = chat.goes_later();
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
    let is_taken = is_taken(&chat);
    if is_taken && lies_over_another {
      comes_back(&clock, &chat);
    }
    change(&queue, |queue| match is_taken {
      true => {
        queue.moves(&draft, &chat.in_box_untracked());
        queue.becomes(Message::Taken);
      }
      false => queue.becomes(Message::Written),
    });
    if is_taken && begins_no_turn {
      change(&queue, Queue::is_settled);
    } else if is_taken {
      let works = until(&chat.listed, |listed| {
        listed.as_ref().is_some_and(|listed| listed.chat.now != Now::Idle)
      });
      tokio::select! {
        () = works => {}
        () = clock.after(AT_MOST) => {}
      }
      change(&queue, Queue::is_settled);
    }
  });
}

pub fn stop(chat: &OpenChat) {
  let works = chat.is_at_work();
  let is_for_the_agent_alone = works && chat.goes_later();
  if is_for_the_agent_alone || !takes_back(chat) || works {
    chat.stop();
  }
}

pub fn takes_back(chat: &OpenChat) -> bool {
  let has_waited = change(&Queue::of(chat), Queue::takes_back);
  if has_waited {
    chat.waits_no_more();
  }
  has_waited
}

pub(super) fn is_taken(chat: &OpenChat) -> bool {
  let WasTaken(was_taken) = chat.own(Key::Entry(0)).get_untracked();
  was_taken
}
