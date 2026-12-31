use std::sync::Arc;

use lurq::app::theme::BorderSize;
use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::border::Border;

use crate::accounts::lined;
use crate::rows::card;
use crate::theme::{Shade, Space, Type, height};

pub fn heading(title: &str, note: &str, button: Option<Element>) -> Row {
  let note = (!note.is_empty()).then(|| Text::new(note).variant(Type::Body.wrapped()).color(Shade::Soft));
  let words = Column::new()
    .flex(1.0)
    .align_items(Alignment::Start)
    .spacing(Space::Xs)
    .child(Text::new(title).variant(Type::Heading))
    .with_children(note);
  Row::new()
    .spacing(Space::Lg)
    .align_items(Alignment::Center)
    .child(words)
    .with_children(button)
}

pub fn section(title: &str, button: Option<Element>, card: impl Into<Element>) -> Column {
  let heading = Row::new()
    .spacing(Space::Sm)
    .min_height(height::ROW)
    .align_items(Alignment::Center)
    .child(Text::new(title).variant(Type::Strong).flex(1.0))
    .with_children(button);
  Column::new().spacing(Space::Sm).child(heading).child(card)
}

pub fn note(text: &str) -> Text {
  Text::new(text).variant(Type::Caption.wrapped()).color(Shade::Soft)
}

pub fn settings(settings: impl IntoIterator<Item = impl Into<Element>>) -> Column {
  let rows = settings.into_iter().enumerate().map(|(at, setting)| {
    let row = Column::new().child(setting);
    match at {
      0 => row,
      _ => row.border_top(Border::inside(BorderSize::Sm, Shade::Line)),
    }
  });
  card().padding(0.0).with_children(rows)
}

/// For settings that come and go, each with its key.
pub fn settings_by_name(settings: impl IntoIterator<Item = (Arc<str>, impl Into<Element>)>) -> Column {
  lined(
    settings
      .into_iter()
      .map(|(name, setting)| (name, Column::new().child(setting))),
  )
}

pub fn setting(name: &str, note: &str, control: impl Into<Element>) -> Row {
  let note = (!note.is_empty()).then(|| Text::new(note).variant(Type::Label.wrapped()).color(Shade::Soft));
  let words = Column::new()
    .flex(1.0)
    .align_items(Alignment::Start)
    .spacing(Space::Xxs)
    .child(Text::new(name).variant(Type::Body))
    .with_children(note);
  Row::new()
    .spacing(Space::Lg)
    .align_items(Alignment::Center)
    .min_height(height::LINE + 2.0 * Space::Md.px())
    .padding_horizontal(Space::Lg)
    .padding_vertical(Space::Md)
    .child(words)
    .child(control)
}
