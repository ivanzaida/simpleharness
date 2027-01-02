use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseEvent;
use lurq::app::theme::IconSize;
use lurq::components::{self, Column, Grid, Row, Stack, Text};
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::{Alignment, StackAlignment};
use lurq::node::dimension::Dimension;
use lurq::node::{CursorIcon, Element, Style};
use lurq::ui::{Button, ButtonSize, Styled};
use simpleharness_link::approval::Mode;
use simpleharness_link::tools::BuiltIn;
use simpleharness_link::visible::written_out;

use crate::accounts::{NAMES_BEGIN, Said, lined, refused_below};
use crate::code::Stands;
use crate::controls::{focus, quiet, switch, symbol};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::motion::{OPENS, come_and_go, grows, turned, unfolds};
use crate::output::{Output, Printed};
use crate::presses::Presses;
use crate::rows::cut;
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type};
use crate::words::in_one_line;

const ALL: Dimension = Dimension::Pct(100.0);
const ARROW: f32 = 12.0;
const LEAST_NAME: f32 = 96.0;
const FIRST_TOOLS: usize = 9;
const MOST_COLUMNS: usize = 3;
const LEAST_COLUMN: f32 = 150.0;
const RULE: f32 = 240.0;
const LEAST_RULE: f32 = 120.0;
const LEAST_TOOLS: f32 = 160.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  Switch(bool),
  SignIn,
  Cancel,
  Reconnect,
  SignOut,
  Edit,
  Remove,
}

impl Press {
  fn names(self) -> (&'static str, &'static str, &'static str) {
    match self {
      Self::Switch(_) => ("switch", "servers.on", "servers.on"),
      Self::SignIn => ("sign-in", "common.sign_in", "common.of.sign_in"),
      Self::Cancel => ("cancel", "common.cancel", "common.of.cancel"),
      Self::Reconnect => ("reconnect", "common.reconnect", "common.of.reconnect"),
      Self::SignOut => ("sign-out", "servers.sign_out", "common.of.sign_out"),
      Self::Edit => ("edit", "common.edit", "common.of.edit"),
      Self::Remove => ("remove", "common.remove", "common.of.remove"),
    }
  }
}

/// What is pressed has an id that ends with this one, `remove-server-github` for `server-github`.
#[derive(Clone)]
pub struct ServerRow {
  pub id: Arc<str>,
  pub name: String,
  pub place: String,
  pub said: Option<Said>,
  pub helps: Option<Press>,
  pub is_on: bool,
  pub begins_open: bool,
  pub details: ServerDetails,
  /// The button of it says so. A switch does not, for one that is dimmed would lose the focus.
  pub busy: Option<Press>,
  pub refused: Option<String>,
  pub row: ElementRef,
  /// There only while the row is open.
  pub removes: ElementRef,
  /// Made once, in `create`: a new one in each `render` would render the row each time.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerDetails {
  pub tools: Arc<[String]>,
  pub left_out: Option<String>,
  pub trouble: Option<String>,
  pub printed: Arc<str>,
  pub can_reconnect: bool,
  pub can_sign_out: bool,
}

impl PartialEq for ServerRow {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.name, &self.place, &self.said) == (&other.id, &other.name, &other.place, &other.said)
      && (self.helps, self.is_on, self.begins_open) == (other.helps, other.is_on, other.begins_open)
      && (&self.details, self.busy, &self.refused) == (&other.details, other.busy, &other.refused)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<ServerRow> for Element {
  fn from(server: ServerRow) -> Self {
    Element::component_keyed::<Server>(server.id.clone(), server)
  }
}

/// "Reconnect" stands in the row or below it, and is one button to whoever has pressed it.
struct Buttons {
  all: [(Press, ElementRef); 4],
  awaited: Ref<Option<Press>>,
}

impl Buttons {
  fn new() -> Self {
    let all = [Press::SignIn, Press::Cancel, Press::Reconnect, Press::SignOut];
    Self {
      all: all.map(|press| (press, ElementRef::new())),
      awaited: Ref::new(None),
    }
  }

  fn at(&self, press: Press) -> Option<&ElementRef> {
    let mut all = self.all.iter();
    all.find_map(|(own, at)| (*own == press).then_some(at))
  }

