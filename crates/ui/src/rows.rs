mod cut;
mod sidebar;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{MouseButton, MouseEvent};
use lurq::app::theme::{BorderSize, IconSize};
use lurq::components::{self, Column, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ShrinkLimit};
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::node::{BackgroundColor, CursorIcon, Element, EventHandler, FocusGroup, IntoMouseEventHandler, Style};
use lurq::ui::{Button, ButtonSize};
use simpleharness_link::changes::Lines;

pub use self::cut::{Cut, cut};
pub(crate) use self::cut::{LEAST_OF_A_NAME, MOST_IN_A_TIP, Tip};
use self::cut::{LEAST_OF_A_TITLE, Whole};
pub use self::sidebar::{ChatRow, Elsewhere, ProjectRow, Reached, button, sidebar_link};
use crate::controls::{focus, plain, spinner, symbol};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::motion::{HoldsStill, unfolds};
use crate::sight::InPlace;
use crate::theme::{Radius, Shade, Space, Type, even_digits, height, icon, pointed_in_pane};

const ALL: Dimension = Dimension::Pct(100.0);
const CROSS: f32 = 14.0;
const WIDTH_OF_DOT_AND_ELLIPSIS: f32 = 24.0;
const LEAST_CONTROL: f32 = 72.0;
const LEAST_BESIDE_A_CONTROL: f32 = 96.0;
const WIDEST_NOTE: f32 = 280.0;

/// The order counts: the more urgent come first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
  Needs,
  Works,
  New,
}

impl Mark {
  pub(crate) fn drawn(self, words: &Words) -> components::Row {
    let (row, says) = match self {
      Self::Works => (components::Row::new().child(spinner()), "rows.works"),
      Self::Needs => (dot(Shade::Attention), "rows.needs_you"),
      Self::New => (dot(Shade::Link), "rows.new"),
    };
    row.describe("a11y_name", words.t(says))
  }
}

impl From<Mark> for Element {
  fn from(mark: Mark) -> Self {
    // Without a key it would take the place of what is mounted behind it when it comes.
    Element::component_keyed::<Marked>("mark", mark)
  }
}

struct Marked;

impl Component for Marked {
  type Props = Mark;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    ctx.props::<Mark>().drawn(&Words::of(ctx))
  }
}

fn dot(shade: Shade) -> components::Row {
  components::Row::new()
    .size(Space::Sm.px(), Space::Sm.px())
    .rounded(Radius::Full)
    .background(shade)
}

pub fn badge(name: &str) -> Element {
  let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
  components::Row::new()
    .size(Space::Lg.px(), Space::Lg.px())
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .rounded(Radius::Sm)
    .border(Border::inside(BorderSize::Sm, Shade::Edge))
    .child(Text::new(&letter).variant(Type::Badge).color(Shade::Soft))
    .into()
}

fn place(what: impl IntoIterator<Item = Element>) -> components::Row {
  components::Row::new()
    .size(Space::Lg.px(), Space::Lg.px())
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .with_children(what)
}

pub fn row(name: &str) -> Entry {
  Entry {
    name: name.to_owned(),
    ..Entry::default()
  }
}

enum Note {
  Says(String, Shade),
  Drawn(Element),
}

#[derive(Default)]
#[must_use = "it is an element once it is put into one"]
pub struct Entry {
  id: Option<Arc<str>>,
  key: Option<Arc<str>>,
  leading: Option<Element>,
  gives_way: Option<(String, String)>,
  name: String,
  is_code: bool,
  detail: Option<String>,
  is_a_value: bool,
  whole: Option<Arc<str>>,
  is_whole_code: bool,
  said: Option<Arc<str>>,
  read_as: Option<Arc<str>>,
  lines: Option<Lines>,
  is_running: bool,
  note: Option<Note>,
  mark: Option<Mark>,
  controls: Vec<Element>,
  has_a_control_to_cut: bool,
  reaches_into_padding: f32,
  opens: bool,
  is_selected: bool,
  is_ticked: Option<bool>,
  is_tall: bool,
  is_in_pane: bool,
  is_disabled: bool,
  is_quiet: bool,
  is_soft: bool,
  has_the_name_cut_last: bool,
  shares_with_its_detail: bool,
  has_one_gap_before_its_note: bool,
  note_stands_still: bool,
  is_heading: bool,
  is_in_sidebar: bool,
  is_tip_disabled: bool,
  on_click: Option<EventHandler<MouseEvent>>,
  on_menu: Option<EventHandler<MouseEvent>>,
  element: Option<ElementRef>,
  in_place: Option<InPlace>,
  controls_in_place: Option<InPlace>,
}

