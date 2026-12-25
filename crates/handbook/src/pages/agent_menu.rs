use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseEvent;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::{Element, FocusGroup};
use lurq::ui::{Button, MenuItem, MenuKeys};
use simpleharness_ui::agent_menu::{
  AfterEnter, Model, Typing, account_on_top, accounts, accounts_on_top, agents, efforts, model, models, name_field,
  trouble, typed_effort, waiting,
};
use simpleharness_ui::controls::{menu_button, quiet};
use simpleharness_ui::menu::{Handle, Line, Menu, item, note};
use simpleharness_ui::message_box::agent_picker;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Shade, Space};
use simpleharness_ui::under_box::Opens;
use simpleharness_ui::words::agent_symbol;

use crate::pages::Page;
use crate::show::{all, component, keeps};

pub const PAGE: Page = Page::of("agent_menu", "Agent menu", draw);

const PART: f32 = 300.0 + Space::Sm.px();
const NORTHWIND: &str = "Northwind client of the harbour office";
const SIGNED_OUT: &str = "This account is signed out.";
const KEY_REFUSED: &str = "DeepSeek doesn’t accept the key of this account.";
const NOT_REACHED: &str =
  "Ollama in the studio cannot be reached at http://192.168.1.20:11434/v1: nobody answers there.";
const NOT_ANSWERED: &str = "Northwind gateway answered with 502 Bad Gateway: <html><head><title>502 Bad Gateway</title></head><body><h1>The server returned an invalid or incomplete response.</h1><p>The request to https://models.northwind.example/v1/models was passed on to three servers of the harbour office, and none of them answered within 60 seconds. If you are the owner of this website, check that the servers are running, that the firewall lets the gateway through, and that its certificate has not run out. If you are a visitor, wait a few minutes and try again.</p><p>Request 8f3a1c77e2d94b06, at 2026-12-24T09:41:07Z, from 192.168.1.44, by simpleharness/1.4.0.</p></body></html>";
const NOT_LISTED: &str = "This API doesn’t list its models. Type a name as its provider writes it.";
const BROWSER: &str = "Waiting for your browser";
const MODELS: [&str; 2] = ["northwind-large", "northwind-small"];

fn draw(ctx: &mut Ctx) -> Element {
  let begins = |id, effort| Element::component_keyed::<Effort>(id, Begins { id, effort });
  all([
    component("agent_menu::agents").state("From the button in the message box", ctx.mount::<AgentMenu>(())),
    component("agent_menu::models").state(
      "Of one account",
      opens(ctx, "one-account", "Opus 5.6", |handle| {
        models(handle).items(["Opus 5.6", "Opus 5.5", "Fable 5.2"].map(item))
      }),
    ),
    component("agent_menu::accounts")
      .state(
        "Under the message box",
        opens(ctx, "accounts", "Personal", |handle| {
          some_accounts(accounts(handle, Opens::Below))
        }),
      )
      .state(
        "Of an API that is paid for",
        opens(ctx, "accounts-paid", "Main", |handle| {
          accounts(handle, Opens::Below)
            .item(item("Main").detail("$8.42 left").checked(true))
            .item(item("Team").trouble("Key refused"))
            .separator()
            .item(item("Manage accounts").opens())
        }),
      ),
    component("agent_menu::accounts_on_top").state(
      "Of the agent whose models are shown",
      opens(ctx, "accounts-on-top", "Personal", |handle| {
        some_accounts(accounts_on_top(handle))
      }),
    ),
    component("agent_menu::account_on_top").state("In the heading of such a page", ctx.mount::<OnTop>(())),
    component("agent_menu::efforts").state(
      "Of a model that names its own",
      opens(ctx, "efforts", "Medium", |handle| {
        let some = ["Default", "Low", "Medium", "High", "Extra high"];
        efforts(handle).items(some.map(|effort| item(effort).checked(effort == "Medium")))
      }),
    ),
    component("agent_menu::model")
      .on(Shade::Raised)
      .within(
        PART,
        "Used last",
        model(ctx, of("Work", Some("High"), None)).checked(true),
      )
      .within(PART, "Found", model(ctx, of("Work", None, None)))
      .within(PART, "Used up", model(ctx, of("Personal", None, Some("back at 16:00"))))
      .within(
        PART,
        "Used up, of an account with a long name",
        model(ctx, of(NORTHWIND, Some("High"), Some("back on Monday at 09:00"))).checked(true),
      ),
    component("agent_menu::name_field").state("In the menu of such an API", ctx.mount::<NotListed>(())),
    component("agent_menu::trouble")
      .on(Shade::Raised)
      .within(
        PART,
        "Signed out",
        keeps(false, |_, is_waiting| signs_in("part", is_waiting)),
      )
      .within(
        PART,
        "Its key is refused",
        trouble(KEY_REFUSED, [helps("replace-key", "Replace key")]),
      )
      .within(
        PART,
        "Cannot be reached",
        trouble(NOT_REACHED, [helps("ask-again", "Try again")]),
      )
      .within(
        PART,
        "Longer than there is room for",
        trouble(NOT_ANSWERED, [helps("ask-once-more", "Try again")]),
      ),
    component("agent_menu::waiting")
      .on(Shade::Raised)
      .within(
        PART,
        "For the browser",
        waiting(BROWSER, [helps("waiting-cancel", "Cancel")]),
      )
      .within(PART, "For the models", waiting("Asking for the models", [])),
    component("agent_menu::typed_effort")
      .on(Shade::Raised)
      .within(PART, "The default of the model", begins("effort-default", None))
      .within(PART, "Typed", begins("effort-typed", Some("high")))
      .within(
        PART,
        "A long one",
        begins("effort-long", Some("thinking-budget-32768-tokens-with-summaries")),
      ),
  ])
}

