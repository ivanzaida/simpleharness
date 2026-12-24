use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use simpleharness_link::messages::{Ask, With};
use simpleharness_link::settings::Change;

use crate::desk::Desk;
use crate::known::{Choosing, OpenChat};

/// It tells one choice after the other, or the runner could hear the last one first.
#[derive(Clone)]
pub struct Begins {
  desk: Desk,
  chat: OpenChat,
  waiting: Arc<Mutex<Waiting>>,
}

#[derive(Default)]
struct Waiting {
  is_busy: bool,
  next: VecDeque<With>,
}

impl Begins {
  pub fn new(desk: &Desk, chat: &OpenChat) -> Self {
    Self {
      desk: desk.clone(),
      chat: chat.clone(),
      waiting: Arc::default(),
    }
  }

  pub fn with(&self, with: With) {
    {
      let mut waiting = self.waiting();
      waiting.next.push_back(with);
      if waiting.is_busy {
        return;
      }
      waiting.is_busy = true;
    }
    let begins = self.clone();
    self.desk.spawn(async move {
      while let Some(With { account, model, effort }) = begins.next() {
        let change = Change::AccountModel { account, model, effort };
        let taken = begins.desk.known.ask(Ask::Change(change)).await;
        begins.chat.chose(Choosing::Agent, taken.map(|_| ()));
      }
    });
  }

  fn next(&self) -> Option<With> {
    let mut waiting = self.waiting();
    let next = waiting.next.pop_front();
    waiting.is_busy = next.is_some();
    next
  }

  fn waiting(&self) -> MutexGuard<'_, Waiting> {
    self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
