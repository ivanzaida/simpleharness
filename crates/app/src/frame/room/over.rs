use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseEvent};
use lurq::app::theme::{BorderSize, ShadowStyle};
use lurq::components::{Column, Row};
use lurq::layout::layout_kind::Justify;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::node::{Element, HitTestBehavior};
use simpleharness_ui::keys::{self, Listening};
use simpleharness_ui::sidebar;
use simpleharness_ui::theme::{Radius, Shade, Space};

use crate::desk::Desk;
use crate::frame::room::{AroundLines, DETAILS, GAP, Layout, NARROW_PANES, Part, Stands};

const ALL: Dimension = Dimension::Pct(100.0);
const BEFORE_CARDS: f32 = Space::Md.px();

/// One and the same beside the chat and over it, so that what stands in a pane stays as it is while the window gets narrow.
pub struct PlaceOfPanes {
  layout: Layout,
  has_focus: Arc<AtomicBool>,
}

impl Component for PlaceOfPanes {
  type Props = Stands;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      layout: Layout::of(ctx),
      has_focus: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let stands = *ctx.props::<Stands>();
    let panes = Column::new().size(ALL, ALL).with_children(ctx.children().to_vec());
    let place = watched(&self.layout, Part::Panes, &self.has_focus)
      .id("place-of-panes")
      .height(ALL);
    let is_large = match stands {
      Stands::Beside(width) => {
        let place = place.width(width).flex_shrink(0.0).child(panes);
        return at_the_right(place).padding_bottom(GAP);
      }
      Stands::Over { is_large } => is_large,
    };
    let place = match is_large {
      true => {
        let panes = panes.background(Shade::Frame).rounded(Radius::Xl);
        place.width(ALL).background(Shade::Panel).child(panes)
      }
      false => {
        let place = place.width(NARROW_PANES).flex_shrink(1.0).background(Shade::Frame);
        over_the_page(place).child(panes)
      }
    };
    let esc = Esc {
      part: Part::Panes,
      has_focus: self.has_focus.clone(),
    };
    let place = place.child(ctx.mount_keyed::<Closes>("esc", esc));
    over_the_lines(&self.layout, place)
  }
}

#[derive(Clone, Copy, PartialEq)]
pub struct LaidOver {
  pub part: Part,
  pub has_panes_beside: bool,
}

pub struct PlaceOver {
  layout: Layout,
  has_focus: Arc<AtomicBool>,
}

impl Component for PlaceOver {
  type Props = LaidOver;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      layout: Layout::of(ctx),
      has_focus: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let LaidOver { part, has_panes_beside } = *ctx.props::<LaidOver>();
    let holds = Column::new().size(ALL, ALL).with_children(ctx.children().to_vec());
    let place = watched(&self.layout, part, &self.has_focus)
      .height(ALL)
      .flex_shrink(0.0);
    let esc = Esc {
      part,
      has_focus: self.has_focus.clone(),
    };
    let place = place.child(holds).child(ctx.mount_keyed::<Closes>("esc", esc));
    if part == Part::Sidebar {
      let place = place
        .id("sidebar-over")
        .width(sidebar::WIDTH)
        .background(Shade::Frame)
        .border_right(Border::inside(BorderSize::Sm, Shade::Edge))
        .box_shadow(ShadowStyle::Md);
      return layer().child(place);
    }
    let place = place
      .id("details-over")
      .width(BEFORE_CARDS + DETAILS)
      .padding_left(BEFORE_CARDS)
      .background(Shade::Panel);
    let place = over_the_page(place);
    match has_panes_beside {
      true => at_the_right(place).padding_bottom(GAP),
      false => over_the_lines(&self.layout, place),
    }
  }
}

fn layer() -> Row {
  Row::new().size(ALL, ALL).hit_test(HitTestBehavior::ContentOnly)
}

fn at_the_right(place: Column) -> Row {
  layer().padding_horizontal(GAP).justify(Justify::End).child(place)
}

/// The shadow ends with the lines, for it is cut where the inner layer does.
fn over_the_lines(layout: &Layout, place: Column) -> Row {
  let AroundLines { above, below } = layout.0.around_lines.get();
  layer()
    .padding_top(above)
    .padding_bottom(below)
    .child(at_the_right(place))
}

fn over_the_page(place: Column) -> Column {
  place
    .rounded(Radius::Xl)
    .border_outside(BorderSize::Sm, Shade::Edge)
    .box_shadow(ShadowStyle::Md)
}

fn watched(layout: &Layout, part: Part, has_focus: &Arc<AtomicBool>) -> Column {
  let (layout, has_focus) = (layout.clone(), has_focus.clone());
  Column::new()
    .on_mouse_down(move |_: MouseEvent| layout.is_pressed_in(part))
    .on_key_down(move |event: KeyboardEvent| has_focus.store(event.focus_within, Ordering::Relaxed))
}

#[derive(Clone)]
struct Esc {
  part: Part,
  has_focus: Arc<AtomicBool>,
}

impl PartialEq for Esc {
  fn eq(&self, other: &Self) -> bool {
    self.part == other.part && Arc::ptr_eq(&self.has_focus, &other.has_focus)
  }
}

/// Is there only while something lies over the page, and so asked before all that was there already.
struct Closes {
  _listening: Listening,
}

impl Component for Closes {
  type Props = Esc;

  fn create(ctx: &mut Ctx) -> Self {
    let Esc { part, has_focus } = ctx.props::<Esc>().clone();
    let (desk, layout) = (Desk::of(ctx), Layout::of(ctx));
    let listening = keys::on_page(ctx, "Esc", move || {
      layout.close(part);
      // It goes with what it is in, and where it was before nobody knows any more.
      if has_focus.load(Ordering::Relaxed) {
        desk.places.to_message_box();
      }
      true
    });
    Self { _listening: listening }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