  /// A second Enter is to do no harm: "Cancel", come in the place of the "Sign in" that was pressed, does not get the focus.
  fn keep_the_focus(&self, ctx: &Ctx, server: &ServerRow, is_open: bool) {
    let has_focus = |at: &ElementRef| at.focus_signal().get_untracked();
    let is_there = |press: &Press| {
      let is_below = match press {
        Press::Reconnect => server.details.can_reconnect,
        Press::SignOut => server.details.can_sign_out,
        _ => false,
      };
      server.helps.as_ref() == Some(press) || (is_open && is_below)
    };
    let had = self.all.iter().find(|(_, at)| has_focus(at)).map(|(press, _)| *press);
    if let Some(gone) = had.filter(|had| !is_there(had)) {
      let next = server.helps.filter(|_| gone == Press::Cancel);
      ctx.focus(next.and_then(|next| self.at(next)).unwrap_or(&server.row));
      let comes_back = matches!(gone, Press::SignIn | Press::Reconnect);
      self.awaited.set(comes_back.then_some(gone));
    } else if let Some(back) = self.awaited.get().filter(is_there) {
      self.awaited.set(None);
      if let Some(at) = self.at(back).filter(|_| has_focus(&server.row)) {
        ctx.focus(at);
      }
    }
  }
}

struct Server {
  buttons: Buttons,
  is_open: Signal<bool>,
  shows_all: Signal<bool>,
  printed: Ref<(Arc<str>, Signal<Printed>)>,
}

impl Component for Server {
  type Props = ServerRow;

  fn create(ctx: &mut Ctx) -> Self {
    let begins_open = ctx.props::<ServerRow>().begins_open;
    Self {
      buttons: Buttons::new(),
      is_open: ctx.signal(begins_open),
      shows_all: ctx.signal(false),
      printed: Ref::new((Arc::default(), Signal::new(Printed::default()))),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, server) = (Words::of(ctx), ctx.props::<ServerRow>().clone());
    let is_open = self.is_open.get();
    self.buttons.keep_the_focus(ctx, &server, is_open);
    let presses = Keys::of(ctx).presses().clone();
    let details = is_open.then(|| self.details(&words, &server, &presses));
    Column::new()
      .width(ALL)
      .child(self.row(&words, &server, &presses, is_open))
      .child(unfolds("refused", server.refused.as_deref().map(refused_below)))
      .child(unfolds("details", details))
  }
}

impl Server {
  fn button(&self, words: &Words, server: &ServerRow, presses: &Presses, press: Press) -> Button {
    let ((name, label, whose), on_press) = (press.names(), server.on_press.clone());
    let id = format!("{name}-{}", server.id);
    let button = quiet(&words.t(label))
      .size(ButtonSize::Sm)
      .id(&*id)
      .describe("a11y_name", words.t_args(whose, [("name", in_one_line(&server.name))]))
      .loading(server.busy == Some(press))
      .on_click(presses.once(&id, move || on_press(press)));
    match self.buttons.at(press) {
      Some(at) => button.ref_element(at.clone()),
      None if press == Press::Remove => button.ref_element(server.removes.clone()),
      None => button,
    }
  }

