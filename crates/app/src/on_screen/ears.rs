//! Windows does not tell everything, and nothing of a program with more rights than ours. The rest is seen by the look that is
//! taken four times a second all the same.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{
  EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_REORDER,
  EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, OBJID_WINDOW,
  WINEVENT_OUTOFCONTEXT,
};

type Heard = fn(window: i64, moves: bool);

const OF_EACH: [(u32, u32); 3] = [
  (EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER),
  (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
  (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
];
const OF_ALL: [(u32, u32); 2] = [
  (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
  (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
];
const EVERY_PROGRAM: u32 = 0;

/// Its thread has to take its messages.
#[derive(Default)]
pub struct Ears {
  hooks: HashMap<u32, Hooks>,
}

struct Hooks(Vec<HWINEVENTHOOK>);

impl Drop for Hooks {
  fn drop(&mut self) {
    for hook in &self.0 {
      // SAFETY: it is one of ours, and taken away once.
      unsafe {
        UnhookWinEvent(*hook);
      }
    }
  }
}

impl Ears {
  pub fn listen_to(&mut self, programs: &HashSet<u32>) {
    self
      .hooks
      .retain(|program, _| programs.contains(program) || *program == EVERY_PROGRAM && !programs.is_empty());
    if programs.is_empty() {
      return;
    }
    self
      .hooks
      .entry(EVERY_PROGRAM)
      .or_insert_with(|| hooks(&OF_ALL, EVERY_PROGRAM));
    for program in programs {
      self.hooks.entry(*program).or_insert_with(|| hooks(&OF_EACH, *program));
    }
  }
}

fn hooks(events: &[(u32, u32)], program: u32) -> Hooks {
  let hook = |(first, last): &(u32, u32)| {
    // SAFETY: the function stays for as long as the program, and is called on this thread.
    unsafe {
      SetWinEventHook(
        *first,
        *last,
        null_mut(),
        Some(hears),
        program,
        0,
        WINEVENT_OUTOFCONTEXT,
      )
    }
  };
  Hooks(events.iter().map(hook).filter(|hook| !hook.is_null()).collect())
}

thread_local! {
  static TELLS: Cell<Option<Heard>> = const { Cell::new(None) };
}

pub fn tell(heard: Heard) {
  TELLS.set(Some(heard));
}

unsafe extern "system" fn hears(_: HWINEVENTHOOK, event: u32, window: HWND, object: i32, child: i32, _: u32, _: u32) {
  let is_the_window = object == OBJID_WINDOW && child == 0;
  // What is in a window tells of itself as well, and of a window that has come before another its parent does.
  if (is_the_window || event == EVENT_OBJECT_REORDER)
    && let Some(tells) = TELLS.get()
  {
    tells(window as i64, event == EVENT_OBJECT_LOCATIONCHANGE);
  }
}
