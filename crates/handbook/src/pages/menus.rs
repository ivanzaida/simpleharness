use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::ui::{ButtonSize, MenuEntry, MenuItem, MenuKeys};
use simpleharness_ui::controls::menu_button;
use simpleharness_ui::menu::{Handle, Line, Menu, WIDTH, choice, item, menu, more, note, search, trouble};
use simpleharness_ui::rows::badge;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Shade, Space};
use simpleharness_ui::words::agent_symbol;

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("menus", "Menus", draw);

const MODES: [(&str, &str, &str); 3] = [
  (
    "eye",
    "Workspace read",
    "Reads in the workspace. Asks before anything else.",
  ),
  (
    "pencil",
    "Workspace write",
    "Edits there too. Asks before anything else.",
  ),
  (
    "chevrons-right",
    "Autopilot",
    "Never asks, not even outside the workspace. Commands aren’t sandboxed.",
  ),
];

const NOT_LISTED: &str = "This API doesn’t list its models. Type a name as its provider writes it.";
const NORTHWIND: &str = "Northwind client of the harbour office";
const LIST: f32 = 200.0;
const SOME: &str = "The first few";
const ALL: &str = "All of them";

fn draw(ctx: &mut Ctx) -> Element {
  all([
    component("menu::search").state("With pages, a second menu and its keys", ctx.mount::<Models>(())),
    component("menu::note")
      .on(Shade::Raised)
      .within(WIDTH, "Something to know", note(NOT_LISTED)),
    component("menu::trouble").on(Shade::Raised).within(
      WIDTH,
      "Something that needs you",
      trouble("Reached its limit, back at 16:00"),
    ),
    menus(ctx),
    items(ctx),
    component("menu::more").state(
      "Shows what is hidden",
      opens(ctx, "more-menu", SOME, |menu, shown| {
        let (_, models) = AGENTS[1];
        let has_all = shown.get() == ALL;
        let (many, hidden) = if has_all {
          (models.len(), None)
        } else {
          (FIRST, Some(models.len() - FIRST))
        };
        let turns = shown.clone();
        menu
          .items(models[..many].iter().map(|name| item(name)))
          .item(more(hidden).on_select(move || turns.set(if has_all { SOME } else { ALL })))
      }),
    ),
    component("menu::choice").state(
      "Says what it means",
      opens(ctx, "mode-menu", "Workspace write", |menu, mode| {
        MODES.into_iter().fold(menu.width(372.0), |menu, (symbol, name, says)| {
          menu.item(chooses(name, mode, choice(symbol, name, says)))
        })
      }),
    ),
  ])
}

fn menus(ctx: &mut Ctx) -> Shown {
  component("menu::menu")
    .state(
      "Opens at its button",
      opens(ctx, "chat-menu", "Of a chat", |menu, _| {
        menu
          .width(LIST)
          .items([item("Rename"), item("Archive")])
          .separator()
          .item(item("Delete"))
      }),
    )
    .state(
      "Grows for a long name",
      opens(ctx, "account-menu", "Personal", |menu, account| {
        let northwind = item(NORTHWIND).quiet().detail("back tomorrow at 09:00");
        menu
          .width(240.0)
          .grows()
          .item(chooses(
            "Personal",
            account,
            item("Personal").quiet().detail("back at 16:00"),
          ))
          .item(chooses("Work", account, item("Work")))
          .item(chooses(NORTHWIND, account, northwind))
          .separator()
          .item(item("Manage accounts").opens())
      }),
    )
    .state(
      "Past the edge of its button, and further from it",
      opens(ctx, "offset-menu", "Moved", |menu, _| {
        menu
          .width(LIST)
          .offset(Space::Sm.px(), Space::Md.px())
          .items([item("Rename"), item("Archive")])
      }),
    )
    .state(
      "Longer than the window",
      opens(ctx, "long-menu", "A hundred projects", |menu, _| {
        let projects = (1..=100).map(|number| item(&format!("ferry-times {number}")).icon("folder"));
        menu
          .heading("Projects")
          .lines(projects)
          .separator()
          .item(item("Add project").icon("plus"))
      }),
    )
}

