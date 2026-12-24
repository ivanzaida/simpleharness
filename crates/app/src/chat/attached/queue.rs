use std::collections::VecDeque;

use lurq::core::Signal;

use crate::known::OpenChat;
use crate::story::Key;

/// All that is attached is read at the same time, but comes into the draft in the order in which it was attached.
#[derive(Default)]
pub struct Queue {
  next: u64,
  read: VecDeque<Reading>,
  message: Message,
}

struct Reading {
  number: u64,
  pictures: usize,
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

impl Queue {
  pub fn of(chat: &OpenChat) -> Signal<Self> {
    chat.own(Key::Entry(0))
  }

  pub fn joins(&mut self, pictures: usize) -> u64 {
    self.next += 1;
    self.read.push_back(Reading {
      number: self.next,
      pictures,
    });
    self.next
  }

  pub fn is_next(&self, number: u64) -> bool {
    self.message != Message::OnItsWay && self.read.front().is_some_and(|first| first.number == number)
  }

  /// Tells whether the message goes now, and so does `sends`.
  pub fn leaves(&mut self) -> bool {
    self.read.pop_front();
    self.goes()
  }

  pub fn sends(&mut self) -> bool {
    self.message = Message::Waits;
    self.goes()
  }

  fn goes(&mut self) -> bool {
    let goes = self.message == Message::Waits && self.read.is_empty();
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

  /// Without those of the next message.
  pub fn awaited(&self) -> usize {
    match self.message {
      Message::OnItsWay => 0,
      _ => self.read.iter().map(|reading| reading.pictures).sum(),
    }
  }
}

pub fn change<T>(queue: &Signal<Queue>, change: impl FnOnce(&mut Queue) -> T) -> T {
  let mut answer = None;
  queue.update(|queue| answer = Some(change(queue)));
  answer.expect("`update` always calls it")
}