fn of<'a>(account: &'a str, effort: Option<&'a str>, back: Option<&'a str>) -> Model<'a> {
  Model {
    agent: "Claude Code",
    name: "Opus 5.6",
    effort,
    account,
    back,
  }
}

fn some_accounts(menu: Menu) -> Menu {
  menu
    .item(item("Personal").quiet().detail("back at 16:00").checked(true))
    .item(item("Work").detail("71% used"))
    .item(item(NORTHWIND).trouble("Signed out"))
    .separator()
    .item(item("Manage accounts").opens())
}

type Fills = fn(&Handle) -> Menu;

fn opens(ctx: &mut Ctx, id: &'static str, label: &'static str, fills: Fills) -> Element {
  ctx.mount_keyed::<ByItself>(id, Filled { id, label, fills })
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

struct ByItself {
  handle: Handle,
}

impl Component for ByItself {
  type Props = Filled;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Filled { id, label, fills } = *ctx.props::<Filled>();
    let button = self.handle.on(menu_button(label)).id(format!("opens-{id}"));
    Column::new().child(button.mount(ctx)).child(fills(&self.handle))
  }
}

struct OnTop {
  handle: Handle,
  keys: MenuKeys,
}

impl Component for OnTop {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
      keys: MenuKeys::new(ElementRef::new()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let button = account_on_top(ctx, "account-on-top", "Personal", &self.handle, &self.keys);
    Column::new()
      .child(button)
      .child(some_accounts(accounts_on_top(&self.handle)))
  }
}

fn helps(id: &str, label: &str) -> Button {
  quiet(label).id(id).on_click(|_| {})
}

fn signs_in(id: &str, is_waiting: &Signal<bool>) -> Element {
  let turns = |to: bool| {
    let is_waiting = is_waiting.clone();
    move |_: MouseEvent| set(&is_waiting, to)
  };
  match is_waiting.get() {
    true => waiting(
      BROWSER,
      [quiet("Cancel").id(format!("{id}-cancel")).on_click(turns(false))],
    ),
    false => trouble(
      SIGNED_OUT,
      [quiet("Sign in").id(format!("{id}-sign-in")).on_click(turns(true))],
    ),
  }
}

#[derive(Clone, PartialEq)]
struct Begins {
  id: &'static str,
  effort: Option<&'static str>,
}

struct Effort {
  typing: Typing,
  effort: Signal<Option<String>>,
}

impl Component for Effort {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let Begins { id, effort } = ctx.props::<Begins>().clone();
    let effort = Signal::new(effort.map(str::to_owned));
    Self {
      typing: Typing::new(id, &Handle::new(ctx)),
      effort,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let line = line(ctx, &self.typing, &self.effort);
    // The menu around it is such a group, and by it the focus finds back to the line.
    Column::new().focus_group(FocusGroup::vertical()).child(line)
  }
}