impl Entry {
  pub fn id(mut self, id: impl Into<Arc<str>>) -> Self {
    self.id = Some(id.into());
    self
  }

  pub fn key(mut self, key: impl Into<Arc<str>>) -> Self {
    self.key = Some(key.into());
    self
  }

  pub fn symbol(self, name: &'static str) -> Self {
    self.leading(symbol(name))
  }

  pub fn leading(mut self, leading: impl Into<Element>) -> Self {
    self.leading = Some(leading.into());
    self
  }

  pub fn code(mut self) -> Self {
    self.is_code = true;
    self
  }

  pub fn detail(mut self, detail: impl Into<String>) -> Self {
    self.detail = Some(detail.into());
    self
  }

  /// `first` is cut before the name is, and `between` never.
  pub(crate) fn behind(mut self, first: String, between: String) -> Self {
    self.gives_way = Some((first, between));
    self
  }

  /// A detail that the name reads on into, without a dot between them.
  pub fn value(mut self, value: impl Into<String>) -> Self {
    self.is_a_value = true;
    self.detail(value)
  }

  pub fn lines(mut self, lines: Option<Lines>) -> Self {
    self.lines = lines;
    self
  }

  pub fn running(mut self, is_running: bool) -> Self {
    self.is_running = is_running;
    self
  }

  pub fn note(mut self, note: impl Into<String>) -> Self {
    self.note = Some(Note::Says(note.into(), Shade::Soft));
    self
  }

  pub fn trouble(mut self, note: impl Into<String>) -> Self {
    self.note = Some(Note::Says(note.into(), Shade::Attention));
    self
  }

  /// One that gives way once little is left of the name of the row.
  pub(crate) fn note_to_cut(mut self, note: &str, shade: Shade) -> Self {
    self.has_a_control_to_cut = true;
    let note = components::Row::new()
      .min_width(LEAST_CONTROL)
      .max_width(WIDEST_NOTE)
      .flex_shrink(1.0)
      .justify(Justify::End)
      .child(cut(note, Type::Label).color(shade));
    self.note_drawn(note.into())
  }

  pub(crate) fn note_drawn(mut self, note: Element) -> Self {
    self.note = Some(Note::Drawn(note));
    self
  }

  pub fn mark(mut self, mark: Option<Mark>) -> Self {
    self.mark = mark;
    self
  }

  pub fn control(mut self, control: impl Into<Element>) -> Self {
    self.controls.push(control.into());
    self
  }

  /// One with a name in it, which gives way once little is left of the name of the row.
  pub(crate) fn control_to_cut(mut self, control: impl Into<Element>) -> Self {
    self.has_a_control_to_cut = true;
    let control = components::Row::new()
      .min_width(LEAST_CONTROL)
      .flex_shrink(1.0)
      .child(control.into());
    self.control(control)
  }

  pub fn cross(mut self, ctx: &mut Ctx, cross: Button) -> Self {
    self.reaches_into_padding = (height::ROW - CROSS) / 2.0;
    self.control(cross.size(ButtonSize::Xs).mount(ctx))
  }

  pub fn help(mut self, help: impl Into<Element>) -> Self {
    self.reaches_into_padding = Space::Sm.px();
    self.control(help)
  }

  pub fn opens(mut self) -> Self {
    self.opens = true;
    self
  }

  pub fn selected(mut self, is_selected: bool) -> Self {
    self.is_selected = is_selected;
    self
  }

  pub(crate) fn ticked(mut self, is_ticked: bool) -> Self {
    self.is_ticked = Some(is_ticked);
    let (name, shade) = match is_ticked {
      true => ("square-check", Shade::Text),
      false => ("square", Shade::Soft),
    };
    self.leading(symbol(name).color(shade))
  }

