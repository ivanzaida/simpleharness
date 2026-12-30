use objc2_app_kit::NSWindowOrderingMode;

use crate::on_screen::desktop::{Listed, SIGNS, front_first, ours};

const MENUS_AND_HINTS: std::ops::RangeInclusive<isize> = 1..=200;

pub fn is_topmost(window: i64) -> bool {
  ours(window).is_some_and(|window| window.level() == SIGNS)
}

/// Another program like this one can have a frame around the same window. The two would push each other away for ever.
fn is_right_above(all: &[Listed], window: i64, below: usize) -> bool {
  let above = all[..below].iter().rev();
  above
    .take_while(|other| other.is_a_mark || other.window == window)
    .any(|other| other.window == window)
}

/// `false` if `below` is not in sight.
pub fn put_right_above(window: i64, below: i64) -> bool {
  let all = front_first();
  let Some(at) = all.iter().position(|other| other.window == below) else {
    return false;
  };
  if !is_right_above(&all, window, at)
    && let Some(ours) = ours(window)
  {
    if ours.level() != all[at].layer {
      ours.setLevel(all[at].layer);
    }
    ours.orderWindow_relativeTo(NSWindowOrderingMode::Above, below as isize);
  }
  true
}

pub fn put_before_all(window: i64) {
  if let Some(ours) = ours(window) {
    ours.setLevel(SIGNS);
    ours.orderFrontRegardless();
  }
}

/// A dialog does not belong to it, for that is a window like any other. A sheet stands in the window and looks like one that
/// is as small by chance, which does no harm.
pub fn front_of_what_belongs_to(window: i64, below: i64) -> i64 {
  let all = front_first();
  let position = |window: i64| all.iter().position(|other| other.window == window);
  let (Some(its), Some(at)) = (position(window), position(below)) else {
    return below;
  };
  let its = &all[its];
  let belongs = |other: &&Listed| {
    let lies_over_it = other.layer > its.layer && MENUS_AND_HINTS.contains(&other.layer);
    other.process == its.process && (lies_over_it || other.layer == its.layer && its.place.holds(other.place))
  };
  all[..at].iter().find(belongs).map_or(below, |front| front.window)
}
