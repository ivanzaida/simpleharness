use lurq::core::Effect;
use simpleharness_link::chat::Begun;
use simpleharness_link::messages::With;
use simpleharness_link::settings::Account;
use simpleharness_link::told::{Told, Value};
use simpleharness_link::turn::{Ended, Failure, FailureKind};
use simpleharness_link::visible::written_out;
use simpleharness_ui::signals::set;

use crate::chat::models::choice::{filled, first};
use crate::known::{Connection, Known, OpenChat, Said};
use crate::story::{End, Key};

pub fn next(known: &Known, chat: &OpenChat, end: &End) -> Option<With> {
  let shown = chat.goes_with()?;
  let was_at_limit = matches!(
    &end.how,
    Ended::Failed(Failure {
      kind: FailureKind::AtLimit { .. },
      ..
    })
  );
  // What the person has chosen since then is not changed again.
  let is_same = shown.account == end.by.account;
  if was_at_limit && is_same && is_used_up(known, &shown) {
    return Some(free(known, &shown).unwrap_or(shown));
  }
  Some(shown)
}

/// The model that is used up, by the name that the limits have for it: what Claude Code takes by itself is "Default" in its
/// list and "Opus" in the limit.
pub fn met(known: &Known, end: &End) -> Option<String> {
  let Ended::Failed(Failure {
    kind: FailureKind::AtLimit { .. },
    told,
  }) = &end.how
  else {
    return None;
  };
  match told.key.as_str() {
    "agent.model_at_limit" => model_in(told),
    // It was saved before there were keys.
    "" => {
      let model = end.by.model.clone().or_else(|| first(known, &end.by.account));
      known.limit(&end.by.account, model.as_deref())?.model
    }
    _ => None,
  }
}

pub fn model_in(told: &Told) -> Option<String> {
  match told.values.get("model")? {
    Value::Text(model) => Some(model.clone()),
    Value::Number(_) | Value::Told(_) => None,
  }
}

pub fn is_used_up(known: &Known, with: &With) -> bool {
  let model = filled(known, with.clone()).model;
  known.used_up(&with.account, model.as_deref()).is_some()
}

fn free(known: &Known, before: &With) -> Option<With> {
  let (own, others) = own_and_others(known, before);
  first_free(known, before, own).or_else(|| first_free(known, before, others))
}

/// By its name, for the account of `before` can be gone.
pub fn free_of_its_agent(known: &Known, before: &With, agent: &str) -> Option<With> {
  let agents = known.agents().into_iter();
  let own = agents
    .filter(|own| own.kind.name() == agent)
    .flat_map(|own| own.accounts);
  first_free(known, before, all_behind(before, own.collect()))
}

fn own_and_others(known: &Known, before: &With) -> (Vec<Account>, Vec<Account>) {
  let (own, others): (Vec<_>, Vec<_>) = known
    .agents()
    .into_iter()
    .map(|agent| agent.accounts)
    .partition(|accounts| accounts.iter().any(|account| account.id == before.account));
  (all_behind(before, own.concat()), others.concat())
}

fn all_behind(before: &With, mut accounts: Vec<Account>) -> Vec<Account> {
  if let Some(at) = accounts.iter().position(|account| account.id == before.account) {
    accounts.rotate_left(at);
    accounts.remove(0);
  }
  accounts
}

fn first_free(known: &Known, before: &With, accounts: Vec<Account>) -> Option<With> {
  accounts.into_iter().find_map(|account| {
    if !matches!(known.standing(&account.id).get(), Said::Is(_)) {
      return None;
    }
    let with = known.with_account(before, &account.id);
    (!is_used_up(known, &with)).then_some(with)
  })
}

pub fn other(known: &Known, with: &With, before: &Begun) -> Option<String> {
  if with.account == before.account {
    return None;
  }
  let settings = known.settings().get();
  let account = settings.account(&with.account)?;
  let agent = account.agent.name();
  let other = if agent == before.agent { &account.name } else { agent };
  Some(written_out(other).into_owned())
}

#[derive(Default, PartialEq)]
pub struct IsTried(pub bool);

#[derive(Default)]
struct UntilOver(#[expect(dead_code, reason = "it watches as long as it is kept")] Option<Effect>);

pub fn tries(known: &Known, chat: &OpenChat, key: Key, with: &With) {
  if chat.goes_with().as_ref() != Some(with) {
    chat.chosen.set(Some(with.clone()));
  }
  // An earlier refusal would end this try before it begins.
  set(&chat.refused, None);
  let is_tried = chat.own::<IsTried>(key);
  is_tried.set(IsTried(true));
  // It is kept with the chat, for this line can be out of sight when a refusal comes and is closed. A runner that goes can
  // lose the turn it has begun, also before the window hears of it, and this end is the last one again.
  let until_over = {
    let (refused, connection) = (chat.refused.clone(), known.connection().clone());
    Effect::new(move || {
      let is_refused = refused.with(Option::is_some);
      let is_there = connection.with(|connection| *connection == Connection::There);
      if is_refused || !is_there {
        set(&is_tried, IsTried(false));
      }
    })
  };
  chat.own(key).set(UntilOver(Some(until_over)));
  chat.try_again();
}
