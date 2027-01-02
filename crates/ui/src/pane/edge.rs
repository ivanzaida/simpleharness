use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{DragEvent, KeyboardEvent, MouseButtonMask, MouseEvent, TapEvent};
use lurq::components::{Column, Row};
use lurq::layout::layout_kind::Justify;
use lurq::node::background_color::BackgroundColor;
use lurq::node::color::Color;
use lurq::node::{CursorIcon, Element};

use super::ALL;
use crate::i18n::Words;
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
  dragged_from: Option<f32>,
}

impl Stand {
  fn becomes(&mut self, width: f32) -> Option<Widened> {
    let width = width.min(self.most).max(self.least);
    let is_other = width != self.width;
    self.width = width;
    is_other.then_some(Widened::To(width))
  }

  fn is_dragged(&mut self, by: f32) -> Option<Widened> {
    self.dragged_from.and_then(|from| self.becomes(from - by))
  }
}

/// lurq goes on with the handlers of the press while the edge is dragged, so what they need of later renders is in here.
#[derive(Clone, Default)]
struct Drawn(Arc<Mutex<Stand>>);

impl Drawn {
  fn with<R>(&self, does: impl FnOnce(&mut Stand) -> R) -> R {
    does(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
  }
}

impl Component for Drawn {
  type Props = Edge;

  fn create(_: &mut Ctx) -> Self {
    Self::default()
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Edge {
      id,
      width,
      least,
      most,
      on_change,
    } = ctx.props::<Edge>().clone();
    self.with(|stand| {
      *stand = Stand {
        width,
        least,
        most,
        ..*stand
      }
    });
    let line = Column::new()
      .size(LINE, ALL)
      .rounded(Radius::Full)
      .background(BackgroundColor::CurrentForeground);
    let (starts, moves, ends, twice) = (self.clone(), self.clone(), self.clone(), self.clone());
    let (moved, clicked, tapped) = (on_change.clone(), on_change.clone(), on_change.clone());
    Row::new()
      .id(id)
      .size(Space::Sm.px(), ALL)
      .flex_shrink(0.0)
      .justify(Justify::Center)
      .padding_vertical(Space::Lg)
      .foreground(Color::new(0, 0, 0, 0))
      .cursor(CursorIcon::EwResize)
      .tab_index(0)
      .focus_on_press(false)
      .hovered(|style| style.foreground(Shade::Edge))
      .active(|style| style.foreground(Shade::Edge))
      .focus_visible(|style| style.foreground(Shade::Focus))
      .describe("a11y_role", "separator")
      .describe("a11y_orientation", "vertical")
      .describe("a11y_name", Words::of(ctx).t("pane.edge"))
      .describe("a11y_valuenow", width.round().to_string())
      .describe("a11y_valuemin", least.round().to_string())
      .describe("a11y_valuemax", most.round().to_string())
      .start_drag_buttons(MouseButtonMask::LEFT)
      .on_drag_start(move |_: DragEvent| starts.with(|stand| stand.dragged_from = Some(stand.width)))
      .on_drag_move(move |event: DragEvent| {
        if let Some(widened) = moves.with(|stand| stand.is_dragged(event.total_delta_x)) {
          moved(widened);
        }
      })
      .on_drag_end(move |_: DragEvent| ends.with(|stand| stand.dragged_from = None))
      // The second press has begun a drag before it is told as a double click.
      .on_dblclick(move |_: MouseEvent| {
        twice.with(|stand| stand.dragged_from = None);
        clicked(Widened::Back);
      })
      .on_double_tap(move |event: TapEvent| {
        if event.fingers == 1 {
          tapped(Widened::Back);
        }
      })
      .on_key_down(self.hears_keys(on_change))
      .child(line)
  }

  /// lurq goes on with a drag whose element is gone.
  fn on_unmounted(&self) {
    self.with(|stand| stand.dragged_from = None);
  }
}

impl Drawn {
  fn hears_keys(&self, on_change: OnChange) -> impl Fn(KeyboardEvent) + Send + Sync + 'static {
    let steps = self.clone();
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
      if let Some(widened) = steps.with(|stand| stand.becomes(stand.width + by)) {
        on_change(widened);
      }
    }
  }
}
