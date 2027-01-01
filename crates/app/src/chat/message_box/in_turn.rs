use std::collections::VecDeque;
use std::mem;
use std::sync::Mutex;

use lurq::core::Signal;

use super::sent::typed_since;
use crate::known::{OpenChat, lock};
use crate::story::Key;

type Act = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct InTurn {
  /// A new chat that begins has its next box before the last one is gone.
  boxes: usize,
  acts: Mutex<VecDeque<Act>>,
}

impl InTurn {
  fn takes(&mut self) -> VecDeque<Act> {
    mem::take(&mut *lock(&self.acts))
  }
}

/// A runner answers on another thread. What is typed or pasted there between a look at the box and a change of it would be lost,
/// so the window does both between two inputs. Without a box there is no input, and nobody who would do it later.
pub fn in_turn(chat: &OpenChat, act: impl FnOnce() + Send + 'static) {
  let mut act: Option<Act> = Some(Box::new(act));
  chat.own::<InTurn>(Key::Entry(0)).update(|turns| {
    if turns.boxes > 0 {
      lock(&turns.acts).extend(act.take());
    }
  });
  if let Some(act) = act {
    act();
  }
}

pub fn box_opens(chat: &OpenChat) {
  chat.own::<InTurn>(Key::Entry(0)).update(|turns| turns.boxes += 1);
}

pub fn box_closes(chat: &OpenChat) {
  ends(chat, 1);
}

/// The window does nothing more by itself.
pub fn all_boxes_close(chat: &OpenChat) {
  ends(chat, usize::MAX);
}

fn ends(chat: &OpenChat, boxes: usize) {
  let mut left = VecDeque::new();
  chat.own::<InTurn>(Key::Entry(0)).update(|turns| {
    turns.boxes = turns.boxes.saturating_sub(boxes);
    if turns.boxes == 0 {
      left = turns.takes();
    }
  });
  left.into_iter().for_each(|act| act());
}

pub fn has_acts(chat: &OpenChat) -> bool {
  chat
    .own::<InTurn>(Key::Entry(0))
    .with(|turns| !lock(&turns.acts).is_empty())
}

/// None of them while an input method writes a word, for lurq puts that where it began. Also what these lead to: a key that was pressed before the next input is not to find what that one has done.
pub fn acts(chat: &OpenChat) {
  let turns = chat.own::<InTurn>(Key::Entry(0));
  while has_acts_now(&turns) && !typed_since(chat).is_composing() {
    let mut now = VecDeque::new();
    turns.update(|turns| now = turns.takes());
    now.into_iter().for_each(|act| act());
  }
}

fn has_acts_now(turns: &Signal<InTurn>) -> bool {
  turns.with_untracked(|turns| !lock(&turns.acts).is_empty())
}
