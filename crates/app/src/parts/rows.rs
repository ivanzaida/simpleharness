//! What lists are made of: the group `Rows`.

use std::sync::Arc;

use lurq::app::events::{MouseButton, MouseEvent};
use lurq::app::theme::IconSize;
use lurq::components::{self, Column, Text, TextOverflow};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::{CursorIcon, Element, EventHandler, IntoMouseEventHandler, Style};
use lurq::ui::{Button, ButtonSize, Icon};
use simpleharness_link::changes::Lines;

use crate::parts::controls::{focus, plain, spinner, symbol};
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words;

/// What a chat is at, or a project whose chats are folded away. The first ones are the more urgent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
  /// It waits for the person, or broke off and they have not seen it: an orange dot.
  Needs,
  /// A ring that turns.
  Works,
  /// It has finished and they have not seen it: a blue dot.
  New,
}

impl From<Mark> for Element {
  fn from(mark: Mark) -> Self {
    let (row, says) = match mark {
      Mark::Works => (components::Row::new().child(spinner()), "Works"),
      Mark::Needs => (dot(Shade::Attention), "Needs you"),
      Mark::New => (dot(Shade::Link), "New"),
    };
    row.describe("a11y_name", says).into()
  }
}

fn dot(shade: Shade) -> components::Row {
  components::Row::new()
    .size(Space::Sm.px(), Space::Sm.px())
    .rounded(Radius::Full)
    .background(shade)
}

/// The letter of a server, in a square as large as a symbol.
pub fn badge(name: &str) -> Element {
  let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
  components::Row::new()
    .size(Space::Lg.px(), Space::Lg.px())
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .rounded(Radius::Sm)
    .background(Shade::Raised2)
    .child(Text::new(&letter).variant(Type::Badge).color(Shade::Soft))
    .into()
}

/// A row of a card, a list or a pane: `row("csv.rs").symbol("file-code").detail("src/import").on_click(..)`.
pub fn row(name: &str) -> Entry {
  Entry {
    name: name.to_owned(),
    ..Entry::default()
  }
}

/// See [`row`]. What it is given stands in this order: symbol, name, detail, lines, ring, note, mark, its controls, arrow.
#[derive(Default)]
#[must_use = "it is an element once it is put into one"]
pub struct Entry {
  id: Option<Arc<str>>,
  key: Option<Arc<str>>,
  leading: Option<Element>,
  name: String,
  is_code: bool,
  detail: Option<String>,
  lines: Option<Lines>,
  is_running: bool,
  note: Option<(String, Shade)>,
  mark: Option<Mark>,
  controls: Vec<Element>,
  opens: bool,
  is_selected: bool,
  is_tall: bool,
  is_disabled: bool,
  on_click: Option<EventHandler<MouseEvent>>,
  on_menu: Option<EventHandler<MouseEvent>>,
}

impl Entry {
  pub fn id(mut self, id: impl Into<Arc<str>>) -> Self {
    self.id = Some(id.into());
    self
  }

  /// Which row it is among others that come and go.
  pub fn key(mut self, key: impl Into<Arc<str>>) -> Self {
    self.key = Some(key.into());
    self
  }

  pub fn symbol(self, name: &'static str) -> Self {
    self.leading(symbol(name))
  }

  /// A [`badge`], a [`Mark`], or a symbol of another colour.
  pub fn leading(mut self, leading: impl Into<Element>) -> Self {
    self.leading = Some(leading.into());
    self
  }

  /// The name is a command, and looks like one.
  pub fn code(mut self) -> Self {
    self.is_code = true;
    self
  }

  /// What stands behind the name, after a dot.
  pub fn detail(mut self, detail: impl Into<String>) -> Self {
    self.detail = Some(detail.into());
    self
  }

  pub fn lines(mut self, lines: Option<Lines>) -> Self {
    self.lines = lines;
    self
  }

  pub fn running(mut self, is_running: bool) -> Self {
    self.is_running = is_running;
    self
  }

  /// What stands at the end of the row: "1 min 14 s", "18 tools".
  pub fn note(mut self, note: impl Into<String>) -> Self {
    self.note = Some((note.into(), Shade::Soft));
    self
  }

  /// The same where the person is needed: "Failed", "Key refused".
  pub fn trouble(mut self, note: impl Into<String>) -> Self {
    self.note = Some((note.into(), Shade::Attention));
    self
  }

  pub fn mark(mut self, mark: Option<Mark>) -> Self {
    self.mark = mark;
    self
  }

