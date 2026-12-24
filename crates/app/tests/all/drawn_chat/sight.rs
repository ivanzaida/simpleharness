use lurq::components::OBJECT_CHARACTER;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::color::Color;

use crate::support::screen::Screen;

const NEAR: f32 = 0.6;

#[derive(Clone, Copy, Debug)]
pub struct Area {
  left: f32,
  top: f32,
  right: f32,
  bottom: f32,
}

impl Area {
  pub const fn at(x: f32, y: f32, width: f32, height: f32) -> Self {
    Self {
      left: x,
      top: y,
      right: x + width,
      bottom: y + height,
    }
  }

  fn of(quad: &Quad) -> Self {
    Self::at(quad.x, quad.y, quad.width, quad.height)
  }

  fn shared_with(self, other: Self) -> Self {
    Self {
      left: self.left.max(other.left),
      top: self.top.max(other.top),
      right: self.right.min(other.right),
      bottom: self.bottom.min(other.bottom),
    }
  }

  fn is_seen(self) -> bool {
    self.right - self.left > 1.5 && self.bottom - self.top > 2.5
  }

  fn is_cut_at_a_side_of(self, clip: Self) -> bool {
    self.left < clip.left - NEAR || self.right > clip.right + NEAR
  }

  fn holds(self, inner: Self) -> bool {
    self.left <= inner.left + NEAR
      && self.top <= inner.top + NEAR
      && self.right >= inner.right - NEAR
      && self.bottom >= inner.bottom - NEAR
  }
}

fn clip(quad: &Quad) -> Area {
  let clip = &quad.clip;
  match clip.active {
    true => Area::at(clip.x, clip.y, clip.width, clip.height),
    false => Area {
      left: f32::MIN,
      top: f32::MIN,
      right: f32::MAX,
      bottom: f32::MAX,
    },
  }
}

fn says(quad: &Quad) -> Option<String> {
  let text = match &quad.content {
    QuadContent::Text { text, .. } => text.to_string(),
    QuadContent::RichText { spans, .. } => spans.iter().map(|span| &*span.text).collect(),
    _ => return None,
  };
  // A symbol is a letter as well, and one that turns is painted at the place from which it is turned.
  let is_symbol = text.chars().all(|letter| ('\u{E000}'..='\u{F8FF}').contains(&letter));
  (!text.trim().is_empty() && !is_symbol).then_some(text)
}

fn covers(quad: &Quad, under: Area) -> bool {
  let is_ground = matches!(quad.content, QuadContent::Rect { color, .. } if color.a() == 255) && quad.opacity >= 1.0;
  is_ground && Area::of(quad).shared_with(clip(quad)).holds(under)
}

pub fn spoilt(screen: &Screen<'_>, (width, height): (u32, u32)) -> Vec<String> {
  let window = Area::at(0.0, 0.0, width as f32, height as f32);
  let quads = screen.painted();
  let mut texts: Vec<(usize, Area, String)> = Vec::new();
  let mut spoilt = Vec::new();
  for (at, quad) in quads.iter().enumerate().filter(|(_, quad)| quad.opacity > 0.0) {
    let (whole, clip) = (Area::of(quad), clip(quad));
    let seen = whole.shared_with(clip);
    let Some(words) = says(quad).filter(|_| seen.is_seen()) else {
      continue;
    };
    if !window.holds(seen) {
      spoilt.push(format!("{words:?} reaches out of the window: {seen:?}"));
    }
    if whole.is_cut_at_a_side_of(clip) {
      spoilt.push(format!("{words:?} is cut: {whole:?} at {clip:?}"));
    }
    // A line has left room for what stands in it as an object.
    for (under, place, other) in texts.iter().filter(|(_, _, other)| !other.contains(OBJECT_CHARACTER)) {
      let shared = seen.shared_with(*place);
      if shared.is_seen() && !quads[under + 1..at].iter().any(|ground| covers(ground, shared)) {
        spoilt.push(format!("{words:?} stands on {other:?}: {shared:?}"));
      }
    }
    texts.push((at, seen, words));
  }
  spoilt
}

pub fn colours(screen: &Screen<'_>, area: Area) -> Vec<Color> {
  let quads = screen.painted().into_iter();
  let quads = quads.filter(|quad| Area::of(quad).holds(area) && area.holds(Area::of(quad)));
  let colours = quads.filter_map(|quad| match quad.content {
    QuadContent::Rect { color, .. } => Some(color),
    QuadContent::Text { style, .. } => Some(style.color),
    _ => None,
  });
  colours.filter(|colour| colour.a() > 0).collect()
}
