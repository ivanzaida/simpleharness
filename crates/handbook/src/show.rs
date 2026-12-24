use std::ptr;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::controls::Rename;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Radius, Shade, Space, Type};

const ALL: Dimension = Dimension::Pct(100.0);

/// `name` is that of the code without the crate, such as `controls::main`. The tests find by it what is shown here.
pub fn component(name: &'static str) -> Shown {
  Shown {
    name,
    ground: None,
    states: Vec::new(),
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct Shown {
  name: &'static str,
  ground: Option<Shade>,
  states: Vec<Element>,
}

impl Shown {
  /// What the states after this stand on in the app, if that is not the ground of a page.
  pub fn on(mut self, ground: Shade) -> Self {
    self.ground = Some(ground);
    self
  }

  pub fn state(self, word: &str, shows: impl Into<Element>) -> Self {
    let shows = self.grounded(shows).align_items(Alignment::Start);
    self.put(captioned(word, shows).align_items(Alignment::Start))
  }

  /// For what takes the width that it is given, which is less where there is no room for it.
  pub fn within(self, width: f32, word: &str, shows: impl Into<Element>) -> Self {
    let shows = self.grounded(shows).align_items(Alignment::Stretch);
    let state = captioned(word, shows).align_items(Alignment::Stretch);
    self.put(state.width(width).max_width(ALL))
  }

  pub fn wide(self, word: &str, shows: impl Into<Element>) -> Self {
    let shows = self.grounded(shows).align_items(Alignment::Stretch);
    self.put(captioned(word, shows).align_items(Alignment::Stretch).width(ALL))
  }

  fn grounded(&self, shows: impl Into<Element>) -> Column {
    let shows = Column::new().overflow_visible().child(shows);
    match self.ground {
      Some(ground) => shows.padding(Space::Sm).rounded(Radius::Xl).background(ground),
      None => shows,
    }
  }

  fn put(mut self, state: Column) -> Self {
    self.states.push(state.into());
    self
  }
}

fn captioned(word: &str, shows: Column) -> Column {
  Column::new()
    .overflow_visible()
    .spacing(Space::Sm)
    .child(Text::new(word).variant(Type::Caption).color(Shade::Soft))
    .child(shows)
}

impl From<Shown> for Element {
  fn from(shown: Shown) -> Self {
    assert!(!shown.states.is_empty(), "{} is shown in no state", shown.name);
    let states = Row::new()
      .overflow_visible()
      .width(ALL)
      .wrap()
      .spacing(Space::Xl)
      .align_items(Alignment::Start)
      .with_children(shown.states);
    Column::new()
      .overflow_visible()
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
    .overflow_visible()
    .width(ALL)
    .spacing(Space::Section)
    .with_children(components)
    .into()
}

pub fn group(heading: &str, rows: impl IntoIterator<Item = impl Into<Element>>) -> Column {
  Column::new()
    .overflow_visible()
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

/// It asks for the focus as it appears, and whoever opens a page would then write into a field that may be far below what
/// they see. So it is inert until the page is made, by when nobody asks any more.
pub fn from_the_start(rename: Rename) -> Element {
  Element::component_keyed::<FromTheStart>(rename.id.clone(), rename)
}

struct FromTheStart {
  is_made: Signal<bool>,
}

impl Component for FromTheStart {
  type Props = Rename;

  fn create(ctx: &mut Ctx) -> Self {
    let is_made = ctx.signal(false);
    let makes = is_made.clone();
    ctx.create_timeout(Duration::ZERO, move || set(&makes, true)).start();
    Self { is_made }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let rename = ctx.props::<Rename>().clone();
    Row::new().max_width(ALL).inert(!self.is_made.get()).child(rename)
  }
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
