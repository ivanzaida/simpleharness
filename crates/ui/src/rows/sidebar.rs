use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{MouseButton, MouseEvent};
use lurq::app::theme::IconSize;
use lurq::components::{self, Row, Stack, Text};
use lurq::core::ElementRef;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::layout::stack_alignment::StackAlignment;
use lurq::layout::text_style::TextAlign;
use lurq::node::{CursorIcon, Element, Style};
use lurq::ui::{Button, ButtonPart};
use simpleharness_link::visible::written_out;

use super::cut::Tip;
use super::{Entry, Mark, behind, cut, place, row};
use crate::clock::Clock;
use crate::controls::{focus, icon_button, symbol, tip_beside};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::marks::{SIDE, at_work};
use crate::motion::turned;
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words::split_path;

/// So wide that the clocks of all chats stand below each other, and stay there when a mark takes the place of the age.
const AGE: f32 = 27.0;
const MOST_OF_A_COMPUTER: f32 = 104.0;

pub fn sidebar_link(symbol_name: &'static str, label: &str) -> Entry {
  Entry {
    is_in_sidebar: true,
    ..row(label).symbol(symbol_name)
  }
}

/// Its label becomes a tooltip only with `.mount(ctx)`.
pub fn button(ctx: &mut Ctx, symbol_name: &'static str, label: &str) -> Button {
  icon_button(symbol_name, label)
    .tooltip(tip_beside(ctx, label))
    .style(ButtonPart::Root, |style| style.square(height::PANE_BUTTON))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elsewhere {
  pub computer: Arc<str>,
  pub reached: Reached,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reached {
  Well,
  /// It is on, but one of the two has to be updated first.
  OtherVersion,
  Offline,
}

pub struct ProjectRow {
  pub id: Arc<str>,
  /// Else the folder says it.
  pub name: Option<String>,
  pub folder: String,
  pub differs_in: Option<String>,
  /// `None` also if it is on this computer as well.
  pub elsewhere: Option<Elsewhere>,
  pub folded: Option<(usize, Option<Mark>)>,
  pub is_selected: bool,
  pub buttons: Vec<Element>,
  pub on_click: Arc<dyn Fn() + Send + Sync>,
}

impl ProjectRow {
  pub fn with_open_menu(self, is_open: bool) -> Element {
    let name = self.name.as_deref().unwrap_or(split_path(&self.folder).0);
    let shown = Shown {
      id: self.id,
      name: written_out(name).into(),
      elsewhere: self.elsewhere,
      differs_in: self.differs_in.map(|folder| written_out(&folder).into()),
      folder: Some(written_out(&self.folder).into()),
      sign: Sign::Folder {
        is_folded: self.folded.is_some(),
      },
      chats: self.folded.map(|(chats, _)| chats),
      mark: self.folded.and_then(|(_, mark)| mark),
      agent: None,
      next_message: None,
      age: String::new(),
      is_selected: self.is_selected,
      has_open_menu: is_open,
      on_click: self.on_click,
      on_menu: None,
    };
    shown.with(self.buttons)
  }
}

impl From<ProjectRow> for Element {
  fn from(project: ProjectRow) -> Self {
    project.with_open_menu(false)
  }
}

pub struct ChatRow {
  pub id: Arc<str>,
  pub name: String,
  pub elsewhere: Option<Elsewhere>,
  pub mark: Option<Mark>,
  /// Shown only with `Mark::Works`. Without it that is a ring with nothing in it.
  pub agent: Option<Arc<str>>,
  /// In milliseconds since 1970.
  pub next_message: Option<u64>,
  pub age: String,
  pub is_selected: bool,
  pub menu: Option<Element>,
  pub renaming: Option<Element>,
  pub on_click: Arc<dyn Fn() + Send + Sync>,
  pub on_menu: Arc<dyn Fn((f32, f32)) + Send + Sync>,
}

impl ChatRow {
  pub fn with_open_menu(self, is_open: bool) -> Element {
    if let Some(field) = self.renaming {
      return Row::new()
        .spacing(Space::Xs)
        .align_items(Alignment::Start)
        .padding_horizontal(Space::Sm)
        .padding_vertical(Space::Xs)
        .child(place(None).height(height::PANE_BUTTON))
        .child(field)
        .into();
    }
    let shown = Shown {
      id: self.id,
      name: self.name.into(),
      elsewhere: self.elsewhere,
      differs_in: None,
      folder: None,
      sign: Sign::Chat,
      chats: None,
      mark: self.mark,
      agent: self.agent,
      next_message: self.next_message,
      age: self.age,
      is_selected: self.is_selected,
      has_open_menu: is_open,
      on_click: self.on_click,
      on_menu: Some(self.on_menu),
    };
    shown.with(self.menu)
  }
}

impl From<ChatRow> for Element {
  fn from(chat: ChatRow) -> Self {
    chat.with_open_menu(false)
  }
}

#[derive(Clone)]
struct Shown {
  id: Arc<str>,
  name: Arc<str>,
  elsewhere: Option<Elsewhere>,
  differs_in: Option<Arc<str>>,
  folder: Option<Arc<str>>,
  sign: Sign,
  chats: Option<usize>,
  mark: Option<Mark>,
  agent: Option<Arc<str>>,
  next_message: Option<u64>,
  age: String,
  is_selected: bool,
  has_open_menu: bool,
  on_click: Arc<dyn Fn() + Send + Sync>,
  on_menu: Option<OnMenu>,
}

type OnMenu = Arc<dyn Fn((f32, f32)) + Send + Sync>;

#[derive(Clone, Copy, PartialEq)]
enum Sign {
  Folder { is_folded: bool },
  Chat,
}

impl PartialEq for Shown {
  fn eq(&self, other: &Self) -> bool {
    let on_menu = match (&self.on_menu, &other.on_menu) {
      (Some(one), Some(other)) => Arc::ptr_eq(one, other),
      (one, other) => one.is_none() && other.is_none(),
    };
    on_menu
      && Arc::ptr_eq(&self.on_click, &other.on_click)
      && (&self.id, &self.name, &self.elsewhere) == (&other.id, &other.name, &other.elsewhere)
      && (&self.differs_in, &self.folder) == (&other.differs_in, &other.folder)
      && (self.sign, self.next_message, &self.age) == (other.sign, other.next_message, &other.age)
      && (self.chats, self.mark, &self.agent) == (other.chats, other.mark, &other.agent)
      && (self.is_selected, self.has_open_menu) == (other.is_selected, other.has_open_menu)
  }
}

impl Shown {
  fn with(self, buttons: impl IntoIterator<Item = Element>) -> Element {
    let key = self.id.clone();
    Element::component_with::<SidebarRow>(self, buttons.into_iter().collect()).key(key)
  }
}

struct SidebarRow {
  row: ElementRef,
}

impl Component for SidebarRow {
  type Props = Shown;

  fn create(_: &mut Ctx) -> Self {
    Self { row: ElementRef::new() }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let is_lit = shown.has_open_menu || self.row.focus_visible_within();
    let buttons = ctx.children().to_vec();
    let has_buttons = !buttons.is_empty();
    let words = Words::of(ctx);
    let sign = match shown.sign {
      Sign::Chat => place(None).into(),
      Sign::Folder { is_folded } => {
        let folder = place([symbol("folder").into()]);
        let chevron = place([turned(symbol("chevron-right"), !is_folded, true).into()]);
        Element::from(Stack::with(
          StackAlignment::Center,
          [at_rest(folder, is_lit), under_pointer(chevron, is_lit)],
        ))
      }
    };
    let of = match shown.sign {
      Sign::Folder { .. } => Type::Strong,
      Sign::Chat => Type::Body,
    };
    let chats = shown.chats.map(|chats| {
      let chats = format!("· {}", words.number(chats));
      Text::new(&chats)
        .variant(Type::Label)
        .color(Shade::Soft)
        .nowrap()
        .flex_shrink(0.0)
    });
    let shade = match shown
      .elsewhere
      .as_ref()
      .is_some_and(|there| there.reached != Reached::Well)
    {
      true => Shade::Soft,
      false => Shade::Text,
    };
    let ends_with: Option<Element> = match (shown.sign, shown.mark) {
      (Sign::Folder { .. }, mark) => mark.map(|mark| mark.drawn(&words).into()),
      (Sign::Chat, Some(mark)) => Some(in_place_of_the_age(&shown.id, mark, shown.agent.clone(), &words).into()),
      (Sign::Chat, None) => (!shown.age.is_empty()).then(|| age(&shown.age).into()),
    };
    let next_message = shown.next_message.map(|at| {
      let id = format!("{}-next", shown.id);
      ctx.mount_keyed::<NextMessage>("next", Next { id, at })
    });
    // The last to be mounted: a chat can come to another computer only with another row, but a project can.
    let (computer, project_of) = match (shown.sign, &shown.elsewhere) {
      (_, None) => (None, None),
      (Sign::Chat, Some(there)) => (Some(on_computer(ctx, &shown.id, there, &words)), None),
      (Sign::Folder { .. }, Some(there)) => (None, Some(named_computer(there, &words))),
    };
    let mut end = vec![
      Row::new()
        .spacing(Space::Sm)
        .align_items(Alignment::Center)
        .padding_end(Space::Xs)
        .with_children(project_of)
        .with_children(ends_with),
    ];
    if has_buttons {
      // lurq tells the row of a press on what is in it.
      let buttons = Row::new()
        .align_items(Alignment::Center)
        .on_click(|event: MouseEvent| event.stop_propagation())
        .with_children(buttons);
      end = end.into_iter().map(|rests| at_rest(rests, is_lit)).collect();
      end.push(under_pointer(buttons, is_lit));
    }
    let (ground, pointed) = match shown.is_selected {
      true => (Some(Shade::Raised), Shade::Raised),
      false => (is_lit.then_some(Shade::Panel), Shade::Panel),
    };
    let name = |has: Tip| {
      let name = cut(&shown.name, of).name().color(shade).tip(has);
      let name = match &shown.differs_in {
        Some(folder) => Row::new()
          .min_width(0.0)
          .flex_shrink(1.0)
          .spacing(Space::Xs)
          .align_items(Alignment::Center)
          .child(name)
          .child(behind(folder, true, Tip::Never))
          .into(),
        None => Element::from(name),
      };
      Row::new()
        .flex(1.0)
        .min_width(0.0)
        .spacing(Space::Sm)
        .align_items(Alignment::Center)
        .child(name)
        .with_children(chats)
    };
    let name = match &shown.folder {
      // Two projects can have the same name.
      Some(folder) => tip_beside(ctx, folder).mount(ctx, name(Tip::Never)),
      None => name(Tip::WhenCut).into(),
    };
    let called = match &shown.differs_in {
      Some(folder) => format!("{} · {folder}", shown.name).into(),
      None => shown.name.clone(),
    };
    let on_click = shown.on_click.clone();
    let mut row = components::Button::empty()
      .describe("a11y_role", "button")
      .describe("a11y_name", called)
      .ref_element(self.row.clone())
      .interaction_group(true)
      .tab_index(0)
      .stops_inside(has_buttons)
      .focus_visible(|style| style.outline(focus()))
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .padding_start(Space::Sm)
      .padding_end(Space::Xs)
      .height(height::LINE)
      .rounded(Radius::Lg)
      .cursor(CursorIcon::Pointer)
      .hovered(move |style| style.background(pointed))
      .on_click(Keys::of(ctx).presses().once(&shown.id, move || on_click()))
      .child(sign)
      .child(name)
      .with_children(next_message)
      .with_children(computer)
      .child(Stack::with(StackAlignment::CenterEnd, end))
      .id(shown.id);
    if let Some(ground) = ground {
      row = row.background(ground);
    }
    if shown.is_selected {
      row = row.describe("a11y_selected", "true");
    }
    let there = shown.elsewhere.map(|there| there.says(&words));
    if let Some(description) = shown.folder.or(there) {
      row = row.describe("a11y_description", description);
    }
    if let Sign::Folder { is_folded } = shown.sign {
      row = row.describe("a11y_expanded", if is_folded { "false" } else { "true" });
    }
    if let Some(on_menu) = shown.on_menu {
      row = row.on_mouse_click(MouseButton::Right, move |event: MouseEvent| on_menu((event.x, event.y)));
    }
    row
  }
}

impl Elsewhere {
  fn says(&self, words: &Words) -> Arc<str> {
    let name = written_out(&self.computer);
    match self.reached {
      Reached::Offline => words.t_args("rows.offline", [("computer", name)]),
      Reached::OtherVersion | Reached::Well => name.into(),
    }
  }
}

fn on_computer(ctx: &mut Ctx, chat: &str, there: &Elsewhere, words: &Words) -> Element {
  let says = there.says(words);
  let name = match there.reached {
    Reached::Offline => "monitor-off",
    Reached::OtherVersion | Reached::Well => "monitor",
  };
  let computer = Row::new()
    .id(format!("{chat}-computer"))
    .flex_shrink(0.0)
    .describe("a11y_role", "img")
    .describe("a11y_name", &*says)
    .child(symbol(name).size(IconSize::Sm));
  tip_beside(ctx, &says).mount(ctx, computer)
}

fn named_computer(there: &Elsewhere, words: &Words) -> Row {
  Row::new()
    .max_width(MOST_OF_A_COMPUTER)
    .child(cut(&there.says(words), Type::Caption).color(Shade::Soft))
}

fn age(says: &str) -> Text {
  Text::new(says)
    .variant(Type::Caption)
    .color(Shade::Soft)
    .nowrap()
    .min_width(AGE)
    .text_align(TextAlign::Right)
    .flex_shrink(0.0)
}

fn in_place_of_the_age(chat: &str, mark: Mark, agent: Option<Arc<str>>, words: &Words) -> Row {
  let id = format!("{chat}-mark");
  let mark = match (mark, agent) {
    (Mark::Works, Some(agent)) => at_work(id.into(), agent),
    (mark, _) => mark.drawn(words).id(id).into(),
  };
  Row::new()
    .size(AGE, SIDE)
    .padding_start(AGE - SIDE)
    .flex_shrink(0.0)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .child(mark)
}

#[derive(PartialEq)]
struct Next {
  id: String,
  at: u64,
}

/// By itself, because "tomorrow" is "today" at midnight.
struct NextMessage {
  clock: Clock,
}

impl Component for NextMessage {
  type Props = Next;

  fn create(ctx: &mut Ctx) -> Self {
    Self { clock: Clock::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let Next { id, at } = ctx.props::<Next>();
    let (id, at) = (id.clone(), *at);
    let when = words.at(at, self.clock.by_the_minute(), &self.clock.zone());
    let says = words.t_args("rows.next_message", [("when", when)]);
    let clock = Row::new()
      .id(id)
      .flex_shrink(0.0)
      .describe("a11y_role", "img")
      .describe("a11y_name", &*says)
      .child(symbol("clock").size(IconSize::Sm));
    tip_beside(ctx, &says).mount(ctx, clock)
  }
}

fn at_rest(what: Row, is_lit: bool) -> Row {
  what
    .opacity(if is_lit { 0.0 } else { 1.0 })
    .within_hovered_style(Style::new().opacity(0.0))
}

fn under_pointer(what: Row, is_lit: bool) -> Row {
  what
    .opacity(if is_lit { 1.0 } else { 0.0 })
    .within_hovered_style(Style::new().opacity(1.0))
}
