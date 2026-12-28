use std::sync::Arc;

use lurq::app::ctx::{Ctx, Placement};
use lurq::app::events::MouseEvent;
use lurq::components::{Row, Text};
use lurq::core::{Effect, Memo};
use lurq::ui::{Button, MenuItem};
use simpleharness_link::settings::{AgentKind, Change};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{menu_button, quiet, symbol};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Line, Menu, choice, item, menu};
use simpleharness_ui::page::setting;
use simpleharness_ui::words::agent_symbol;

use crate::chat::models::instead::{all_look_again, trouble_of};
use crate::desk::Desk;
use crate::known::Known;
use crate::place::{Page, Place};
use crate::settings::choice::{Choice, closes_without_a_runner, with_menu};

pub struct StartWith {
  desk: Desk,
  project: Option<String>,
  begins: Memo<Begins>,
  choice: Choice<Pick>,
  menu: Handle,
  _closes: Effect,
}

#[derive(Clone, PartialEq)]
struct Begins {
  accounts: Arc<[Named]>,
  general: Option<String>,
  last: Option<String>,
  chosen: Pick,
}

#[derive(Clone, PartialEq)]
enum Pick {
  General,
  Last,
  Account(String),
}

#[derive(Clone, PartialEq)]
pub(super) struct Named {
  pub id: String,
  agent: String,
  name: String,
}

impl Named {
  pub fn all(known: &Known, wanted: impl Fn(&AgentKind) -> bool) -> Arc<[Self]> {
    let accounts = known.agents().into_iter().flat_map(|agent| agent.accounts);
    let accounts = accounts.filter(|account| wanted(&account.agent));
    let accounts = accounts.map(|account| Self {
      agent: written_out(account.agent.name()).into_owned(),
      name: written_out(&account.name).into_owned(),
      id: account.id,
    });
    accounts.collect()
  }

  pub fn says(&self, words: &Words) -> Arc<str> {
    words.t_args(
      "common.account_of_agent",
      [("agent", &self.agent), ("account", &self.name)],
    )
  }

  pub fn line(&self, words: &Words, known: &Known) -> MenuItem {
    let line = match trouble_of(words, known, &self.id) {
      // The trouble stands where the name does otherwise.
      Some(trouble) => item(&self.says(words)).trouble(&trouble),
      None => item(&self.agent).named(&self.name),
    };
    line.leading(symbol(agent_symbol(&self.agent)))
  }
}

pub(super) fn named<'a>(accounts: &'a [Named], id: Option<&str>) -> Option<&'a Named> {
  accounts.iter().find(|account| Some(account.id.as_str()) == id)
}

pub(super) fn looks_when_opened(known: &Known, menu: &Handle) -> impl Fn(MouseEvent) + Send + Sync + use<> {
  let (known, menu) = (known.clone(), menu.clone());
  move |_| {
    if menu.is_open() {
      all_look_again(&known);
    }
  }
}

