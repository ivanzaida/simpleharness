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
  /// The runner has gone, or needs this no longer.
  Closed,
  /// The number is that of a pane.
  Made,
  Pressed(u64, Press),
  Pointed(u64, bool),
  /// Where the left upper corner is to be.
  Dragged(u64, Point),
  Dropped(u64),
}

/// From any thread to the one that has the windows, and to that from itself where it is in the middle of something.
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
