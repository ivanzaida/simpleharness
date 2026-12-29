use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::node::Element;
use lurq::ui::{Button, MenuItem};
use simpleharness_link::messages::Refusal;
use simpleharness_link::settings::Account;
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::agent_menu::{trouble, waiting};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, Line, item};
use simpleharness_ui::usage::Allowance;
use simpleharness_ui::words::in_one_line;

use crate::chat::models::choice::back;
use crate::desk::Desk;
use crate::known::{AtLimit, Known, Mend, Room, Said, SignInTo, SigningIn, too_old};

/// A program is looked for each time that is missing or too old: it is installed outside the app, and nobody tells it.
pub fn looks_again(known: &Known, account: &str) {
  let standing = known.standing(account).get_untracked();
  let of_the_program = |refusal: &Refusal| refusal.kind == FailureKind::NotInstalled || too_old(refusal).is_some();
  if standing.refusal().is_some_and(of_the_program) {
    known.ask_again(account);
  }
}

pub fn all_look_again(known: &Known) {
  for account in &known.settings().get_untracked().accounts {
    looks_again(known, &account.id);
  }
}

pub fn instead_of_models(ctx: &Ctx, desk: &Desk, menu: &Handle, account: &Account) -> Option<Element> {
  let (known, words, presses) = (&desk.known, Words::of(ctx), desk.keys.presses());
  let is_away = known.is_away();
  let to = SignInTo::Account(account.id.clone());
  let signing_in = known.sign_in_of(&to);
  if let Some(SigningIn { refused: None, .. }) = signing_in {
    let cancels = known.clone();
    let cancel = quiet(&words.t("common.cancel"))
      .id("cancel-sign-in")
      .disabled(is_away)
      .on_click(presses.once("cancel-sign-in", move || cancels.cancel(&to)));
    return Some(waiting(&words.t("common.waiting_for_browser"), [cancel]));
  }
  // A list alone proves nothing: Claude Code gives one while it is signed out, and many an API whatever its key is.
  let standing = known.standing(&account.id).get();
  if let Some(mend) = known.mends(&account.id) {
    let agent = in_one_line(account.agent.name());
    let refused = signing_in.and_then(|signing_in| signing_in.refused);
    let why = match (mend, refused) {
      (Mend::SignIn, Some(refusal)) => words.told(&refusal.told),
      (Mend::SignIn, None) => words.t("agent_menu.signed_out"),
      (Mend::ReplaceKey, _) => words.t_args("agent_menu.key_refused", [("agent", agent)]),
      (Mend::AddKey, _) => words.t("agent_menu.no_key"),
      (Mend::Install, _) => words.t_args("agent_menu.not_installed", [("agent", agent)]),
    };
    return Some(trouble(&why, [helps(&words, desk, menu, account, mend)]));
  }
  let models = known.models(&account.id).get();
  let too_old = standing.refusal().filter(|refusal| too_old(refusal).is_some()).cloned();
  match too_old.map_or(models, Said::Refused) {
    Said::Is(_) => None,
    Said::Asking => Some(waiting(&words.t("agent_menu.asking"), [])),
    Said::Refused(_) if standing == Said::Asking => Some(waiting(&words.t("agent_menu.asking"), [])),
    Said::Refused(refusal) => {
      let (known, id) = (known.clone(), account.id.clone());
      let again = quiet(&words.t("common.try_again"))
        .id("ask-again")
        .disabled(is_away)
        .on_click(presses.once("ask-again", move || known.ask_again(&id)));
      Some(trouble(&words.told(&refusal.told), [again]))
    }
  }
}

fn helps(words: &Words, desk: &Desk, menu: &Handle, account: &Account, mend: Mend) -> Button {
  let (id, label) = match mend {
    Mend::SignIn => ("sign-in", words.t("common.sign_in")),
    Mend::ReplaceKey => ("replace-key", words.t("common.replace_key")),
    Mend::AddKey => ("add-key", words.t("common.add_key")),
    Mend::Install => ("how-to-install", words.t("common.how_to_install")),
  };
  let (helps, menu, account) = (desk.clone(), menu.clone(), account.id.clone());
  quiet(&label)
    .id(id)
    .disabled(desk.known.is_away() && mend != Mend::Install)
    .on_click(desk.keys.presses().once(id, move || {
      if matches!(mend, Mend::ReplaceKey | Mend::AddKey | Mend::Install) {
        menu.close();
      }
      helps.help(&account, mend);
    }))
}

pub fn trouble_of(words: &Words, known: &Known, account: &str) -> Option<Arc<str>> {
  let says = match known.mends(account)? {
    Mend::SignIn => "agent_menu.account.signed_out",
    Mend::ReplaceKey => "agent_menu.account.key_refused",
    Mend::AddKey => "agent_menu.account.no_key",
    Mend::Install => "agent_menu.account.not_installed",
  };
  Some(words.t(says))
}

pub struct AccountLine {
  pub line: MenuItem,
  pub works: bool,
}

pub fn how_much(words: &Words, clock: &Clock, room: &Room) -> Arc<str> {
  match room {
    // Who has run out of money is at a limit without an end, and how much there is says more.
    Room::UsedUp {
      limit: AtLimit { until: None, .. },
      counts: Some(money @ Allowance::Balance(balance)),
    } if balance.left.is_little() => words.used_or_left(money),
    Room::UsedUp { limit, .. } => back(words, clock, limit),
    Room::BeyondThePlan(allowance) | Room::Within(allowance) => words.used_or_left(allowance),
  }
}

/// Without a model only what holds for the whole account is said.
pub fn account_line(ctx: &Ctx, desk: &Desk, account: &Account, model: Option<&str>) -> AccountLine {
  let words = Words::of(ctx);
  let line = item(&in_one_line(&account.name));
  if let Some(says) = trouble_of(&words, &desk.known, &account.id) {
    return AccountLine {
      line: line.trouble(&says),
      works: false,
    };
  }
  let line = match desk.known.room(&account.id, model) {
    Some(room) => {
      let line = line.detail(&how_much(&words, &desk.clock, &room));
      if matches!(room, Room::UsedUp { .. }) {
        line.quiet()
      } else {
        line
      }
    }
    None => line,
  };
  AccountLine { line, works: true }
}
