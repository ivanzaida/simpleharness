use std::sync::Arc;

use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Row, Text};
use lurq::core::{Effect, Memo};
use lurq::ui::MenuItem;
use simpleharness_link::settings::Change;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{menu_button, quiet, symbol};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Line, Menu, item, menu};
use simpleharness_ui::page::setting;
use simpleharness_ui::words::agent_symbol;

use crate::chat::models::instead::{all_look_again, trouble_of};
use crate::desk::Desk;
use crate::place::{Page, Place};
use crate::settings::choice::{Choice, closes_without_a_runner, with_menu};

pub struct StartWith {
  desk: Desk,
  project: Option<String>,
  begins: Memo<Begins>,
  choice: Choice<Option<String>>,
  menu: Handle,
  _closes: Effect,
}

#[derive(Clone, PartialEq)]
struct Begins {
  accounts: Arc<[Named]>,
  general: Option<String>,
  own: Option<String>,
}

#[derive(Clone, PartialEq)]
struct Named {
  id: String,
  agent: String,
  name: String,
}

impl Named {
  fn says(&self, words: &Words) -> Arc<str> {
    words.t_args(
      "common.account_of_agent",
      [("agent", &self.agent), ("account", &self.name)],
    )
  }
}

impl StartWith {
  pub fn new(ctx: &mut Ctx, desk: &Desk, project: Option<String>) -> Self {
    let menu = Handle::new(ctx);
    let what = match &project {
      Some(project) => format!("start-with-of-{project}"),
      None => "start-with".to_owned(),
    };
    let begins = {
      let (known, project) = (desk.known.clone(), project.clone());
      ctx.memo(move || {
        let accounts = known.agents().into_iter().flat_map(|agent| agent.accounts);
        let accounts = accounts.map(|account| Named {
          agent: written_out(account.agent.name()).into_owned(),
          name: written_out(&account.name).into_owned(),
          id: account.id,
        });
        let settings = known.settings().get();
        let own = project.as_deref().and_then(|project| settings.project(project));
        let own = own.and_then(|own| settings.account(own.start_with.as_deref()?));
        Begins {
          accounts: accounts.collect(),
          general: settings.beginning("").account.map(|account| account.id.clone()),
          own: own.map(|account| account.id.clone()),
        }
      })
    };
    Self {
      desk: desk.clone(),
      project,
      begins,
      choice: Choice::of(desk, what),
      _closes: closes_without_a_runner(desk, &menu),
      menu,
    }
  }

  pub fn refused(&self, words: &Words) -> Option<Text> {
    self.choice.refused(words)
  }

  pub fn setting(&self, words: &Words) -> Row {
    let begins = self.begins.get();
    let title = words.t("general.start_with");
    if begins.accounts.is_empty() {
      let (places, presses) = (self.desk.places.clone(), self.desk.keys.presses());
      let add = quiet(&words.t("common.add_account"))
        .id("add-account")
        .on_click(presses.once("add-account", move || places.go(Place::Settings(Page::Agents))));
      return setting(&title, &words.t("general.no_account"), add);
    }
    let general = begins.general.as_deref();
    let (chosen, note) = match &self.project {
      None => (self.choice.or(begins.general.clone()), None),
      Some(_) => match self.choice.or(begins.own.clone()) {
        Some(own) => (Some(own), None),
        None => (None, begins.named(general)),
      },
    };
    let note = note.map(|now| words.t_args("general.now_account", [("agent", &now.agent), ("account", &now.name)]));
    let button = match begins.named(chosen.as_deref()) {
      Some(account) => account.says(words),
      None => words.t("general.same_as_general"),
    };
    let looks = {
      let (known, menu) = (self.desk.known.clone(), self.menu.clone());
      move |_| {
        if menu.is_open() {
          all_look_again(&known);
        }
      }
    };
    let button = self.menu.on(menu_button(&button)).on_click(looks).id("start-with");
    let menu = self.menu(words, &begins, chosen.as_deref());
    setting(&title, note.as_deref().unwrap_or(""), with_menu(&title, button, menu))
  }

  fn menu(&self, words: &Words, begins: &Begins, chosen: Option<&str>) -> Menu {
    let menu = menu(&self.menu)
      .id("start-with-menu")
      .placement(Placement::BottomEnd)
      .grows();
    if !self.menu.is_open() {
      return menu;
    }
    let menu = match self.project {
      None => menu,
      Some(_) => {
        let same = item(&words.t("general.same_as_general"))
          .icon("settings-2")
          .checked(chosen.is_none());
        let same = match begins.named(begins.general.as_deref()) {
          Some(general) => same.named(&general.says(words)),
          None => same,
        };
        menu.item(self.chooses(same, None).id("start-with-general")).separator()
      }
    };
    menu.lines(begins.accounts.iter().map(|account| {
      let line = match trouble_of(words, &self.desk.known, &account.id) {
        // The trouble stands where the name does otherwise.
        Some(trouble) => item(&account.says(words)).trouble(&trouble),
        None => item(&account.agent).named(&account.name),
      };
      let line = line
        .leading(symbol(agent_symbol(&account.agent)))
        .checked(chosen == Some(&account.id));
      self
        .chooses(line, Some(account.id.clone()))
        .id(format!("start-with-{}", account.id))
    }))
  }

  fn chooses(&self, item: MenuItem, account: Option<String>) -> MenuItem {
    let (choice, project) = (self.choice.clone(), self.project.clone());
    item.disabled(self.choice.is_busy()).on_select(move || {
      let (account, project) = (account.clone(), project.clone());
      let change = match project.clone() {
        None => Change::StartWith(account.clone()),
        Some(project) => Change::ProjectStartWith {
          project,
          account: account.clone(),
        },
      };
      choice.choose(account.clone(), change, move |settings| match &project {
        None => settings.general.start_with == account,
        Some(project) => settings
          .project(project)
          .is_none_or(|project| project.start_with == account),
      });
    })
  }
}

impl Begins {
  fn named(&self, id: Option<&str>) -> Option<&Named> {
    self.accounts.iter().find(|account| Some(account.id.as_str()) == id)
  }
}