fn items(ctx: &mut Ctx) -> Shown {
  component("menu::item")
    .state(
      "With its keys",
      opens(ctx, "allow-menu", "Allow", |menu, _| {
        menu
          .item(item("Allow once").shortcut("Ctrl+Enter"))
          .item(item("Allow this command in this chat"))
      }),
    )
    .state(
      "One that cannot be chosen now says why",
      opens(ctx, "working-menu", "Of a chat at work", |menu, _| {
        menu
          .width(LIST)
          .item(item("Rename"))
          .item(item("Archive").unavailable("still working"))
          .separator()
          .item(item("Delete"))
      }),
    )
    .state(
      "With symbols",
      opens(ctx, "project-menu", "ferry-times", |menu, project| {
        menu
          .grows()
          .item(chooses("ferry-times", project, item("ferry-times").icon("folder")))
          .item(chooses("photo-sorter", project, item("photo-sorter").icon("folder")))
          .item(chooses("notes-site", project, item("notes-site").icon("folder")))
          .separator()
          .item(item("Add project").icon("plus"))
      }),
    )
    .state(
      "With whose account it is",
      opens(ctx, "lately-menu", "Opus 5.6", |menu, model| {
        let of = |agent: &str, name, account: &str| item(name).icon(agent_symbol(agent)).named(account);
        menu
          .width(300.0)
          .item(chooses(
            "Opus 5.6",
            model,
            of("Claude Code", "Opus 5.6", NORTHWIND).beside("High"),
          ))
          .item(chooses(
            "GPT-6.3-Astra",
            model,
            of("Codex", "GPT-6.3-Astra", "Work").beside("Medium"),
          ))
          .item(chooses(
            "deepseek-flash",
            model,
            of("DeepSeek", "deepseek-flash", "Main"),
          ))
      }),
    )
    .state("With switches", ctx.mount::<Servers>(()))
}

type Fills = fn(Menu, &Signal<&'static str>) -> Menu;

/// `fills` is also given what the button says, for a menu in which one of several things is chosen.
fn opens(ctx: &mut Ctx, id: &'static str, label: &'static str, fills: Fills) -> Element {
  ctx.mount_keyed::<Opens>(id, Filled { id, label, fills })
}

fn chooses(name: &'static str, chosen: &Signal<&'static str>, item: MenuItem) -> MenuItem {
  let chooses = chosen.clone();
  item
    .checked(chosen.get() == name)
    .on_select(move || set(&chooses, name))
}

#[derive(Clone, Copy)]
struct Filled {
  id: &'static str,
  label: &'static str,
  fills: Fills,
}

impl PartialEq for Filled {
  fn eq(&self, other: &Self) -> bool {
    self.id == other.id
  }
}

struct Opens {
  handle: Handle,
  says: Signal<&'static str>,
}

impl Component for Opens {
  type Props = Filled;

  fn create(ctx: &mut Ctx) -> Self {
    let label = ctx.props::<Filled>().label;
    Self {
      handle: Handle::new(ctx),
      says: ctx.signal(label),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Filled { id, fills, .. } = *ctx.props::<Filled>();
    let button = self.handle.on(menu_button(self.says.get())).id(id);
    let menu = match self.handle.is_open() {
      true => fills(menu(&self.handle), &self.says),
      false => menu(&self.handle),
    };
    Column::new().child(button.mount(ctx)).child(menu)
  }
}

struct Servers {
  handle: Handle,
  on: Signal<[bool; 3]>,
}

impl Component for Servers {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
      on: ctx.signal([true, true, false]),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let on = self.on.get();
    let servers = [("GitHub", Some("· 18")), ("Postgres", Some("· 6")), ("Figma", None)];
    let servers = servers.into_iter().enumerate().map(|(at, (name, tools))| {
      let turns = self.on.clone();
      let server = item(name)
        .leading(badge(name))
        .id(format!("server-{name}"))
        .switch(on[at])
        .on_select(move || turns.update(|on| on[at] = !on[at]));
      match tools {
        Some(tools) => server.beside(tools),
        None => server.trouble("Sign in"),
      }
    });
    let many = on.iter().filter(|on| **on).count();
    let button = self
      .handle
      .on(menu_button(&format!("{many} servers on")))
      .id("servers-menu");
    let menu = menu(&self.handle)
      .width(284.0)
      .items(servers)
      .separator()
      .item(item("Manage servers").icon("settings-2").opens());
    Column::new().child(button.mount(ctx)).child(menu)
  }
}

const AGENTS: [(&str, &[&str]); 3] = [
  ("Claude Code", &["Opus 5.6", "Sonnet 5.6", "Haiku 5.6", "Fable 5.2"]),
  (
    "Codex",
    &[
      "GPT-6.3-Astra",
      "GPT-6.2-Astra",
      "GPT-6.2-Sol",
      "GPT-6.1 Terra",
      "GPT-6.1-Sol",
      "GPT-6.0",
      "GPT-5.9",
      "GPT-5.9 mini",
      "GPT-5.8",
    ],
  ),
  ("DeepSeek", &["deepseek-flash", "deepseek-pro"]),
];
const EFFORTS: [&str; 5] = ["Default", "Low", "Medium", "High", "Extra high"];
const FIRST: usize = 5;

struct Models {
  handle: Handle,
  effort: Handle,
  accounts: Handle,
  keys: MenuKeys,
  text: Signal<String>,
  page: Signal<Option<usize>>,
  has_all: Signal<bool>,
  chosen: Signal<&'static str>,
  much: Signal<&'static str>,
  account: Signal<&'static str>,
}

impl Component for Models {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
      effort: Handle::new(ctx),
      accounts: Handle::new(ctx),
      keys: MenuKeys::new(ElementRef::new()),
      text: ctx.signal(String::new()),
      page: ctx.signal(None),
      has_all: ctx.signal(false),
      chosen: ctx.signal("Opus 5.6"),
      much: ctx.signal("Medium"),
      account: ctx.signal("Work"),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let menu = menu(&self.handle).width(300.0).placement(Placement::BottomStart);
    let menu = match self.page.get() {
      Some(agent) => self.models_of(ctx, agent, menu),
      None => self.found(menu),
    };
    let button = self.handle.on(menu_button(self.chosen.get())).id("model-menu");
    Column::new().child(button.mount(ctx)).child(menu)
  }
}

