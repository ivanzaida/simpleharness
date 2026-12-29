pub mod group;
mod install;
pub mod line;
pub use install::Install;
pub mod remove;
pub mod stands;

use std::mem;
use std::sync::{Arc, Mutex};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Effect, Memo};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::settings::Change;
use simpleharness_ui::accounts::{Keyed, card};
use simpleharness_ui::controls::{main, switch};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::{heading, note, section, setting, settings};
use simpleharness_ui::theme::Space;

use self::group::{AgentGroup, NoAccount, NoAccountProps};
pub use self::remove::{RemoveAccount, RemoveAccountProps};
use self::stands::{Answers, Broken};
use crate::desk::Desk;
use crate::known::{Agent, Known, lock};
use crate::place::Dialog;
use crate::settings::choice::Choice;
use crate::settings::lines::Lines;

const ALL: Dimension = Dimension::Pct(100.0);

pub struct AgentsPage {
  desk: Desk,
  broken: Broken,
  lines: Lines,
}

impl Component for AgentsPage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    Answers::provide(ctx);
    keeps_the_versions_new(ctx, &desk);
    Self {
      broken: Broken::found(ctx, &desk),
      lines: Lines::provide(ctx),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let add = {
      let (dialogs, presses) = (self.desk.dialogs.clone(), self.desk.keys.presses());
      main(&words.t("common.add_account"))
        .icon("plus")
        .id("agents-add")
        .ref_element(self.lines.adds().clone())
        .on_click(presses.once("agents-add", move || dialogs.open(Dialog::AddAccount { agent: None })))
    };
    Column::new()
      .width(ALL)
      .spacing(Space::Xl)
      .child(heading(
        &words.t("agents.title"),
        &words.t("agents.note"),
        Some(add.into()),
      ))
      .child(ctx.mount::<Accounts>(()))
      .child(ctx.mount::<Delegation>(()))
  }

  fn on_mounted(&self) {
    self.broken.ask_again();
  }
}

fn keeps_the_versions_new(ctx: &mut Ctx, desk: &Desk) {
  let known = desk.known.clone();
  ctx.watch(desk.places.in_front(), move |is_in_front| {
    if *is_in_front {
      known.renew_installed();
    }
  });
  let known = desk.known.clone();
  let last = Mutex::new(known.update().get_untracked().versions);
  ctx.watch(desk.known.update(), move |update| {
    let before = mem::replace(&mut *lock(&last), update.versions);
    if before != update.versions {
      known.renew_installed();
    }
  });
  desk.known.renew_installed();
}

struct Accounts {
  agents: Memo<Vec<Agent>>,
  _leads_on: Effect,
}

impl Component for Accounts {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let known = desk.known.clone();
    let as_listed = move || {
      let accounts = known.agents().into_iter().flat_map(|agent| agent.accounts);
      accounts.map(|account| account.id).collect()
    };
    let leads_on = Lines::of(ctx).leads_on_after_removal(&desk, as_listed, |dialog| match dialog {
      Dialog::RemoveAccount { account } => Some(account),
      _ => None,
    });
    let known = desk.known.clone();
    Self {
      agents: ctx.memo(move || known.agents()),
      _leads_on: leads_on,
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let agents = self.agents.get();
    let accounts = agents.iter().flat_map(|agent| &agent.accounts);
    let note = NoteProps {
      accounts: accounts.map(|account| account.id.clone()).collect(),
    };
    let agents = agents.into_iter().map(|agent| {
      let key: Arc<str> = agent.kind.name().into();
      let agent = match agent.accounts.is_empty() {
        true => Element::component_keyed::<NoAccount>(key.clone(), NoAccountProps { agent: agent.kind }),
        false => Element::component_keyed::<AgentGroup>(key.clone(), agent),
      };
      Keyed { key, agent }
    });
    Column::new()
      .width(ALL)
      .spacing(Space::Sm)
      .child(card(agents))
      .child(Element::component_keyed::<Note>(note.accounts.join(" "), note))
  }
}

#[derive(Clone, PartialEq)]
struct NoteProps {
  accounts: Vec<String>,
}

struct Note {
  has_menu: Memo<bool>,
}

impl Component for Note {
  type Props = NoteProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (known, answers) = (Desk::of(ctx).known.clone(), Answers::of(ctx));
    let accounts = ctx.props::<NoteProps>().accounts.clone();
    Self {
      has_menu: ctx.memo(move || {
        // All are asked, for a memo follows only what its first run has read.
        let helps: Vec<_> = accounts.iter().map(|id| answers.what_helps(&known, id)).collect();
        helps.iter().any(Option::is_none)
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    note(&match self.has_menu.get() {
      true => words.t("agents.model_on_the_right"),
      false => words.t("agents.first_account_helps"),
    })
  }
}

struct Delegation {
  desk: Desk,
  is_on: Memo<bool>,
  turns: Choice<bool>,
}

impl Component for Delegation {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let settings = desk.known.settings().clone();
    Self {
      is_on: ctx.memo(move || settings.with(|settings| settings.general.delegation)),
      turns: Choice::of(&desk, "delegation"),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let name = words.t("agents.delegation.name");
    let turn = {
      let turns = self.turns.clone();
      let control = self.desk.keys.presses().control("delegation");
      switch(&name)
        .id("delegation")
        .on(self.turns.or(self.is_on.get()))
        .on_change(move |is_on| {
          if control.hears() {
            turns.choose(is_on, Change::Delegation(is_on), move |settings| {
              settings.general.delegation == is_on
            });
          }
        })
    };
    let setting = setting(&name, &words.t("agents.delegation.note"), turn);
    section(&words.t("agents.delegation.title"), None, settings([setting])).with_children(self.turns.refused(&words))
  }
}
