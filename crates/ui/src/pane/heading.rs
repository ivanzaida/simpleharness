use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Row;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::ui::ButtonSize;
use simpleharness_link::changes::Lines;

use super::{ALL, in_one_line};
use crate::controls::{ON, icon_button};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::rows::{changed, cut};
use crate::theme::{Shade, Space, Type, height};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pin {
  Off,
  On,
  NotNow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  Add,
  Pin,
  Enlarge,
  Close,
}

#[derive(Clone)]
pub struct Heading {
  pub id: Arc<str>,
  pub title: String,
  pub note: Option<String>,
  pub lines: Option<Lines>,
  /// What a plus before the other buttons adds, where the pane has one.
  pub adds: Option<Arc<str>>,
  pub pin: Pin,
  pub is_large: bool,
  /// Made once, in `create`: a new one in each `render` would render the heading each time.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for Heading {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.title, &self.note) == (&other.id, &other.title, &other.note)
      && (self.lines, self.pin, self.is_large) == (other.lines, other.pin, other.is_large)
      && self.adds == other.adds
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Heading> for Element {
  fn from(heading: Heading) -> Self {
    Element::component_keyed::<HeadingView>(heading.id.clone(), heading)
  }
}

struct HeadingView;

impl Component for HeadingView {
  type Props = Heading;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let heading = ctx.props::<Heading>().clone();
    let note = heading.note.as_deref().filter(|note| !note.is_empty());
    let title = Row::new()
      .flex_full(1.0, 1.0, None)
      .min_width(0.0)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(cut(&in_one_line(&heading.title), Type::Strong).name())
      .with_children(note.map(|note| cut(&in_one_line(note), Type::Label).detail()));
    let lines = heading
      .lines
      .map(|lines| Row::new().flex_shrink(0.0).child(changed(lines)));
    let (words, keys) = (Words::of(ctx), Keys::of(ctx));
    let mut button = |press: Press, symbol, label: &str, is_on: bool, is_off: bool| {
      let does = match press {
        Press::Add => "add",
        Press::Pin => "pin",
        Press::Enlarge => "enlarge",
        Press::Close => "close",
      };
      let (on_press, id) = (heading.on_press.clone(), format!("{does}-{}", heading.id));
      icon_button(symbol, label)
        .size(ButtonSize::Xs)
        .state(ON, is_on)
        .disabled(is_off)
        .on_click(keys.presses().once(&id, move || on_press(press)))
        .id(id)
        .mount(ctx)
    };
    let pin = match heading.pin {
      Pin::On => "pane.unpin",
      Pin::Off | Pin::NotNow => "pane.pin",
    };
    let (sized, size) = match heading.is_large {
      true => ("minimize-2", "pane.smaller"),
      false => ("maximize-2", "pane.larger"),
    };
    let adds = heading
      .adds
      .as_deref()
      .map(|adds| button(Press::Add, "plus", adds, false, false));
    let buttons = [
      button(
        Press::Pin,
        "pin",
        &words.t(pin),
        heading.pin == Pin::On,
        heading.pin == Pin::NotNow,
      ),
      button(Press::Enlarge, sized, &words.t(size), false, false),
      button(Press::Close, "x", &words.t("common.close"), false, false),
    ];
    Row::new()
      .width(ALL)
      .height(height::TITLE_BAR)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .padding_left(Space::Lg)
      .padding_right(Space::Sm)
      .foreground(Shade::Text)
      .child(title)
      .with_children(lines)
      .child(
        Row::new()
          .flex_shrink(0.0)
          .spacing(Space::Xxs)
          .align_items(Alignment::Center)
          .with_children(adds)
          .with_children(buttons),
      )
  }
}
