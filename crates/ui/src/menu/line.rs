use lurq::app::theme::IconSize;
use lurq::components::{Row, Text};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ShrinkLimit};
use lurq::node::Element;
use lurq::ui::{MenuItem, MenuItemPart, MenuItemView};

use crate::controls::switch;
use crate::rows::{LEAST_OF_A_NAME, cut};
use crate::theme::{Shade, Space, Type, has_symbol, icon};

pub const TROUBLE: &str = "trouble";
pub const QUIET: &str = "quiet";
pub(crate) const CHOICE: &str = "choice";
pub(crate) const SWITCH: &str = "switch";
pub(crate) const MORE: &str = "more";
pub(crate) const KEYED: &str = "keyed";
pub(crate) const BACK: &str = "back";
const OPENS: &str = "opens";
const NAMED: &str = "named";
/// A renderer is not told of a state, but it can ask for the part that is
/// styled only in it.
pub(crate) const TOLD: [&str; 6] = [CHOICE, SWITCH, MORE, BACK, OPENS, NAMED];

/// `.detail(..)` is said at the end of a line, and so is why it is `.unavailable(..)`. Neither is ever cut.
pub trait Line {
  /// A detail that a person has named, such as an account. It is cut where it is long.
  fn named(self, detail: &str) -> Self;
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
  fn named(self, detail: &str) -> Self {
    self.detail(detail).state(NAMED, true)
  }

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
  if let Some(name) = &line.icon {
    has_symbol(name);
  }
  let is = |state: &str| line.recipe.has(told(state));
  let (is_choice, has_switch, is_more, is_back, opens) = (is(CHOICE), is(SWITCH), is(MORE), is(BACK), is(OPENS));
  let across = if is_choice { Alignment::Start } else { Alignment::Center };
  let mut start = Row::new().spacing(Space::Sm).align_items(across);
  start = match is_choice {
    true => start.min_width(0.0).flex_full(1.0, 1.0, Some(0.0)),
    false => gives_way(start, ShrinkLimit::Content)
      .shrink_order(1)
      .shrink_then(3, ShrinkLimit::MinSize),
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
      gives_way(Row::new(), ShrinkLimit::Content)
        .align_items(Alignment::Center)
        .part(&part)
        .spacing(if is_more { Space::Sm } else { Space::Xs })
        .child(cut(&line.label, Type::Label).name())
        .child(detail),
    ),
    None => start.child(gives_way(Row::new(), ShrinkLimit::ContentOr(LEAST_OF_A_NAME)).child(line.label())),
  };
  let mut end: Vec<Element> = Vec::new();
  let (note, is_named) = match &line.reason {
    Some(reason) => (Some(reason), false),
    None => (line.detail.as_ref(), line.recipe.has(told(NAMED))),
  };
  if let Some(note) = note {
    let part = line.part(MenuItemPart::Detail);
    end.push(match is_named {
      true => {
        let least = ShrinkLimit::ContentOr(LEAST_OF_A_NAME);
        gives_way(Row::new(), least)
          .part(&part)
          .child(cut(note, Type::Label))
          .into()
      }
      false => part.text(note).part(&part).nowrap().flex_shrink(0.0).into(),
    });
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
    end.push(icon("check").size(IconSize::Sm).color(Shade::Text).into());
  }
  let chevron = match line.has_submenu() {
    true => Some("chevron-down"),
    false => opens.then_some("chevron-right"),
  };
  if let Some(chevron) = chevron {
    end.push(icon(chevron).size(IconSize::Xs).color(Shade::Soft).into());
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
    // A name in it gives way before that of the line, down to its least, and once both are there it goes first again.
    let end = gives_way(Row::new(), ShrinkLimit::Content)
      .shrink_then(2, ShrinkLimit::Content)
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

fn gives_way(row: Row, least: ShrinkLimit) -> Row {
  row
    .min_width(0.0)
    .flex_shrink(1.0)
    .shrink_limit(least)
    .shrink_then(1, ShrinkLimit::MinSize)
}

pub(crate) fn told(state: &str) -> String {
  format!("is-{state}")
}
