use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::controls::symbol;
use simpleharness_ui::theme::{Radius, Shade, Space, Type, height};

use crate::pages::Page;
use crate::show::{group, note};

pub const PAGE: Page = Page::of("spacing", "Spacing", draw);

const NAME: f32 = 160.0;
const NUMBER: f32 = 40.0;
const CORNER: (f32, f32) = (64.0, 40.0);
const TILE: f32 = 168.0;

fn draw(_: &mut Ctx) -> Element {
  Column::new()
    .width(Dimension::Pct(100.0))
    .spacing(Space::Section)
    .child(note("Names and steps are lurq’s. 2xs and 2xl are added here."))
    .child(group("Spacing", Space::ALL.map(distance)))
    .child(group("Corners", [tiles(Radius::ALL.map(corner))]))
    .child(group("Heights of controls", [tiles(HEIGHTS.map(high))]))
    .child(group("Icons", [tiles(ICONS.map(icon))]))
    .into()
}

fn tiles(tiles: impl IntoIterator<Item = Column>) -> Row {
  Row::new()
    .width(Dimension::Pct(100.0))
    .wrap()
    .spacing(Space::Xl)
    .with_children(tiles)
}

fn tile(shows: impl Into<Element>, name: &str, used: &str) -> Column {
  Column::new()
    .width(TILE)
    .spacing(Space::Sm)
    .align_items(Alignment::Start)
    .child(shows)
    .child(Text::new(name).variant(Type::Code))
    .child(note(used))
}

fn distance(space: Space) -> Row {
  let used = match space {
    Space::Xxs => "Inside a switch",
    Space::Xs => "Inside a menu",
    Space::Sm => "Between an icon and its text",
    Space::Md => "Padding of a card",
    Space::Lg => "Between fields",
    Space::Xl => "Between sections, padding of a dialog",
    Space::Section => "Around a page",
  };
  let bar = Row::new().size(space.px(), Space::Md.px()).background(Shade::Link);
  Row::new()
    .width(Dimension::Pct(100.0))
    .align_items(Alignment::Center)
    .child(Text::new(&format!("Space::{space:?}")).variant(Type::Code).width(NAME))
    .child(Text::new(&space.px().to_string()).variant(Type::Label).width(NUMBER))
    .child(Row::new().width(NAME).child(bar))
    .child(note(used).flex(1.0).min_width(0.0))
}

fn corner(radius: Radius) -> Column {
  let used = match radius {
    Radius::Sm => "Marks",
    Radius::Md => "Small buttons",
    Radius::Lg => "Buttons, fields, rows",
    Radius::Xl => "Cards, menus, panes",
    Radius::Xxl => "Dialogs, message box",
    Radius::Full => "Switches, dots",
  };
  let name = match radius {
    Radius::Full => "Radius::Full".to_owned(),
    _ => format!("Radius::{radius:?} {}", radius.px()),
  };
  let (width, high) = CORNER;
  let shape = Row::new().size(width, high).rounded(radius).background(Shade::Raised2);
  tile(shape, &name, used)
}

const HEIGHTS: [(&str, f32, &str); 5] = [
  ("height::PANE_BUTTON", height::PANE_BUTTON, "Icon in a pane heading"),
  ("height::ROW", height::ROW, "Rows in cards and menus, small buttons"),
  ("height::LINE", height::LINE, "Rows in the sidebar, buttons"),
  ("height::FIELD", height::FIELD, "Fields, rows in a pane"),
  ("height::TITLE_BAR", height::TITLE_BAR, "The title bar"),
];

fn high((name, high, used): (&str, f32, &str)) -> Column {
  let shape = Row::new()
    .size(TILE, high)
    .rounded(Radius::Lg)
    .background(Shade::Raised2);
  tile(shape, &format!("{name} {high}"), used)
}

const ICONS: [(&str, IconSize, &str); 3] = [
  ("IconSize::Xs 12", IconSize::Xs, "Arrows"),
  ("IconSize::Sm 14", IconSize::Sm, "In a small button"),
  ("IconSize::Md 16", IconSize::Md, "Everywhere else"),
];

fn icon((name, size, used): (&str, IconSize, &str)) -> Column {
  tile(symbol("folder").size(size), name, used)
}
