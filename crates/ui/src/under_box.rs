use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::theme::IconSize;
use lurq::components::{Row, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{Justify, ShrinkLimit};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{ButtonPart, ButtonSize, MenuItem, Recipe};
use simpleharness_link::approval::Mode;
use simpleharness_link::visible::written_out;

use crate::controls::{icon_button, plain, spinner, tip};
use crate::i18n::Words;
use crate::menu::{Handle, Line as _, Menu, WIDTH, item, menu, note};
use crate::rows::{LEAST_OF_A_NAME, cut, middle_dot};
use crate::signals::{Watching, set};
use crate::theme::{Radius, Shade, Space, Type, height, icon};
use crate::words;

const ALL: Dimension = Dimension::Pct(100.0);

/// With its symbol and its arrow, so that a few letters of it are left.
const LEAST_OF_A_LONG_NAME: f32 = 80.0;

pub const MODES: f32 = 372.0;
const SERVERS: f32 = 284.0;
const PLACES: f32 = 300.0;
const COMPUTERS: f32 = 284.0;

/// The menus stand beside the row, with whoever shows it. What has none cannot be chosen, and has no arrow.
#[derive(Clone, PartialEq)]
pub struct SettingsRow {
  pub id: Arc<str>,
  pub project: String,
  pub project_menu: Option<Handle>,
  /// `None` on this one, unless another one can be chosen.
  pub computer: Option<String>,
  pub computers_menu: Option<Handle>,
  /// `None` in the project's folder once the chat has begun, and in a new one if there is no choice.
  pub works: Option<Works>,
  pub places_menu: Option<Handle>,
  /// Not every agent has one.
  pub account: Option<String>,
  pub account_trouble: Option<String>,
  pub account_menu: Option<Handle>,
  pub mode: Mode,
  pub plans_first: bool,
  pub mode_menu: Option<Handle>,
  pub tools_on: usize,
  pub tools_menu: Option<Handle>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Works {
  InProject,
  InNewWorktree,
  InWorktree { branch: Arc<str> },
}

impl From<SettingsRow> for Element {
  fn from(row: SettingsRow) -> Self {
    Element::component_keyed::<Line>(row.id.clone(), row)
  }
}

struct Line {
  room: ElementRef,
  begins: ElementRef,
  last: ElementRef,
  too_long: Signal<Option<TooLong>>,
  watching: Watching,
}

#[derive(Clone, PartialEq)]
struct TooLong {
  row: SettingsRow,
  needs: f32,
}

impl Component for Line {
  type Props = SettingsRow;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      room: ElementRef::new(),
      begins: ElementRef::new(),
      last: ElementRef::new(),
      too_long: ctx.signal(None),
      watching: Watching::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let row = ctx.props::<SettingsRow>().clone();
    let needs = self.too_long.with(|long| {
      let long = long.as_ref().filter(|long| long.row == row);
      long.map(|long| long.needs)
    });
    self.measure(&row, needs);
    let is_short = needs.is_some();
    let settings = Settings { row: &row, is_short };
    let (project, mode, tools) = (settings.project(ctx), settings.mode(ctx), settings.tools(ctx));
    // The last to be mounted, for what is mounted after something that comes and goes is made anew with it.
    let account = settings.account(ctx);
    let works = settings.works(ctx);
    let computer = settings.computer(ctx);
    let trouble = row.account_trouble.as_deref().map(|trouble| {
      let text = ctx.app_ref().measure_text(&behind(trouble), &Type::Caption.style());
      text.width * ctx.theme().text_scale() + Space::Xs.px()
    });
    let least_of_account = LEAST_OF_A_LONG_NAME + trouble.unwrap_or_default();
    let mut project = gives_way(0, LEAST_OF_A_LONG_NAME, project);
    let mut account = account.map(|account| gives_way(1, least_of_account, account));
    let mut works = works.map(|works| gives_way(-1, LEAST_OF_A_LONG_NAME, works));
    let mut computer = computer.map(|computer| gives_way(0, LEAST_OF_A_LONG_NAME, computer));
    if is_short {
      project = cut_further(project);
      (account, works) = (account.map(cut_further), works.map(cut_further));
      computer = computer.map(cut_further);
    }
    let begins = Row::new()
      .ref_element(self.begins.clone())
      .flex_shrink(1.0)
      .min_width(0.0)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(project)
      .with_children(computer)
      .with_children(works)
      .with_children(account)
      .child(stays(mode).ref_element(self.last.clone()));
    Row::new()
      .id(&*row.id)
      .ref_element(self.room.clone())
      .width(ALL)
      .height(height::PANE_BUTTON)
      .padding_horizontal(Space::Sm)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .justify(Justify::SpaceBetween)
      .child(begins)
      .child(stays(tools))
  }
}

impl Line {
  fn measure(&self, row: &SettingsRow, needs: Option<f32>) {
    let (row, too_long) = (row.clone(), self.too_long.clone());
    let (room, begins, last) = (self.room.clone(), self.begins.clone(), self.last.clone());
    self
      .watching
      .watches_only([&self.room, &self.begins, &self.last], move || {
        let has = room.width();
        let needs = needs.unwrap_or_else(|| {
          // Only with both names as short as they can be does the last one reach out of its part of the row. Of two that move,
          // one has moved before the other, so where they stand in the window says nothing.
          let last = last.bounds();
          has + last.relative_x + last.width - begins.width()
        });
        let long = (needs > has + 0.5).then(|| TooLong {
          row: row.clone(),
          needs,
        });
        set(&too_long, long);
      });
  }
}

struct Settings<'r> {
  row: &'r SettingsRow,
  is_short: bool,
}

