use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::settings::{Change, NewAccount, Typed, deepseek};
use simpleharness_link::turn::FailureKind;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{field, main, secret, working};
use simpleharness_ui::dialog::{NARROW, buttons, dialog, refused};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::come_and_go;
use simpleharness_ui::theme::Space;

use super::attempt::{At, Attempt, Stand, Wrong, add_with_key, stands};
use super::{cancel, on_enter};
use crate::computers::names;
use crate::desk::Desk;
use crate::known::Known;
use crate::place::Opened;

pub const NOTE: &str = match cfg!(target_os = "macos") {
  true => "accounts.key_note_on_a_mac",
  false => "accounts.key_note",
};
const REPLACE_NOTE: &str = match cfg!(target_os = "macos") {
  true => "accounts.key_replace_note_on_a_mac",
  false => "accounts.key_replace_note",
};

#[derive(Clone, PartialEq)]
pub struct KeyOfProps {
  pub opened: Opened,
  /// `None` for the first key of DeepSeek, which has no account yet.
  pub account: Option<String>,
}

pub struct KeyOf(Arc<Inner>);

struct Inner {
  desk: Desk,
  opened: Opened,
  of: Of,
  key: Signal<String>,
  attempt: Attempt,
}

/// As it was at first: a key that is refused has taken the place of the old one, and the account then has one.
#[derive(Clone)]
enum Of {
  NewAccount,
  Account {
    id: String,
    agent: String,
    name: String,
    had_key: bool,
  },
  Gone {
    id: String,
  },
}

impl Of {
  fn read(known: &Known, account: Option<String>) -> Self {
    let Some(id) = account else {
      return Self::NewAccount;
    };
    let settings = known.settings().get_untracked();
    match settings.account(&id) {
      Some(account) => Self::Account {
        agent: account.agent.name().to_owned(),
        name: account.name.clone(),
        had_key: account.key.is_some(),
        id,
      },
      None => Self::Gone { id },
    }
  }

  fn had_key(&self) -> bool {
    matches!(self, Self::Account { had_key: true, .. })
  }

  fn label(&self, words: &Words) -> Arc<str> {
    let shown = |name: &str| written_out(name).into_owned();
    match self {
      Self::NewAccount => words.t_args("accounts.key_of_agent", [("agent", deepseek().name())]),
      Self::Account {
        agent, name, had_key, ..
      } => {
        let names = [("agent", shown(agent)), ("account", shown(name))];
        match had_key {
          true => words.t_args("accounts.new_key_of_account", names),
          false => words.t_args("accounts.key_of_account", names),
        }
      }
      Self::Gone { .. } => words.t("accounts.key"),
    }
  }
}

impl Component for KeyOf {
  type Props = KeyOfProps;

  fn create(ctx: &mut Ctx) -> Self {
    let KeyOfProps { opened, account } = ctx.props::<KeyOfProps>().clone();
    let desk = Desk::of(ctx);
    Self(Arc::new(Inner {
      of: Of::read(&desk.known, account),
      desk,
      opened,
      key: Signal::new(String::new()),
      attempt: Attempt::default(),
    }))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Self(inner) = self;
    let words = Words::of(ctx);
    let (stand, label) = (inner.attempt.stand(), inner.of.label(&words));
    let title = |here, there| names::title(&words, &inner.desk, here, there);
    let (title, note) = match inner.of.had_key() {
      true => (
        title("common.replace_key", "computers.dialogs.replace_key"),
        words.t(REPLACE_NOTE),
      ),
      false => (title("common.add_key", "computers.dialogs.add_key"), words.t(NOTE)),
    };
    let key = {
      let inner = inner.clone();
      secret(&label, &inner.key).on_input(move |typed| inner.attempt.hears(At::Key, typed))
    };
    let key = field(&label, key.id("key"));
    inner.attempt.leads(ctx);
    let (at_key, below) = match stand.wrong().first() {
      Some(wrong) if wrong.at() == Some(At::Key) => (Some(wrong), None),
      wrong => (None, wrong),
    };
    let key = inner.attempt.placed(
      At::Key,
      match at_key {
        Some(wrong) => key.error(&wrong.says(&words)),
        None => key.description(&note),
      },
    );
    let was_asked = stand.wrong().iter().any(Wrong::was_asked_of_the_runner);
    let button = match stand == Stand::Going {
      true => working(main(&words.t("accounts.checking"))),
      false if was_asked => main(&words.t("common.try_again")),
      false => main(&title),
    };
    let saves = {
      let words = words.clone();
      move |inner: &Arc<Inner>| inner.saves(&words)
    };
    on_enter(&inner.opened, inner, saves.clone());
    let button = {
      let saving = inner.clone();
      let saves = inner.desk.keys.presses().once("key-save", move || saves(&saving));
      button
        .id("key-save")
        .disabled(stand != Stand::Going && inner.desk.known.is_away())
        .on_click(saves)
    };
    dialog(ctx, &inner.opened, &title)
      .id("key-of")
      .width(NARROW)
      .child(come_and_go("body").gap(Space::Lg).row("key", key).row_if(
        "refused",
        below.map(|wrong| refused(&wrong.says(&words)).id("key-refused")),
      ))
      .footer(buttons([
        cancel("key-cancel", &words, &inner.desk, &inner.opened),
        button,
      ]))
  }
}

impl Inner {
  fn saves(&self, words: &Words) {
    let Self {
      desk,
      opened,
      of,
      key,
      attempt,
    } = self;
    if attempt.is_going() || desk.known.is_away() {
      return;
    }
    let key = key.with_untracked(|key| key.trim().to_owned());
    if key.is_empty() {
      attempt.is_wrong(vec![Wrong::KeyMissing]);
      return;
    }
    let (key, known) = (Typed::new(key), desk.known.clone());
    match of.clone() {
      Of::NewAccount => {
        let agents = known.agents().into_iter().map(|agent| agent.kind);
        let agent = agents.into_iter().find(|kind| kind.name() == deepseek().name());
        let account = NewAccount {
          name: words.t("accounts.main").to_string(),
          agent: agent.unwrap_or_else(deepseek),
          key: Some(key),
          model: None,
          effort: None,
        };
        let adds = add_with_key(known, account);
        attempt.begin(desk, opened, adds, |trying| trying.keep());
      }
      Of::Account { id, agent, had_key, .. } => {
        let replaces = replace(known, id, key, agent, had_key);
        attempt.begin(desk, opened, replaces, |()| {});
      }
      Of::Gone { id } => {
        let replaces = replace(known, id, key, String::new(), false);
        attempt.begin(desk, opened, replaces, |()| {});
      }
    }
  }
}

async fn replace(known: Known, account: String, key: Typed, agent: String, had_key: bool) -> Result<(), Wrong> {
  let change = Change::AccountKey {
    account: account.clone(),
    key: Some(key),
  };
  let changed = known.ask(Ask::Change(change)).await;
  changed.map_err(|Refusal { told, .. }| Wrong::Refused { why: told })?;
  let stands = stands(&known, &account).await;
  stands.map_err(|Refusal { kind, told }| match (kind, had_key) {
    (FailureKind::KeyRefused, true) => Wrong::KeyRefusedAndOldOneGone { agent },
    (FailureKind::KeyRefused, false) => Wrong::KeyRefused { agent },
    (_, true) => Wrong::KeyReplacedButNotTried { why: told },
    (_, false) => Wrong::KeySavedButNotTried { why: told },
  })
}