  pub fn tall(mut self) -> Self {
    self.is_tall = true;
    self
  }

  pub fn in_pane(mut self) -> Self {
    self.is_in_pane = true;
    self.tall()
  }

  pub fn disabled(mut self, is_disabled: bool) -> Self {
    self.is_disabled = is_disabled;
    self
  }

  pub(crate) fn soft(mut self) -> Self {
    self.is_soft = true;
    self
  }

  pub(crate) fn cuts_the_name_last(mut self) -> Self {
    self.has_the_name_cut_last = true;
    self
  }

  pub(crate) fn shares_with_its_detail(mut self) -> Self {
    self.shares_with_its_detail = true;
    self
  }

  /// It does not count, so its digits need no more room than they have by themselves.
  pub(crate) fn note_stands_still(mut self) -> Self {
    self.note_stands_still = true;
    self
  }

  pub(crate) fn with_one_gap_before_its_note(mut self) -> Self {
    self.has_one_gap_before_its_note = true;
    self
  }

  pub fn on_click(mut self, handler: impl IntoMouseEventHandler) -> Self {
    self.on_click = Some(handler.into_event_handler());
    self
  }

  /// It has to be asked in `on_click` as well.
  pub(crate) fn in_place(mut self, place: &InPlace) -> Self {
    self.in_place = Some(place.clone());
    self
  }

  pub(crate) fn controls_in_place(mut self, place: &InPlace) -> Self {
    self.controls_in_place = Some(place.clone());
    self
  }

  pub(crate) fn quiet(mut self) -> Self {
    self.is_quiet = true;
    self
  }

  pub(crate) fn read_as(mut self, says: Arc<str>) -> Self {
    self.read_as = Some(says);
    self
  }

  pub(crate) fn tip_disabled(mut self, is_tip_disabled: bool) -> Self {
    self.is_tip_disabled = is_tip_disabled;
    self
  }

  /// Without `on_click` it does nothing.
  pub fn ref_element(mut self, element: ElementRef) -> Self {
    self.element = Some(element);
    self
  }

  /// Without `on_click` it does nothing.
  pub fn on_menu(mut self, handler: impl IntoMouseEventHandler) -> Self {
    self.on_menu = Some(handler.into_event_handler());
    self
  }
}