struct Setting<'r> {
  name: &'static str,
  symbol: Option<&'static str>,
  says: &'r str,
  trouble: Option<&'r str>,
  shade: Shade,
  menu: Option<&'r Handle>,
}

impl Settings<'_> {
  fn project(&self, ctx: &mut Ctx) -> Element {
    self.with_words(
      ctx,
      &Setting {
        name: "project",
        symbol: Some("folder"),
        says: &written_out(&self.row.project),
        trouble: None,
        shade: Shade::Soft,
        menu: self.row.project_menu.as_ref(),
      },
    )
  }

  fn computer(&self, ctx: &mut Ctx) -> Option<Element> {
    let computer = Setting {
      name: "computer",
      symbol: Some("monitor"),
      says: &written_out(self.row.computer.as_deref()?),
      trouble: None,
      shade: Shade::Soft,
      menu: self.row.computers_menu.as_ref(),
    };
    Some(self.with_words(ctx, &computer))
  }

  fn works(&self, ctx: &mut Ctx) -> Option<Element> {
    let words = Words::of(ctx);
    let says = match self.row.works.as_ref()? {
      Works::InProject => words.t("under_box.in_project"),
      Works::InNewWorktree => words.t("under_box.new_worktree"),
      Works::InWorktree { branch } => written_out(branch).into(),
    };
    let works = Setting {
      name: "works",
      symbol: Some("git-branch"),
      says: &says,
      trouble: None,
      shade: Shade::Soft,
      menu: self.row.places_menu.as_ref(),
    };
    Some(self.with_words(ctx, &works))
  }

  fn account(&self, ctx: &mut Ctx) -> Option<Element> {
    let account = self.row.account.as_deref()?;
    let trouble = self.row.account_trouble.as_deref();
    let account = Setting {
      name: "account",
      symbol: Some("circle-user"),
      says: &written_out(account),
      trouble,
      shade: match trouble {
        Some(_) => Shade::Attention,
        None => Shade::Soft,
      },
      menu: self.row.account_menu.as_ref(),
    };
    Some(self.with_words(ctx, &account))
  }

  fn mode(&self, ctx: &mut Ctx) -> Element {
    let (mode, words) = (self.row.mode, Words::of(ctx));
    let (symbol, says) = match self.row.plans_first {
      true => (
        "list-checks",
        words.t_args("under_box.plan_first", [("mode", words.mode(mode))]),
      ),
      false => (words::mode_symbol(mode), words.mode(mode)),
    };
    let setting = Setting {
      name: "mode",
      symbol: Some(symbol),
      says: &says,
      trouble: None,
      shade: match mode {
        Mode::Autopilot => Shade::Attention,
        Mode::Read | Mode::Write => Shade::Soft,
      },
      menu: self.row.mode_menu.as_ref(),
    };
    match self.is_short && mode != Mode::Autopilot {
      true => self.symbol_alone(ctx, symbol, &setting),
      false => self.with_words(ctx, &setting),
    }
  }

  fn tools(&self, ctx: &mut Ctx) -> Element {
    let says = Words::of(ctx).t_count("under_box.tools_on", self.row.tools_on);
    let setting = Setting {
      name: "tools",
      symbol: None,
      says: &says,
      trouble: None,
      shade: Shade::Soft,
      menu: self.row.tools_menu.as_ref(),
    };
    match self.is_short {
      true => self.symbol_alone(ctx, "wrench", &setting),
      false => self.with_words(ctx, &setting),
    }
  }

  fn part(&self, setting: &Setting) -> String {
    format!("{}-{}", self.row.id, setting.name)
  }

  fn with_words(&self, ctx: &mut Ctx, setting: &Setting) -> Element {
    let of_symbol = setting.trouble.map_or(setting.shade, |_| Shade::Soft);
    let trouble = setting.trouble.map(|trouble| {
      let trouble = Text::new(&behind(trouble)).variant(Type::Caption).color(setting.shade);
      trouble.nowrap().flex_shrink(0.0)
    });
    let Some(menu) = setting.menu else {
      let symbol = setting
        .symbol
        .map(|name| icon(name).size(IconSize::Sm).color(of_symbol));
      let shown = Row::new()
        .flex_shrink(1.0)
        .shrink_limit(ShrinkLimit::Content)
        .height(height::PANE_BUTTON)
        .spacing(Space::Xs)
        .align_items(Alignment::Center)
        .padding_horizontal(Space::Xs)
        .with_children(symbol)
        .child(cut(setting.says, Type::Caption).color(setting.shade))
        .with_children(trouble);
      return Element::from(shown).id(self.part(setting));
    };
    let ends = Row::new()
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .with_children(trouble)
      .child(icon("chevron-down").size(IconSize::Xs).color(Shade::Soft));
    let mut button = plain(setting.says)
      .size(ButtonSize::Sm)
      .trailing(ends)
      .style(ButtonPart::Root, |root| {
        root
          .height(height::PANE_BUTTON)
          .padding_x(Space::Xs)
          .gap(Space::Xs)
          .radius(Radius::Md)
      })
      .style(ButtonPart::Label, |label| label.typography(Type::Caption))
      .style(ButtonPart::Icon, |symbol| symbol.foreground(of_symbol))
      .rules(&ink(setting.shade, menu.is_open()))
      .tooltip_when_cut(true);
    if let Some(symbol) = setting.symbol {
      button = button.icon(symbol);
    }
    menu.on(button).id(self.part(setting)).mount(ctx)
  }

  fn symbol_alone(&self, ctx: &mut Ctx, symbol: &'static str, setting: &Setting) -> Element {
    let Some(menu) = setting.menu else {
      let shown = Row::new()
        .size(height::PANE_BUTTON, height::PANE_BUTTON)
        .align_items(Alignment::Center)
        .justify(Justify::Center)
        .describe("a11y_name", setting.says)
        .child(icon(symbol).size(IconSize::Sm).color(setting.shade));
      return tip(setting.says).mount(ctx, Element::from(shown).id(self.part(setting)));
    };
    let button = icon_button(symbol, setting.says)
      .size(ButtonSize::Xs)
      .style(ButtonPart::Root, |root| {
        root.square(height::PANE_BUTTON).radius(Radius::Md)
      })
      .rules(&ink(setting.shade, menu.is_open()));
    menu.on(button).id(self.part(setting)).mount(ctx)
  }
}

