use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::automation::Automation;
use super::not_among;
use crate::hands::Trouble;
use crate::hands::look::Element;
use crate::hands::patience::Free;
use crate::hands::stop::View;

#[cfg_attr(windows, path = "control/windows.rs")]
#[cfg_attr(target_os = "macos", path = "control/mac.rs")]
mod system;

const NO_VALUE: &str = "Its value cannot be set. Use `press`, `click` or `type` for it.";
const AT_ITS_END: &str = "It is at its end already, so nothing scrolls further that way.";
/// A person turns a wheel by one notch and moves a text by as many lines.
const LINES: i32 = 3;
pub const NOT_BY_CONTROL: &str = "It does not scroll that way.";
/// Nobody hears it any more.
const GIVEN_UP: &str = "It was given up.";

pub enum Failed {
  NothingDone(Trouble),
  Halfway(Trouble),
}

/// Whoever asks an app gives up after a while, and tells how it went. What the app was not asked by then must not be done any
/// more: it would come in between the next actions.
#[derive(Clone, Default)]
pub struct Leave(Arc<Mutex<Progress>>);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Progress {
  #[default]
  NothingDone,
  Begun,
  GivenUp,
}

impl Leave {
  fn scroll(&self, view: &View, mut line: impl FnMut() -> Result<(), Failed>) -> Result<(), Failed> {
    for _ in 0..LINES {
      self.run(view, &mut line)??;
    }
    Ok(())
  }

  fn run<T>(&self, view: &View, deed: impl FnOnce() -> T) -> Result<T, Failed> {
    view.check().map_err(|why| {
      if self.has_begun() {
        Failed::Halfway(why)
      } else {
        Failed::NothingDone(why)
      }
    })?;
    if !self.begin() {
      return Err(refused(GIVEN_UP));
    }
    Ok(deed())
  }

  pub fn begin(&self) -> bool {
    let mut progress = self.progress();
    if *progress != Progress::GivenUp {
      *progress = Progress::Begun;
    }
    *progress == Progress::Begun
  }

  pub fn has_begun(&self) -> bool {
    *self.progress() == Progress::Begun
  }

  pub fn give_up(&self) -> GaveUp {
    match mem::replace(&mut *self.progress(), Progress::GivenUp) {
      Progress::Begun => GaveUp::Halfway,
      _ => GaveUp::BeforeAnything,
    }
  }

  fn progress(&self) -> MutexGuard<'_, Progress> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GaveUp {
  BeforeAnything,
  Halfway,
}

#[derive(Clone)]
pub struct Asked {
  pub view: View,
  pub element: Free<Element>,
  #[cfg_attr(not(windows), expect(dead_code, reason = "a control of macOS is asked by itself"))]
  pub automation: Automation,
  pub app: String,
  pub leave: Leave,
}

fn takes_none(others: &[String], why: &str) -> Failed {
  match others.is_empty() {
    true => refused(why),
    false => Failed::NothingDone(not_among(others)),
  }
}

fn refused(why: &str) -> Failed {
  Failed::NothingDone(Trouble::Refused(why.into()))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn hands_stop_scrolling_a_control_when_the_sign_disappears_or_esc_is_pressed() {
    use crate::hands::{Stop, Why};

    for after in [1, LINES] {
      let stop = Stop::never();
      let view = stop.view();
      let mut count = 0;
      let mut scroll = || {
        count += 1;
        if count == after {
          stop.watched(false);
        }
        Ok(())
      };
      let result = super::super::notches(80, 0).try_for_each(|_| {
        let leave = Leave::default();
        leave.scroll(&view, &mut scroll)
      });
      assert!(matches!(
        result,
        Err(Failed::NothingDone(Trouble::Changed) | Failed::Halfway(Trouble::Changed))
      ));
      assert_eq!(count, after);
      stop.watched(true);
      let leave = Leave::default();
      assert!(leave.run(&view, || count += 1).is_err());
      let fresh = stop.view();
      stop.now(Why::Esc);
      assert!(matches!(
        leave.run(&fresh, || count += 1),
        Err(Failed::NothingDone(Trouble::Stopped(Why::Esc)))
      ));
      assert_eq!(count, after);
    }
  }

  #[test]
  fn hands_do_nothing_more_once_they_have_given_up() {
    let leave = Leave::default();
    assert!(leave.begin() && leave.begin());
    assert_eq!(leave.give_up(), GaveUp::Halfway);
    assert!(!leave.begin());

    let leave = Leave::default();
    assert_eq!(leave.give_up(), GaveUp::BeforeAnything);
    assert!(!leave.begin());
  }
}