impl From<Entry> for Element {
  fn from(entry: Entry) -> Self {
    let name = match (entry.is_code, entry.is_in_sidebar) {
      (true, _) => Type::Code,
      (_, true) => Type::Body,
      _ => Type::Label,
    };
    let has_a_control_to_cut = entry.has_a_control_to_cut;
    let named = match has_a_control_to_cut {
      true => named(&entry, name)
        .shrink_limit(ShrinkLimit::ContentOr(LEAST_BESIDE_A_CONTROL))
        .shrink_then(2, ShrinkLimit::MinSize),
      false => named(&entry, name),
    };
    let whole = entry.whole.map(|says| Whole {
      id: entry.id.clone().unwrap_or_default(),
      says,
      said: entry.said.clone(),
      name: entry.name.as_str().into(),
      is_code: entry.is_code || entry.is_whole_code,
      is_tip_disabled: entry.is_tip_disabled,
    });
    let read_as = entry.read_as.unwrap_or_else(|| entry.name.into());
    let mut inside: Vec<Element> = Vec::new();
    inside.extend(entry.leading.map(|leading| place([leading]).into()));
    let has_one_gap = entry.has_one_gap_before_its_note;
    inside.push(match has_one_gap {
      true => components::Row::new().flex(1.0).min_width(0.0).child(named).into(),
      false => named.into(),
    });
    if entry.is_heading && entry.opens {
      inside.push(arrow("chevron-right"));
    }
    if !has_one_gap {
      inside.push(components::Row::new().flex(1.0).into());
    }
    let mut values: Vec<Element> = Vec::new();
    values.extend(entry.lines.map(changed));
    if entry.is_running {
      values.push(spinner().color(Shade::Text).into());
    }
    values.extend(entry.note.map(|note| match note {
      Note::Says(says, shade) if entry.is_in_sidebar => noted(&says, Type::Caption, shade).into(),
      Note::Says(says, shade) if entry.note_stands_still => said(&says, Type::Label, shade).into(),
      Note::Says(says, shade) => noted(&says, Type::Label, shade).into(),
      Note::Drawn(note) => note,
    }));
    values.extend(entry.mark.map(Element::from));
    let has_controls = !entry.controls.is_empty();
    if has_controls {
      let row_place = entry.in_place.clone();
      // lurq tells the row of a press on what is in it. The arrows go from row to row.
      let mut controls = components::Row::new()
        .focus_group(FocusGroup::none())
        .spacing(Space::Xs)
        .align_items(Alignment::Center)
        .cursor(CursorIcon::Default)
        .on_click(move |event: MouseEvent| {
          if let Some(place) = &row_place {
            place.forget_goes_down();
          }
          event.stop_propagation()
        })
        .with_children(entry.controls);
      if let Some(place) = entry.controls_in_place {
        let own = place.clone();
        controls = controls.on_mouse_down(move |_: MouseEvent| own.goes_down());
      }
      values.push(match has_a_control_to_cut {
        true => controls.min_width(LEAST_CONTROL).flex_shrink(1.0).into(),
        false => controls.into(),
      });
    }
    if entry.opens && !entry.is_heading {
      values.push(arrow("chevron-right"));
    }
    if !values.is_empty() {
      let values = components::Row::new()
        .spacing(Space::Sm)
        .align_items(Alignment::Center)
        .with_children(values);
      inside.push(match has_a_control_to_cut {
        true => values
          .flex_shrink(1.0)
          .shrink_order(1)
          .shrink_limit(ShrinkLimit::Content)
          .into(),
        false => values.flex_shrink(0.0).into(),
      });
    }
    let high = match (entry.is_in_sidebar, entry.is_tall) {
      (true, _) => height::LINE,
      (_, true) => height::FIELD,
      _ => height::ROW,
    };
    let corners = match high > height::ROW {
      true => Radius::Lg,
      false => Radius::Md,
    };
    let pointed: BackgroundColor = match (entry.is_selected, entry.is_in_sidebar, entry.is_in_pane) {
      (true, ..) => Shade::Raised.into(),
      (_, true, _) => Shade::Panel.into(),
      (_, _, true) => pointed_in_pane().into(),
      _ => Shade::Raised2.into(),
    };
    let end = Space::Sm.px() - entry.reaches_into_padding;
    let gap = if entry.is_heading { Space::Xs } else { Space::Sm };
    let ground = entry.is_selected.then_some(Shade::Raised);
    let mut row: Element = match entry.on_click {
      Some(on_click) => {
        let mut row = components::Button::empty()
          .describe(
            "a11y_role",
            if entry.is_ticked.is_some() {
              "checkbox"
            } else {
              "button"
            },
          )
          .describe("a11y_name", read_as)
          .tab_index(0)
          .stops_inside(has_controls)
          .focus_visible(|style| style.outline(focus()))
          .with_children(inside)
          .spacing(gap)
          .align_items(Alignment::Center)
          .padding_start(Space::Sm)
          .padding_end(end)
          .height(high)
          .rounded(corners)
          .cursor(CursorIcon::Pointer)
          .hovered(move |style| style.background(pointed))
          .disabled(entry.is_disabled)
          .disabled_style(Style::new().opacity(crate::theme::NOT_NOW).cursor(CursorIcon::Default))
          .on_click(on_click);
        if let Some(element) = entry.element {
          row = row.ref_element(element);
        }
        if let Some(place) = entry.in_place {
          let own = place.clone();
          row = row.on_mouse_down(move |_: MouseEvent| own.goes_down());
        }
        if let Some(on_menu) = entry.on_menu {
          row = row.on_mouse_click(MouseButton::Right, on_menu);
        }
        if let Some(is_ticked) = entry.is_ticked {
          row = row.describe("a11y_checked", if is_ticked { "true" } else { "false" });
        }
        if let Some(ground) = ground {
          row = row.background(ground).describe("a11y_selected", "true");
        }
        row.into()
      }
      None => {
        let mut row = components::Row::new()
          .describe("a11y_role", "listitem")
          .describe("a11y_name", read_as)
          .with_children(inside)
          .spacing(gap)
          .align_items(Alignment::Center)
          .padding_start(Space::Sm)
          .padding_end(end)
          .height(high)
          .rounded(corners);
        if entry.is_disabled {
          row = row.opacity(crate::theme::NOT_NOW);
        }
        if let Some(ground) = ground {
          row = row.background(ground).describe("a11y_selected", "true");
        }
        row.into()
      }
    };
    if let Some(id) = entry.id {
      row = row.id(id);
    }
    if let Some(whole) = whole {
      row = whole.of(row);
    }
    if let Some(key) = entry.key {
      row = row.key(key);
    }
    row
  }
}