impl Models {
  fn found(&self, menu: Menu) -> Menu {
    let text = self.text.get().to_lowercase();
    let all = AGENTS.iter().flat_map(|(_, models)| models.iter().copied());
    let is_found = |name: &&str| name.to_lowercase().contains(&text);
    let lately = if text.is_empty() { 3 } else { usize::MAX };
    let found = all.filter(is_found).take(lately);
    let mut lines: Vec<MenuEntry> = found
      .map(|name| chooses(name, &self.chosen, item(name)).into())
      .collect();
    if lines.is_empty() {
      lines.push(MenuEntry::Element(note("No model has this name.")));
    }
    if text.is_empty() {
      lines.push(MenuEntry::Separator);
      lines.extend(AGENTS.iter().enumerate().map(|(agent, (name, _))| {
        let page = self.page.clone();
        let opens = item(name).icon(agent_symbol(name)).id(format!("agent-{agent}")).opens();
        MenuEntry::Item(opens.keeps_open(true).on_select(move || page.set(Some(agent))))
      }));
    }
    menu
      .keeps_focus(&self.keys)
      .child(search("Search models", &self.text, &self.keys))
      .separator()
      .lines(lines)
  }

  fn models_of(&self, ctx: &mut Ctx, agent: usize, menu: Menu) -> Menu {
    let (name, models) = AGENTS[agent];
    let (page, has_all) = (self.page.clone(), self.has_all.clone());
    let is_open = has_all.get();
    let shown = if is_open { models.len() } else { FIRST };
    let hidden = models.len().saturating_sub(FIRST);
    let mut lines: Vec<MenuItem> = models[..shown.min(models.len())]
      .iter()
      .map(|name| chooses(name, &self.chosen, item(name)))
      .collect();
    if hidden > 0 {
      let more = more((!is_open).then_some(hidden)).id("models-more");
      lines.push(more.on_select(move || has_all.set(!is_open)));
    }
    let efforts = EFFORTS.map(|effort| chooses(effort, &self.much, item(effort)));
    let second = simpleharness_ui::menu::menu(&self.effort).width(160.0).items(efforts);
    let account = menu_button(self.account.get()).size(ButtonSize::Xs);
    let account = self.accounts.on(account).id("models-account").mount(ctx);
    let accounts = ["Work", "Personal"].map(|name| chooses(name, &self.account, item(name)));
    let accounts = simpleharness_ui::menu::menu(&self.accounts)
      .width(220.0)
      .placement(Placement::BottomEnd)
      .items(accounts)
      .separator()
      .item(item("Manage accounts").opens());
    let back = move || set(&page, None);
    menu
      .back(ctx, "models-back", name, [account, accounts.into()], back)
      .lines(lines)
      .separator()
      .opens(item("Effort").id("model-effort").detail(self.much.get()), second)
  }
}
