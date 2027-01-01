use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Placement};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::MenuItem;
use simpleharness_link::approval::Mode;
use simpleharness_ui::controls::{menu_button, tipped};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Line, Menu, WIDTH, choice, item, menu};
use simpleharness_ui::rows::{badge, row};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Shade, Space};
use simpleharness_ui::under_box::{
  self, CanHaveWorktree, ComputerLine, Opens, Places, SettingsRow, Works, computers_menu, mode_menu, places_menu,
  project_menu, servers_menu,
};
use simpleharness_ui::words::mode_symbol;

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
const IN_PROJECT: &str = "in the project";
const IN_WORKTREE: &str = "in a worktree";
const SERVERS: [(&str, usize); 3] = [("github", 12), ("playwright", 9), ("postgres", 8)];
const COMPUTERS: [(&str, Option<&str>, Option<usize>); 4] = [
  ("Mini PC", Some("main"), Some(0)),
  ("This PC", Some("main"), Some(3)),
  ("Laptop", None, None),
  (NEVER_THERE, None, None),
];
const NEVER_THERE: &str = "Office";
const LONG: &str = "harbour-office-winter-timetable-import-and-everything-that-belongs-to-it";
const DEEP: &str = r"E:\shared\customers\northwind-ferries\timetables\winter-2026\checked-by-hand";

