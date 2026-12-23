use lurq::app::theme::IconSize;
use lurq::components::{Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::ui::{Icon, MenuItem, MenuItemPart, MenuItemView};

use crate::controls::switch;
use crate::rows::cut;
use crate::theme::{Shade, Space, Type};

pub const TROUBLE: &str = "trouble";
pub const QUIET: &str = "quiet";
pub(crate) const CHOICE: &str = "choice";
pub(crate) const SWITCH: &str = "switch";
pub(crate) const MORE: &str = "more";
pub(crate) const KEYED: &str = "keyed";
pub(crate) const BACK: &str = "back";
const OPENS: &str = "opens";
/// A renderer is not told of a state, but it can ask for the part that is
/// styled only in it.
pub(crate) const TOLD: [&str; 5] = [CHOICE, SWITCH, MORE, BACK, OPENS];

/// `.detail(..)` is said at the end of a line, and so is why it is `.unavailable(..)`.
pub trait Line {
  /// Said right after the name.
  fn beside(self, detail: &str) -> Self;
  fn trouble(self, detail: &str) -> Self;
  /// For what can be chosen but will not do now, such as an account at its limit.
  fn quiet(self) -> Self;
  /// The whole line turns it. It leaves the menu open.
  fn switch(self, is_on: bool) -> Self;
  /// Where it leads to a page of the same menu, it needs `.keeps_open(true)` too.
  fn opens(self) -> Self;
}

impl Line for MenuItem {
  fn beside(self, detail: &str) -> Self {
    self.content(
      Text::new(detail)
        .variant(Type::Label)
        .color(Shade::Soft)
        .nowrap()
        .flex_shrink(0.0),
    )
  }

  fn trouble(self, detail: &str) -> Self {
    self.detail(detail).state(TROUBLE, true)
  }

  fn quiet(self) -> Self {
    self.state(QUIET, true)
  }

  fn switch(self, is_on: bool) -> Self {
    self.checked(is_on).state(SWITCH, true).keeps_open(true)
  }

  fn opens(self) -> Self {
    self.state(OPENS, true)
  }
}

pub(crate) fn draw_line(mut line: MenuItemView) -> Element {
  let is = |state: &str| line.recipe.has(told(state));
  let (is_choice, has_switch, is_more, is_back, opens) = (is(CHOICE), is(SWITCH), is(MORE), is(BACK), is(OPENS));
  let across = if is_choice { Alignment::Start } else { Alignment::Center };
  let mut start = Row::new().min_width(0.0).spacing(Space::Sm).align_items(across);
  start = match is_choice {
    true => start.flex_full(1.0, 1.0, Some(0.0)),
    false => start.flex_shrink(1.0),
  };
  if let Some(sign) = line.leading().or_else(|| line.icon()) {
    // The sign of a choice is level with the first of its lines.
    let above = if is_choice { Space::Xxs.px() } else { 0.0 };
    start = start.child(Row::new().flex_shrink(0.0).padding_top(above).child(sign));
  }
  let part = line.part(MenuItemPart::Label);
  start = match line.content.take() {
    Some(meaning) if is_choice => start.child(
      Row::new()
        .flex_full(1.0, 1.0, Some(0.0))
        .min_width(0.0)
        .part(&part)
        .child(meaning),
    ),
    Some(detail) => start.child(
      Row::new()
        .min_width(0.0)
        .flex_shrink(1.0)
        .align_items(Alignment::Center)
        .part(&part)
        .spacing(if is_more { Space::Sm } else { Space::Xs })
        .child(cut(&line.label, Type::Label))
        .child(detail),
    ),
    None => start.child(line.label()),
  };
  let mut end: Vec<Element> = Vec::new();
  if let Some(note) = line.reason.as_ref().or(line.detail.as_ref()) {
    let part = line.part(MenuItemPart::Detail);
    end.push(part.text(note).part(&part).nowrap().flex_shrink(0.0).into());
  }
  if let Some(keys) = &line.shortcut {
    let part = line.part(MenuItemPart::Shortcut);
    let keys: Vec<&str> = keys.split('+').collect();
    end.push(part.text(&keys.join(" ")).part(&part).nowrap().flex_shrink(0.0).into());
  }
  let is_on = line.checked == Some(true);
  if has_switch {
    let switch = switch(&line.label).on(is_on).focusable(false);
    end.push(Row::new().pointer_events_none().child(switch).into());
  } else if is_on {
    end.push(Icon::new("check").size(IconSize::Sm).color(Shade::Text).into());
  }
  let chevron = match line.has_submenu() {
    true => Some("chevron-down"),
    false => opens.then_some("chevron-right"),
  };
  if let Some(chevron) = chevron {
    end.push(Icon::new(chevron).size(IconSize::Xs).color(Shade::Soft).into());
  }
  let mut root = line
    .root()
    .align_items(across)
    .justify(Justify::SpaceBetween)
    .child(start);
  if is_back {
    root = root.describe("a11y_name", format!("Back from {}", line.label));
  }
  if !end.is_empty() {
    let end = Row::new()
      .flex_shrink(0.0)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .with_children(end);
    root = root.child(end);
  }
  match line.submenu() {
    Some(second) => lurq::components::Column::new()
      .align_items(Alignment::Stretch)
      .child(root)
      .child(second)
      .into(),
    None => root.into(),
  }
}

pub(crate) fn told(state: &str) -> String {
  format!("is-{state}")
}
