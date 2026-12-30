use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::reader::Bell;
use simpleharness_link::on_screen::{Order, Point};
use simpleharness_ui::marks::Press;

#[derive(Clone, Debug, PartialEq)]
pub enum Word {
  Order(Order),
  Closed,
  Made,
  Pressed {
    pane: u64,
    press: Press,
    /// `None` for one without the pointer.
    at: Option<Point>,
  },
  Pointed {
    pane: u64,
    is_over_it: bool,
  },
  Dragged {
    pane: u64,
    left_upper_corner: Point,
  },
  Dropped,
}

#[derive(Clone)]
pub struct Inbox {
  words: Arc<Mutex<VecDeque<Word>>>,
  bell: Bell,
}

impl Inbox {
  pub fn of(bell: Bell) -> Self {
    Self {
      words: Arc::default(),
      bell,
    }
  }

  pub fn put(&self, word: Word) {
    self.words().push_back(word);
    self.bell.rings();
  }

  pub fn take(&self) -> Option<Word> {
    self.words().pop_front()
  }

  pub fn calls_again_for_the_rest(&self) {
    if !self.words().is_empty() {
      self.bell.rings();
    }
  }

  fn words(&self) -> MutexGuard<'_, VecDeque<Word>> {
    self.words.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