  fn row(&self, words: &Words, server: &ServerRow, presses: &Presses, is_open: bool) -> Element {
    let name = in_one_line(&server.name);
    let folds = {
      let (is_open, awaited) = (self.is_open.clone(), self.buttons.awaited.clone());
      presses.once(&server.id, move || {
        awaited.set(None);
        is_open.update(|is_open| *is_open = !*is_open);
      })
    };
    let named = Column::new()
      .flex_full(1.0, 0.0, Some(LEAST_NAME))
      .align_items(Alignment::Start)
      .spacing(Space::Xxs)
      .child(cut(&name, Type::Strong))
      .child(cut(&in_one_line(&server.place), Type::Code).color(Shade::Soft));
    let turns = {
      let id = format!("{}-{}", Press::Switch(true).names().0, server.id);
      let (on_press, control) = (server.on_press.clone(), presses.control(&id));
      switch(&name).on(server.is_on).id(&*id).on_change(move |is_on| {
        if control.hears() {
          on_press(Press::Switch(is_on));
        }
      })
    };
    let helps = server.helps.map(|press| {
      let button = self.button(words, server, presses, press);
      Row::new().child(button)
    });
    // lurq tells the row of a press on what is in it.
    let controls = Row::new()
      .key("controls")
      .spacing(Space::Md)
      .align_items(Alignment::Center)
      .cursor(CursorIcon::Default)
      .on_click(|event: MouseEvent| event.stop_propagation())
      .with_children(helps)
      .child(turns);
    let row = components::Button::empty()
      .ref_element(server.row.clone())
      .width(ALL)
      .spacing(Space::Md)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Lg)
      .padding_vertical(Space::Md)
      .rounded(Radius::Xl)
      .interaction_group(true)
      .focus_visible(|style| style.outline(focus()))
      .cursor(CursorIcon::Pointer)
      .tab_index(0)
      .stops_inside(true)
      .describe("a11y_role", "button")
      .describe("a11y_name", name)
      .describe("a11y_expanded", if is_open { "true" } else { "false" })
      .on_click(folds)
      .child(arrow(is_open))
      .child(named)
      .with_children(server.said.as_ref().map(Said::shown))
      .child(controls);
    Element::from(row).id(server.id.clone())
  }

  fn details(&self, words: &Words, server: &ServerRow, presses: &Presses) -> Element {
    let details = &server.details;
    let trouble = details.trouble.as_deref().map(|why| {
      Text::new(&written_out(why))
        .variant(Type::Label.wrapped())
        .color(Shade::Attention)
    });
    let output = (!details.printed.is_empty()).then(|| {
      let printed = self.printed(&details.printed);
      what_it_said(words, &format!("printed-{}", server.id), printed)
    });
    let shows_all = self.shows_all.get();
    let hides = details.tools.len() > FIRST_TOOLS;
    let tools = (!details.tools.is_empty()).then(|| {
      Element::component::<Tools>(Shown {
        tools: details.tools.clone(),
        all: shows_all,
      })
    });
    let left_out = details.left_out.as_deref().map(|why| {
      Text::new(&written_out(why))
        .variant(Type::Label.wrapped())
        .color(Shade::Soft)
    });
    let shows = hides.then(|| {
      let label = match shows_all {
        true => words.t("common.show_less"),
        false => words.t_count("servers.show_all", details.tools.len()),
      };
      let (shows_all, id) = (self.shows_all.clone(), format!("tools-{}", server.id));
      quiet(&label)
        .size(ButtonSize::Sm)
        .id(&*id)
        .on_click(presses.once(&id, move || shows_all.update(|all| *all = !*all)))
    });
    let helps = [
      Some(Press::Edit),
      details.can_reconnect.then_some(Press::Reconnect),
      details.can_sign_out.then_some(Press::SignOut),
      Some(Press::Remove),
    ];
    let buttons = Row::new()
      .width(ALL)
      .wrap()
      .spacing(Space::Sm)
      .with_children(shows)
      .with_children(
        helps
          .into_iter()
          .flatten()
          .map(|press| self.button(words, server, presses, press)),
      );
    let gap = if tools.is_some() { Space::Lg } else { Space::Md };
    let tools = tools.map(|tools| grows("grid", tools).within(OPENS));
    let parts = come_and_go("parts")
      .gap(gap)
      .row_if("trouble", trouble)
      .row_if("output", output)
      .row_if("tools", tools)
      .row_if("left-out", left_out)
      .row("buttons", buttons);
    Column::new()
      .width(ALL)
      .padding_left(NAMES_BEGIN)
      .padding_right(Space::Lg)
      .padding_bottom(Space::Lg)
      .child(parts)
      .into()
  }
}

impl Server {
  fn printed(&self, text: &Arc<str>) -> Signal<Printed> {
    if self.printed.with(|(last, _)| last != text) {
      self.printed.set((text.clone(), Printed::whole(text.clone())));
    }
    self.printed.with(|(_, printed)| printed.clone())
  }
}

pub fn what_it_said(words: &Words, id: &str, printed: Signal<Printed>) -> Output {
  Output {
    id: id.into(),
    label: words.t("servers.said"),
    heading: Some(words.t("servers.said")),
    printed,
    stands: Stands::InChat,
  }
}

fn arrow(is_open: bool) -> Row {
  let drawn = |shade: Shade| Row::new().child(symbol("chevron-right").size(IconSize::Xs).color(shade));
  let both = Stack::new()
    .size(ARROW, ARROW)
    .stack_align(StackAlignment::Center)
    .child(drawn(Shade::Soft))
    .child(
      drawn(Shade::Text)
        .opacity(0.0)
        .within_hovered_style(Style::new().opacity(1.0)),
    );
  turned(both, is_open, true)
}

#[derive(Clone, PartialEq)]
struct Shown {
  tools: Arc<[String]>,
  all: bool,
}

struct Tools {
  grid: ElementRef,
  columns: Signal<usize>,
}

impl Component for Tools {
  type Props = Shown;