  /// A control of its own at the end of the row: a switch, a small button, a [`help`]. A press on it is none on the row.
  pub fn control(mut self, control: impl Into<Element>) -> Self {
    self.controls.push(control.into());
    self
  }

  /// An arrow at its end: a press leads somewhere.
  pub fn opens(mut self) -> Self {
    self.opens = true;
    self
  }

  pub fn selected(mut self, is_selected: bool) -> Self {
    self.is_selected = is_selected;
    self
  }

  /// As high as the rows of a pane.
  pub fn tall(mut self) -> Self {
    self.is_tall = true;
    self
  }

  /// It cannot be pressed now, and is dimmed.
  pub fn disabled(mut self, is_disabled: bool) -> Self {
    self.is_disabled = is_disabled;
    self
  }

  pub fn on_click(mut self, handler: impl IntoMouseEventHandler) -> Self {
    self.on_click = Some(handler.into_event_handler());
    self
  }

  /// A press with the right button. It is for a row that can be pressed.
  pub fn on_menu(mut self, handler: impl IntoMouseEventHandler) -> Self {
    self.on_menu = Some(handler.into_event_handler());
    self
  }
}

impl From<Entry> for Element {
  fn from(entry: Entry) -> Self {
    let name = if entry.is_code { Type::Code } else { Type::Label };
    let mut inside: Vec<Element> = Vec::new();
    inside.extend(entry.leading);
    inside.push(cut(&entry.name, name).into());
    if let Some(detail) = &entry.detail {
      inside.push(cut(&format!("· {detail}"), Type::Label).color(Shade::Soft).into());
    }
    inside.push(components::Row::new().flex(1.0).into());
    inside.extend(entry.lines.map(changed));
    if entry.is_running {
      inside.push(spinner().into());
    }
    if let Some((note, shade)) = &entry.note {
      inside.push(Text::new(note).variant(Type::Label).color(*shade).nowrap().into());
    }
    inside.extend(entry.mark.map(Element::from));
    let has_controls = !entry.controls.is_empty();
    if has_controls {
      // lurq tells the row of a press on what is in it.
      let controls = components::Row::new()
        .spacing(Space::Xs)
        .align_items(Alignment::Center)
        .on_click(|event: MouseEvent| event.stop_propagation())
        .with_children(entry.controls);
      inside.push(controls.into());
    }
    if entry.opens {
      inside.push(arrow("chevron-right"));
    }
    let high = if entry.is_tall { height::FIELD } else { height::ROW };
    let ground = entry.is_selected.then_some(Shade::Raised);
    // What cannot be pressed is no stop of Tab.
    let mut row: Element = match entry.on_click {
      Some(on_click) => {
        let mut row = components::Button::empty()
          .describe("a11y_role", "button")
          .describe("a11y_name", entry.name)
          .tab_index(0)
          .stops_inside(has_controls)
          .focus_visible(|style| style.outline(focus()))
          .with_children(inside)
          .spacing(Space::Sm)
          .align_items(Alignment::Center)
          .padding_horizontal(Space::Sm)
          .height(high)
          .rounded(Radius::Md)
          .cursor(CursorIcon::Pointer)
          .hovered(|style| style.background(Shade::Raised2))
          .disabled(entry.is_disabled)
          .disabled_style(Style::new().opacity(crate::theme::NOT_NOW))
          .on_click(on_click);
        if let Some(on_menu) = entry.on_menu {
          row = row.on_mouse_click(MouseButton::Right, on_menu);
        }
        if let Some(ground) = ground {
          row = row.background(ground).describe("a11y_selected", "true");
        }
        row.into()
      }
      None => {
        let mut row = components::Row::new()
          .describe("a11y_role", "listitem")
          .describe("a11y_name", entry.name)
          .with_children(inside)
          .spacing(Space::Sm)
          .align_items(Alignment::Center)
          .padding_horizontal(Space::Sm)
          .height(high)
          .rounded(Radius::Md);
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
    if let Some(key) = entry.key {
      row = row.key(key);
    }
    row
  }
}

/// A text of one line that ends in "…" where it does not fit.
pub fn cut(text: &str, of: Type) -> Text {
  Text::new(text)
    .variant(of)
    .nowrap()
    .text_overflow(TextOverflow::Elipsis)
    .min_width(0.0)
}

fn arrow(name: &'static str) -> Element {
  Icon::new(name).size(IconSize::Xs).color(Shade::Soft).into()
}

/// How many lines were added and removed, as far as there are some of each: "+23 −1".
pub fn changed(lines: Lines) -> Element {
  let many = |sign: &str, many: u64, shade: Shade| {
    let many = usize::try_from(many).unwrap_or(usize::MAX);
    let text = format!("{sign}{}", words::grouped(many));
    (many > 0).then(|| Text::new(&text).variant(Type::Label).color(shade).nowrap())
  };
  components::Row::new()
    .spacing(Space::Sm)
    .with_children(many("+", lines.added, Shade::Added))
    .with_children(many("−", lines.removed, Shade::Removed))
    .into()
}

/// What helps, at the end of a row that needs the person: "Sign in".
pub fn help(label: &str) -> Button {
  plain(label).size(ButtonSize::Sm).state("help", true)
}

/// A long list shows the first of its rows and folds the others: "Show more · 4", and "Show less" once it is open. `open`
/// is made in `create` and kept there; the component that calls this renders when it changes.
pub fn folding(id: &str, open: &Signal<bool>, first: usize, mut rows: Vec<Element>) -> Column {
  let hidden = rows.len().saturating_sub(first);
  let is_open = open.get();
  if !is_open {
    rows.truncate(first);
  }
  let list = Column::new().with_children(rows);
  if hidden == 0 {
    return list;
  }
  list.child(show_more(id, (!is_open).then_some(hidden), {
    let open = open.clone();
    move || open.set(!is_open)
  }))
}

/// The row below a list that folds: with the number that is hidden, or without one if all of it is shown.
pub fn show_more(id: &str, hidden: Option<usize>, on_click: impl Fn() + Send + Sync + 'static) -> Element {
  let row = match hidden {
    Some(hidden) => row("Show more").symbol("chevron-down").detail(words::grouped(hidden)),
    None => row("Show less").symbol("chevron-up"),
  };
  row.id(id).on_click(move |_| on_click()).into()
}

/// A card of the details, or of a page.
pub fn card() -> Column {
  Column::new()
    .padding(Space::Xs)
    .rounded(Radius::Xl)
    .background(Shade::Raised)
}

/// The first row of a card. It is pressed if it opens something, and has an arrow then.
pub fn card_heading(title: &str) -> Entry {
  row(title)
}

/// A row of a sidebar that leads somewhere: "New chat", "Settings".
pub fn sidebar_link(symbol_name: &'static str, label: &str) -> Entry {
  row(label).symbol(symbol_name)
}

/// A project in the sidebar.
pub struct ProjectRow {
  pub id: Arc<str>,
  pub name: String,
  /// How many chats it has, if they are folded away, and the most urgent of their marks.
  pub folded: Option<(usize, Option<Mark>)>,
  /// Its buttons, which are there under the pointer and with the focus.
  pub buttons: Vec<Element>,
  pub on_click: Arc<dyn Fn() + Send + Sync>,
}

impl From<ProjectRow> for Element {
  fn from(project: ProjectRow) -> Self {
    let mut row = row(&project.name).id(project.id).symbol("folder");
    if let Some((chats, mark)) = project.folded {
      row = row.detail(words::grouped(chats)).mark(mark);
    }
    for button in project.buttons {
      row = row.control(button);
    }
    let on_click = project.on_click;
    row.on_click(move |_| on_click()).into()
  }
}

/// A chat in the sidebar.
pub struct ChatRow {
  pub id: Arc<str>,
  pub name: String,
  pub mark: Option<Mark>,
  /// How long ago something happened in it: "4m".
  pub age: String,
  pub is_selected: bool,
  /// The button of its menu, which takes the place of the age under the pointer and with the focus.
  pub menu: Option<Element>,
  /// The field for another name, in place of the name.
  pub renaming: Option<Element>,
  pub on_click: Arc<dyn Fn() + Send + Sync>,
  /// A press with the right button, and where.
  pub on_menu: Arc<dyn Fn((f32, f32)) + Send + Sync>,
}

impl From<ChatRow> for Element {
  fn from(chat: ChatRow) -> Self {
    let ChatRow { on_click, on_menu, .. } = chat;
    let mark = components::Row::new()
      .size(Space::Lg.px(), Space::Lg.px())
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .with_children(chat.mark);
    if let Some(field) = chat.renaming {
      return components::Row::new()
        .spacing(Space::Sm)
        .align_items(Alignment::Center)
        .padding_horizontal(Space::Sm)
        .height(height::LINE)
        .child(mark)
        .child(field)
        .into();
    }
    let mut row = row(&chat.name)
      .id(chat.id)
      .leading(mark)
      .note(chat.age)
      .selected(chat.is_selected)
      .on_click(move |_| on_click())
      .on_menu(move |event: MouseEvent| on_menu((event.x, event.y)));
    if let Some(menu) = chat.menu {
      row = row.control(menu);
    }
    row.into()
  }
}
