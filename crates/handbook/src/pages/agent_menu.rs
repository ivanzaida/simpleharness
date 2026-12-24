use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::MouseEvent;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::{Element, FocusGroup};
use lurq::ui::{Button, MenuItem};
use simpleharness_ui::agent_menu::{Typing, trouble, typed_effort, waiting};
use simpleharness_ui::controls::{menu_button, quiet};
use simpleharness_ui::menu::{Handle, Line, Menu, item, menu, note};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Shade, Space};
use simpleharness_ui::words::agent_symbol;

use crate::pages::Page;
use crate::show::{all, component, keeps};

pub const PAGE: Page = Page::of("agent_menu", "Agent menu", draw);

const WIDTH: f32 = 300.0;
const PART: f32 = WIDTH + Space::Sm.px();
const SIGNED_OUT: &str = "This account is signed out.";
const KEY_REFUSED: &str = "DeepSeek doesn’t accept the key of this account.";
const NOT_REACHED: &str = "Ollama in the studio cannot be reached at http://192.168.1.20:11434/v1: No connection could be made because the target machine actively refused it. (os error 10061).";
const NOT_ANSWERED: &str = "Northwind gateway answered with 502 Bad Gateway: <html><head><title>502 Bad Gateway</title></head><body><h1>The server returned an invalid or incomplete response.</h1><p>The request to https://models.northwind.example/v1/models was passed on to three servers of the harbour office, and none of them answered within 60 seconds. If you are the owner of this website, check that the servers are running, that the firewall lets the gateway through, and that its certificate has not run out. If you are a visitor, wait a few minutes and try again.</p><p>Request 8f3a1c77e2d94b06, at 2026-12-24T09:41:07Z, from 192.168.1.44, by simpleharness/1.4.0.</p></body></html>";
const NOT_LISTED: &str = "This API doesn’t list its models. Type a name as its provider writes it.";
const BROWSER: &str = "Waiting for your browser";
const MODELS: [&str; 2] = ["northwind-large", "northwind-small"];

fn draw(ctx: &mut Ctx) -> Element {
  let begins = |id, effort| Element::component_keyed::<Effort>(id, Begins { id, effort });
  all([
    component("agent_menu::trouble")
      .state("In the menu, where one can sign in", ctx.mount::<AgentMenu>(()))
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
  typed_effort(ctx, typing, effort.get().as_deref(), move |typed| set(&saves, typed))
}

#[derive(Clone, Copy, PartialEq)]
enum Agent {
  Codex,
  DeepSeek,
  Northwind,
}

impl Agent {
  const ALL: [Self; 3] = [Self::Codex, Self::DeepSeek, Self::Northwind];

  fn name(self) -> &'static str {
    match self {
      Self::Codex => "Codex",
      Self::DeepSeek => "DeepSeek",
      Self::Northwind => "Northwind gateway",
    }
  }
}

struct AgentMenu {
  handle: Handle,
  page: Signal<Option<Agent>>,
  is_waiting: Signal<bool>,
  typing: Typing,
  effort: Signal<Option<String>>,
  chosen: Signal<&'static str>,
}

impl Component for AgentMenu {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let effort = Signal::new(None);
    let handle = Handle::new(ctx);
    Self {
      typing: Typing::new("agent-menu-effort", &handle),
      handle,
      page: Signal::new(None),
      is_waiting: Signal::new(false),
      effort,
      chosen: Signal::new(MODELS[0]),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let menu = menu(&self.handle).width(WIDTH).placement(Placement::BottomStart);
    let menu = match self.page.get() {
      Some(agent) => self.models(ctx, agent, menu),
      None => menu.items(Agent::ALL.map(|agent| self.leads_to(agent))),
    };
    let button = self.handle.on(menu_button(self.chosen.get())).id("agent-menu");
    Column::new().child(button.mount(ctx)).child(menu)
  }
}

impl AgentMenu {
  fn leads_to(&self, agent: Agent) -> MenuItem {
    let page = self.page.clone();
    item(agent.name())
      .icon(agent_symbol(agent.name()))
      .id(format!("agent-menu-{}", agent.name()))
      .opens()
      .keeps_open(true)
      .on_select(move || set(&page, Some(agent)))
  }

  fn models(&self, ctx: &mut Ctx, agent: Agent, menu: Menu) -> Menu {
    let page = self.page.clone();
    let menu = menu.back(ctx, "agent-menu-back", agent.name(), [], move || set(&page, None));
    match agent {
      Agent::Codex => menu.child(signs_in("agent-menu", &self.is_waiting)),
      Agent::DeepSeek => menu.child(trouble(KEY_REFUSED, [helps("agent-menu-key", "Replace key")])),
      Agent::Northwind => {
        let models = MODELS.map(|name| {
          let chosen = self.chosen.clone();
          item(name)
            .checked(self.chosen.get() == name)
            .on_select(move || set(&chosen, name))
        });
        let effort = line(ctx, &self.typing, &self.effort);
        menu.lines(models).child(note(NOT_LISTED)).separator().item(effort)
      }
    }
  }
}
