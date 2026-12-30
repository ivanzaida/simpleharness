use std::time::Duration;

use super::super::Trouble;
use super::kinds::{UIA_CONTROLTYPE_ID, UIA_DocumentControlTypeId, UIA_EditControlTypeId};
use super::tree::Raw;

#[cfg_attr(windows, path = "controls/windows.rs")]
#[cfg_attr(target_os = "macos", path = "controls/mac.rs")]
mod system;

pub use system::{Asker, Element};

pub const USUAL_LIMITS: Limits = Limits {
  controls: 5000,
  // Edge tells of 2,400 controls in 0.2 seconds.
  at_once: Duration::from_secs(2),
  one_by_one: Duration::from_millis(1500),
  whole_reading: Duration::from_secs(5),
  slow_for: Duration::from_secs(10),
};

/// An app that is only slow answers each question in time, the last one too. So this is longer than that takes.
const LAST_ANSWER: Duration = Duration::from_secs(3);

/// Longer ones are cut. They are kept for each mark, and an open file can have megabytes.
const LONGEST_VALUE: usize = 64 * 1024;

#[derive(Clone, Copy)]
pub struct Limits {
  pub controls: usize,
  pub at_once: Duration,
  pub one_by_one: Duration,
  /// With menus and all that was looked inside. What is not asked by then is missing in it.
  pub whole_reading: Duration,
  /// Then it is asked for all at once again, for it can have been busy only for a moment. Step by step a large window is never
  /// read to its end.
  pub slow_for: Duration,
}

#[derive(Clone)]
pub struct Found {
  pub raws: Vec<Raw>,
  pub elements: Vec<Element>,
  pub slow: Slow,
}

#[derive(Clone, Copy, Default)]
pub struct Slow {
  pub controls: bool,
  pub values: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Silence {
  Gone,
  Hangs,
  NoTimeLeft,
  Stopped(Trouble),
  Failed(String),
}

impl Found {
  fn above(&self, at: usize) -> impl Iterator<Item = &Raw> {
    std::iter::successors(self.raws.get(at), |raw| self.raws.get(raw.parent?))
  }

  /// Those that stand inside a control come after it, but not all next to each other.
  fn are_inside(&self, at: usize) -> Vec<bool> {
    let mut are_inside = vec![false; self.raws.len()];
    for index in at + 1..are_inside.len() {
      are_inside[index] = self.raws[index]
        .parent
        .is_some_and(|parent| parent == at || are_inside[parent]);
    }
    are_inside
  }

  fn with_all_inside(&self, at: usize) -> impl Iterator<Item = &Raw> {
    let inside = self
      .raws
      .iter()
      .zip(self.are_inside(at))
      .filter(|(_, is_inside)| *is_inside);
    std::iter::once(&self.raws[at]).chain(inside.map(|(raw, _)| raw))
  }

  pub fn lacks_some(&self, at: usize) -> bool {
    self
      .with_all_inside(at)
      .any(|raw| raw.lacks_some_inside || raw.is_unread)
  }

  /// A slow app can tell less this time than it has before.
  pub fn replace_if_more_is_known(&mut self, at: usize, read_from_there: Self) {
    let known = |found: &Self, at| found.with_all_inside(at).filter(|raw| !raw.is_unread).count();
    if !read_from_there.lacks_some(0) || known(&read_from_there, 0) >= known(self, at) {
      self.replace_inside(at, read_from_there);
    }
  }

  /// What is not there although all around it was read is gone, whatever the app still says of it.
  pub fn graft(&mut self, branch: &Self) -> Option<usize> {
    let place = |raw: &Raw| self.raws.iter().position(|own| own.is_in_place_of(raw));
    let mut known = branch.raws.iter().enumerate().rev();
    let (nearest, mut at) = known.find_map(|(index, raw)| Some((index, place(raw)?)))?;
    let missing = branch.raws.iter().zip(&branch.elements).skip(nearest + 1);
    if missing.len() > 0 && !self.raws[at].lacks_some_inside {
      return None;
    }
    for (raw, element) in missing {
      self.raws.push(Raw {
        parent: Some(at),
        ..raw.clone()
      });
      self.elements.push(element.clone());
      at = self.raws.len() - 1;
    }
    Some(at)
  }

  fn replace_inside(&mut self, at: usize, read_from_there: Self) {
    let goes = self.are_inside(at);
    let mut left = 0;
    let places: Vec<_> = goes
      .iter()
      .map(|goes| {
        left += usize::from(!goes);
        left.saturating_sub(1)
      })
      .collect();
    let mut all = goes.iter();
    self.elements.retain(|_| all.next() == Some(&false));
    let mut all = goes.iter();
    self.raws.retain(|_| all.next() == Some(&false));
    for raw in &mut self.raws {
      raw.parent = raw.parent.map(|parent| places[parent]);
    }
    let place = |index: usize| if index == 0 { at } else { left + index - 1 };
    let parent = self.raws[at].parent;
    let new = read_from_there.raws.into_iter().zip(read_from_there.elements);
    for (index, (mut raw, element)) in new.enumerate() {
      raw.parent = raw.parent.map(place);
      if index == 0 {
        self.raws[at] = Raw { parent, ..raw };
        self.elements[at] = element;
      } else {
        self.raws.push(raw);
        self.elements.push(element);
      }
    }
  }
}

fn has_value(raw: &Raw) -> bool {
  raw.has_value || raw.range.is_some()
}

fn may_have_a_value(raw: &Raw) -> bool {
  let kind = UIA_CONTROLTYPE_ID(raw.kind);
  has_value(raw) || kind == UIA_DocumentControlTypeId || kind == UIA_EditControlTypeId
}

fn round(amount: f64) -> f64 {
  (amount * 100.0).round() / 100.0
}