fn draw(_: &mut Ctx) -> Element {
  let begun = Begins {
    id: "row-begun",
    project: PROJECTS[0],
    is_new: false,
    computer: None,
    works: None,
    account: ACCOUNTS[0],
    trouble: None,
    mode: Mode::Write,
    plans_first: false,
  };
  let long = Begins {
    id: "row-long",
    project: LONG,
    account: "kim.andersen-lindqvist@harbour-office.example",
    ..begun
  };
  let signed_out = Begins {
    id: "row-signed-out",
    account: "Northwind client",
    trouble: Some("Signed out"),
    ..begun
  };
  let nearly_used_up = Begins {
    id: "row-nearly-used-up",
    account: ACCOUNTS[1],
    trouble: Some("92% used"),
    ..begun
  };
  let little_money = Begins {
    id: "row-little-money",
    account: "Main",
    trouble: Some("$0.42 left"),
    ..begun
  };
  let row = component("under_box::SettingsRow")
    .within(COLUMN, "In a chat that has begun", tried(begun))
    .within(
      COLUMN,
      "In a new chat the project can be chosen",
      tried(Begins {
        id: "row-new",
        is_new: true,
        works: Some(IN_PROJECT),
        mode: Mode::Read,
        ..begun
      }),
    )
    .within(
      COLUMN,
      "On another computer that can be chosen",
      tried(Begins {
        id: "row-new-elsewhere",
        is_new: true,
        computer: Some("Mini PC"),
        works: Some(IN_PROJECT),
        ..begun
      }),
    )
    .within(
      COLUMN,
      "In a chat that has begun on another computer",
      tried(Begins {
        id: "row-elsewhere",
        computer: Some("Mini PC"),
        ..begun
      }),
    )
    .within(
      COLUMN,
      "It will get a worktree",
      tried(Begins {
        id: "row-new-worktree",
        is_new: true,
        works: Some(IN_WORKTREE),
        ..begun
      }),
    )
    .within(
      COLUMN,
      "In a worktree",
      tried(Begins {
        id: "row-worktree",
        works: Some("last-csv-row"),
        ..begun
      }),
    )
    .within(
      COLUMN,
      "In a worktree with a long name",
      tried(Begins {
        id: "row-worktree-long",
        works: Some("skip-duplicate-imports-from-two-cameras-and-everything-else"),
        account: ACCOUNTS[1],
        trouble: Some("92% used"),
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
    .within(
      COLUMN,
      "While /plan is in the box",
      tried(Begins {
        id: "row-plans",
        plans_first: true,
        ..begun
      }),
    )
    .within(COLUMN, "With an account that does not work", tried(signed_out))
    .within(COLUMN, "Nearly used up", tried(nearly_used_up))
    .within(COLUMN, "With little money", tried(little_money))
    .within(COLUMN, "Long names", tried(long))
    .within(
      NARROW,
      "With less room",
      tried(Begins {
        id: "row-narrow",
        is_new: true,
        works: Some(IN_WORKTREE),
        ..begun
      }),
    )
    .within(
      NARROWEST,
      "With the least room, and long names",
      tried(Begins {
        id: "row-narrowest",
        is_new: true,
        works: Some(IN_PROJECT),
        ..long
      }),
    );
  all([
    row,
    component("under_box::project_menu").state("In a new chat", hangs("projects", PROJECTS[0], projects)),
    component("under_box::project")
      .on(Shade::Raised)
      .within(
        WIDTH,
        "Chosen",
        under_box::project("ferry-times", r"E:\code").checked(true),
      )
      .within(WIDTH, "A whole drive", under_box::project("D:", ""))
      .within(WIDTH, "In a deep folder", under_box::project("ferry-times", DEEP))
      .within(
        WIDTH,
        "With a long name in a deep folder",
        under_box::project(LONG, DEEP).checked(true),
      ),
    component("under_box::places_menu")
      .state("In a new chat", hangs("places", "New worktree", places))
      .state(
        "In a project without a commit",
        hangs("places-without-commit", "In the project", places_without_commit),
      ),
    component("under_box::computers_menu").state("In a new chat", hangs("computers", "Mini PC", computers)),
    component("under_box::mode_menu").state("In a new chat", hangs("modes", "Workspace write", modes)),
    component("under_box::servers_menu").state(
      "With servers that do not work yet",
      hangs("servers", "33 tools on", servers),
    ),
    component("under_box::ring")
      .on(Shade::Raised)
      .state("In place of the letter of a server", under_box::ring()),
  ])
}

fn projects(_: &mut Ctx, handle: &Handle) -> Menu {
  let lines = PROJECTS.map(|name| under_box::project(name, r"E:\code").checked(name == PROJECTS[0]));
  project_menu(handle, Opens::Below)
    .lines(lines)
    .separator()
    .item(item("Add project").icon("plus"))
}

fn places(ctx: &mut Ctx, handle: &Handle) -> Menu {
  let places = Places {
    branch_or_commit: Some("main".into()),
    in_worktree: true,
    can_have_worktree: CanHaveWorktree::Yes { uncommitted: Some(3) },
  };
  places_menu(&Words::of(ctx), handle, &places, |_| {})
}

fn computers(ctx: &mut Ctx, handle: &Handle) -> Menu {
  computers_menu(&Words::of(ctx), handle, &lines("computers", Some("Mini PC")), |_| {})
}

fn lines(id: &str, chosen: Option<&str>) -> [ComputerLine; 4] {
  COMPUTERS.map(|(name, branch, uncommitted)| ComputerLine {
    id: format!("{id}-{name}").into(),
    name: name.into(),
    is_chosen: chosen == Some(name),
    is_offline: branch.is_none(),
    has_been_there: name != NEVER_THERE,
    branch_or_commit: branch.map(Arc::from),
    uncommitted,
  })
}

fn places_without_commit(ctx: &mut Ctx, handle: &Handle) -> Menu {
  let places = Places {
    branch_or_commit: Some("main".into()),
    in_worktree: false,
    can_have_worktree: CanHaveWorktree::No {
      why: "A worktree needs a first commit.".into(),
    },
  };
  places_menu(&Words::of(ctx), handle, &places, |_| {})
}

fn modes(ctx: &mut Ctx, handle: &Handle) -> Menu {
  let words = Words::of(ctx);
  let lines =
    MODES.map(|mode| choice(mode_symbol(mode), &words.mode(mode), &words.mode_says(mode)).checked(mode == Mode::Write));
  mode_menu(handle, Opens::Below).items(lines)
}

fn servers(_: &mut Ctx, handle: &Handle) -> Menu {
  let server = |name: &str| item(name).leading(badge(name)).switch(true);
  let waits = tipped("Waiting for your browser", under_box::ring());
  servers_menu(handle, Opens::Below)
    .child(row("Built-in tools").symbol("wrench").detail("21").note("always on"))
    .lines([
      server("GitHub").beside("· 12"),
      server("Postgres").leading(under_box::ring()),
      server("Playwright")
        .helps("Reconnect", || {})
        .why("The server ended before it had answered."),
      server("Figma").helps("Sign in", || {}),
      server("Linear").leading(waits).helps("Cancel", || {}).quiet(),
      item("Sentry").leading(badge("Sentry")).switch(false),
    ])
    .separator()
    .item(item("Manage servers").icon("settings-2").opens())
}

type Fills = fn(&mut Ctx, &Handle) -> Menu;

fn hangs(id: &'static str, says: &'static str, fills: Fills) -> Element {
  Element::component_keyed::<Hangs>(id, Filled { id, says, fills })
}

#[derive(Clone, Copy)]
struct Filled {
  id: &'static str,
  says: &'static str,
  fills: Fills,
}

impl PartialEq for Filled {
  fn eq(&self, other: &Self) -> bool {
    self.id == other.id
  }
}

struct Hangs(Handle);

impl Component for Hangs {
  type Props = Filled;

  fn create(ctx: &mut Ctx) -> Self {
    Self(Handle::new(ctx))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Filled { id, says, fills } = *ctx.props::<Filled>();
    let button = self.0.on(menu_button(says)).id(id).mount(ctx);
    let menu = match self.0.is_open() {
      true => fills(ctx, &self.0),
      false => menu(&self.0),
    };
    Column::new().child(button).child(menu)
  }
}

pub fn tried(begins: Begins) -> Element {
  Element::component_keyed::<Tried>(begins.id, begins)
}

#[derive(Clone, Copy, PartialEq)]
pub struct Begins {
  pub id: &'static str,
  pub project: &'static str,
  pub is_new: bool,
  pub computer: Option<&'static str>,
  pub works: Option<&'static str>,
  pub account: &'static str,
  pub trouble: Option<&'static str>,
  pub mode: Mode,
  pub plans_first: bool,
}

struct Tried {
  project_menu: Handle,
  computers_menu: Handle,
  computer: Signal<Option<&'static str>>,
  places_menu: Handle,
  account_menu: Handle,
  mode_menu: Handle,
  tools_menu: Handle,
  project: Signal<&'static str>,
  works: Signal<Option<&'static str>>,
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
      computers_menu: Handle::new(ctx),
      computer: ctx.signal(begins.computer),
      places_menu: Handle::new(ctx),
      account_menu: Handle::new(ctx),
      mode_menu: Handle::new(ctx),
      tools_menu: Handle::new(ctx),
      project: ctx.signal(begins.project),
      works: ctx.signal(begins.works),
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
      trouble,
      plans_first,
      ..
    } = *ctx.props::<Begins>();
    let on = self.servers.get();
    let servers = SERVERS.iter().filter(|(name, _)| on.contains(name));
    let row = SettingsRow {
      id: id.into(),
      project: self.project.get().to_owned(),
      project_menu: is_new.then(|| self.project_menu.clone()),
      computer: self.computer.get().map(str::to_owned),
      computers_menu: is_new.then(|| self.computers_menu.clone()),
      works: self.works.get().map(|works| match works {
        IN_PROJECT => Works::InProject,
        IN_WORKTREE => Works::InNewWorktree,
        branch => Works::InWorktree { branch: branch.into() },
      }),
      places_menu: is_new.then(|| self.places_menu.clone()),
      account: Some(self.account.get().to_owned()),
      account_trouble: trouble.filter(|_| self.account.get() == account).map(str::to_owned),
      account_menu: Some(self.account_menu.clone()),
      mode: self.mode.get(),
      plans_first,
      mode_menu: Some(self.mode_menu.clone()),
      tools_on: BUILT_IN + servers.map(|(_, tools)| tools).sum::<usize>(),
      tools_menu: Some(self.tools_menu.clone()),
    };
    let (projects, accounts) = (
      names(Some("folder"), project, &PROJECTS, &self.project),
      names(None, account, &ACCOUNTS, &self.account),
    );
    let account = menu(&self.account_menu)
      .width(240.0)
      .placement(Placement::TopStart)
      .offset(Space::Sm.px(), Space::Xs.px());
    let (project, mode, tools) = (
      project_menu(&self.project_menu, Opens::Above),
      mode_menu(&self.mode_menu, Opens::Above),
      servers_menu(&self.tools_menu, Opens::Above),
    );
    let places = Places {
      branch_or_commit: Some("main".into()),
      in_worktree: self.works.get() == Some(IN_WORKTREE),
      can_have_worktree: CanHaveWorktree::Yes { uncommitted: Some(3) },
    };
    let chosen = self.works.clone();
    let on_select = move |in_worktree| set(&chosen, Some(if in_worktree { IN_WORKTREE } else { IN_PROJECT }));
    let places = match self.places_menu.is_open() {
      true => places_menu(&Words::of(ctx), &self.places_menu, &places, on_select),
      false => menu(&self.places_menu),
    };
    let computers = lines(id, self.computer.get());
    let chosen = self.computer.clone();
    let on_select = move |at: usize| set(&chosen, Some(COMPUTERS[at].0));
    let computers = match self.computers_menu.is_open() {
      true => computers_menu(&Words::of(ctx), &self.computers_menu, &computers, on_select),
      false => menu(&self.computers_menu),
    };
    Column::new()
      .child(row)
      .with_children(is_new.then_some(places))
      .with_children(is_new.then_some(computers))
      .child(holds(project, &format!("{id}-project"), projects))
      .child(holds(account, &format!("{id}-account"), accounts))
      .child(holds(mode, &format!("{id}-mode"), self.modes(&Words::of(ctx))))
      .child(holds(tools, &format!("{id}-tools"), self.switches(&on)))
  }
}

impl Tried {
  fn modes(&self, words: &Words) -> Vec<MenuItem> {
    let now = self.mode.get();
    let modes = MODES.map(|mode| {
      let chosen = self.mode.clone();
      choice(mode_symbol(mode), &words.mode(mode), &words.mode_says(mode))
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

fn holds(menu: Menu, id: &str, items: Vec<MenuItem>) -> Menu {
  let items = items.into_iter().enumerate();
  menu
    .id(format!("{id}-menu"))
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
