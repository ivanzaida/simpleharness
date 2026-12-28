use std::iter;
use std::time::Duration;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{GetUpdateRect, RDW_INVALIDATE, RDW_NOCHILDREN, RedrawWindow};

use crate::hands::patience::is_answered_within;
use crate::hands::{Handle, window};

const PIXEL: RECT = RECT {
  left: 0,
  top: 0,
  right: 1,
  bottom: 1,
};

/// Whether a key still waits for its app. Windows answers for an app before its other messages, but lets it draw only once
/// neither a message nor a key waits. So one pixel that still has to be drawn anew tells that a key may wait too.
pub struct Waiting {
  asked: Vec<Handle>,
  marked: Vec<Handle>,
  takes_marks: bool,
}

impl Waiting {
  pub fn at(field: Handle, top: Handle) -> Self {
    let mut asked = vec![field];
    // In some apps the field is of another thread than the window, and hands the key on to it.
    if window::thread_of(top) != window::thread_of(field) {
      asked.push(top);
    }
    // What is all covered by its children takes no mark, and the field can have no size.
    let above = iter::successors(Some(field), |window| window::parent(*window));
    let mut marked: Vec<_> = above.take(window::MOST_OWNERS).collect();
    if !marked.contains(&top) {
      marked.push(top);
    }
    Self {
      asked,
      marked,
      takes_marks: false,
    }
  }

  pub fn mark(&mut self) {
    for window in &self.marked {
      // SAFETY: the pixel outlives the call, and a window that is gone is refused.
      let _ = unsafe {
        RedrawWindow(
          Some((*window).into()),
          Some(&PIXEL),
          None,
          RDW_INVALIDATE | RDW_NOCHILDREN,
        )
      };
    }
    self.takes_marks |= self.is_marked();
  }

  pub fn is_marked(&self) -> bool {
    // SAFETY: it only asks, and a window that is gone has nothing to draw.
    let has_to_draw = |window: &Handle| unsafe { GetUpdateRect((*window).into(), None, false) }.as_bool();
    self.marked.iter().any(has_to_draw)
  }

  /// `false` as well if an app was so quick each time that no mark was seen.
  pub fn takes_marks(&self) -> bool {
    self.takes_marks
  }

  pub fn is_answered(&self, limit: Duration) -> bool {
    let is_answered = |window: &Handle| is_answered_within(limit, *window) || !window::exists(*window);
    self.asked.iter().all(is_answered)
  }
}

#[cfg(test)]
mod tests {
  use windows::Win32::Foundation::{LPARAM, WPARAM};
  use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, PostMessageW, WM_KEYDOWN, WM_PAINT,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
  };
  use windows::core::w;

  use super::*;

  #[test]
  fn hands_see_a_mark_until_an_app_has_come_through_its_keys() {
    let (extra, style) = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, WS_POPUP | WS_VISIBLE);
    // SAFETY: the window stands outside of every screen, belongs to this thread and is gone at the end of the test.
    unsafe {
      let made = CreateWindowExW(
        extra,
        w!("STATIC"),
        w!(""),
        style,
        -9_000,
        -4_000,
        9,
        9,
        None,
        None,
        None,
        None,
      );
      let window = made.unwrap();
      let next = || {
        let mut message = MSG::default();
        PeekMessageW(&mut message, Some(window), 0, 0, PM_REMOVE)
          .as_bool()
          .then(|| {
            DispatchMessageW(&message);
            message.message
          })
      };
      while next().is_some() {}
      let mut waiting = Waiting::at(window.into(), window.into());
      assert!(!waiting.is_marked() && !waiting.takes_marks());
      for _ in 0..2 {
        PostMessageW(Some(window), WM_KEYDOWN, WPARAM(0), LPARAM(0)).unwrap();
      }
      waiting.mark();
      for _ in 0..2 {
        assert!(waiting.is_marked() && waiting.takes_marks());
        assert_eq!(next(), Some(WM_KEYDOWN));
      }
      assert!(waiting.is_marked());
      assert_eq!(next(), Some(WM_PAINT));
      assert!(!waiting.is_marked() && waiting.takes_marks());
      DestroyWindow(window).unwrap();
    }
  }
}
