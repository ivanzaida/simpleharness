use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::changes::Lines;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::details::{
  Browser, Changes, Context, Environment, Held, Helpers, OnPress, Press, Server, ServerState, Servers, Tasks, Usage,
  card_if_any, column,
};
use simpleharness_ui::pane::{Helper, Task};
use simpleharness_ui::theme::Space;
use simpleharness_ui::usage::Allowance;

use super::{five_helpers, four_tasks, high, server};
use crate::pages::browser::two_pages;
use crate::show::note;
use crate::used::Used;

const TOO_LOW_FOR_ALL: f32 = 560.0;

const HELPED: Duration = Duration::from_millis(1500);

pub struct ToTry {
  instructions: Signal<Arc<[String]>>,
  servers: Signal<Vec<Server>>,
  said: Signal<String>,
  helpers: Arc<[Helper]>,
  tasks: Arc<[Task]>,
  usage: Arc<[Allowance]>,
  open: [Signal<bool>; 6],
  on_press: OnPress,
  _connects: Timeout,
}

impl ToTry {
  pub fn shown() -> Element {
    Element::component::<Self>(())
  }
}

impl Component for ToTry {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let now = Clock::of(ctx).now();
    let instructions: Signal<Arc<[String]>> = ctx.signal(Arc::new([]));
    let begins = [
      server("Figma", ServerState::NeedsSignIn { why: None }),
      server("Postgres", ServerState::Failed { why: None }),
      server("GitHub", ServerState::Works),
      server("Sentry", ServerState::Works),
    ];
    let servers = ctx.signal(begins.to_vec());
    let said = Signal::new("Nothing was pressed yet.".to_owned());
    let connects = ctx.create_timeout(HELPED, {
      let servers = servers.clone();
      move || {
        servers.update(|servers| {
          let connecting = |server: &&mut Server| server.state == ServerState::Connects;
          for server in servers.iter_mut().filter(connecting) {
            server.state = ServerState::Works;
          }
        });
      }
    });
    let on_press: OnPress = {
      let (instructions, servers, said, connects) =
        (instructions.clone(), servers.clone(), said.clone(), connects.clone());
      Arc::new(move |press, _| {
        let becomes = |name: &str, state: ServerState| {
          servers.update(|servers| {
            if let Some(server) = servers.iter_mut().find(|server| &*server.name == name) {
              server.state = state;
            }
          });
        };
        match &press {
          Press::AddInstructions => instructions.set(Arc::new(["AGENTS.md".to_owned()])),
          Press::SignIn(name) => becomes(name, ServerState::WaitsForBrowser),
          Press::Cancel(name) => becomes(name, ServerState::NeedsSignIn { why: None }),
          Press::Reconnect(name) => {
            becomes(name, ServerState::Connects);
            connects.restart();
          }
          _ => {}
        }
        said.set(format!("Pressed: {press:?}"));
      })
    };
    Self {
      instructions,
      servers,
      said,
      helpers: five_helpers(now).into(),
      tasks: four_tasks(now).into(),
      usage: Used { now }.plan(71).into(),
      open: [false; 6].map(Signal::new),
      on_press,
      _connects: connects,
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let [browser, context, usage, helpers, tasks, servers] = self.open.clone();
    let on_press = || self.on_press.clone();
    let held = |agent: &str, holds, fits| Held {
      agent: agent.to_owned(),
      holds,
      fits: Some(fits),
    };
    let cards: [Element; 8] = [
      Environment {
        computer: None,
        folder: r"E:\code\ferry-times".into(),
        trusted: 2,
        branch: Some("main".into()),
        worktree: None,
        instructions: Some(self.instructions.get()),
        on_press: on_press(),
      }
      .into(),
      Browser {
        pages: two_pages().into(),
        is_open: browser,
        on_press: on_press(),
      }
      .into(),
      Changes {
        lines: Lines { added: 23, removed: 1 },
        on_press: on_press(),
      }
      .into(),
      Context {
        chosen_agent_holds: 93_000,
        chosen_agent_fits: 272_000,
        agents: Arc::new([held("Claude Code", 220_000, 1_000_000), held("Codex", 93_000, 272_000)]),
        is_open: context,
      }
      .into(),
      Usage {
        agent: "Claude Code".into(),
        heading: self.usage[1].clone(),
        goes_beyond_the_plan: false,
        allowances: self.usage.clone(),
        is_open: usage,
        on_press: on_press(),
      }
      .into(),
      Helpers {
        helpers: self.helpers.clone(),
        is_open: helpers,
        on_press: on_press(),
      }
      .into(),
      Tasks {
        tasks: self.tasks.clone(),
        is_open: tasks,
        on_press: on_press(),
      }
      .into(),
      Servers {
        servers: self.servers.get().into(),
        is_open: servers,
        on_press: on_press(),
      }
      .into(),
    ];
    Column::new()
      .spacing(Space::Md)
      .child(high(TOO_LOW_FOR_ALL, column(cards.map(Some).map(card_if_any))))
      .child(Element::component::<Said>(SaidProps(self.said.clone())))
  }
}

pub struct Comes {
  is_there: Signal<bool>,
  on_press: OnPress,
}

impl Comes {
  pub fn shown() -> Element {
    Element::component::<Self>(())
  }
}

impl Component for Comes {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_there: ctx.signal(true),
      on_press: Arc::new(|_, _| {}),
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let card = self.is_there.get().then(|| Changes {
      lines: Lines { added: 41, removed: 8 },
      on_press: self.on_press.clone(),
    });
    let turns = self.is_there.clone();
    Column::new()
      .child(
        quiet("Come or go")
          .id("details-card-comes")
          .on_click(move |_| turns.update(|is_there| *is_there = !*is_there)),
      )
      .child(card_if_any(card))
      .child(note("What stands below"))
  }
}

#[derive(Clone)]
struct SaidProps(Signal<String>);

impl PartialEq for SaidProps {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

struct Said;

impl Component for Said {
  type Props = SaidProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    note(&ctx.props::<SaidProps>().0.get())
  }
}
