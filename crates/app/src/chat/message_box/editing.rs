use std::sync::Arc;

use simpleharness_link::chat::Picture;
use simpleharness_ui::signals::set;

use crate::chat::attached::queue::{Queue, change};
use crate::chat::attached::{Attaching, NoLongerKept};
use crate::desk::Desk;
use crate::known::{Draft, Editing, OpenChat, Opening};
use crate::story::Key;

pub fn begins(desk: &Desk, chat: &OpenChat, message: u64, text: &str, pictures: Arc<[Picture]>) {
  if chat.sending.get_untracked() {
    return;
  }
  leaves(chat);
  let draft = Draft::new(text.to_owned(), Arc::default());
  chat.editing.set(Some(Arc::new(Editing { message, draft })));
  let attaching = Attaching {
    desk: desk.clone(),
    chat: chat.clone(),
  };
  attaching.kept_with_a_message(&pictures);
  desk.places.to_message_box();
}

pub fn ends(desk: &Desk, chat: &OpenChat) {
  if chat.sending.get_untracked() {
    return;
  }
  leaves(chat);
  desk.places.to_message_box();
}

fn leaves(chat: &OpenChat) {
  if let Some(editing) = chat.editing.get_untracked() {
    chat.editing.set(None);
    change(&Queue::of(chat), |queue| queue.forgets(&editing.draft));
    set(&chat.own(Key::Entry(0)), NoLongerKept::default());
  }
}

/// Another window can go back behind the message that is edited here, and what was written here is not to go with it.
pub fn outlives_its_message(chat: &OpenChat) -> impl Fn() + Send + Sync + use<> {
  let chat = chat.clone();
  move || {
    let (editing, lines) = (chat.editing.get(), chat.lines.get());
    let (is_sending, opening) = (chat.sending.get(), chat.opening.get());
    let Some(editing) = editing.filter(|_| !is_sending && opening == Opening::There) else {
      return;
    };
    let is_there = lines.iter().any(|line| line.key == Key::Entry(editing.message));
    if !is_there {
      goes_into_the_draft(&chat, &editing);
    }
  }
}

pub fn goes_into_the_draft(chat: &OpenChat, editing: &Editing) {
  let Draft { text, pictures } = &editing.draft;
  chat.draft.begins_with(&text.get_untracked(), &pictures.get_untracked());
  change(&Queue::of(chat), |queue| queue.moves(&editing.draft, &chat.draft));
  chat.editing.set(None);
}
