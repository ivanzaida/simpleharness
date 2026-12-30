use std::collections::HashMap;

use simpleharness_link::on_screen::Point;

use super::place::{Area, Monitor, Seen, View};

#[cfg_attr(windows, path = "desktop/windows.rs")]
#[cfg_attr(target_os = "macos", path = "desktop/mac.rs")]
mod system;

pub use system::*;

#[derive(Default)]
pub struct Desktop {
  monitors: Option<Vec<Monitor>>,
  last_look_around: Around,
}

#[derive(Clone, Default)]
pub struct Around {
  signs_give_way_to: Vec<Area>,
  start_menu_on: Option<isize>,
  filled_by_others: Vec<isize>,
  are_notices_at_the_left: bool,
}

impl Desktop {
  pub fn on_made_up(monitors: Option<Vec<Monitor>>) -> Self {
    Self {
      monitors,
      ..Self::default()
    }
  }

  pub fn out_of_sight(&self) -> Point {
    let made_up = self.monitors.iter().flatten().copied();
    let all: Vec<_> = monitors().into_iter().chain(made_up).collect();
    beside(&all)
  }

  pub fn look(&mut self, windows: &[i64], looks_around: bool) -> View {
    let monitors = self.monitors.clone().unwrap_or_else(monitors);
    if looks_around {
      self.last_look_around = around(windows, &monitors);
    }
    let Around {
      signs_give_way_to,
      start_menu_on,
      filled_by_others,
      are_notices_at_the_left,
    } = self.last_look_around.clone();
    let windows: HashMap<i64, Seen> = windows
      .iter()
      .filter_map(|window| Some((*window, seen(*window)?)))
      .collect();
    View {
      monitors,
      windows,
      signs_give_way_to,
      start_menu_on,
      filled_by_others,
      are_notices_at_the_left,
    }
  }
}

#[cfg(feature = "driven")]
pub fn scale_near(area: Area) -> f32 {
  let real = View {
    monitors: monitors(),
    ..View::default()
  };
  real.monitor_with_most_of(area).map_or(1.0, |monitor| monitor.scale)
}
