use std::collections::VecDeque;
use std::mem;

use futures_util::future::{BoxFuture, Shared};
use lurq::core::Signal;

use super::Read;
use crate::known::{Attached, Draft, OpenChat};
use crate::story::Key;

/// All that is attached is read at the same time, but comes into its draft in the order in which it was attached.
#[derive(Default)]
pub struct Queue {
  next: u64,
  /// The window in which files are chosen can stay open while another message comes into the box.
  choosing: Vec<Choosing>,
  read: VecDeque<Reading>,
  message: Message,
  sent: Option<Draft>,
}

struct Choosing {
  number: u64,
  draft: Draft,
}

struct Reading {
  number: u64,
  draft: Draft,
  what: ToRead,
}

pub struct ToRead {
  pub pictures: usize,
  pub read: Shared<BoxFuture<'static, Read>>,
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

  pub fn joins(&mut self, what: ToRead, draft: Draft) -> u64 {
    self.next += 1;
    self.read.push_back(Reading {
      number: self.next,
      draft,
      what,
    });
    self.next
  }

  pub fn begins_to_choose(&mut self, draft: Draft) -> u64 {
    self.next += 1;
    self.choosing.push(Choosing {
      number: self.next,
      draft,
    });
    self.next
  }

  /// `None` as with `draft_of`.
  pub fn has_chosen(&mut self, choosing: u64, what: ToRead) -> Option<u64> {
    let at = self.choosing.iter().position(|one| one.number == choosing)?;
    let Choosing { draft, .. } = self.choosing.remove(at);
    Some(self.joins(what, draft))
  }

  pub fn times_choosing(&self, draft: &Draft) -> usize {
    self.choosing.iter().filter(|one| one.draft == *draft).count()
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

  /// Tells whether the message goes now, and so does `sends`. `None` as with `draft_of`, and nobody can give the draft away between
  /// that and the pictures.
  pub fn arrives(&mut self, number: u64, pictures: Vec<Attached>) -> Option<bool> {
    let draft = self.draft_of(number)?;
    if !pictures.is_empty() {
      draft
        .pictures
        .update(|before| *before = before.iter().cloned().chain(pictures).collect());
    }
    self.read.retain(|reading| reading.number != number);
    Some(self.goes())
  }

  pub fn gives_away(&mut self, draft: &Draft) -> Vec<ToRead> {
    let (own, others) = mem::take(&mut self.read)
      .into_iter()
      .partition::<Vec<_>, _>(|reading| reading.draft == *draft);
    self.read = others.into();
    own.into_iter().map(|reading| reading.what).collect()
  }

  pub fn forgets(&mut self, draft: &Draft) {
    self.read.retain(|reading| reading.draft != *draft);
    self.choosing.retain(|one| one.draft != *draft);
  }

  pub fn moves(&mut self, from: &Draft, to: &Draft) {
    let own = self.read.iter_mut().filter(|reading| reading.draft == *from);
    own.for_each(|reading| reading.draft = to.clone());
    let own = self.choosing.iter_mut().filter(|one| one.draft == *from);
    own.for_each(|one| one.draft = to.clone());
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
    let own = self.read.iter().filter(|reading| reading.draft == *draft);
    match self.message {
      Message::OnItsWay => 0,
      _ => own.map(|reading| reading.what.pictures).sum(),
    }
  }
}

pub fn change<T>(queue: &Signal<Queue>, change: impl FnOnce(&mut Queue) -> T) -> T {
  let mut answer = None;
  queue.update(|queue| answer = Some(change(queue)));
  answer.expect("`update` always calls it")
}
