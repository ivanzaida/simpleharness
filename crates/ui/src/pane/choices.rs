use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::ui::MenuItem;
use simpleharness_link::changes::Lines;

use super::ALL;
use crate::controls::symbol;
use crate::keys::Keys;
use crate::menu::{self, Line, item};
use crate::rows::row;
use crate::theme::Space;

/// What a pane can open, both in the menu of its plus and in an empty one.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
  pub key: Arc<str>,
  pub symbol: &'static str,
  pub name: Arc<str>,
  pub value: Option<Arc<str>>,
  pub lines: Option<Lines>,
}

impl Choice {
  fn lines(&self) -> Option<Lines> {
    self.lines.filter(|lines| lines.added + lines.removed > 0)
  }

  pub(super) fn in_menu(&self) -> MenuItem {
    let line = item(&self.name)
      .leading(symbol(self.symbol))
      .id(format!("add-{}", self.key));
    match (self.lines(), &self.value) {
      (Some(lines), _) => line.changed(lines),
      (None, Some(value)) => line.detail(value),
      (None, None) => line,
    }
  }
}

#[derive(Clone)]
pub struct Choices {
  pub choices: Arc<[Choice]>,
  /// Made once, in `create`: a new one in each `render` would render the list each time.
  pub on_press: Arc<dyn Fn(Arc<str>) + Send + Sync>,
}

impl PartialEq for Choices {
  fn eq(&self, other: &Self) -> bool {
    self.choices == other.choices && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Choices> for Element {
  fn from(choices: Choices) -> Self {
    Element::component_keyed::<Drawn>("pane-choices", choices)
  }
}

struct Drawn;

impl Component for Drawn {
  type Props = Choices;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Choices { choices, on_press } = ctx.props::<Choices>().clone();
    let keys = Keys::of(ctx);
    let rows = choices.iter().map(|choice| {
      let id = format!("choice-{}", choice.key);
      let (on_press, key) = (on_press.clone(), choice.key.clone());
      let drawn = row(&choice.name)
        .symbol(choice.symbol)
        .in_pane()
        .lines(choice.lines())
        .on_click(keys.presses().once(&id, move || on_press(key.clone())))
        .key(id.clone())
        .id(id);
      Element::from(match &choice.value {
        Some(value) => drawn.note(value.to_string()),
        None => drawn,
      })
    });
    let rows = Column::new()
      .width(menu::WIDTH)
      .max_width(ALL)
      .spacing(Space::Xxs)
      .with_children(rows.collect::<Vec<_>>());
    Column::new()
      .size(ALL, ALL)
      .padding(Space::Sm)
      .justify(Justify::Center)
      .align_items(Alignment::Center)
      .child(rows)
  }
}
