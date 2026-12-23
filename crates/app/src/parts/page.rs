//! What the pages of the settings are made of.

use lurq::components::{Column, Row, Text};
use lurq::layout::Alignment;
use lurq::node::Element;

use crate::parts::rows::card;
use crate::theme::{Shade, Space, Type};

/// The title of a page with a line about it, and the button for the main thing one does there, if there is one.
pub fn heading(title: &str, note: &str, button: Option<Element>) -> Row {
  let words = Column::new()
    .flex(1.0)
    .align_items(Alignment::Start)
    .spacing(Space::Sm)
    .child(Text::new(title).variant(Type::Heading))
    .child(Text::new(note).variant(Type::Body.wrapped()).color(Shade::Soft));
  Row::new()
    .spacing(Space::Lg)
    .align_items(Alignment::Start)
    .child(words)
    .with_children(button)
}

/// A part of a page: its title with a small button, if there is one, and a card with its rows.
pub fn section(title: &str, button: Option<Element>, rows: impl IntoIterator<Item = impl Into<Element>>) -> Column {
  let heading = Row::new()
    .align_items(Alignment::Center)
    .child(Text::new(title).variant(Type::Strong).flex(1.0))
    .with_children(button);
  Column::new()
    .spacing(Space::Sm)
    .child(heading)
    .child(card().with_children(rows))
}

/// Something to set: its name, a line about it, and the control with which it is set.
pub fn setting(name: &str, note: &str, control: impl Into<Element>) -> Row {
  let words = Column::new()
    .flex(1.0)
    .align_items(Alignment::Start)
    .spacing(Space::Xs)
    .child(Text::new(name).variant(Type::Body))
    .child(Text::new(note).variant(Type::Label.wrapped()).color(Shade::Soft));
  Row::new()
    .spacing(Space::Lg)
    .align_items(Alignment::Center)
    .padding_horizontal(Space::Lg)
    .padding_vertical(Space::Md)
    .child(words)
    .child(control)
}
