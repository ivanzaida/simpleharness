use std::ops::{Deref, DerefMut};

use lurq::app::ctx::Ctx;
use lurq::core::ElementRect;
use lurq::layout::render_list::{RectCmd, RenderList};
use lurq::node::Element;
use simpleharness_link::settings::Theme;
use simpleharness_ui::theme::{Radius, Shade};

use super::SIZE;
use crate::support::Screen;

pub struct Sight(Screen);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
  pub width: f32,
  pub seen: f32,
  pub scale: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Glyph {
  pub from_left: f32,
  pub size: (f32, f32),
}

impl Sight {
  pub fn of(draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Self {
    let mut screen = Screen::of(SIZE, draws);
    screen.hold_still();
    Self(screen)
  }

  /// Of the menus, the one below first.
  pub fn panels(&self) -> Vec<Panel> {
    let list = self.drawn();
    let of_menus = fills(&list, Shade::Raised).filter(|(rect, _)| rect.radii[0] == Radius::Xl.px());
    let panels = of_menus.map(|(rect, seen)| Panel {
      width: rect.width,
      seen,
      scale: rect.transform[0],
    });
    panels.collect()
  }

  #[track_caller]
  pub fn fills(&mut self, id: &str, shade: Shade) -> Vec<(f32, f32)> {
    let (bounds, list) = (self.bounds(id), self.drawn());
    let seen = fills(&list, shade).filter(|(rect, seen)| {
      let middle = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
      *seen > 0.0 && is_in(&bounds, middle)
    });
    seen.map(|(rect, _)| (rect.width, rect.height)).collect()
  }

  #[track_caller]
  pub fn colours(&mut self, id: &str) -> Vec<[f32; 4]> {
    let (bounds, list) = (self.bounds(id), self.drawn());
    let own = list
      .glyphs
      .iter()
      .filter(|glyph| is_in(&bounds, (glyph.x + glyph.width / 2.0, glyph.y + glyph.height / 2.0)));
    let mut colours: Vec<_> = own.map(|glyph| glyph.color).collect();
    colours.dedup();
    colours
  }

  /// From left to right.
  #[track_caller]
  pub fn glyphs(&mut self, id: &str) -> Vec<Glyph> {
    let (bounds, list) = (self.bounds(id), self.drawn());
    let seen = list.glyphs.iter().filter_map(|glyph| {
      // What is turned has its first corner where that is after the turn.
      let ([a, b, c, d], (wide, high)) = (glyph.transform, (glyph.width, glyph.height));
      let middle = (
        glyph.x + (a * wide + c * high) / 2.0,
        glyph.y + (b * wide + d * high) / 2.0,
      );
      let size = ((a * wide).abs() + (c * high).abs(), (b * wide).abs() + (d * high).abs());
      let is_seen = glyph.color[3] * seen(&list, glyph.order) > 0.0 && is_in(&bounds, middle);
      is_seen.then(|| Glyph {
        from_left: middle.0 - size.0 / 2.0 - bounds.x,
        size: (size.0.round(), size.1.round()),
      })
    });
    let mut glyphs: Vec<Glyph> = seen.collect();
    glyphs.sort_by(|one, other| one.from_left.total_cmp(&other.from_left));
    glyphs
  }
}

impl Deref for Sight {
  type Target = Screen;

  fn deref(&self) -> &Screen {
    &self.0
  }
}

impl DerefMut for Sight {
  fn deref_mut(&mut self) -> &mut Screen {
    &mut self.0
  }
}

fn is_in(bounds: &ElementRect, (x, y): (f32, f32)) -> bool {
  (bounds.x..bounds.x + bounds.width).contains(&x) && (bounds.y..bounds.y + bounds.height).contains(&y)
}

fn fills(list: &RenderList, shade: Shade) -> impl Iterator<Item = (&RectCmd, f32)> {
  let shade = shade.value(Theme::Dark);
  let is_of_shade = move |rect: &&RectCmd| {
    let color = rect.color;
    rect.shadow.is_none() && color.a() > 0 && (color.r(), color.g(), color.b()) == (shade.r(), shade.g(), shade.b())
  };
  let seen = |rect: &RectCmd| seen(list, rect.order) * f32::from(rect.color.a()) / 255.0;
  list
    .rects
    .iter()
    .filter(is_of_shade)
    .map(move |rect| (rect, seen(rect)))
}

fn seen(list: &RenderList, order: usize) -> f32 {
  let layers = list
    .layers
    .iter()
    .filter(|layer| (layer.start_order..layer.end_order).contains(&order));
  layers.map(|layer| layer.opacity).product()
}