  fn create(ctx: &mut Ctx) -> Self {
    let (grid, columns) = (ElementRef::new(), ctx.signal(MOST_COLUMNS));
    grid.observe_rect_before_paint({
      let columns = columns.clone();
      move |room| set(&columns, columns_in(room.width))
    });
    Self { grid, columns }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Shown { tools, all } = ctx.props::<Shown>().clone();
    let many = if all { tools.len() } else { FIRST_TOOLS };
    let names = tools.iter().take(many).map(|name| cut(&in_one_line(name), Type::Code));
    Grid::with_columns(self.columns.get())
      .ref_element(self.grid.clone())
      .width(ALL)
      .column_gap(Space::Xl)
      .row_gap(Space::Sm)
      .with_children(names)
  }
}

fn columns_in(width: f32) -> usize {
  let gap = Space::Xl.px();
  let fit = |columns: usize| (LEAST_COLUMN + gap) * columns as f32 - gap <= width;
  (2..=MOST_COLUMNS).rev().find(|columns| fit(*columns)).unwrap_or(1)
}

/// The first of each pair is the key of the second: a [`ServerRow`], or what makes one of news that only it reads. The last
/// lines are of [`crate::imports::left`].
pub fn card<Line: Into<Element>>(
  words: &Words,
  servers: impl IntoIterator<Item = (Arc<str>, Line)>,
  last: Option<Column>,
) -> Column {
  let mut lines: Vec<_> = servers
    .into_iter()
    .map(|(key, server)| (format!("server:{key}").into(), Column::new().child(server)))
    .collect();
  if lines.is_empty() {
    let empty = words.t("servers.none_yet");
    let empty = Text::new(&empty).variant(Type::Label.wrapped()).color(Shade::Soft);
    lines.push(("none-yet".into(), Column::new().padding(Space::Lg).child(empty)));
  }
  lines.extend(last.map(|last| ("last-lines".into(), last)));
  lined(lines)
}

/// On which computers they are, if the window works with several.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum On {
  TheOnlyOne,
  Every,
  One(Arc<str>),
}

pub fn built_in_tools(words: &Words, on: &On, tools: &[BuiltIn]) -> Column {
  let many = match on {
    On::TheOnlyOne => words.t_count("servers.built_in_tools", tools.len()),
    On::Every => words.t_count("servers.built_in_tools_on_every", tools.len()),
    On::One(computer) => words.t_count_args("servers.built_in_tools_on_one", tools.len(), [("computer", computer)]),
  };
  let heading = Row::new()
    .width(ALL)
    .spacing(Space::Sm)
    .align_items(Alignment::Center)
    .child(Text::new(&words.t("servers.built_in")).variant(Type::Strong).flex(1.0))
    .child(Text::new(&many).variant(Type::Label).color(Shade::Soft).nowrap());
  let groups = tools.chunk_by(|one, next| one.asks_up_to == next.asks_up_to);
  let note = words.t("servers.what_asks");
  Column::new()
    .width(ALL)
    .spacing(Space::Sm)
    .padding_horizontal(Space::Lg)
    .padding_vertical(Space::Md)
    .rounded(Radius::Xl)
    .background(Shade::Raised)
    .child(heading)
    .with_children(groups.map(|tools| group(words, tools)))
    .child(Text::new(&note).variant(Type::Caption.wrapped()).color(Shade::Soft))
}

fn group(words: &Words, tools: &[BuiltIn]) -> Row {
  let in_mode = |key: &str, mode: Mode| words.t_args(key, [("mode", words.mode(mode))]);
  let asks = match tools.first().and_then(|tool| tool.asks_up_to) {
    None => words.t("servers.asks.never"),
    Some(Mode::Read) => in_mode("servers.asks.in", Mode::Read),
    Some(Mode::Write) => in_mode("servers.asks.except_in", Mode::Autopilot),
    Some(Mode::Autopilot) => words.t("servers.asks.always"),
  };
  let names: Vec<&str> = tools.iter().map(|tool| tool.name).collect();
  let rule = Column::new()
    .width(RULE)
    .min_width(LEAST_RULE)
    .flex_shrink(1.0)
    .child(Text::new(&asks).variant(Type::Label.wrapped()).color(Shade::Soft));
  let names = Column::new()
    .flex_full(1.0, 0.0, Some(LEAST_TOOLS))
    .child(Text::new(&names.join("  ")).variant(Type::Code.wrapped()));
  Row::new()
    .width(ALL)
    .align_items(Alignment::Start)
    .child(rule)
    .child(names)
}
