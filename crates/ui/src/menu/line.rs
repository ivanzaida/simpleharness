use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseEvent};
use lurq::app::theme::IconSize;
use lurq::components::{Button, Column, Row, Text};
use lurq::core::ElementRef;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ShrinkLimit};
use lurq::node::dimension::Dimension;
use lurq::node::{Element, HitTestBehavior};
use lurq::ui::{MenuItem, MenuItemPart, MenuItemView};
use simpleharness_link::changes::Lines;

use super::Does;
use crate::controls::{Tipped, switch};
use crate::dot::Dot;
use crate::keys::Keys;
use crate::pane::in_one_line;
use crate::rows::{Cut, LEAST_OF_A_NAME, Tip, changed, cut};
use crate::theme::{Shade, Space, Type, has_symbol, height, icon};

const ALL: Dimension = Dimension::Pct(100.0);
const SYMBOL: f32 = 16.0;

pub const TROUBLE: &str = "trouble";
pub const QUIET: &str = "quiet";
pub const CODE: &str = "code";
pub(crate) const CHOICE: &str = "choice";
pub(crate) const SWITCH: &str = "switch";
pub(crate) const MORE: &str = "more";
pub(crate) const KEYED: &str = "keyed";
pub(crate) const HELPS: &str = "helps";
pub(crate) const STILL: &str = "still";
pub(crate) const TYPED: &str = "typed";
pub(crate) const BEGINS: &str = "begins";
pub(crate) const STARTS: &str = "starts";
pub(crate) const NOT_DIMMED: &str = "not-dimmed";
const OPENS: &str = "opens";
const NAMED: &str = "named";
const WHY: &str = "why";
const ABOUT: &str = "about";
const CHANGED: &str = "changed";
const NEEDS: &str = "needs";
const NEW: &str = "new";
/// A renderer is not told of a state, but it can ask for the part that is
/// styled only in it.
pub(crate) const TOLD: [&str; 15] = [
  CHOICE, SWITCH, MORE, OPENS, NAMED, WHY, ABOUT, HELPS, STILL, TYPED, BEGINS, STARTS, CHANGED, NEEDS, NEW,
];

