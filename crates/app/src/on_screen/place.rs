use std::collections::HashMap;

use simpleharness_link::on_screen::Point;

/// In the pixels that the monitors really have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
  pub left: i32,
  pub top: i32,
  pub right: i32,
  pub bottom: i32,
}

impl Area {
  pub fn at(left: i32, top: i32, (width, height): (i32, i32)) -> Self {
    Self {
      left,
      top,
      right: left.saturating_add(width),
      bottom: top.saturating_add(height),
    }
  }

  pub fn width(self) -> i32 {
    self.right.saturating_sub(self.left)
  }

  pub fn height(self) -> i32 {
    self.bottom.saturating_sub(self.top)
  }

  pub fn size(self) -> (i32, i32) {
    (self.width(), self.height())
  }

  pub fn has(self, at: Point) -> bool {
    (self.left..self.right).contains(&at.x) && (self.top..self.bottom).contains(&at.y)
  }

  pub fn holds(self, other: Self) -> bool {
    self.common(other) == Some(other)
  }

  pub fn common(self, other: Self) -> Option<Self> {
    let common = Self {
      left: self.left.max(other.left),
      top: self.top.max(other.top),
      right: self.right.min(other.right),
      bottom: self.bottom.min(other.bottom),
    };
    (common.left < common.right && common.top < common.bottom).then_some(common)
  }

  pub fn grown(self, by: i32) -> Self {
    Self {
      left: self.left.saturating_sub(by),
      top: self.top.saturating_sub(by),
      right: self.right.saturating_add(by),
      bottom: self.bottom.saturating_add(by),
    }
  }

  /// What is larger than `other` begins where that does.
  pub fn moved_into(self, other: Self) -> Self {
    let left = self.left.min(other.right - self.width()).max(other.left);
    let top = self.top.min(other.bottom - self.height()).max(other.top);
    Self::at(left, top, self.size())
  }

  fn pixels(self) -> i64 {
    i64::from(self.width()) * i64::from(self.height())
  }

  fn far_from(self, other: Self) -> i64 {
    let middle = |area: Self| {
      (
        i64::from(area.left) + i64::from(area.right),
        i64::from(area.top) + i64::from(area.bottom),
      )
    };
    let (one, two) = (middle(self), middle(other));
    (one.0 - two.0).pow(2) + (one.1 - two.1).pow(2)
  }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
  pub id: isize,
  pub whole: Area,
  /// Without the taskbar, wherever that is. One that hides by itself takes nothing away.
  pub work: Area,
  pub scale: f32,
}

impl Monitor {
  pub fn px(&self, logical: f32) -> i32 {
    (logical * self.scale).round() as i32
  }

  /// No smaller than what is drawn in it.
  pub fn size(&self, (width, height): (f32, f32)) -> (i32, i32) {
    ((width * self.scale).ceil() as i32, (height * self.scale).ceil() as i32)
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
  /// Without the edges that Windows adds and nobody sees.
  pub place: Area,
  /// Not minimised, not hidden and on the desktop that is shown. Another window may well cover it.
  pub is_in_sight: bool,
  pub is_maximized: bool,
  pub is_rounded: bool,
  pub process: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
  /// The main one first.
  pub monitors: Vec<Monitor>,
  /// One that is closed is not in it.
  pub windows: HashMap<i64, Seen>,
  /// Taskbars, and the signs of another program like this one.
  pub in_the_way: Vec<Area>,
  pub start_menu_on: Option<isize>,
  /// Those that a window of nobody at work fills, as a film does.
  pub filled: Vec<isize>,
  /// As Windows is in a language that is written from the right. Its notices stand at the left then.
  pub is_mirrored: bool,
}

impl View {
  pub fn monitor(&self, id: isize) -> Option<&Monitor> {
    self.monitors.iter().find(|monitor| monitor.id == id)
  }

  pub fn in_sight(&self, window: i64) -> Option<&Seen> {
    self.windows.get(&window).filter(|seen| seen.is_in_sight)
  }

  /// The one that has the most of it, else the nearest. `None` only where there is no monitor at all.
  pub fn monitor_of(&self, area: Area) -> Option<&Monitor> {
    let most = |monitor: &&Monitor| {
      let common = monitor.whole.common(area).map_or(0, Area::pixels);
      (common, -monitor.whole.far_from(area))
    };
    // Of two that are alike it is the first.
    self.monitors.iter().rev().max_by_key(most)
  }
}

pub fn far_beside(monitors: &[Area]) -> Point {
  /// Minimised windows stand at 32,000, and numbers of 16 bits end soon after that.
  const FAR: i32 = 16_000;
  let least = |side: fn(&Area) -> i32| monitors.iter().map(side).min().unwrap_or(0);
  Point {
    x: least(|area| area.left) - FAR,
    y: least(|area| area.top) - FAR,
  }
}
