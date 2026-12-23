//! How much memory a piece of code takes, for the tests: no decoder tells it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
  /// What this thread has taken and not given back. It is below zero if the thread gave back what others took.
  static TAKEN: Cell<i64> = const { Cell::new(0) };
  static MOST: Cell<i64> = const { Cell::new(0) };
}

struct Counting;

#[global_allocator]
static COUNTING: Counting = Counting;

fn count(bytes: i64) {
  // A thread that is about to end has these no more.
  let _ = TAKEN.try_with(|taken| {
    taken.set(taken.get() + bytes);
    let _ = MOST.try_with(|most| most.set(most.get().max(taken.get())));
  });
}

// SAFETY: the system's allocator does all of it.
unsafe impl GlobalAlloc for Counting {
  unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
    count(layout.size() as i64);
    unsafe { System.alloc(layout) }
  }

  unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
    count(layout.size() as i64);
    unsafe { System.alloc_zeroed(layout) }
  }

  unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
    count(-(layout.size() as i64));
    unsafe { System.dealloc(memory, layout) }
  }

  unsafe fn realloc(&self, memory: *mut u8, layout: Layout, size: usize) -> *mut u8 {
    // For a moment there may be both.
    count(size as i64);
    count(-(layout.size() as i64));
    unsafe { System.realloc(memory, layout, size) }
  }
}

/// The most bytes that this thread had at once while `run` was at work, beside those that it had before.
pub fn most_during<T>(run: impl FnOnce() -> T) -> (T, u64) {
  let before = TAKEN.get();
  MOST.set(before);
  let result = run();
  (result, (MOST.get() - before) as u64)
}