pub(crate) fn noted(says: &str, of: Type, shade: Shade) -> Text {
  even_digits(said(says, of, shade))
}

fn said(says: &str, of: Type, shade: Shade) -> Text {
  Text::new(says).variant(of).color(shade).nowrap().flex_shrink(0.0)
}

fn named(entry: &Entry, of: Type) -> components::Row {
  let tip = match entry.whole {
    Some(_) => Tip::Never,
    None => Tip::WhenCut,
  };
  let gives_way = entry.gives_way.as_ref().map(|(first, between)| {
    let between = Text::new(between).variant(of).nowrap().flex_shrink(0.0);
    [cut(first, of).before_a_name().tip(tip).into(), Element::from(between)]
  });
  let name = cut(&entry.name, of);
  let name = match entry.has_the_name_cut_last || gives_way.is_some() {
    true => name.last(),
    false if entry.shares_with_its_detail => name.shares(),
    false => name.name(),
  };
  let name = name.tip(tip);
  let is_soft = entry.is_soft || entry.is_quiet;
  let name = if is_soft { name.color(Shade::Soft) } else { name };
  let least = match entry.has_the_name_cut_last {
    true => ShrinkLimit::ContentOr(WIDTH_OF_DOT_AND_ELLIPSIS),
    false => ShrinkLimit::MinSize,
  };
  let detail = entry.detail.as_ref();
  let detail = detail.map(|detail| {
    let detail = behind(detail, !entry.is_a_value, tip);
    match entry.shares_with_its_detail {
      true => detail
        .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_TITLE))
        .shrink_then(2, ShrinkLimit::MinSize),
      false => detail.shrink_limit(least),
    }
  });
  let gap = match (&gives_way, entry.is_quiet) {
    (Some(_), _) => 0.0,
    (None, true) => Space::Sm.px(),
    (None, false) => Space::Xs.px(),
  };
  components::Row::new()
    .spacing(gap)
    .align_items(Alignment::Center)
    .min_width(0.0)
    .flex_shrink(1.0)
    .with_children(gives_way.into_iter().flatten())
    .child(name)
    .with_children(detail)
}

fn behind(detail: &str, has_dot: bool, tip: Tip) -> components::Row {
  let dot = has_dot.then(|| middle_dot().min_width(0.0).flex_shrink(1.0).shrink_order(3));
  components::Row::new()
    .spacing(Space::Xs)
    .align_items(Alignment::Center)
    .min_width(0.0)
    .flex_shrink(1.0)
    .shrink_order(1)
    // Where there is no room for the detail, there is none for its dot.
    .with_children(dot)
    .child(cut(detail, Type::Label).detail().tip(tip))
}

/// A text of its own, or it would stand behind a name that is read from right to left.
pub(crate) fn middle_dot() -> Text {
  Text::new("·")
    .variant(Type::Label)
    .color(Shade::Soft)
    .nowrap()
    .flex_shrink(0.0)
}

pub(crate) fn meant(name: &str, says: &str) -> Column {
  Column::new()
    .flex(1.0)
    .align_items(Alignment::Start)
    .spacing(Space::Xxs)
    .child(Text::new(name).variant(Type::Label.wrapped()))
    .child(Text::new(says).variant(Type::Caption.wrapped()).color(Shade::Soft))
}

fn arrow(name: &'static str) -> Element {
  icon(name).size(IconSize::Xs).color(Shade::Soft).into()
}

pub fn changed(lines: Lines) -> Element {
  changed_in(Type::Label, lines)
}