fn behind(what: &str) -> String {
  format!("· {what}")
}

fn gives_way(order: i32, least: f32, name: Element) -> Row {
  Row::new()
    .flex_shrink(1.0)
    .shrink_order(order)
    .shrink_limit(ShrinkLimit::ContentOr(least))
    .child(name)
}

fn cut_further(name: Row) -> Row {
  name.shrink_then(2, ShrinkLimit::Content)
}

/// A button alone would give way.
fn stays(shown: Element) -> Row {
  Row::new().flex_shrink(0.0).child(shown)
}

fn ink(shade: Shade, is_open: bool) -> Recipe {
  let (at_rest, pointed_at) = match shade {
    Shade::Soft if is_open => (Shade::Text, Shade::Text),
    Shade::Soft => (Shade::Soft, Shade::Text),
    other => (other, other),
  };
  Recipe::new()
    .base(ButtonPart::Root, |root| root.foreground(at_rest))
    .hovered(ButtonPart::Root, |root| root.foreground(pointed_at))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
  Above,
  Below,
}

pub fn project_menu(handle: &Handle, opens: Opens) -> Menu {
  at_the_start(menu(handle).width(WIDTH).grows(), opens)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputerLine {
  pub id: Arc<str>,
  pub name: Arc<str>,
  pub is_chosen: bool,
  pub is_offline: bool,
  /// Since the window was opened. Before that nobody knows what a chat there can begin with.
  pub has_been_there: bool,
  pub branch_or_commit: Option<Arc<str>>,
  /// `None` until somebody has counted them.
  pub uncommitted: Option<usize>,
}

pub fn computers_menu(
  words: &Words,
  handle: &Handle,
  computers: &[ComputerLine],
  chooses: impl Fn(usize) + Clone + Send + Sync + 'static,
) -> Menu {
  let lines = computers.iter().enumerate().map(|(at, computer)| {
    let chooses = chooses.clone();
    let line = item(&written_out(&computer.name))
      .id(computer.id.to_string())
      .icon("monitor")
      .checked(computer.is_chosen);
    let line = match (computer.is_offline, &computer.branch_or_commit) {
      (true, _) if !computer.has_been_there => {
        let why = words.t("under_box.offline");
        line.icon("monitor-off").unavailable(&why)
      }
      (true, _) => line.icon("monitor-off").says(&behind(&words.t("under_box.offline"))),
      (false, Some(branch)) => line.says(&behind(&written_out(branch))),
      (false, None) => line,
    };
    let uncommitted = computer.uncommitted.filter(|many| *many > 0 && !computer.is_offline);
    let line = match uncommitted {
      Some(many) => line.beside(&words.t_count("under_box.not_committed", many)),
      None => line,
    };
    line.on_select(move || chooses(at))
  });
  at_the_start(menu(handle).width(COMPUTERS).grows(), Opens::Below)
    .id("computers-menu")
    .lines(lines)
    .separator()
    .child(note(&words.t("under_box.own_copies")))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
  pub branch_or_commit: Option<Arc<str>>,
  pub in_worktree: bool,
  pub can_have_worktree: CanHaveWorktree,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CanHaveWorktree {
  /// `None` until somebody has counted them.
  Yes {
    uncommitted: Option<usize>,
  },
  No {
    why: Arc<str>,
  },
}

pub fn places_menu(
  words: &Words,
  handle: &Handle,
  places: &Places,
  chooses_worktree: impl Fn(bool) + Clone + Send + Sync + 'static,
) -> Menu {
  let can = matches!(places.can_have_worktree, CanHaveWorktree::Yes { .. });
  let at = places.branch_or_commit.as_deref().map(written_out);
  let line = |id: &'static str, key, at: Option<String>, in_worktree| {
    let chooses_worktree = chooses_worktree.clone();
    let line = item(&words.t(key)).id(id).checked(places.in_worktree == in_worktree);
    let line = match at {
      Some(at) => line.says(&at),
      None => line,
    };
    line.on_select(move || chooses_worktree(in_worktree))
  };
  let from = at.as_ref().map(|at| words.t_args("under_box.from", [("branch", at)]));
  let in_project = line("in-project", "under_box.in_project", at.as_deref().map(behind), false);
  let in_worktree = line(
    "in-worktree",
    "under_box.in_new_worktree",
    from.as_deref().map(behind),
    true,
  );
  let says = match &places.can_have_worktree {
    CanHaveWorktree::Yes { uncommitted: None } => words.t("under_box.a_copy.without_uncommitted"),
    CanHaveWorktree::Yes { uncommitted: Some(0) } => words.t("under_box.a_copy.of_all"),
    CanHaveWorktree::Yes {
      uncommitted: Some(many),
    } => words.t_count("under_box.a_copy.without", *many),
    CanHaveWorktree::No { why } => why.clone(),
  };
  at_the_start(menu(handle).width(PLACES), Opens::Below)
    .id("places-menu")
    .item(in_project)
    .item(in_worktree.disabled(!can))
    .separator()
    .child(note(&says))
}

pub fn mode_menu(handle: &Handle, opens: Opens) -> Menu {
  at_the_start(menu(handle).width(MODES), opens)
}

pub fn servers_menu(handle: &Handle, opens: Opens) -> Menu {
  let placement = match opens {
    Opens::Above => Placement::TopEnd,
    Opens::Below => Placement::BottomEnd,
  };
  menu(handle)
    .width(SERVERS)
    .placement(placement)
    .offset(Space::Sm.px(), Space::Sm.px())
}

fn at_the_start(menu: Menu, opens: Opens) -> Menu {
  let placement = match opens {
    Opens::Above => Placement::TopStart,
    Opens::Below => Placement::BottomStart,
  };
  menu.placement(placement).offset(Space::Sm.px(), Space::Xs.px())
}

/// A drive stands in no folder.
pub fn project(name: &str, folder: &str) -> MenuItem {
  let project = item(&written_out(name)).icon("folder");
  if folder.is_empty() {
    return project;
  }
  let folder = cut(&written_out(folder), Type::Label)
    .color(Shade::Soft)
    .keeps_its_end();
  // It gives way before the name, which a line of a menu cuts in the order 0.
  let folder = Row::new()
    .min_width(0.0)
    .flex_shrink(1.0)
    .shrink_order(-1)
    .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_NAME))
    .shrink_then(1, ShrinkLimit::MinSize)
    .spacing(Space::Xs)
    .align_items(Alignment::Center)
    .child(middle_dot())
    .child(folder);
  project.content(folder)
}

pub fn ring() -> Row {
  Row::new()
    .size(Space::Lg.px(), Space::Lg.px())
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .child(spinner())
}