fn line(ctx: &mut Ctx, typing: &Typing, effort: &Signal<Option<String>>) -> MenuItem {
  let saves = effort.clone();
  let effort = effort.get();
  typed_effort(ctx, typing, effort.as_deref(), AfterEnter::MenuCloses, move |typed| {
    set(&saves, typed);
  })
}

const AGENTS: [&str; 3] = ["Codex", "DeepSeek", "OpenRouter"];

struct AgentMenu {
  handle: Handle,
  page: Signal<Option<&'static str>>,
  is_waiting: Signal<bool>,
}

impl Component for AgentMenu {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      handle: Handle::new(ctx),
      page: Signal::new(None),
      is_waiting: Signal::new(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let menu = agents(&self.handle);
    let menu = match self.page.get() {
      Some(agent) => {
        let page = self.page.clone();
        let stands = match agent {
          "Codex" => signs_in("agent-menu", &self.is_waiting),
          "DeepSeek" => trouble(KEY_REFUSED, [helps("agent-menu-key", "Replace key")]),
          _ => waiting("Asking for the models", []),
        };
        menu
          .back(ctx, "agent-menu-back", agent, [], move || set(&page, None))
          .child(stands)
      }
      None => {
        let used = [
          model(ctx, of("Work", Some("High"), None)).checked(true),
          model(ctx, of("Personal", Some("Medium"), Some("back at 16:00"))),
        ];
        menu
          .items(used)
          .separator()
          .items(AGENTS.map(|agent| self.leads_to(agent)))
      }
    };
    let button = self
      .handle
      .on(agent_picker("Claude Code", "Opus 5.6 High", self.handle.is_open()));
    Column::new().child(button.id("agent-menu").mount(ctx)).child(menu)
  }
}

impl AgentMenu {
  fn leads_to(&self, agent: &'static str) -> MenuItem {
    let page = self.page.clone();
    item(agent)
      .icon(agent_symbol(agent))
      .id(format!("agent-menu-{agent}"))
      .opens()
      .keeps_open(true)
      .on_select(move || set(&page, Some(agent)))
  }
}

struct NotListed {
  handle: Handle,
  account: Handle,
  name: Signal<String>,
  keys: MenuKeys,
  typing: Typing,
  effort: Signal<Option<String>>,
  chosen: Signal<String>,
}

impl Component for NotListed {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let handle = Handle::new(ctx);
    Self {
      typing: Typing::new("agent-menu-effort", &handle),
      handle,
      account: Handle::new(ctx),
      name: Signal::new(String::new()),
      keys: MenuKeys::new(ElementRef::new()),
      effort: Signal::new(None),
      chosen: Signal::new(MODELS[0].to_owned()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chosen = self.chosen.get();
    let account = account_on_top(ctx, "not-listed-account", "Main", &self.account, &self.keys);
    let field = name_field("Name of the model", &self.name, &self.keys).below(&self.account);
    let typed = self.name.get();
    let chooses = |name: &str| {
      let (chosen, name) = (self.chosen.clone(), name.to_owned());
      move || set(&chosen, name.clone())
    };
    let as_typed =
      (!typed.is_empty()).then(|| item(&typed).detail("as typed").checked(true).on_select(chooses(&typed)));
    let others = MODELS.map(|name| {
      let is_chosen = typed.is_empty() && chosen == name;
      item(name).checked(is_chosen).on_select(chooses(name))
    });
    let accounts = accounts_on_top(&self.account)
      .id("not-listed-accounts")
      .item(item("Main").checked(true));
    let menu = agents(&self.handle)
      .back(
        ctx,
        "not-listed-back",
        "Northwind gateway",
        [account, accounts.into()],
        || {},
      )
      .keeps_focus(&self.keys)
      .child(self.typing.beside(field))
      .separator()
      .lines(as_typed.into_iter().chain(others))
      .child(note(NOT_LISTED))
      .separator()
      .item(line(ctx, &self.typing, &self.effort));
    let button = self.handle.on(menu_button(&chosen)).id("not-listed");
    Column::new().child(button.mount(ctx)).child(menu)
  }
}
