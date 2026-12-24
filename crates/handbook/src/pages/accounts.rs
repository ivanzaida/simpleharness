use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::accounts::{
  AccountRow, AgentHeading, Help, Keyed, Said, card, first_start_card, first_start_heading, note,
};
use simpleharness_ui::controls::{Rename, main};
use simpleharness_ui::menu::{Handle, Menu, item, menu};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("accounts", "Accounts", draw);

const COLUMN: f32 = 800.0;
const FIRST_START: f32 = 560.0;

const LONG: &str = "The account of the harbour office that its timetable team shares with everybody who answers the \
                    telephone on Sundays, in the holidays and whenever the ferry to the islands is late or cancelled \
                    because of the wind";
const NOT_REACHED: &str = "Ollama in the studio cannot be reached at 192.168.1.20:11434. Is it running, and does it \
                           listen for other computers too?";

fn draw(ctx: &mut Ctx) -> Element {
  all([
    headings(),
    rows(),
    component("accounts::card").within(COLUMN, "Every agent, two of them added by you", ctx.mount::<Every>(())),
    component("accounts::note").within(
      COLUMN,
      "Below the card",
      note(
        "The menu on the right is the model a chat with that account starts with. A helper uses its agent’s first account.",
      ),
    ),
    first_start_headings(),
    component("accounts::first_start_card").within(
      FIRST_START,
      "On the page of the first start",
      ctx.mount::<FirstStart>(()),
    ),
  ])
}

fn first_start_headings() -> Shown {
  let project = "A project is a folder on this computer. Agents read and change the files in it, and ask you before they run \
                 a command there.";
  let heading = |refused| {
    let button = main("Add project").icon("plus");
    first_start_heading("Add a project to begin", project, button, refused)
  };
  component("accounts::first_start_heading")
    .within(FIRST_START, "With its button", heading(None))
    .within(
      FIRST_START,
      "The runner has refused the project",
      heading(Some(
        r"E:\code\ferry-times cannot be opened: Access is denied. (os error 5)",
      )),
    )
}

fn heading(id: &str, agent: &str, said: Option<Said>, helps: Option<Help>) -> AgentHeading {
  AgentHeading {
    id: id.into(),
    agent: agent.to_owned(),
    said,
    helps,
    is_busy: false,
    refused: None,
    on_press: Arc::new(|_| {}),
  }
}

fn headings() -> Shown {
  let version = Some(Said::quiet("version 2.1.312"));
  let missing = Some(Said::quiet("Not installed"));
  let address = Some(Said::quiet("openrouter.ai"));
  let refused = AgentHeading {
    refused: Some("The runner, which does the work, has stopped.".to_owned()),
    ..heading(
      "refused",
      "Codex",
      Some(Said::trouble("Signed out")),
      Some(Help::SignIn),
    )
  };
  let long = Some(Said::quiet(format!(
    "models.{}.example.com",
    "harbour-office-".repeat(15)
  )));
  component("accounts::AgentHeading")
    .on(Shade::Raised)
    .within(COLUMN, "Installed", heading("installed", "Claude Code", version, None))
    .within(
      COLUMN,
      "Not installed",
      heading("missing", "Codex", missing, Some(Help::HowToInstall)),
    )
    .within(
      COLUMN,
      "Added by you",
      heading("added", "OpenRouter", address, Some(Help::Edit)),
    )
    .within(COLUMN, "The runner has refused what was pressed", refused)
    .within(
      COLUMN,
      "A long name and address",
      heading("long", LONG, long, Some(Help::Edit)),
    )
}

fn rows() -> Shown {
  let begins = |id, name: &str, said, helps| Begins {
    id,
    name: name.to_owned(),
    said,
    helps,
    model: "Opus 5.6 High",
    naming: Naming::No,
    refused: None,
  };
  let plan = Said::quiet("Max plan").under_the_pointer("ada@ferry-times.example");
  let waits = Said::waits("Waiting for your browser");
  let out = || Said::trouble("Signed out");
  let renamed = |id, naming| Begins {
    naming,
    ..begins(id, "Northwind client", out(), Some(Help::SignIn))
  };
  component("accounts::AccountRow")
    .on(Shade::Raised)
    .within(
      COLUMN,
      "Works. The pointer on the plan says who is signed in",
      one(begins("personal", "Personal", plan, None)),
    )
    .within(
      COLUMN,
      "Signed out",
      one(begins("harbour", "Harbour office team", out(), Some(Help::SignIn))),
    )
    .within(
      COLUMN,
      "Being signed in",
      one(begins("waits", "Northwind client", waits, Some(Help::Cancel))),
    )
    .within(
      COLUMN,
      "Being asked",
      one(begins("checks", "Work", Said::waits("Checking"), None)),
    )
    .within(
      COLUMN,
      "A long state, and a model to begin with",
      one(Begins {
        model: "qwen3-coder:30b",
        ..begins("studio", "Main", Said::trouble(NOT_REACHED), None)
      }),
    )
    .within(COLUMN, "Being renamed", one(renamed("renamed", Naming::Asks)))
    .within(
      COLUMN,
      "A new name that was refused",
      one(renamed("refused-name", Naming::Refused(TAKEN.into()))),
    )
    .within(
      COLUMN,
      "The runner has refused what was pressed",
      one(Begins {
        refused: Some("Another window has removed this account."),
        ..begins("gone", "Work", Said::quiet("Team plan"), None)
      }),
    )
    .within(
      COLUMN,
      "A long name and model",
      one(Begins {
        model: LONG,
        ..begins("long-account", LONG, Said::trouble(NOT_REACHED), None)
      }),
    )
}