pub(crate) fn changed_in(of: Type, lines: Lines) -> Element {
  Element::component_keyed::<Changed>("changed", ChangedProps { of, lines })
}

#[derive(Clone, PartialEq)]
struct ChangedProps {
  of: Type,
  lines: Lines,
}

struct Changed;

impl Component for Changed {
  type Props = ChangedProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, ChangedProps { of, lines }) = (Words::of(ctx), ctx.props::<ChangedProps>().clone());
    let many = |sign: &str, many: u64, shade: Shade| {
      let many = usize::try_from(many).unwrap_or(usize::MAX);
      let text = format!("{sign}{}", words.number(many));
      (many > 0).then(|| Text::new(&text).variant(of).color(shade).nowrap())
    };
    components::Row::new()
      .spacing(Space::Sm)
      .with_children(many("+", lines.added, Shade::Added))
      .with_children(many("−", lines.removed, Shade::Removed))
  }
}

pub fn help(label: &str) -> Button {
  plain(label).size(ButtonSize::Sm).state("help", true)
}

pub fn folding(ctx: &mut Ctx, id: &str, open: &Signal<bool>, first: usize, rows: Vec<Element>) -> Column {
  let hidden = rows.len().saturating_sub(first);
  folding_away(ctx, id, open, (first, hidden), rows)
}

/// The last row can stand for many, so what is `hidden` can be more than there are rows.
pub(crate) fn folding_away(
  ctx: &mut Ctx,
  id: &str,
  open: &Signal<bool>,
  (first, hidden): (usize, usize),
  mut rows: Vec<Element>,
) -> Column {
  let is_open = open.get();
  let rest = rows.split_off(first.min(rows.len()));
  // Also where nothing is behind it yet: only a press opens it, and what comes later is there at once.
  let behind = ctx.element_ref();
  let rest = is_open.then(|| Column::new().ref_element(behind.clone()).with_children(rest).into());
  let folds = (hidden > 0).then(|| {
    let folds = Folds {
      id: id.into(),
      behind,
      hidden: (!is_open).then_some(hidden),
      open: open.clone(),
    };
    ctx.mount_keyed::<FoldsRows>(id, folds)
  });
  Column::new()
    .child(unfolds("rows", rest).below(rows))
    .with_children(folds)
}

#[derive(Clone)]
struct Folds {
  id: Arc<str>,
  behind: ElementRef,
  hidden: Option<usize>,
  open: Signal<bool>,
}

impl PartialEq for Folds {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, self.hidden) == (&other.id, other.hidden) && self.open.id() == other.open.id()
  }
}

struct FoldsRows {
  at: ElementRef,
}

impl Component for FoldsRows {
  type Props = Folds;

  fn create(_: &mut Ctx) -> Self {
    Self { at: ElementRef::new() }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Folds {
      id,
      behind,
      hidden,
      open,
    } = ctx.props::<Folds>().clone();
    let (control, holds, at) = (
      Keys::of(ctx).presses().control(&id),
      ctx.use_context::<HoldsStill>(),
      self.at.clone(),
    );
    let more = show_more(&Words::of(ctx), &id, hidden, move || {
      if !control.hears() {
        return;
      }
      let is_open = hidden.is_none();
      match &holds {
        Some(holds) if is_open => holds.folds(&at),
        Some(holds) => holds.opens(&at, &behind),
        None => {}
      }
      open.set(!is_open);
    });
    Column::new().width(ALL).ref_element(self.at.clone()).child(more)
  }
}

pub fn show_more(
  words: &Words,
  id: &str,
  hidden: Option<usize>,
  on_click: impl Fn() + Send + Sync + 'static,
) -> Element {
  let row = match hidden {
    Some(hidden) => row(&words.t("common.show_more"))
      .symbol("chevron-down")
      .detail(words.number(hidden)),
    None => row(&words.t("common.show_less")).symbol("chevron-up"),
  };
  row.quiet().id(id).on_click(move |_| on_click()).into()
}

pub fn card() -> Column {
  Column::new()
    .padding(Space::Xs)
    .rounded(Radius::Xl)
    .background(Shade::Raised)
}

pub fn card_heading(title: &str) -> Entry {
  Entry {
    is_heading: true,
    ..row(title)
  }
}
