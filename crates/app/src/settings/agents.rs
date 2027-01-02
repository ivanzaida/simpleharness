pub mod group;
mod install;
mod install_there;
pub mod line;
pub use install::Install;
pub use install_there::InstallThere;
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
use simpleharness_ui::controls::{main, quiet, switch};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::{heading, note, section, setting, settings};
use simpleharness_ui::theme::Space;

use self::group::AgentGroup;
pub use self::remove::{RemoveAccount, RemoveAccountProps};
use self::stands::{Broken, what_helps};
use crate::computers::{Computers, key_on, mount_on};
use crate::desk::Desk;
use crate::known::{Agent, lock};
use crate::place::Dialog;
use crate::settings::choice::{Choice, with_refusal};
use crate::settings::lines::Lines;
use crate::settings::parts::{Part, dimmed};

const ALL: Dimension = Dimension::Pct(100.0);

pub struct AgentsPage {
  computers: Computers,
}

impl Component for AgentsPage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      computers: Computers::of_window(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, desks) = (Words::of(ctx), self.computers.all());
    let is_alone = desks.len() == 1;
    let title = (!is_alone).then(|| heading(&words.t("agents.title"), &words.t("agents.note"), None));
    let parts: Vec<_> = desks
      .iter()
      .map(|desk| mount_on::<OfComputer>(ctx, "accounts", desk, OfComputerProps { is_alone }))
      .collect();
    let delegation = mount_on::<Delegation>(ctx, "delegation", self.computers.here(), ());
    Column::new()
      .width(ALL)
      .spacing(Space::Xl)
      .with_children(title)
      .with_children(parts)
      .child(dimmed(delegation, !is_alone && self.computers.here().known.is_away()))
  }
}

#[derive(Clone, PartialEq)]
struct OfComputerProps {
  is_alone: bool,
}

struct OfComputer {
  desk: Desk,
  lines: Lines,
  part: Part,
}

impl Component for OfComputer {
  type Props = OfComputerProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    Self {
      lines: Lines::provide(ctx),
      part: Part::of(ctx, &desk),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OfComputerProps { is_alone } = *ctx.props::<OfComputerProps>();
    let (words, id) = (Words::of(ctx), key_on(&self.desk, "agents-add"));
    let (label, dialogs) = (words.t("common.add_account"), self.desk.dialogs.clone());
    let adds = move || dialogs.open(Dialog::AddAccount { agent: None });
    let adds = self.desk.keys.presses().once(&id, adds);
    let add = if is_alone { main(&label) } else { quiet(&label) };
    let add = add
      .icon("plus")
      .id(id)
      .ref_element(self.lines.adds().clone())
      .on_click(adds);
    let accounts = |ctx: &mut Ctx| ctx.mount_keyed::<Accounts>("accounts", ());
    if !is_alone {
      let waits = words.t("agents.shown_once_back");
      return self.part.section(ctx, &waits, Some(add), accounts);
    }
    let title = heading(&words.t("agents.title"), &words.t("agents.note"), Some(add.into()));
    Column::new()
      .width(ALL)
      .spacing(Space::Xl)
      .child(title)
      .child(accounts(ctx))
  }
}

/// What is said of a version can change with it, whoever is signed in.
fn hears_of_new_lists(ctx: &mut Ctx, desk: &Desk) {
  let known = desk.known.clone();
  let last = Mutex::new(known.update().get_untracked().versions);
  ctx.watch(desk.known.update(), move |update| {
    let before = mem::replace(&mut *lock(&last), update.versions);
    if before != update.versions {
      known.renew_all_but(&[]);
    }
  });
}

struct Accounts {
  agents: Memo<Vec<Agent>>,
  broken: Broken,
  _leads_on: Effect,
}

impl Component for Accounts {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    hears_of_new_lists(ctx, &desk);
    let broken = Broken::found_among_all(ctx, &desk);
    let known = desk.known.clone();
    let as_listed = move || {
      let accounts = known.agents().into_iter().flat_map(|agent| agent.accounts);
      accounts.map(|account| account.id).collect()
    };
    let leads_on = Lines::of(ctx).leads_on_after_removal(&desk, as_listed, |dialog| match dialog {
      Dialog::RemoveAccount { account } => Some(account.clone()),
      _ => None,
    });
    let known = desk.known.clone();
    Self {
      agents: ctx.memo(move || known.agents()),
      broken,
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
      Keyed {
        agent: Element::component_keyed::<AgentGroup>(key.clone(), agent),
        key,
      }
    });
    Column::new()
      .width(ALL)
      .spacing(Space::Sm)
      .child(card(agents))
      .child(Element::component_keyed::<Note>(note.accounts.join(" "), note))
  }

  fn on_mounted(&self) {
    self.broken.ask_again();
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
    let known = Desk::of(ctx).known.clone();
    let accounts = ctx.props::<NoteProps>().accounts.clone();
    Self {
      has_menu: ctx.memo(move || {
        // All are asked, for a memo follows only what its first run has read.
        let helps: Vec<_> = accounts.iter().map(|id| what_helps(&known, id)).collect();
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
    with_refusal(
      section(&words.t("agents.delegation.title"), None, settings([setting])),
      self.turns.refused(&words),
    )
  }
}
