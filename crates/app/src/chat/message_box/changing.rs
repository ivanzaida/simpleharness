use std::collections::BTreeMap;
use std::sync::Arc;

use simpleharness_link::chat::{Message, Waiting};
use simpleharness_link::messages::{TakenOut, With};
use simpleharness_link::turn::Image;
use simpleharness_ui::clock::Clock;

use super::just_put::{is_just_put, is_put};
use crate::chat::refused::forget_all_refused;
use crate::desk::Desk;
use crate::known::{Attached, Draft, Editing, Edits, OpenChat};
use crate::story::Key;

/// With what was in the box at the latest press. The runner answers each time with the whole message, and may need longer than a
/// double click.
#[derive(Default)]
struct AskedFor(BTreeMap<u64, InBox>);

impl AskedFor {
  fn has_gone_on(&self, chat: &OpenChat, planned: u64) -> bool {
    chat.sending.get_untracked() || !chat.is_shown() || self.0.get(&planned) != Some(&in_box(chat))
  }
}

pub fn changes(desk: &Desk, chat: &OpenChat, waiting: u64) {
  let is_asked_back = chat.asked_back.with_untracked(|asked| asked.contains(&waiting));
  if chat.sending.get_untracked() || is_just_put(desk, chat) || is_asked_back {
    return;
  }
  if chat
    .planned
    .with_untracked(|planned| planned.iter().any(|row| row.number == waiting))
  {
    return changes_a_planned(desk, chat, waiting);
  }
  let rows = chat.waiting.get_untracked();
  let Some(row) = rows.iter().find(|row| row.number == waiting).cloned() else {
    return;
  };
  let (clock, own, before) = (desk.clock.clone(), chat.clone(), in_box(chat));
  chat.take_out(waiting, move |taken| match taken {
    Ok(Some(taken)) if has_gone_on(&own, waiting, &before) => own.put_back(row, taken),
    Ok(Some(taken)) => comes(&clock, &own, row, taken),
    Ok(None) => {}
    Err(refusal) => own.refused.set(Some(refusal.into())),
  });
  // lurq keeps the focus there when the box gets another text.
  goes_to_the_box(desk, chat);
}

fn changes_a_planned(desk: &Desk, chat: &OpenChat, planned: u64) {
  let asked_for = chat.own::<AskedFor>(Key::Entry(0));
  let mut is_new = false;
  asked_for.update(|AskedFor(all)| is_new = all.insert(planned, in_box(chat)).is_none());
  if is_new {
    let (clock, own) = (desk.clock.clone(), chat.clone());
    chat.hold_planned(planned, move |held| {
      match held {
        Ok(Some(_)) if asked_for.with_untracked(|asked| asked.has_gone_on(&own, planned)) => {
          own.let_go_planned(planned)
        }
        Ok(Some(TakenOut { message, with, times })) => {
          let what = Edits::Planned {
            number: planned,
            times: times.unwrap_or_else(|| unreachable!("the runner says when a planned one goes")),
            chosen_before: own.chosen.get_untracked(),
          };
          is_in_box(&clock, &own, message, with, what);
        }
        Ok(None) => {}
        Err(refusal) => own.refused.set(Some(refusal.into())),
      }
      asked_for.update(|AskedFor(all)| _ = all.remove(&planned));
    });
  }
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

type InBox = (Draft, String, Arc<[Attached]>);

fn in_box(chat: &OpenChat) -> InBox {
  let draft = chat.in_box_untracked();
  let (text, pictures) = (draft.text.get_untracked(), draft.pictures.get_untracked());
  (draft, text, pictures)
}

/// If it takes long, the person does something else, and the rest of a sentence would go on in the message that comes.
fn has_gone_on(chat: &OpenChat, waiting: u64, before: &InBox) -> bool {
  let is_late = chat.asked_back.with_untracked(|asked| asked.contains(&waiting));
  chat.sending.get_untracked() || is_late && (!chat.is_shown() || in_box(chat) != *before)
}

fn comes(clock: &Clock, chat: &OpenChat, row: Arc<Waiting>, taken: TakenOut) {
  let TakenOut { message, with, .. } = taken.clone();
  let what = Edits::Waiting {
    row,
    taken: taken.into(),
    chosen_before: chat.chosen.get_untracked(),
  };
  is_in_box(clock, chat, message, with, what);
}

fn is_in_box(clock: &Clock, chat: &OpenChat, message: Message, with: With, what: Edits) {
  forget_all_refused(chat);
  // The box tells its pictures apart by their bytes, and the same one can be in a message twice.
  let pictures = message.images.into_iter().map(|Image { media_type, bytes }| {
    let bytes = Arc::from(&*bytes);
    Attached::from(Image { media_type, bytes })
  });
  let editing = Editing {
    draft: Draft::new(message.text, pictures.collect()),
    what,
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
