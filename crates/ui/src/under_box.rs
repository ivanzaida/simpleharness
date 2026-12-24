use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::theme::IconSize;
use lurq::components::Row;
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
use crate::menu::{Handle, Menu, WIDTH, item, menu};
use crate::rows::{LEAST_OF_A_NAME, cut};
use crate::signals::{Watching, set};
use crate::theme::{Radius, Shade, Space, Type, height, icon};
use crate::words;

const ALL: Dimension = Dimension::Pct(100.0);

/// Two of it are what the narrowest row has for its names.
const LEAST_OF_A_LONG_NAME: f32 = 116.0;

pub const MODES: f32 = 372.0;
const SERVERS: f32 = 284.0;

/// The menus stand beside the row, with whoever shows it. What has none cannot be chosen, and has no arrow.
#[derive(Clone, PartialEq)]
pub struct SettingsRow {
  pub id: Arc<str>,
  pub project: String,
  pub project_menu: Option<Handle>,
  /// Not every agent has one.
  pub account: Option<String>,
  pub account_menu: Option<Handle>,
  pub mode: Mode,
  pub mode_menu: Option<Handle>,
  pub tools_on: usize,
  pub tools_menu: Option<Handle>,
}

impl From<SettingsRow> for Element {
  fn from(row: SettingsRow) -> Self {
    Element::component_keyed::<Line>(row.id.clone(), row)
  }
}

struct Line {
  room: ElementRef,
  begins: ElementRef,
  ends: ElementRef,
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
      ends: ElementRef::new(),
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
    let begins = Row::new()
      .ref_element(self.begins.clone())
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(name(project))
      .with_children(account.map(name))
      .child(mode);
    let begins = match is_short {
      true => begins.flex_shrink(1.0).min_width(0.0),
      false => begins,
    };
    // A row of its own, for a button alone would give way.
    let ends = Row::new().ref_element(self.ends.clone()).child(tools);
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
      .child(ends)
  }
}

impl Line {
  fn measure(&self, row: &SettingsRow, needs: Option<f32>) {
    let (row, too_long) = (row.clone(), self.too_long.clone());
    let (room, begins, ends) = (self.room.clone(), self.begins.clone(), self.ends.clone());
    self
      .watching
      .watches_only([&self.room, &self.begins, &self.ends], move || {
        let has = room.width();
        let needs = needs.unwrap_or_else(|| begins.width() + ends.width() + 3.0 * Space::Sm.px());
        let long = (needs > has).then(|| TooLong {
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
        shade: Shade::Soft,
        menu: self.row.project_menu.as_ref(),
      },
    )
  }

  fn account(&self, ctx: &mut Ctx) -> Option<Element> {
    let account = self.row.account.as_deref()?;
    let account = Setting {
      name: "account",
      symbol: Some("circle-user"),
      says: &written_out(account),
      shade: Shade::Soft,
      menu: self.row.account_menu.as_ref(),
    };
    Some(self.with_words(ctx, &account))
  }

  fn mode(&self, ctx: &mut Ctx) -> Element {
    let mode = self.row.mode;
    let says = Words::of(ctx).mode(mode);
    let setting = Setting {
      name: "mode",
      symbol: Some(words::mode_symbol(mode)),
      says: &says,
      shade: match mode {
        Mode::Autopilot => Shade::Attention,
        Mode::Read | Mode::Write => Shade::Soft,
      },
      menu: self.row.mode_menu.as_ref(),
    };
    match self.is_short {
      true => self.symbol_alone(ctx, words::mode_symbol(mode), &setting),
      false => self.with_words(ctx, &setting),
    }
  }

  fn tools(&self, ctx: &mut Ctx) -> Element {
    let says = Words::of(ctx).t_count("under_box.tools_on", self.row.tools_on);
    let setting = Setting {
      name: "tools",
      symbol: None,
      says: &says,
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
    let Some(menu) = setting.menu else {
      let symbol = setting
        .symbol
        .map(|name| icon(name).size(IconSize::Sm).color(setting.shade));
      let shown = Row::new()
        .flex_shrink(1.0)
        .shrink_limit(ShrinkLimit::Content)
        .height(height::PANE_BUTTON)
        .spacing(Space::Xs)
        .align_items(Alignment::Center)
        .padding_horizontal(Space::Xs)
        .with_children(symbol)
        .child(cut(setting.says, Type::Caption).color(setting.shade));
      return Element::from(shown).id(self.part(setting));
    };
    let mut button = plain(setting.says)
      .size(ButtonSize::Sm)
      .trailing(icon("chevron-down").size(IconSize::Xs).color(Shade::Soft))
      .style(ButtonPart::Root, |root| {
        root
          .height(height::PANE_BUTTON)
          .padding_x(Space::Xs)
          .gap(Space::Xs)
          .radius(Radius::Md)
      })
      .style(ButtonPart::Label, |label| label.typography(Type::Caption))
      .style(ButtonPart::Icon, |symbol| symbol.foreground(setting.shade))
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

fn name(shown: Element) -> Row {
  Row::new()
    .flex_shrink(1.0)
    .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_LONG_NAME))
    .shrink_then(1, ShrinkLimit::Content)
    .child(shown)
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
  let folder = cut(&format!("· {}", written_out(folder)), Type::Label).color(Shade::Soft);
  // It gives way before the name, which a line of a menu cuts in the order 0.
  let folder = Row::new()
    .min_width(0.0)
    .flex_shrink(1.0)
    .shrink_order(-1)
    .shrink_limit(ShrinkLimit::ContentOr(LEAST_OF_A_NAME))
    .shrink_then(1, ShrinkLimit::MinSize)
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
