use std::sync::Arc;

use super::just_put::{comes_back, has_just_come_back, is_just_put, is_put};
use super::through::{forgets_presses, is_taken_back};
use crate::chat::attached::Attaching;
use crate::chat::attached::queue::{Queue, change, is_on_its_way};
use crate::chat::refused::forget_all_refused;
use crate::desk::Desk;
use crate::known::{Draft, Editing, Edits, InQueue, Is, OpenChat, Opening};
use crate::story::{Key, Says};

pub fn begins_or_ends(desk: &Desk, chat: &OpenChat, message: u64) {
  if chat.sending.get_untracked() || is_just_put(desk, chat) || is_on_its_way(chat) {
    return;
  }
  let is_edited = chat
    .editing
    .with_untracked(|editing| editing.as_ref().and_then(|editing| editing.earlier()) == Some(message));
  if is_edited {
    ends(desk, chat);
  } else {
    begins(desk, chat, message);
  }
}

fn begins(desk: &Desk, chat: &OpenChat, message: u64) {
  let line = chat.line(Key::Entry(message));
  let says = line.as_ref().map(|line| &line.says);
  let Some(Says::You {
    text,
    pictures,
    command,
    ..
  }) = says
  else {
    return;
  };
  leaves(chat);
  // One that waits can lie over another.
  while chat.editing.with_untracked(Option::is_some) {
    leaves(chat);
  }
  let draft = Draft::new(text.clone(), Arc::default());
  draft.picked.set(command.clone());
  let editing = Editing {
    what: Edits::Earlier { entry: message },
    draft,
    stood_there_before: None,
  };
  chat.editing.set(Some(Arc::new(editing)));
  let attaching = Attaching {
    desk: desk.clone(),
    chat: chat.clone(),
  };
  attaching.kept_with_a_message(pictures);
  is_put(&desk.clock, chat);
  desk.places.to_message_box();
}

pub fn ends(desk: &Desk, chat: &OpenChat) {
  if chat.sending.get_untracked() || has_just_come_back(desk, chat) {
    return;
  }
  forgets_presses(chat);
  leaves(chat);
  chat.caret_goes_where_the_up_key_left_it();
  comes_back(&desk.clock, chat);
  desk.places.to_message_box();
}

pub fn takes_back(desk: &Desk, chat: &OpenChat) {
  let is_waiting = |editing: &Option<Arc<Editing>>| {
    matches!(
      editing.as_ref().map(|editing| &editing.what),
      Some(Edits::Waiting { .. })
    )
  };
  let is_meant = chat.editing.with_untracked(is_waiting) && !has_just_come_back(desk, chat);
  if chat.sending.get_untracked() || !is_meant {
    return;
  }
  forgets_presses(chat);
  if let Some(editing) = chat.stops_editing() {
    change(&Queue::of(chat), |queue| queue.forgets(&editing.draft));
    is_taken_back(chat, &editing);
  }
  forget_all_refused(chat);
  desk.known.has_unsent();
  chat.caret_goes_where_the_up_key_left_it();
  comes_back(&desk.clock, chat);
  desk.places.to_message_box();
}

pub fn leaves(chat: &OpenChat) {
  if let Some(editing) = chat.stops_editing() {
    // A copy gets its pictures also while it is not in the box.
    if !matches!(editing.what, Edits::Sent { .. }) {
      change(&Queue::of(chat), |queue| queue.forgets(&editing.draft));
    }
    match &editing.what {
      Edits::Earlier { .. } | Edits::Sent { .. } => {}
      Edits::Waiting { row, before, taken, .. } => {
        let (row, before) = (row.clone(), before.clone());
        chat.put_back(InQueue { row, before }, (**taken).clone());
      }
      Edits::Planned { number, held, .. } => match held.get_untracked().is {
        Is::There { .. } | Is::LeftByTheWindowBefore { .. } => chat.let_go_planned(*number),
        // Another window can have it by now.
        Is::GoneOrChanged { .. } => {}
      },
    }
  }
  // A refused picture stays marked: it can be one of the draft that comes back.
  forget_all_refused(chat);
}

/// Another window can go back behind the message that is edited here, and what was written here is not to go with it. A planned one
/// can go or be changed while nobody holds it for this window.
pub fn outlives_its_message(chat: &OpenChat) -> impl Fn() + Send + Sync + use<> {
  let chat = chat.clone();
  move || {
    let (editing, lines) = (chat.editing.get(), chat.lines.get());
    let (is_sending, opening) = (chat.sending.get(), chat.opening.get());
    let Some(editing) = editing.filter(|_| !is_sending) else {
      return;
    };
    let is_there = |message| lines.iter().any(|line| line.key == Key::Entry(message));
    match &editing.what {
      Edits::Earlier { entry } if opening == Opening::There && !is_there(*entry) => {
        goes_into_the_draft(&chat, &editing);
      }
      Edits::Planned { held, .. } => match held.get().is {
        Is::GoneOrChanged { has_own_words: true } => goes_into_the_draft(&chat, &editing),
        Is::GoneOrChanged { has_own_words: false } => leaves(&chat),
        Is::There { .. } | Is::LeftByTheWindowBefore { .. } => {}
      },
      Edits::Earlier { .. } | Edits::Waiting { .. } | Edits::Sent { .. } => {}
    }
  }
}

/// Two can want this at once, the effect and whoever has gone back in this window: only one of them may do it.
pub fn goes_into_the_draft(chat: &OpenChat, editing: &Arc<Editing>) {
  let mut is_mine = false;
  chat.editing.update(|now| {
    is_mine = now.as_ref().is_some_and(|now| Arc::ptr_eq(now, editing));
    if is_mine {
      now.clone_from(&editing.stood_there_before);
    }
  });
  if !is_mine {
    return;
  }
  // Without one the words are in the box as before, and stay for the agent that is named there.
  if editing.stood_there_before.is_some() {
    chat.chooses_as_before(editing);
  }
  chat.draft.begins_with(&editing.draft.text.get_untracked(), &[]);
  chat.draft.begins_with_command(editing.draft.picked.get_untracked());
  change(&Queue::of(chat), |queue| queue.hands_over(&editing.draft, &chat.draft));
}