const TAKEN: &str = "Codex has an account Work already. Take another name, to tell them apart.";

#[derive(Clone, PartialEq)]
enum Naming {
  No,
  Asks,
  Refused(Arc<str>),
}

#[derive(Clone, PartialEq)]
struct Begins {
  id: &'static str,
  name: String,
  said: Said,
  helps: Option<Help>,
  model: &'static str,
  naming: Naming,
  refused: Option<&'static str>,
}

fn one(begins: Begins) -> Element {
  Element::component_keyed::<One>(begins.id, begins)
}

/// The field of a name takes the focus as it appears, which whoever opens the page has not asked for.
struct One {
  account: Kept,
  is_made: Signal<bool>,
}

impl Component for One {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = ctx.props::<Begins>().clone();
    let is_made = ctx.signal(false);
    let makes = is_made.clone();
    ctx.create_timeout(Duration::ZERO, move || set(&makes, true)).start();
    Self {
      account: Kept::new(ctx, begins),
      is_made,
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Column::new()
      .width(Dimension::Pct(100.0))
      .inert(!self.is_made.get())
      .child(self.account.row())
      .with_children(self.account.menus())
  }
}

struct Kept {
  id: &'static str,
  name: Signal<String>,
  state: Signal<(Said, Option<Help>)>,
  model: Signal<String>,
  naming: Signal<Naming>,
  refused: Option<&'static str>,
  models: Handle,
  options: Handle,
  on_press: Arc<dyn Fn(Help) + Send + Sync>,
  save: Arc<dyn Fn(String) + Send + Sync>,
  cancel: Arc<dyn Fn() + Send + Sync>,
}

impl Kept {
  fn new(ctx: &mut Ctx, begins: Begins) -> Self {
    let name = ctx.signal(begins.name);
    let state = ctx.signal((begins.said, begins.helps));
    let naming = ctx.signal(begins.naming);
    let on_press = {
      let state = state.clone();
      Arc::new(move |help| {
        if let Some(next) = after(help) {
          state.set(next);
        }
      })
    };
    let save = {
      let (name, naming) = (name.clone(), naming.clone());
      Arc::new(move |new: String| match &*new {
        "Work" => naming.set(Naming::Refused(TAKEN.into())),
        _ => {
          name.set(new);
          naming.set(Naming::No);
        }
      })
    };
    let cancel = {
      let naming = naming.clone();
      Arc::new(move || naming.set(Naming::No))
    };
    Self {
      id: begins.id,
      name,
      state,
      model: ctx.signal(begins.model.to_owned()),
      naming,
      refused: begins.refused,
      models: Handle::new(ctx),
      options: Handle::new(ctx),
      on_press,
      save,
      cancel,
    }
  }

  fn row(&self) -> AccountRow {
    let (said, helps) = self.state.get();
    let refused = match self.naming.get() {
      Naming::No => None,
      Naming::Asks => Some(None),
      Naming::Refused(why) => Some(Some(why)),
    };
    let name = self.name.get();
    let renames = refused.map(|refused| Rename {
      id: format!("name-{}", self.id).into(),
      label: "Name of the account".into(),
      name: name.as_str().into(),
      width: 0.0,
      refused,
      beside: true,
      save: self.save.clone(),
      cancel: self.cancel.clone(),
    });
    AccountRow {
      id: self.id.into(),
      name,
      said: Some(said),
      model: helps.is_none().then(|| (self.model.get(), self.models.clone())),
      helps,
      is_busy: false,
      options: self.options.clone(),
      renames,
      refused: self.refused.map(str::to_owned),
      on_press: self.on_press.clone(),
    }
  }

  fn menus(&self) -> [Menu; 2] {
    let models = ["Opus 5.6 High", "Sonnet 5.6 Medium", "Haiku 5.6"].map(|name| {
      let model = self.model.clone();
      item(name)
        .id(format!("{name}-{}", self.id))
        .on_select(move || set(&model, name.to_owned()))
    });
    let naming = self.naming.clone();
    let options = menu(&self.options)
      .item(
        item("Rename")
          .id(format!("rename-{}", self.id))
          .on_select(move || naming.set(Naming::Asks)),
      )
      .item(item("Put first"))
      .item(item("Replace key"))
      .separator()
      .item(item("Remove account"))
      .width(200.0);
    [menu(&self.models).items(models).width(200.0), options]
  }
}

