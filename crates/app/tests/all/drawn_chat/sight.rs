use lurq::layout::quad::{Quad, QuadContent};
use lurq::node::color::Color;

use crate::support::screen::Screen;

/// From the left, the top, the right and the bottom.
type Area = [f32; 4];

fn area(quad: &Quad) -> Area {
  [quad.x, quad.y, quad.x + quad.width, quad.y + quad.height]
}

fn cut_to(quad: &Quad) -> Area {
  let clip = &quad.clip;
  match clip.active {
    true => [clip.x, clip.y, clip.x + clip.width, clip.y + clip.height],
    false => [f32::MIN, f32::MIN, f32::MAX, f32::MAX],
  }
}

fn both(one: Area, other: Area) -> Area {
  [
    one[0].max(other[0]),
    one[1].max(other[1]),
    one[2].min(other[2]),
    one[3].min(other[3]),
  ]
}

fn is_seen(area: Area) -> bool {
  area[2] - area[0] > 1.5 && area[3] - area[1] > 2.5
}

fn holds(outer: Area, inner: Area) -> bool {
  let near = 0.6;
  outer[0] <= inner[0] + near
    && outer[1] <= inner[1] + near
    && outer[2] >= inner[2] - near
    && outer[3] >= inner[3] - near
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
  is_ground && holds(both(area(quad), cut_to(quad)), under)
}

/// What is painted outside of the window, is cut at its side, or stands on other words.
pub fn spoilt(screen: &Screen<'_>, (width, height): (u32, u32)) -> Vec<String> {
  let window = [0.0, 0.0, width as f32, height as f32];
  let quads = screen.painted();
  let mut texts: Vec<(usize, Area, String)> = Vec::new();
  let mut spoilt = Vec::new();
  for (at, quad) in quads.iter().enumerate().filter(|(_, quad)| quad.opacity > 0.0) {
    let (whole, cut) = (area(quad), cut_to(quad));
    let seen = both(whole, cut);
    let Some(words) = says(quad).filter(|_| is_seen(seen)) else {
      continue;
    };
    if !holds(window, seen) {
      spoilt.push(format!("{words:?} reaches out of the window: {seen:?}"));
    }
    if whole[0] < cut[0] - 0.6 || whole[2] > cut[2] + 0.6 {
      spoilt.push(format!("{words:?} is cut: {whole:?} at {cut:?}"));
    }
    for (under, place, other) in &texts {
      let shared = both(seen, *place);
      if is_seen(shared) && !quads[under + 1..at].iter().any(|ground| covers(ground, shared)) {
        spoilt.push(format!("{words:?} stands on {other:?}: {shared:?}"));
      }
    }
    texts.push((at, seen, words));
  }
  spoilt
}

/// The grounds and the symbols that are painted in just this place, given as `Get` gives it: with a width and a height.
pub fn colours(screen: &Screen<'_>, [x, y, width, height]: [f32; 4]) -> Vec<Color> {
  let place = [x, y, x + width, y + height];
  let quads = screen.painted().into_iter();
  let quads = quads.filter(|quad| holds(area(quad), place) && holds(place, area(quad)));
  let colours = quads.filter_map(|quad| match quad.content {
    QuadContent::Rect { color, .. } => Some(color),
    QuadContent::Text { style, .. } => Some(style.color),
    _ => None,
  });
  colours.filter(|colour| colour.a() > 0).collect()
}
