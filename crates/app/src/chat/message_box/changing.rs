use std::sync::Arc;

use simpleharness_link::messages::TakenOut;
use simpleharness_link::turn::Image;
use simpleharness_ui::clock::Clock;

use super::just_put::{is_just_put, is_put};
use crate::chat::refused::forget_all_refused;
use crate::desk::Desk;
use crate::known::{Attached, Draft, Editing, Edits, OpenChat};

pub fn changes(desk: &Desk, chat: &OpenChat, waiting: u64) {
  let is_asked_back = chat.asked_back.with_untracked(|asked| asked.contains(&waiting));
  if chat.sending.get_untracked() || is_just_put(desk, chat) || is_asked_back {
    return;
  }
  let (clock, own) = (desk.clock.clone(), chat.clone());
  chat.take_out(waiting, move |taken| match taken {
    Ok(Some(taken)) => comes(&clock, &own, waiting, taken),
    Ok(None) => {}
    Err(refusal) => own.refused.set(Some(refusal.into())),
  });
  // lurq keeps the focus there when the box gets another text.
  goes_to_the_box(desk, chat);
}

pub fn changes_the_last(desk: &Desk, chat: &OpenChat) {
  let last = chat
    .waiting
    .with_untracked(|waiting| waiting.last().map(|last| last.number));
  if let Some(last) = last {
    changes(desk, chat, last);
  }
}

fn comes(clock: &Clock, chat: &OpenChat, number: u64, taken: TakenOut) {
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
  is_put(clock, chat);
}

pub fn removes(desk: &Desk, chat: &OpenChat, waiting: u64) {
  let own = chat.clone();
  chat.take_out(waiting, move |taken| {
    if let Err(refusal) = taken {
      own.refused.set(Some(refusal.into()));
    }
  });
  goes_to_the_box(desk, chat);
}

pub fn sends_now(desk: &Desk, chat: &OpenChat, waiting: u64) {
  chat.send_now(waiting);
  goes_to_the_box(desk, chat);
}

/// A second Enter that was meant for the row sends nothing there, and a second Up brings no other message.
fn goes_to_the_box(desk: &Desk, chat: &OpenChat) {
  is_put(&desk.clock, chat);
  desk.places.to_message_box();
}
