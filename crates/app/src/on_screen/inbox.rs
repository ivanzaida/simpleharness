use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use simpleharness_link::on_screen::{Order, Point};
use simpleharness_ui::marks::Press;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const HAS_WORDS: u32 = WM_APP;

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
  reader: isize,
}

impl Inbox {
  pub fn of(reader: HWND) -> Self {
    Self {
      words: Arc::default(),
      reader: reader as isize,
    }
  }

  pub fn put(&self, word: Word) {
    self.words().push_back(word);
    self.calls();
  }

  pub fn take(&self) -> Option<Word> {
    self.words().pop_front()
  }

  pub fn calls_again_for_the_rest(&self) {
    if !self.words().is_empty() {
      self.calls();
    }
  }

  fn calls(&self) {
    // SAFETY: no pointer is handed over, and once the window has gone it is an error like any other.
    unsafe {
      PostMessageW(self.reader as HWND, HAS_WORDS, 0, 0);
    }
  }

  fn words(&self) -> MutexGuard<'_, VecDeque<Word>> {
    self.words.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
