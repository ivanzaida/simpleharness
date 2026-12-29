use std::collections::VecDeque;

use lurq::core::Signal;
use simpleharness_link::chat::{MOST_BYTES_OF_PICTURES, MOST_PICTURES};

use crate::known::{Attached, Draft, OpenChat};
use crate::story::Key;

/// All that is attached is read at the same time, but comes into its draft in the order in which it was attached.
#[derive(Default)]
pub struct Queue {
  next: u64,
  read: VecDeque<Reading>,
  message: Message,
  sent: Option<Draft>,
}

struct Reading {
  number: u64,
  draft: Draft,
  pictures: usize,
  comes_from: ComesFrom,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ComesFrom {
  ThePerson,
  /// What stood in the chat before, and is there again whenever it is asked for.
  AMessage,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Message {
  #[default]
  Written,
  /// For what was attached before it was sent.
  Waits,
  /// The draft is emptied once it is taken, so what is attached now has to wait for that.
  OnItsWay,
  /// The runner answers as soon as it is saved, and says only after that in the list that an agent works.
  Taken,
}

/// How many of them there was no room for.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Over {
  pub by_number: usize,
  pub by_size: usize,
}

impl Over {
  pub fn all(self) -> usize {
    self.by_number + self.by_size
  }

  fn leaves_out(&mut self, there: &[Attached], new: Vec<Attached>) -> Vec<Attached> {
    let size = |picture: &Attached| picture.image.bytes.len();
    let (mut count, mut bytes) = (there.len(), there.iter().map(size).sum::<usize>());
    let fits = |picture: &Attached| {
      if count >= MOST_PICTURES {
        self.by_number += 1;
        return false;
      }
      if bytes + size(picture) > MOST_BYTES_OF_PICTURES {
        self.by_size += 1;
        return false;
      }
      count += 1;
      bytes += size(picture);
      true
    };
    new.into_iter().filter(fits).collect()
  }
}

impl Queue {
  pub fn of(chat: &OpenChat) -> Signal<Self> {
    chat.own(Key::Entry(0))
  }

  pub fn joins(&mut self, draft: Draft, pictures: usize, comes_from: ComesFrom) -> u64 {
    self.next += 1;
    self.read.push_back(Reading {
      number: self.next,
      draft,
      pictures,
      comes_from,
    });
    self.next
  }

  pub fn has_chosen(&mut self, number: u64, pictures: usize) {
    let own = self.read.iter_mut().find(|reading| reading.number == number);
    own.into_iter().for_each(|own| own.pictures = pictures);
  }

  /// From the click, the paste or the drop on. The box stays with its message for so long.
  pub fn is_on_its_way(&self, draft: &Draft) -> bool {
    let mut own = self.read.iter().filter(|reading| reading.draft == *draft);
    own.any(|reading| reading.comes_from == ComesFrom::ThePerson)
  }

  pub fn has_any(&self, draft: &Draft) -> bool {
    self.read.iter().any(|reading| reading.draft == *draft)
  }

  /// `None` if nobody wants it any more.
  pub fn draft_of(&self, number: u64) -> Option<Draft> {
    let own = self.read.iter().find(|reading| reading.number == number);
    own.map(|own| own.draft.clone())
  }

  pub fn is_next(&self, number: u64) -> bool {
    let Some(draft) = self.draft_of(number) else {
      return true;
    };
    let first = self.read.iter().find(|reading| reading.draft == draft);
    self.message != Message::OnItsWay && first.is_some_and(|first| first.number == number)
  }

  /// Tells whether the message goes now, and so does `sends`. `None` as with `draft_of`.
  pub fn arrives(&mut self, number: u64, pictures: Vec<Attached>) -> Option<(bool, Over)> {
    let own = self.read.iter().find(|reading| reading.number == number)?;
    let (draft, mut over) = (own.draft.clone(), Over::default());
    let pictures = match own.comes_from {
      ComesFrom::ThePerson => over.leaves_out(&draft.pictures.get_untracked(), pictures),
      ComesFrom::AMessage => pictures,
    };
    if !pictures.is_empty() {
      draft
        .pictures
        .update(|before| *before = before.iter().cloned().chain(pictures).collect());
    }
    self.read.retain(|reading| reading.number != number);
    Some((self.goes(), over))
  }

  pub fn forgets(&mut self, draft: &Draft) {
    self.read.retain(|reading| reading.draft != *draft);
  }

  pub fn moves(&mut self, from: &Draft, to: &Draft) {
    let own = self.read.iter_mut().filter(|reading| reading.draft == *from);
    own.for_each(|reading| reading.draft = to.clone());
  }

  /// In one step, for one that is being read arrives in either of the two, and only while nobody else has the queue.
  pub fn hands_over(&mut self, from: &Draft, to: &Draft) {
    to.begins_with("", &from.pictures.get_untracked());
    self.moves(from, to);
  }

  pub fn sends(&mut self, draft: Draft) -> bool {
    self.message = Message::Waits;
    self.sent = Some(draft);
    self.goes()
  }

  fn goes(&mut self) -> bool {
    let is_awaited = |reading: &Reading| Some(&reading.draft) == self.sent.as_ref();
    let goes = self.message == Message::Waits && !self.read.iter().any(is_awaited);
    if goes {
      self.message = Message::OnItsWay;
    }
    goes
  }

  /// Only one that still waits. Of any other the runner knows already.
  pub fn takes_back(&mut self) -> bool {
    let waited = self.message == Message::Waits;
    if waited {
      self.message = Message::Written;
    }
    waited
  }

  pub fn message(&self) -> Message {
    self.message
  }

  pub fn becomes(&mut self, message: Message) {
    self.message = message;
  }

  /// The next one can be on its way by then.
  pub fn is_settled(&mut self) {
    if self.message == Message::Taken {
      self.message = Message::Written;
    }
  }

  /// Without those of the next message.
  pub fn awaited(&self, draft: &Draft) -> usize {
    let count = |comes_from| {
      let own = self.read.iter().filter(|reading| reading.draft == *draft);
      let own = own.filter(|reading| reading.comes_from == comes_from);
      own.map(|reading| reading.pictures).sum::<usize>()
    };
    if self.message == Message::OnItsWay {
      return 0;
    }
    let of_a_message = count(ComesFrom::AMessage);
    let there = draft.pictures.with_untracked(|pictures| pictures.len()) + of_a_message;
    of_a_message + count(ComesFrom::ThePerson).min(MOST_PICTURES.saturating_sub(there))
  }
}

pub fn is_on_its_way(chat: &OpenChat) -> bool {
  Queue::of(chat).with_untracked(|queue| queue.is_on_its_way(&chat.in_box_untracked()))
}

pub fn change<T>(queue: &Signal<Queue>, change: impl FnOnce(&mut Queue) -> T) -> T {
  let mut answer = None;
  queue.update(|queue| answer = Some(change(queue)));
  answer.expect("`update` always calls it")
}