/// `.detail(..)` is said at the end of a line, and so is why it is `.unavailable(..)`. Neither is ever cut.
pub trait Line {
  /// A detail that a person has named, such as an account. It is cut where it is long.
  fn named(self, detail: &str) -> Self;
  /// Said right after the name.
  fn beside(self, detail: &str) -> Self;
  /// As [`Self::beside`], for what is long: it is cut before the name is.
  fn says(self, words: &str) -> Self;
  fn changed(self, lines: Lines) -> Self;
  fn trouble(self, detail: &str) -> Self;
  /// In place of [`Self::says`], whose tip nobody could see there.
  fn not_now(self, words: &str, why: &str) -> Self;
  /// For what can be chosen but will not do now, such as an account at its limit.
  fn quiet(self) -> Self;
  /// The whole line turns it. It leaves the menu open.
  fn switch(self, is_on: bool) -> Self;
  /// For a [`Line::switch`] that needs something else first. A press on the line and Enter do that, a press on the switch and
  /// Space turn it. The words are orange, or [`Line::quiet`] while the name is not. Nothing can stand [`Line::beside`] the name.
  fn helps(self, words: &str, press: impl Fn() + Send + Sync + 'static) -> Self;
  fn turned_only_at_its_switch(self) -> Self;
  fn why(self, says: &str) -> Self;
  /// Where it leads to a page of the same menu, it needs `.keeps_open(true)` too.
  fn opens(self) -> Self;
  /// Over its symbol.
  fn dotted(self, dot: Option<Dot>) -> Self;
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

  fn says(self, words: &str) -> Self {
    if words.is_empty() {
      return self;
    }
    self.content(about(words, about_in_short(words)))
  }

  fn changed(self, lines: Lines) -> Self {
    self.content(changed(lines)).state(CHANGED, true)
  }

  fn trouble(self, detail: &str) -> Self {
    self.detail(detail).state(TROUBLE, true)
  }

  fn not_now(self, words: &str, why: &str) -> Self {
    let line = self.unavailable(why).quiet().state(NOT_DIMMED, true);
    match words.is_empty() {
      true => line,
      false => line.detail(words).state(ABOUT, true),
    }
  }

  fn quiet(self) -> Self {
    self.state(QUIET, true)
  }

  fn switch(self, is_on: bool) -> Self {
    self.checked(is_on).state(SWITCH, true).keeps_open(true)
  }

  fn helps(self, words: &str, press: impl Fn() + Send + Sync + 'static) -> Self {
    let gives = Element::component::<Gives>(Press(Arc::new(press)));
    self.trouble(words).state(HELPS, true).content(gives)
  }

  fn turned_only_at_its_switch(self) -> Self {
    self.state(HELPS, true)
  }

  /// lurq gives a renderer nothing that is only for a tip, and a line that helps has no keys of its own.
  fn why(self, says: &str) -> Self {
    self.shortcut(&in_one_line(says)).state(WHY, true)
  }

  fn opens(self) -> Self {
    self.state(OPENS, true)
  }

  fn dotted(self, dot: Option<Dot>) -> Self {
    match dot {
      Some(Dot::Needs) => self.state(NEEDS, true),
      Some(Dot::New) => self.state(NEW, true),
      None => self,
    }
  }
}

pub(crate) fn draw_line(mut line: MenuItemView) -> Element {
  if let Some(name) = &line.icon {
    has_symbol(name);
  }
  let is = |state: &str| line.recipe.has(told(state));
  let (is_choice, has_switch, is_more, opens) = (is(CHOICE), is(SWITCH), is(MORE), is(OPENS));
  let (is_still, is_typed, begins, starts) = (is(STILL), is(TYPED), is(BEGINS), is(STARTS));
  let dot = match (is(NEEDS), is(NEW)) {
    (true, _) => Some(Dot::Needs),
    (false, true) => Some(Dot::New),
    _ => None,
  };
  // The rows around the symbol cut what stands over their edge, and the line has room for it.
  let dot = dot.map(|dot| dot.over_symbol((0.0, (height::ROW - SYMBOL) / 2.0), SYMBOL));
  // Its content shows it already.
  let described = if is_typed || is_choice {
    line.detail.take()
  } else {
    None
  };
  let helps = (is(HELPS) && !line.disabled).then(Given::default);
  if let Some(helps) = &helps {
    let gives = line.content.take().into_iter().collect();
    line.content = Some(Element::component_with::<Takes>(helps.clone(), gives));
  }
  let changed = if is(CHANGED) { line.content.take() } else { None };
  let why = if is(WHY) { line.shortcut.take() } else { None };
  // In a line that is disabled lurq tells nothing of the pointer, so a tip for what is cut there has to be around the line.
  let words = if is(ABOUT) { line.detail.take() } else { None };
  let words = words.map(|words| (words, ElementRef::new()));
  if let Some((words, element)) = &words {
    line.content = Some(about(words, about_in_short(words).drawn(element)).into());
  }
  let has_tips_of_its_own = line.content.is_some() && (is_choice || !line.disabled);
  let says = match (&why, &words) {
    (Some(why), _) => Some(Tipped::of(&format!("{}\n{why}", line.label))),
    _ if has_tips_of_its_own => None,
    (None, words) => line.label_ref.as_ref().map(|label| match words {
      Some((words, element)) => Tipped::of(&format!("{}\n{words}", line.label))
        .when_cut(label)
        .when_cut(element),
      None => Tipped::of(&line.label).when_cut(label),
    }),
  };
  // The tip of the line says the name as well.
  let of_name = if why.is_some() { Tip::Never } else { Tip::WhenCut };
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
    Some(detail) => {
      let name = cut(&line.label, Type::Label).name();
      let name: Element = match &line.label_ref {
        Some(label) if line.disabled => name.drawn(label).into(),
        _ => name.tip(of_name).into(),
      };
      start.child(
        gives_way(Row::new(), ShrinkLimit::Content)
          .align_items(Alignment::Center)
          .part(&part)
          .spacing(if is_more { Space::Sm } else { Space::Xs })
          .child(name)
          .child(detail),
      )
    }
    None => start.child(gives_way(Row::new(), ShrinkLimit::ContentOr(LEAST_OF_A_NAME)).child(line.label())),
  };
  let mut end: Vec<Element> = changed.into_iter().collect();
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
  let is_chosen = is_on && !has_switch;
  let mut turns = has_switch.then(|| {
    let switch = switch(&line.label).on(is_on).focusable(false);
    let switch = Row::new()
      .align_items(Alignment::Center)
      .pointer_events_none()
      .child(switch);
    Element::from(switch)
  });
  if helps.is_none() {
    end.extend(turns.take());
  }
  if is_chosen {
    end.push(icon("check").size(IconSize::Sm).color(Shade::Text).into());
  }
  let chevron = match line.has_submenu() {
    true => Some("chevron-down"),
    false => opens.then_some("chevron-right"),
  };
  if let Some(chevron) = chevron {
    end.push(icon(chevron).size(IconSize::Xs).color(Shade::Soft).into());
  }
  let mut parts = vec![Element::from(start)];
  if !end.is_empty() {
    // A name in it gives way before that of the line, down to its least, and once both are there it goes first again.
    let end = gives_way(Row::new(), ShrinkLimit::Content)
      .shrink_then(2, ShrinkLimit::Content)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .with_children(end);
    parts.push(end.into());
  }
  let id = id(&line);
  let control = id.clone().unwrap_or_else(|| line.label.clone());
  // With helps there are two controls in the line, and in a field no press is lost.
  let hears =
    (helps.is_none() && !(is_still && is_typed)).then(|| Element::component_keyed::<HearsFirst>("hears", control));
  let mut root = line.root().align_items(across).justify(Justify::SpaceBetween);
  // lurq gives it the focus as the menu opens, and leaves it out of view where the lines before it fill the menu.
  if is_chosen && begins {
    let own = ElementRef::new();
    root = root.ref_element(own.clone());
    parts.push(Element::component_keyed::<Begins>("begins", BeginsAt(own)));
  }
  if let Some(described) = described {
    root = root.describe("a11y_description", described);
  }
  if let Some(detail) = &line.detail {
    root = root.describe("a11y_description", detail.clone());
  }
  if line.disabled {
    root = root.describe("a11y_disabled", "true");
  }
  let root = match (is_still, is_typed) {
    // It can still be given the focus, but the pointer finds only the field in it.
    (true, true) => root.hit_test(HitTestBehavior::ContentOnly),
    (true, false) => root.focusable(false),
    _ => root,
  };
  let root = match helps {
    Some(helps) => helped(root, parts, helps).with_children(turns),
    None => root.with_children(parts),
  };
  let root = root.with_children(dot);
  let root = root.autofocus(starts || is_chosen && !line.disabled);
  let whole = Column::new()
    .align_items(Alignment::Stretch)
    .with_children(hears)
    .child(root)
    .with_children(line.submenu());
  let whole = match says {
    Some(says) => says.on(whole),
    None => whole.into(),
  };
  match id {
    Some(id) => whole.key(id),
    None => whole,
  }
}