fn after(help: Help) -> Option<(Said, Option<Help>)> {
  match help {
    Help::SignIn => Some((Said::waits("Waiting for your browser"), Some(Help::Cancel))),
    Help::Cancel => Some((Said::trouble("Signed out"), Some(Help::SignIn))),
    Help::AddKey | Help::ReplaceKey => Some((Said::quiet("Key saved"), None)),
    Help::HowToInstall | Help::AddAccount | Help::Edit => None,
  }
}

struct Every {
  agents: Vec<(AgentHeading, Vec<Kept>)>,
}

impl Component for Every {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let mut agent = |id: &str, name: &str, said: &str, helps, accounts: &[Begins]| {
      let accounts = accounts.iter().map(|begins| Kept::new(ctx, begins.clone()));
      (
        heading(id, name, Some(Said::quiet(said)), helps),
        accounts.collect::<Vec<_>>(),
      )
    };
    let account = |id, name: &str, said, helps, model| Begins {
      id,
      name: name.to_owned(),
      said,
      helps,
      model,
      naming: Naming::No,
      refused: None,
    };
    let limit =
      Said::trouble("Max plan. Reached its limit, back at 16:00").under_the_pointer("ada@ferry-times.example");
    let wrong_key = Said::trouble("DeepSeek doesn’t accept the key");
    let agents = vec![
      agent(
        "claude-code",
        "Claude Code",
        "version 2.1.312",
        None,
        &[
          account("claude-personal", "Personal", limit, None, "Opus 5.6 High"),
          account("claude-work", "Work", Said::quiet("Team plan"), None, "Opus 5.6 High"),
        ],
      ),
      agent(
        "codex",
        "Codex",
        "version 0.164.0",
        None,
        &[
          account(
            "codex-work",
            "Work",
            Said::quiet("Signed in with ChatGPT"),
            None,
            "GPT-6.3-Astra Medium",
          ),
          account(
            "codex-client",
            "Northwind client",
            Said::trouble("Signed out"),
            Some(Help::SignIn),
            "GPT-6.3-Astra Medium",
          ),
        ],
      ),
      agent(
        "deepseek",
        "DeepSeek",
        "api.deepseek.com",
        None,
        &[
          account(
            "deepseek-main",
            "Main",
            Said::quiet("Key saved"),
            None,
            "deepseek-flash",
          ),
          account(
            "deepseek-team",
            "Team",
            wrong_key,
            Some(Help::ReplaceKey),
            "deepseek-flash",
          ),
        ],
      ),
      agent(
        "openrouter",
        "OpenRouter",
        "openrouter.ai",
        Some(Help::Edit),
        &[account(
          "openrouter-main",
          "Main",
          Said::quiet("Key saved"),
          None,
          "anthropic/claude-sonnet-5.6",
        )],
      ),
      agent(
        "ollama",
        "Ollama in the studio",
        "192.168.1.20:11434",
        Some(Help::Edit),
        &[account(
          "ollama-main",
          "Main",
          Said::quiet("No key"),
          None,
          "qwen3-coder:30b",
        )],
      ),
    ];
    Self { agents }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let rows = self.agents.iter().map(|(heading, accounts)| {
      let accounts = accounts.iter().map(Kept::row);
      let agent = Column::new().child(heading.clone()).with_children(accounts);
      Keyed {
        key: heading.id.clone(),
        agent,
      }
    });
    let menus = self.agents.iter().flat_map(|(_, accounts)| accounts);
    Column::new()
      .child(card(rows))
      .with_children(menus.flat_map(Kept::menus))
  }
}

struct FirstStart {
  codex: Signal<(Said, Option<Help>)>,
  deepseek: Signal<(Said, Option<Help>)>,
  presses: [Arc<dyn Fn(Help) + Send + Sync>; 2],
}

impl Component for FirstStart {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let codex = ctx.signal((Said::trouble("Signed out"), Some(Help::SignIn)));
    let deepseek = ctx.signal((Said::quiet("No key yet"), Some(Help::AddKey)));
    let presses = [&codex, &deepseek].map(|state| -> Arc<dyn Fn(Help) + Send + Sync> {
      let state = state.clone();
      Arc::new(move |help| {
        if let Some(next) = after(help) {
          state.set(next);
        }
      })
    });
    Self {
      codex,
      deepseek,
      presses,
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let plan = Said::quiet("Max plan").under_the_pointer("ada@ferry-times.example");
    let [codex_press, deepseek_press] = self.presses.clone();
    let line = |id, agent, state: &Signal<(Said, Option<Help>)>, on_press| {
      let (said, helps) = state.get();
      AgentHeading {
        on_press,
        ..heading(id, agent, Some(said), helps)
      }
    };
    let lines = [
      heading("first-claude-code", "Claude Code", Some(plan), None),
      line("first-codex", "Codex", &self.codex, codex_press),
      line("first-deepseek", "DeepSeek", &self.deepseek, deepseek_press),
    ];
    first_start_card(lines.map(|agent| Keyed {
      key: agent.id.clone(),
      agent,
    }))
  }
}
