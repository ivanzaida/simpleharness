use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent};
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::layout::layout_kind::Justify;
use lurq::node::background_color::BackgroundColor;
use lurq::node::color::Color;
use lurq::node::{CursorIcon, Element, TextColor};

use super::ALL;
use crate::held::Held;
use crate::i18n::Words;
use crate::signals::set;
use crate::theme::{Radius, Shade, Space};

const LINE: f32 = 2.0;
const STEP: f32 = 16.0;

type OnChange = Arc<dyn Fn(Widened) + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Widened {
  To(f32),
  Back,
}

/// Of a pane that stands at the right. It fills the gap before it, and the room that it is given has to have a height.
#[derive(Clone)]
pub struct Edge {
  pub id: Arc<str>,
  pub width: f32,
  pub least: f32,
  pub most: f32,
  /// Made once, in `create`: a new one in each `render` would render the edge each time.
  pub on_change: OnChange,
}

impl PartialEq for Edge {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.width, self.least, self.most) == (&other.id, other.width, other.least, other.most)
      && Arc::ptr_eq(&self.on_change, &other.on_change)
  }
}

impl From<Edge> for Element {
  fn from(edge: Edge) -> Self {
    Element::component_keyed::<Drawn>(edge.id.clone(), edge)
  }
}

#[derive(Clone, Copy, Default)]
struct Stand {
  width: f32,
  least: f32,
  most: f32,
}

impl Stand {
  fn becomes(&mut self, width: f32) -> Option<Widened> {
    let width = width.min(self.most).max(self.least);
    let is_other = width != self.width;
    self.width = width;
    is_other.then_some(Widened::To(width))
  }
}

#[derive(Clone, Default)]
struct Stands(Arc<Mutex<Stand>>);

impl Stands {
  fn with<R>(&self, does: impl FnOnce(&mut Stand) -> R) -> R {
    does(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
  }
}

struct Drawn {
  stands: Stands,
  held: Held,
  is_dragged: Signal<bool>,
}

impl Component for Drawn {
  type Props = Edge;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      stands: Stands::default(),
      held: Held::of(ctx),
      is_dragged: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Edge {
      id,
      width,
      least,
      most,
      on_change,
    } = ctx.props::<Edge>().clone();
    self.stands.with(|stand| *stand = Stand { width, least, most });
    let line = Column::new()
      .size(LINE, ALL)
      .rounded(Radius::Full)
      .background(BackgroundColor::CurrentForeground);
    let at_rest = match self.is_dragged.get() {
      true => Shade::Edge.into(),
      false => TextColor::from(Color::new(0, 0, 0, 0)),
    };
    Row::new()
      .id(id)
      .size(Space::Sm.px(), ALL)
      .flex_shrink(0.0)
      .justify(Justify::Center)
      .padding_vertical(Space::Lg)
      .foreground(at_rest)
      .cursor(CursorIcon::EwResize)
      .tab_index(0)
      .hovered(|style| style.foreground(Shade::Edge))
      .focus_visible(|style| style.foreground(Shade::Focus))
      .describe("a11y_role", "separator")
      .describe("a11y_orientation", "vertical")
      .describe("a11y_name", Words::of(ctx).t("pane.edge"))
      .describe("a11y_valuenow", width.round().to_string())
      .describe("a11y_valuemin", least.round().to_string())
      .describe("a11y_valuemax", most.round().to_string())
      // Only then lurq says of its release wherever the pointer is.
      .repeat_press(true)
      .on_mouse_down(self.is_pressed(on_change.clone()))
      .on_press_end({
        let (held, is_dragged) = (self.held.clone(), self.is_dragged.clone());
        move || {
          held.ends();
          set(&is_dragged, false);
        }
      })
      .on_key_down(self.hears_keys(on_change))
      .child(line)
  }

  fn on_unmounted(&self) {
    if self.is_dragged.get_untracked() {
      self.held.ends();
    }
  }
}

impl Drawn {
  fn is_pressed(&self, on_change: OnChange) -> impl Fn(MouseEvent) + Send + Sync + 'static {
    let (stands, held, is_dragged) = (self.stands.clone(), self.held.clone(), self.is_dragged.clone());
    move |event| {
      if event.button != MouseButton::Left {
        return;
      }
      // Else lurq begins to select the text beside it, and whoever writes loses the focus.
      event.prevent_default();
      if event.click_count == 2 {
        return on_change(Widened::Back);
      }
      let (from, at) = (stands.with(|stand| stand.width), event.x);
      let (stands, on_change) = (stands.clone(), on_change.clone());
      held.begins(Arc::new(move |now| {
        if let Some(widened) = stands.with(|stand| stand.becomes(from + at - now)) {
          on_change(widened);
        }
      }));
      set(&is_dragged, true);
    }
  }

  fn hears_keys(&self, on_change: OnChange) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
    let stands = self.stands.clone();
    move |event| {
      if !event.focus_within || event.composing || event.default_prevented() {
        return;
      }
      let by = match event.key.as_str() {
        "ArrowLeft" => STEP,
        "ArrowRight" => -STEP,
        _ => return,
      };
      if event.ctrl || event.alt || event.meta || event.shift {
        return;
      }
      event.prevent_default();
      if let Some(widened) = stands.with(|stand| stand.becomes(stand.width + by)) {
        on_change(widened);
      }
    }
  }
}