#[derive(Clone)]
struct BeginsAt(ElementRef);

impl PartialEq for BeginsAt {
  fn eq(&self, other: &Self) -> bool {
    self.0.focus_signal().id() == other.0.focus_signal().id()
  }
}

struct Begins;

impl Component for Begins {
  type Props = BeginsAt;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    ctx.scroll_into_view(&ctx.props::<BeginsAt>().0);
    Row::new().absolute_position(0.0, 0.0)
  }
}

/// lurq tells a renderer only what the parts of a line are called.
fn id(line: &MenuItemView) -> Option<Arc<str>> {
  let part = line.recipe.keyed_id(MenuItemPart::Label, "press")?;
  part.strip_suffix("-label-press").map(Arc::from)
}

/// lurq closes the menu for a press on a line before it says so. This lies where the line does and hears each press first.
struct HearsFirst;

impl Component for HearsFirst {
  type Props = Arc<str>;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let name = ctx.props::<Arc<str>>().clone();
    let control = Keys::of(ctx).presses().control(&name);
    Row::new()
      .absolute_position(0.0, 0.0)
      .size(ALL, ALL)
      .on_click(move |event: MouseEvent| {
        if !control.hears() {
          event.stop_propagation();
        }
      })
  }
}

/// All that is not `parts` stays the root's own, for a press there turns the switch.
fn helped(root: Button, parts: Vec<Element>, helps: Given) -> Button {
  let by_key = helps.clone();
  let helped = Row::new()
    .flex_full(1.0, 1.0, Some(0.0))
    .min_width(0.0)
    .padding_start(Space::Sm)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .justify(Justify::SpaceBetween)
    .with_children(parts)
    .on_click(move |event: MouseEvent| {
      event.stop_propagation();
      helps.press();
    });
  root
    .padding_start(0.0)
    .align_items(Alignment::Stretch)
    .child(helped)
    .on_key_down(move |event: KeyboardEvent| {
      if event.focus_within && event.key == "Enter" && !event.default_prevented() {
        event.stop_propagation();
        event.prevent_default();
        by_key.press();
      }
    })
}

/// lurq tells a renderer nothing of what an item does, only what stands in it. So `Gives` stands there, inside of `Takes`.
#[derive(Clone, Default)]
struct Given(Arc<Mutex<Option<Does>>>);

impl PartialEq for Given {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl Given {
  fn press(&self) {
    let press = self.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some(press) = press {
      press();
    }
  }
}

struct Takes;

impl Component for Takes {
  type Props = Given;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let given = ctx.props::<Given>().clone();
    ctx.provide_if_changed(given);
    Row::new()
      .absolute_position(0.0, 0.0)
      .with_children(ctx.children().to_vec())
  }
}

#[derive(Clone)]
struct Press(Does);

impl PartialEq for Press {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

struct Gives;

impl Component for Gives {
  type Props = Press;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Press(press) = ctx.props::<Press>().clone();
    if let Some(Given(given)) = ctx.use_context::<Given>() {
      *given.lock().unwrap_or_else(PoisonError::into_inner) = Some(press);
    }
    Row::new()
  }
}

fn about_in_short(words: &str) -> Cut {
  cut(words, Type::Label).color(Shade::Soft)
}

fn about(words: &str, in_short: impl Into<Element>) -> Row {
  Row::new()
    .min_width(0.0)
    .flex_shrink(1.0)
    // Before the name, which is cut in the order 0.
    .shrink_order(-1)
    .shrink_limit(ShrinkLimit::MinSize)
    .padding_right(Space::Xl)
    .describe("a11y_role", "note")
    .describe("a11y_name", words)
    .child(in_short)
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