pub(super) fn adds_account(desk: &Desk, words: &Words, id: &'static str) -> Button {
  let places = desk.places.clone();
  let goes = move || places.go(Place::Settings(Page::Agents));
  quiet(&words.t("common.add_account"))
    .id(id)
    .on_click(desk.keys.presses().once(id, goes))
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
        let accounts = Named::all(&known, |_| true);
        let settings = known.settings().get();
        let own = project.as_deref().and_then(|project| settings.project(project));
        let general = settings.beginning("").account.map(|account| account.id.clone());
        let (chosen, last) = match own {
          Some(own) => {
            let chosen = if own.start_with_last {
              Pick::Last
            } else {
              own
                .start_with
                .as_deref()
                .and_then(|id| settings.account(id))
                .map_or(Pick::General, |account| Pick::Account(account.id.clone()))
            };
            (chosen, &own.last)
          }
          None => {
            let chosen = if settings.general.start_with_last {
              Pick::Last
            } else {
              general.clone().map_or(Pick::General, Pick::Account)
            };
            (chosen, &settings.general.last)
          }
        };
        Begins {
          accounts,
          general,
          last: settings.last_account(last.as_ref()).map(|account| account.id.clone()),
          chosen,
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
      let add = adds_account(&self.desk, words, "add-account");
      return setting(&title, &words.t("general.no_account"), add);
    }
    let chosen = self.choice.or(begins.chosen.clone());
    let (button, note) = match &chosen {
      Pick::General => (
        words.t("general.same_as_general"),
        begins.named(begins.general.as_deref()),
      ),
      Pick::Last => (words.t("general.last"), begins.named(begins.last.as_deref())),
      Pick::Account(id) => (
        begins
          .named(Some(id))
          .map(|account| account.says(words))
          .unwrap_or_default(),
        None,
      ),
    };
    let note = note.map(|now| words.t_args("general.now_account", [("agent", &now.agent), ("account", &now.name)]));
    let looks = looks_when_opened(&self.desk.known, &self.menu);
    let button = self.menu.on(menu_button(&button)).on_click(looks).id("start-with");
    let menu = self.menu(words, &begins, &chosen);
    setting(&title, note.as_deref().unwrap_or(""), with_menu(&title, button, menu))
  }

  fn menu(&self, words: &Words, begins: &Begins, chosen: &Pick) -> Menu {
    let menu = menu(&self.menu)
      .id("start-with-menu")
      .placement(Placement::BottomEnd)
      .grows();
    if !self.menu.is_open() {
      return menu;
    }
    // On a line of its own the account is whole, and two of one agent are told apart only by it.
    let now = |symbol, name: &str, account: Option<&str>| {
      let who = begins.named(account).map(|account| account.says(words));
      choice(symbol, name, &who.unwrap_or_default())
    };
    let menu = match self.project {
      None => menu,
      Some(_) => {
        let same = words.t("general.same_as_general");
        let same = now("settings-2", &same, begins.general.as_deref()).checked(*chosen == Pick::General);
        menu.item(self.chooses(same, Pick::General).id("start-with-general"))
      }
    };
    let last = now("clock", &words.t("general.last"), begins.last.as_deref()).checked(*chosen == Pick::Last);
    let menu = menu
      .item(self.chooses(last, Pick::Last).id("start-with-last"))
      .separator();
    menu.lines(begins.accounts.iter().map(|account| {
      let line = account.line(words, &self.desk.known);
      let pick = Pick::Account(account.id.clone());
      self
        .chooses(line.checked(*chosen == pick), pick)
        .id(format!("start-with-{}", account.id))
    }))
  }

  fn chooses(&self, item: MenuItem, pick: Pick) -> MenuItem {
    let (choice, project) = (self.choice.clone(), self.project.clone());
    item.disabled(self.choice.is_busy()).on_select(move || {
      let (pick, project) = (pick.clone(), project.clone());
      let account = match &pick {
        Pick::Account(id) => Some(id.clone()),
        _ => None,
      };
      let change = match (&pick, project.clone()) {
        (Pick::Last, project) => Change::StartWithLast { project },
        (_, None) => Change::StartWith(account.clone()),
        (_, Some(project)) => Change::ProjectStartWith {
          project,
          account: account.clone(),
        },
      };
      choice.choose(pick.clone(), change, move |settings| {
        let (last, fixed) = match &project {
          None => (settings.general.start_with_last, &settings.general.start_with),
          Some(folder) => {
            let Some(own) = settings.project(folder) else {
              return true;
            };
            (own.start_with_last, &own.start_with)
          }
        };
        if last {
          pick == Pick::Last
        } else {
          pick != Pick::Last && *fixed == account
        }
      });
    })
  }
}

impl Begins {
  fn named(&self, id: Option<&str>) -> Option<&Named> {
    named(&self.accounts, id)
  }
}
