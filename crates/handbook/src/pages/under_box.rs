use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Placement};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::MenuItem;
use simpleharness_link::approval::Mode;
use simpleharness_ui::menu::{Handle, Line, Menu, WIDTH, choice, item, menu};
use simpleharness_ui::rows::badge;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;
use simpleharness_ui::under_box::SettingsRow;
use simpleharness_ui::words;

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("under_box", "Under the box", draw);

const COLUMN: f32 = 656.0;
const NARROW: f32 = 400.0;
const NARROWEST: f32 = 320.0;

const PROJECTS: [&str; 3] = ["ferry-times", "photo-sorter", "notes-site"];
const ACCOUNTS: [&str; 2] = ["Personal", "Work"];
const MODES: [Mode; 3] = [Mode::Read, Mode::Write, Mode::Autopilot];
const BUILT_IN: usize = 16;
const SERVERS: [(&str, usize); 3] = [("github", 12), ("playwright", 9), ("postgres", 8)];

fn draw(_: &mut Ctx) -> Element {
  let begun = Begins {
    id: "row-begun",
    project: PROJECTS[0],
    is_new: false,
    account: ACCOUNTS[0],
    mode: Mode::Write,
  };
  let long = Begins {
    id: "row-long",
    project: "harbour-office-winter-timetable-import-and-everything-that-belongs-to-it",
    account: "kim.andersen-lindqvist@harbour-office.example",
    ..begun
  };
  all([component("under_box::SettingsRow")
    .within(COLUMN, "In a chat that has begun", tried(begun))
    .within(
      COLUMN,
      "In a new chat the project can be chosen",
      tried(Begins {
        id: "row-new",
        is_new: true,
        mode: Mode::Read,
        ..begun
      }),
    )
    .within(
      COLUMN,
      "On Autopilot",
      tried(Begins {
        id: "row-autopilot",
        mode: Mode::Autopilot,
        ..begun
      }),
    )
    .within(COLUMN, "Long names", tried(long))
    .within(
      NARROW,
      "With less room",
      tried(Begins {
        id: "row-narrow",
        is_new: true,
        ..begun
      }),
    )
    .within(
      NARROWEST,
      "With the least room, and long names",
      tried(Begins {
        id: "row-narrowest",
        is_new: true,
        ..long
      }),
    )])
}

pub fn tried(begins: Begins) -> Element {
  Element::component_keyed::<Tried>(begins.id, begins)
}

#[derive(Clone, Copy, PartialEq)]
pub struct Begins {
  pub id: &'static str,
  pub project: &'static str,
  pub is_new: bool,
  pub account: &'static str,
  pub mode: Mode,
}

struct Tried {
  project_menu: Handle,
  account_menu: Handle,
  mode_menu: Handle,
  tools_menu: Handle,
  project: Signal<&'static str>,
  account: Signal<&'static str>,
  mode: Signal<Mode>,
  servers: Signal<Vec<&'static str>>,
}

impl Component for Tried {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = *ctx.props::<Begins>();
    Self {
      project_menu: Handle::new(ctx),
      account_menu: Handle::new(ctx),
      mode_menu: Handle::new(ctx),
      tools_menu: Handle::new(ctx),
      project: ctx.signal(begins.project),
      account: ctx.signal(begins.account),
      mode: ctx.signal(begins.mode),
      servers: ctx.signal(SERVERS.iter().map(|(name, _)| *name).collect()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Begins {
      id,
      project,
      is_new,
      account,
      ..
    } = *ctx.props::<Begins>();
    let on = self.servers.get();
    let servers = SERVERS.iter().filter(|(name, _)| on.contains(name));
    let row = SettingsRow {
      id: id.into(),
      project: self.project.get().to_owned(),
      project_menu: is_new.then(|| self.project_menu.clone()),
      account: Some(self.account.get().to_owned()),
      account_menu: Some(self.account_menu.clone()),
      mode: self.mode.get(),
      mode_menu: Some(self.mode_menu.clone()),
      tools_on: BUILT_IN + servers.map(|(_, tools)| tools).sum::<usize>(),
      tools_menu: Some(self.tools_menu.clone()),
    };
    let (projects, accounts) = (
      names(Some("folder"), project, &PROJECTS, &self.project),
      names(None, account, &ACCOUNTS, &self.account),
    );
    let tools = above(&self.tools_menu, &format!("{id}-tools"), self.switches(&on))
      .placement(Placement::TopEnd)
      .offset(Space::Sm.px(), Space::Sm.px());
    Column::new()
      .child(row)
      .child(above(&self.project_menu, &format!("{id}-project"), projects).width(WIDTH))
      .child(above(&self.account_menu, &format!("{id}-account"), accounts).width(240.0))
      .child(above(&self.mode_menu, &format!("{id}-mode"), self.modes()).width(372.0))
      .child(tools.width(284.0))
  }
}

impl Tried {
  fn modes(&self) -> Vec<MenuItem> {
    let now = self.mode.get();
    let modes = MODES.map(|mode| {
      let chosen = self.mode.clone();
      choice(words::mode_symbol(mode), words::mode(mode), words::mode_says(mode))
        .checked(mode == now)
        .on_select(move || set(&chosen, mode))
    });
    modes.into()
  }

  fn switches(&self, on: &[&'static str]) -> Vec<MenuItem> {
    let servers = SERVERS.map(|(name, tools)| {
      let servers = self.servers.clone();
      item(name)
        .leading(badge(name))
        .beside(&format!("· {tools}"))
        .switch(on.contains(&name))
        .on_select(move || {
          servers.update(|on| match on.iter().position(|on| *on == name) {
            Some(at) => drop(on.remove(at)),
            None => on.push(name),
          });
        })
    });
    servers.into()
  }
}

fn above(handle: &Handle, id: &str, items: Vec<MenuItem>) -> Menu {
  let items = items.into_iter().enumerate();
  menu(handle)
    .id(format!("{id}-menu"))
    .placement(Placement::TopStart)
    .offset(Space::Sm.px(), Space::Xs.px())
    .items(items.map(|(at, item)| item.id(format!("{id}-{at}"))))
}

fn names(
  symbol: Option<&'static str>,
  first: &'static str,
  others: &[&'static str],
  chosen: &Signal<&'static str>,
) -> Vec<MenuItem> {
  let now = chosen.get();
  let others = others.iter().copied().filter(|name| *name != first);
  let names = [first].into_iter().chain(others).map(|name| {
    let chosen = chosen.clone();
    let item = item(name).checked(name == now).on_select(move || set(&chosen, name));
    match symbol {
      Some(symbol) => item.icon(symbol),
      None => item,
    }
  });
  names.collect()
}
