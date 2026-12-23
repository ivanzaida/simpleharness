use std::ptr;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::theme::{Shade, Space, Type};

const ALL: Dimension = Dimension::Pct(100.0);

/// `name` is that of the code without the crate, such as `controls::main`. The tests find by it what is shown here.
pub fn component(name: &'static str) -> Shown {
  Shown {
    name,
    states: Vec::new(),
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct Shown {
  name: &'static str,
  states: Vec<Element>,
}

impl Shown {
  pub fn state(self, word: &str, shows: impl Into<Element>) -> Self {
    self.put(captioned(word, shows))
  }

  /// For what takes the width that it is given.
  pub fn within(self, width: f32, word: &str, shows: impl Into<Element>) -> Self {
    self.put(captioned(word, shows).width(width).align_items(Alignment::Stretch))
  }

  pub fn wide(self, word: &str, shows: impl Into<Element>) -> Self {
    self.put(captioned(word, shows).width(ALL).align_items(Alignment::Stretch))
  }

  fn put(mut self, state: Column) -> Self {
    self.states.push(state.into());
    self
  }
}

fn captioned(word: &str, shows: impl Into<Element>) -> Column {
  Column::new()
    .spacing(Space::Sm)
    .align_items(Alignment::Start)
    .child(Text::new(word).variant(Type::Caption).color(Shade::Soft))
    .child(shows)
}

impl From<Shown> for Element {
  fn from(shown: Shown) -> Self {
    let states = Row::new()
      .width(ALL)
      .wrap()
      .spacing(Space::Xl)
      .align_items(Alignment::Start)
      .with_children(shown.states);
    Column::new()
      .id(shown.name)
      .width(ALL)
      .spacing(Space::Md)
      .child(Text::new(shown.name).variant(Type::Code))
      .child(states)
      .into()
  }
}

pub fn all(components: impl IntoIterator<Item = Shown>) -> Element {
  Column::new()
    .width(ALL)
    .spacing(Space::Section)
    .with_children(components)
    .into()
}

pub fn group(heading: &str, rows: impl IntoIterator<Item = impl Into<Element>>) -> Column {
  Column::new()
    .width(ALL)
    .spacing(Space::Md)
    .child(Text::new(heading).variant(Type::Strong))
    .with_children(rows)
}

pub fn note(text: &str) -> Text {
  Text::new(text).variant(Type::Label.wrapped()).color(Shade::Soft)
}

/// For a state that changes while one tries it. It renders by itself.
pub fn keeps<T: Clone + PartialEq + Send + Sync + 'static>(
  value: T,
  draws: fn(&mut Ctx, &Signal<T>) -> Element,
) -> Element {
  Element::component::<Keeps<T>>(Begins { value, draws })
}

#[derive(Clone)]
struct Begins<T> {
  value: T,
  draws: fn(&mut Ctx, &Signal<T>) -> Element,
}

impl<T: PartialEq> PartialEq for Begins<T> {
  fn eq(&self, other: &Self) -> bool {
    self.value == other.value && ptr::fn_addr_eq(self.draws, other.draws)
  }
}

struct Keeps<T> {
  kept: Signal<T>,
}

impl<T: Clone + PartialEq + Send + Sync + 'static> Component for Keeps<T> {
  type Props = Begins<T>;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      kept: Signal::new(ctx.props::<Begins<T>>().value.clone()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let draws = ctx.props::<Begins<T>>().draws;
    draws(ctx, &self.kept)
  }
}
