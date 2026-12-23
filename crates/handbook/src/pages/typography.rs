use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::layout::text_style::FontWeight;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::theme::{Space, Type};

use crate::pages::Page;
use crate::show::note;

pub const PAGE: Page = Page::of("typography", "Typography", draw);

const NAME: f32 = 130.0;
const USED: f32 = 170.0;

fn draw(_: &mut Ctx) -> Element {
  Column::new()
    .width(Dimension::Pct(100.0))
    .spacing(Space::Xl)
    .child(note(
      "Inter for the interface, JetBrains Mono for code, commands and paths. Three weights: 400, 500 and 600. A text that \
       wraps takes `.wrapped()`, which has a line height of 1.5.",
    ))
    .with_children(Type::ALL.map(row))
    .into()
}

fn row(of: Type) -> Row {
  let (sample, used) = match of {
    Type::Heading => ("Settings", "Title of a page"),
    Type::Large => ("What should we work on?", "The question over a new chat"),
    Type::Title => ("Add server", "Title of a dialog"),
    Type::Body => (
      "A last line without a newline is now kept.",
      "Messages, rows in the sidebar",
    ),
    Type::Strong => ("Claude Code", "Names and section titles"),
    Type::Label => ("2 files changed", "Cards, menus, settings, steps"),
    Type::Name => ("Workspace write", "Labels of fields, names in lists"),
    Type::Caption => ("You can change the mode in any chat.", "Notes and ages"),
    Type::Code => ("cargo test --test csv_rows", "Commands, output, changed lines"),
    Type::Badge => ("G", "The letter in a server’s mark"),
  };
  let weight = match of.style().weight {
    FontWeight::SemiBold => "semibold",
    FontWeight::Medium => "medium",
    _ => "regular",
  };
  let name = Column::new()
    .width(NAME)
    .spacing(Space::Xs)
    .child(Text::new(&format!("Type::{of:?}")).variant(Type::Code))
    .child(note(&format!("{}, {weight}", of.size())));
  Row::new()
    .width(Dimension::Pct(100.0))
    .spacing(Space::Lg)
    .align_items(Alignment::Center)
    .child(name)
    .child(Text::new(sample).variant(of).flex(1.0).min_width(0.0))
    .child(note(used).width(USED))
}
