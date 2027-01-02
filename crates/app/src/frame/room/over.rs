use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{MouseButton, MouseEvent};
use lurq::app::theme::{BorderSize, ShadowStyle};
use lurq::components::{Column, Row};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::node::padding::Padding;
use lurq::node::{Element, HitTestBehavior};
use simpleharness_ui::details::WIDTH_OVER;
use simpleharness_ui::keys::{self, Listening};
use simpleharness_ui::pane::{Edge, Widened};
use simpleharness_ui::sidebar;
use simpleharness_ui::theme::{Radius, Shade};

use crate::desk::Desk;
use crate::frame::room::{AroundLines, GAP, Layout, Part, Stands};
use crate::place::{NARROWEST_PANES, PANES};

const ALL: Dimension = Dimension::Pct(100.0);

/// One and the same beside the chat and over it, so that what stands in a pane stays as it is while the window gets narrow.
pub struct PlaceOfPanes {
  layout: Layout,
  desk: Desk,
}

impl Component for PlaceOfPanes {
  type Props = Stands;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      layout: Layout::of(ctx),
      desk: Desk::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    // lurq keeps the children as they were when this was last rendered, and in them a page that is closed would go on.
    self.desk.pages.left_the_screen().get();
    let stands = *ctx.props::<Stands>();
    let panes = Column::new().size(ALL, ALL).with_children(ctx.children().to_vec());
    let place = watched(&self.layout, Part::Panes).height(ALL);
    let closes = self.layout.panes_hear_esc();
    let closes = closes.then(|| ctx.mount_keyed::<Closes>("esc", Part::Panes));
    let is_large = match stands {
      Stands::Beside(width) => {
        let has_edge = !self.desk.side.large().get();
        let edge = has_edge.then(|| ctx.mount_keyed::<EdgeOfPanes>("edge", width));
        let panes = Column::new().id("place-of-panes").size(width, ALL).child(panes);
        let beside = Row::new().height(ALL).with_children(edge).child(panes);
        let place = place.flex_shrink(0.0).child(beside).with_children(closes);
        let layer = layer().padding_right(GAP).padding_bottom(GAP);
        return layer.justify(Justify::End).child(place);
      }
      Stands::Over { is_large } => is_large,
    };
    let place = place
      .id("place-of-panes")
      .child(self.layout.focus().way_in(Part::Panes));
    let place = match is_large {
      true => {
        let panes = panes.background(Shade::Frame).rounded(Radius::Xl);
        place.width(ALL).background(Shade::Panel).child(panes)
      }
      false => {
        let place = place.width(PANES).flex_shrink(1.0).background(Shade::Frame);
        over_the_page(place).child(panes)
      }
    };
    let place = place.with_children(closes);
    // As deep as the other one, or a question would mount the pane anew, and the keyboard would leave it.
    match self.layout.panes_cover_the_box() {
      true => layer().child(at_the_right(place).padding_bottom(GAP)),
      false => over_the_lines(&self.layout, at_the_right(place)),
    }
  }

  fn on_unmounted(&self) {
    self.layout.leaves(Part::Panes);
  }
}

/// By itself, because it renders with whatever happens to the window.
struct EdgeOfPanes {
  layout: Layout,
  on_change: Arc<dyn Fn(Widened) + Send + Sync>,
}

impl Component for EdgeOfPanes {
  type Props = f32;

  fn create(ctx: &mut Ctx) -> Self {
    let layout = Layout::of(ctx);
    let on_change = Arc::new({
      let layout = layout.clone();
      move |widened| match widened {
        Widened::To(width) => layout.widens(width),
        Widened::Back => layout.widens(PANES),
      }
    });
    Self { layout, on_change }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    Edge {
      id: "edge-of-panes".into(),
      width: *ctx.props::<f32>(),
      least: NARROWEST_PANES,
      most: self.layout.0.room_for_panes.get(),
      on_change: self.on_change.clone(),
    }
  }
}

/// By itself, because it renders with each line that is written into the message box.
pub struct BelowDetails {
  layout: Layout,
}

impl Component for BelowDetails {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      layout: Layout::of(ctx),
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let below = self.layout.0.around_lines.get().below;
    Column::new().height((below - GAP).max(0.0)).flex_shrink(0.0)
  }
}

#[derive(Clone, Copy, PartialEq)]
pub struct LaidOver {
  pub part: Part,
  pub right_of_chat: f32,
}

pub struct PlaceOver {
  layout: Layout,
  part: Part,
}

impl Component for PlaceOver {
  type Props = LaidOver;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      layout: Layout::of(ctx),
      part: ctx.props::<LaidOver>().part,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let LaidOver { part, right_of_chat } = *ctx.props::<LaidOver>();
    let holds = Column::new().width(ALL).with_children(ctx.children().to_vec());
    let (holds, place) = match part {
      Part::Details => (holds.flex_shrink(1.0).min_height(0.0), watched(&self.layout, part)),
      _ => (holds.height(ALL), watched(&self.layout, part).height(ALL)),
    };
    let place = place
      .child(self.layout.focus().way_in(part))
      .child(holds)
      .child(ctx.mount_keyed::<Closes>("esc", part));
    if part == Part::Sidebar {
      let place = place
        .id("sidebar-over")
        .flex_shrink(0.0)
        .width(sidebar::WIDTH)
        .background(Shade::Frame)
        .border_right(Border::inside(BorderSize::Sm, Shade::Edge))
        .box_shadow(ShadowStyle::Md);
      return layer().child(place);
    }
    let place = place
      .id("details-over")
      .width(WIDTH_OVER)
      .flex_shrink(1.0)
      .min_height(0.0)
      .background(Shade::Panel);
    let around = Padding::vertical(GAP).right(right_of_chat + GAP);
    let over = Column::new()
      .size(ALL, ALL)
      .hit_test(HitTestBehavior::ContentOnly)
      .align_items(Alignment::End)
      .padding(around)
      .child(over_the_page(place));
    over_the_lines(&self.layout, over)
  }

  fn on_unmounted(&self) {
    self.layout.leaves(self.part);
  }
}

fn layer() -> Row {
  Row::new().size(ALL, ALL).hit_test(HitTestBehavior::ContentOnly)
}

fn at_the_right(place: Column) -> Row {
  layer().padding_horizontal(GAP).justify(Justify::End).child(place)
}

/// The shadow ends with the lines, for it is cut where the inner layer does.
fn over_the_lines(layout: &Layout, layer_within: impl Into<Element>) -> Row {
  let AroundLines { above, below } = layout.0.around_lines.get();
  layer().padding_top(above).padding_bottom(below).child(layer_within)
}

fn over_the_page(place: Column) -> Column {
  place
    .rounded(Radius::Xl)
    .border_outside(BorderSize::Sm, Shade::Edge)
    .box_shadow(ShadowStyle::Md)
}

fn watched(layout: &Layout, part: Part) -> Column {
  let own = layout.clone();
  Column::new()
    .ref_element(layout.focus().place(part).clone())
    .on_mouse_down(move |event: MouseEvent| {
      if event.button != MouseButton::Middle {
        own.is_pressed_in(part);
      }
    })
}

/// Is there only while it can close something, and so asked before all that was there already.
struct Closes {
  _listening: Listening,
}

impl Component for Closes {
  type Props = Part;

  fn create(ctx: &mut Ctx) -> Self {
    let (part, layout) = (*ctx.props::<Part>(), Layout::of(ctx));
    let listening = keys::on_page(ctx, "Esc", move || layout.hears_esc(part));
    Self { _listening: listening }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Column::new()
  }
}
