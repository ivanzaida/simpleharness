use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{MouseButton, MouseEvent};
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
    let place = watched(&self.layout, Part::Panes).id("place-of-panes").height(ALL);
    let closes = self.layout.panes_hear_esc();
    let closes = closes.then(|| ctx.mount_keyed::<Closes>("esc", Part::Panes));
    let is_large = match stands {
      Stands::Beside(width) => {
        let place = place.width(width).flex_shrink(0.0).child(panes).with_children(closes);
        return at_the_right(place).padding_bottom(GAP);
      }
      Stands::Over { is_large } => is_large,
    };
    let place = place.child(self.layout.focus().way_in(Part::Panes));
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
    over_the_lines(&self.layout, place.with_children(closes))
  }

  fn on_unmounted(&self) {
    self.layout.leaves(Part::Panes);
  }
}

#[derive(Clone, Copy, PartialEq)]
pub struct LaidOver {
  pub part: Part,
  pub has_panes_beside: bool,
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
    let LaidOver { part, has_panes_beside } = *ctx.props::<LaidOver>();
    let holds = Column::new().size(ALL, ALL).with_children(ctx.children().to_vec());
    let place = watched(&self.layout, part)
      .height(ALL)
      .flex_shrink(0.0)
      .child(self.layout.focus().way_in(part))
      .child(holds)
      .child(ctx.mount_keyed::<Closes>("esc", part));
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
