use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement, Timeout};
use lurq::components::{Column, Row};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::ui::{ButtonSize, MenuEntry, MenuItem, MenuKeys};
use simpleharness_ui::controls::{menu_button, quiet, spinner, tipped};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{ByKey, Handle, Line, Menu, WIDTH, choice, item, menu, more, note, search, trouble};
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
    "Asks only before it uses a secret, even outside the workspace. Commands aren’t sandboxed.",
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
      opens(ctx, "more-menu", SOME, |words, menu, shown| {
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
          .item(more(words, hidden).on_select(move || turns.set(if has_all { SOME } else { ALL })))
      }),
    ),
    component("menu::choice").state(
      "Says what it means",
      opens(ctx, "mode-menu", "Workspace write", |_, menu, mode| {
        MODES.into_iter().fold(menu.width(372.0), |menu, (symbol, name, says)| {
          menu.item(chooses(name, mode, choice(symbol, name, says)))
        })
      }),
    ),
  ])
}

fn by_key(key: &'static str, item: MenuItem, can_be: bool) -> ByKey {
  ByKey {
    item,
    key,
    can_be,
    keeps_open: false,
    does: Arc::new(|| {}),
  }
}

fn menus(ctx: &mut Ctx) -> Shown {
  component("menu::menu")
    .state(
      "Opens at its button",
      opens(ctx, "chat-menu", "Of a chat", |_, menu, _| {
        menu
          .width(LIST)
          .by_key(by_key("R", item("Rename").icon("pencil"), true))
          .by_key(by_key("A", item("Archive").icon("archive"), true))
          .separator()
          .by_key(by_key("D", item("Delete").icon("trash-2"), true))
      }),
    )
    .state(
      "Grows for a long name",
      opens(ctx, "account-menu", "Personal", |_, menu, account| {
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
      opens(ctx, "offset-menu", "Moved", |_, menu, _| {
        menu
          .width(LIST)
          .offset(Space::Sm.px(), Space::Md.px())
          .items([item("Rename").icon("pencil"), item("Archive").icon("archive")])
      }),
    )
    .state(
      "Longer than the window",
      opens(ctx, "long-menu", "A hundred projects", |_, menu, _| {
        let projects = (1..=100).map(|number| item(&format!("ferry-times {number}")).icon("folder"));
        menu
          .heading("Projects")
          .lines(projects)
          .separator()
          .item(item("Add project").icon("plus"))
      }),
    )
    .state("Opens another one at its button", ctx.mount::<SignedOut>(()))
}

fn items(ctx: &mut Ctx) -> Shown {
  component("menu::item")
    .state(
      "With its keys",
      opens(ctx, "allow-menu", "Allow", |_, menu, _| {
        menu
          .item(item("Allow once").shortcut("Ctrl+Enter"))
          .item(item("Allow this command in this chat"))
      }),
    )
    .state(
      "One that cannot be chosen now says why",
      opens(ctx, "working-menu", "Of a chat at work", |_, menu, _| {
        let archive = item("Archive").icon("archive").unavailable("still working");
        menu
          .width(LIST)
          .by_key(by_key("R", item("Rename").icon("pencil"), true))
          .by_key(by_key("A", archive, false))
          .separator()
          .by_key(by_key("D", item("Delete").icon("trash-2"), true))
      }),
    )
    .state(
      "With symbols",
      opens(ctx, "project-menu", "ferry-times", |_, menu, project| {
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
      opens(ctx, "lately-menu", "Opus 5.6", |_, menu, model| {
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

type Fills = fn(&Words, Menu, &Signal<&'static str>) -> Menu;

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
      true => fills(&Words::of(ctx), menu(&self.handle), &self.says),
      false => menu(&self.handle),
    };
    Column::new().child(button.mount(ctx)).child(menu)
  }
}

const CLIENT: &str = "Northwind client";

struct SignedOut {
  accounts: Handle,
  agent: Handle,
  account: Signal<&'static str>,
  model: Signal<&'static str>,
  is_at_client: Signal<bool>,
  is_signed_in: Signal<bool>,
}

impl Component for SignedOut {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      accounts: Handle::new(ctx),
      agent: Handle::new(ctx),
      account: ctx.signal("Work"),
      model: ctx.signal("GPT-6.3-Astra"),
      is_at_client: ctx.signal(false),
      is_signed_in: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let by_account = self.accounts.on(menu_button(self.account.get())).id("signed-out-menu");
    let by_agent = self.agent.on(menu_button(self.model.get())).id("signed-out-agent-menu");
    let buttons = Row::new()
      .spacing(Space::Sm)
      .child(by_account.mount(ctx))
      .child(by_agent.mount(ctx));
    let client = item(CLIENT).id("signed-out-account");
    let client = if self.is_signed_in.get() {
      chooses(CLIENT, &self.account, client)
    } else {
      let (agent, is_at_client) = (self.agent.clone(), self.is_at_client.clone());
      client.trouble("Signed out").on_select(move || {
        is_at_client.set(true);
        agent.open();
      })
    };
    let accounts = menu(&self.accounts)
      .width(240.0)
      .item(chooses("Work", &self.account, item("Work")))
      .item(client)
      .separator()
      .item(item("Manage accounts").opens());
    let agent = menu(&self.agent).width(300.0).heading("Codex");
    let agent = if self.is_at_client.get() {
      let (signs_in, account, handle) = (self.is_signed_in.clone(), self.account.clone(), self.agent.clone());
      let sign_in = quiet("Sign in").id("signed-out-sign-in").on_click(move |_| {
        signs_in.set(true);
        set(&account, CLIENT);
        handle.close();
      });
      let is_at_client = self.is_at_client.clone();
      agent
        .page(CLIENT, move || set(&is_at_client, false))
        .child(trouble("This account is signed out."))
        .child(Row::new().padding(Space::Sm).child(sign_in.mount(ctx)))
    } else {
      let models = AGENTS[1].1[..3].iter();
      agent.items(models.map(|name| chooses(name, &self.model, item(name))))
    };
    Column::new().child(buttons).child(accounts).child(agent)
  }
}

#[derive(Clone, Copy, PartialEq)]
enum SignIn {
  Needed,
  Waits,
  Done,
}

const SIGNS_IN: Duration = Duration::from_secs(6);

struct Servers {
  handle: Handle,
  on: Signal<[bool; 4]>,
  figma: Signal<SignIn>,
  signs_in: Timeout,
}

impl Servers {
  fn begins(&self) -> impl Fn() + Send + Sync + 'static {
    let (figma, signs_in) = (self.figma.clone(), self.signs_in.clone());
    move || {
      set(&figma, SignIn::Waits);
      signs_in.restart();
    }
  }

  fn cancels(&self) -> impl Fn() + Send + Sync + 'static {
    let (figma, signs_in) = (self.figma.clone(), self.signs_in.clone());
    move || {
      signs_in.cancel();
      set(&figma, SignIn::Needed);
    }
  }
}

impl Component for Servers {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let figma = ctx.signal(SignIn::Needed);
    let is_done = figma.clone();
    Self {
      handle: Handle::new(ctx),
      on: ctx.signal([true, true, false, true]),
      figma,
      signs_in: ctx.create_timeout(SIGNS_IN, move || set(&is_done, SignIn::Done)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let on = self.on.get();
    let many = on.iter().filter(|on| **on).count();
    let button = self
      .handle
      .on(menu_button(&format!("{many} servers on")))
      .id("servers-menu")
      .mount(ctx);
    let figma = self.figma.get();
    let servers = [
      ("GitHub", "· 18"),
      ("Postgres", "· 6"),
      ("Playwright", "· 23"),
      ("Figma", "· 9"),
    ];
    let servers = servers.into_iter().enumerate().map(|(at, (name, tools))| {
      let turns = self.on.clone();
      let server = item(name)
        .id(format!("server-{name}"))
        .leading(badge(name))
        .switch(on[at])
        .on_select(move || turns.update(|on| on[at] = !on[at]));
      match (name, figma) {
        ("Figma", SignIn::Needed) => server.helps("Sign in", self.begins()),
        ("Figma", SignIn::Waits) => {
          let ring = Row::new()
            .size(Space::Lg.px(), Space::Lg.px())
            .justify(Justify::Center)
            .align_items(Alignment::Center)
            .child(spinner());
          let ring = tipped("Waiting for your browser", ring);
          server.leading(ring).helps("Cancel", self.cancels()).quiet()
        }
        _ if on[at] => server.beside(tools),
        _ => server,
      }
    });
    let menu = menu(&self.handle)
      .width(284.0)
      .items(servers)
      .separator()
      .item(item("Manage servers").icon("settings-2").opens());
    Column::new().child(button).child(menu)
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
      let more = more(&Words::of(ctx), (!is_open).then_some(hidden)).id("models-more");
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
