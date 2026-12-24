use std::sync::{Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::window::WindowInfo;
use lurq::components::Column;
use lurq::node::Element;
use simpleharness_ui::signals::set;

use crate::desk::Desk;
use crate::known::WindowPlace;

pub fn restore(desk: &Desk) {
  if let Some(place) = last(desk) {
    desk.window.move_to(place.x, place.y);
    desk.window.resize(place.width, place.height);
    if place.is_maximized {
      desk.window.set_maximized(true);
    }
  }
  set(&desk.known.remembered().is_placed, true);
}

pub fn last(desk: &Desk) -> Option<WindowPlace> {
  let place = desk.known.remembered().window.get_untracked()?;
  desk.outside.is_on_a_screen(&place).then_some(place)
}

/// A large window has besides its place the one to which it gets small again. `None` while it is nowhere.
pub fn place(info: &WindowInfo, before: Option<WindowPlace>) -> Option<WindowPlace> {
  let now = WindowPlace {
    x: info.x,
    y: info.y,
    width: info.resolved_width as u32,
    height: info.resolved_height as u32,
    is_maximized: info.is_maximized,
  };
  if info.is_minimized || info.is_full_screen || now.width == 0 || now.height == 0 {
    return None;
  }
  match before.filter(|_| info.is_maximized) {
    Some(before) => Some(WindowPlace {
      is_maximized: true,
      ..before
    }),
    None => Some(now),
  }
}

/// By itself, because it renders with whatever happens to the window.
pub struct Keep {
  desk: Desk,
  first: Mutex<Option<WindowPlace>>,
}

impl Component for Keep {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      first: Mutex::new(None),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let remembered = self.desk.known.remembered();
    let (info, is_placed) = (ctx.window().info(), remembered.is_placed.get());
    let mut first = self.first.lock().unwrap_or_else(PoisonError::into_inner);
    if !is_placed {
      *first = place(&info, None);
      return Column::new();
    }
    let before = remembered.window.get_untracked().or(*first);
    // Where the system has put it says nothing of the person. While it gets small it stands for a moment far beside every screen.
    let moved =
      place(&info, before).filter(|now| place(&info, None) != *first && self.desk.outside.is_on_a_screen(now));
    if let Some(now) = moved {
      *first = None;
      set(&remembered.window, Some(now));
    }
    Column::new()
  }
}
