use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use simpleharness_link::settings::Theme;
use simpleharness_ui::theme::{Radius, Shade, Space, Type, height};

use crate::pages::Page;
use crate::show::{group, note};

pub const PAGE: Page = Page::of("colours", "Colours", draw);

const CHIP: f32 = 150.0;
const SWATCH: (f32, f32) = (36.0, 20.0);

const COLOURS: [(&str, &[(Shade, &str)]); 8] = [
  (
    "Surfaces",
    &[
      (Shade::Frame, "Window, sidebar, fields and output boxes"),
      (
        Shade::Panel,
        "The chat, side panes, dialogs, a row under the pointer in the sidebar",
      ),
      (Shade::Raised, "Cards, menus, the message box, the selected row"),
      (Shade::Raised2, "Quiet buttons and the row under the pointer"),
    ],
  ),
  (
    "Lines",
    &[
      (Shade::Line, "Around cards and menus, between rows"),
      (Shade::Edge, "Around fields and marks you can press"),
    ],
  ),
  (
    "Text and signs",
    &[
      (Shade::Text, "Everything you read"),
      (Shade::Soft, "Details, notes, icons, comments in code"),
      (Shade::Link, "File names, unread chats, the context meter"),
      (Shade::Attention, "Only what waits for you or failed, and Autopilot"),
      (Shade::Added, "Added lines and their count"),
      (Shade::Removed, "Removed lines and their count"),
    ],
  ),
  (
    "Code",
    &[
      (Shade::CodeKeyword, "Words of the language"),
      (Shade::CodeString, "Strings, regular expressions"),
      (Shade::CodeNumber, "Numbers, constants, attributes"),
      (Shade::CodeFunction, "Functions, macros, tags"),
      (Shade::CodeType, "Types, namespaces"),
    ],
  ),
  (
    "Main button",
    &[
      (
        Shade::Strong,
        "Allow, send, stop and the main button of a page or dialog",
      ),
      (Shade::OnStrong, "Its text and icon"),
      (Shade::OnStrongLine, "The line in the Allow button"),
    ],
  ),
  (
    "Changed lines",
    &[
      (Shade::AddedGround, "Behind an added line"),
      (Shade::RemovedGround, "Behind a removed line"),
    ],
  ),
  (
    "Layers",
    &[(Shade::Scrim, "Behind a dialog"), (Shade::Shadow, "Under a menu")],
  ),
  (
    "States",
    &[
      (Shade::StrongHover, "The main button under the pointer"),
      (Shade::QuietHover, "A quiet button under the pointer"),
      (Shade::Focus, "Around what the keyboard is on"),
      (Shade::Selection, "Behind selected text"),
    ],
  ),
];

fn draw(_: &mut Ctx) -> Element {
  let groups = COLOURS.map(|(heading, shades)| {
    let rows = shades.iter().map(|(shade, used)| colour(*shade, used));
    group(heading, rows)
  });
  Column::new()
    .width(Dimension::Pct(100.0))
    .spacing(Space::Section)
    .child(note("Two themes with the same names. Dark is the default."))
    .with_children(groups)
    .child(note(
      "What can’t be used right now keeps its colours at 45 % opacity, theme::NOT_NOW.",
    ))
    .into()
}

fn colour(shade: Shade, used: &str) -> Row {
  let words = Column::new()
    .flex(1.0)
    .min_width(0.0)
    .spacing(Space::Xs)
    .child(Text::new(&format!("Shade::{shade:?}")).variant(Type::Code))
    .child(note(used));
  Row::new()
    .id(format!("colour-{shade:?}"))
    .width(Dimension::Pct(100.0))
    .spacing(Space::Lg)
    .align_items(Alignment::Center)
    .child(words)
    .child(chip(shade, Theme::Dark))
    .child(chip(shade, Theme::Light))
}

/// In the colours of its own theme, whichever the window has.
fn chip(shade: Shade, theme: Theme) -> Row {
  let (width, high) = SWATCH;
  let line = Border::inside(1.0, Shade::Line.value(theme));
  let swatch = Row::new()
    .size(width, high)
    .rounded(Radius::Sm)
    .border(line.clone())
    .background(shade.value(theme));
  Row::new()
    .width(CHIP)
    .height(height::FIELD)
    .spacing(Space::Md)
    .align_items(Alignment::Center)
    .padding_horizontal(Space::Sm)
    .rounded(Radius::Lg)
    .border(line)
    .background(Shade::Panel.value(theme))
    .child(swatch)
    .child(
      Text::new(&written(shade, theme))
        .variant(Type::Code)
        .color(Shade::Soft.value(theme)),
    )
}

fn written(shade: Shade, theme: Theme) -> String {
  let value = shade.value(theme);
  let opaque = value.with_alpha(u8::MAX).to_hex_upper();
  match value.a() {
    u8::MAX => opaque,
    alpha => format!("{opaque} {:.0}%", f32::from(alpha) / 2.55),
  }
}
