use std::sync::Arc;

use simpleharness_link::messages::TakenOut;
use simpleharness_link::turn::Image;

use super::just_put::{is_just_put, is_put};
use crate::chat::refused::forget_all_refused;
use crate::desk::Desk;
use crate::known::{Attached, Draft, Editing, Edits, OpenChat};
use crate::story::Key;

#[derive(Clone, Copy, Default)]
struct IsOnItsWay(bool);

pub fn changes(desk: &Desk, chat: &OpenChat, waiting: u64) {
  let is_on_its_way = chat.own::<IsOnItsWay>(Key::Entry(0));
  if chat.sending.get_untracked() || is_just_put(desk, chat) || is_on_its_way.get_untracked().0 {
    return;
  }
  is_on_its_way.set(IsOnItsWay(true));
  let (taken, kept_open) = (chat.take_out(waiting), chat.keep_open());
  let (known, desk, chat) = (desk.known.clone(), desk.clone(), chat.clone());
  known.spawn(async move {
    let _kept_open = kept_open;
    let taken = taken.await;
    is_on_its_way.set(IsOnItsWay(false));
    match taken {
      Ok(Some(taken)) => comes(&desk, &chat, waiting, taken),
      Ok(None) => {}
      Err(refusal) => chat.refused.set(Some(refusal.into())),
    }
    if desk.known.shown().get_untracked() == chat {
      desk.places.to_message_box();
    }
  });
}

pub fn changes_the_last(desk: &Desk, chat: &OpenChat) {
  let last = chat
    .waiting
    .with_untracked(|waiting| waiting.last().map(|last| last.number));
  if let Some(last) = last {
    changes(desk, chat, last);
  }
}

fn comes(desk: &Desk, chat: &OpenChat, number: u64, taken: TakenOut) {
  // What was in the box can have been sent meanwhile.
  if chat.sending.get_untracked() {
    chat.put_back(number, taken);
    return;
  }
  forget_all_refused(chat);
  let TakenOut { message, with } = taken.clone();
  // The box tells its pictures apart by their bytes, and the same one can be in a message twice.
  let pictures = message.images.into_iter().map(|Image { media_type, bytes }| {
    let bytes = Arc::from(&*bytes);
    Attached::from(Image { media_type, bytes })
  });
  let editing = Editing {
    draft: Draft::new(message.text, pictures.collect()),
    what: Edits::Waiting {
      number,
      taken,
      chosen_before: chat.chosen.get_untracked(),
    },
    stood_there_before: chat.editing.get_untracked(),
  };
  chat.chosen.set(Some(with));
  chat.editing.set(Some(Arc::new(editing)));
  is_put(desk, chat);
}

pub fn removes(desk: &Desk, chat: &OpenChat, waiting: u64) {
  let removed = chat.take_out(waiting);
  goes_to_the_box(desk, chat);
  let chat = chat.clone();
  desk.known.spawn(async move {
    if let Err(refusal) = removed.await {
      chat.refused.set(Some(refusal.into()));
    }
  });
}

pub fn sends_now(desk: &Desk, chat: &OpenChat, waiting: u64) {
  chat.send_now(waiting);
  goes_to_the_box(desk, chat);
}

/// A second Enter that was meant for the row sends nothing there.
fn goes_to_the_box(desk: &Desk, chat: &OpenChat) {
  is_put(desk, chat);
  desk.places.to_message_box();
}
