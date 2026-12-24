use lurq::core::Effect;
use simpleharness_link::agent::Limit;
use simpleharness_link::chat::Begun;
use simpleharness_link::messages::With;
use simpleharness_link::told::Value;
use simpleharness_link::turn::{Ended, Failure, FailureKind};
use simpleharness_link::visible::written_out;
use simpleharness_ui::signals::set;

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
  if was_at_limit && is_same && is_used_up(known, &shown, end) {
    return Some(free(known, &shown, end).unwrap_or(shown));
  }
  Some(shown)
}

/// The model that is used up, by the name that the limits have for it: what Claude Code takes by itself is "Default" in its
/// list and "Opus" in the limit.
pub fn met(known: &Known, end: &End) -> Option<String> {
  let Ended::Failed(Failure {
    kind: FailureKind::AtLimit { until },
    told,
  }) = &end.how
  else {
    return None;
  };
  match told.key.as_str() {
    "agent.model_at_limit" => match told.values.get("model")? {
      Value::Text(model) => Some(model.clone()),
      Value::Number(_) | Value::Told(_) => None,
    },
    // It was saved before there were keys. The time is the same, for the runner makes the limit and the end of one error.
    "" => with_the_time(known, end, *until)?.model,
    _ => None,
  }
}

fn with_the_time(known: &Known, end: &End, until: Option<u64>) -> Option<Limit> {
  let account = &end.by.account;
  let limits = known.limits().get();
  let same = limits
    .iter()
    .filter(|limit| limit.account == *account && limit.until == until);
  // Those of two models can be over at the same time, and the runner puts the newest last.
  let named = known.limit(account, ran_with(known, &end.by).as_deref());
  let is_named = |limit: &&Limit| named.as_ref().is_some_and(|named| named.model == limit.model);
  same.max_by_key(is_named).cloned()
}

fn is_used_up(known: &Known, with: &With, end: &End) -> bool {
  let own = || {
    let settings = known.settings().get();
    settings.account(&with.account)?.model.clone()
  };
  let model = with.model.clone().or_else(own);
  let model = model.or_else(|| by_itself(known, &with.account));
  let is_at_limit = |model: Option<&str>| known.limit(&with.account, model).is_some();
  let is_that_of_the_end = || {
    let met = met(known, end).filter(|_| model == ran_with(known, &end.by));
    met.is_some_and(|met| is_at_limit(Some(&met)))
  };
  is_at_limit(model.as_deref()) || is_that_of_the_end()
}

fn ran_with(known: &Known, by: &Begun) -> Option<String> {
  by.model.clone().or_else(|| by_itself(known, &by.account))
}

fn by_itself(known: &Known, account: &str) -> Option<String> {
  match known.models(account).get() {
    Said::Is(models) => Some(models.first()?.id.clone()),
    Said::Asking | Said::Refused(_) => None,
  }
}

fn free(known: &Known, before: &With, end: &End) -> Option<With> {
  let (own, others): (Vec<_>, Vec<_>) = known
    .agents()
    .into_iter()
    .map(|agent| agent.accounts)
    .partition(|accounts| accounts.iter().any(|account| account.id == before.account));
  let mut own = own.concat();
  if let Some(at) = own.iter().position(|account| account.id == before.account) {
    own.rotate_left(at);
  }
  own.into_iter().skip(1).chain(others.concat()).find_map(|account| {
    if !matches!(known.standing(&account.id).get(), Said::Is(_)) {
      return None;
    }
    let with = known.with_account(before, &account.id);
    (!is_used_up(known, &with, end)).then_some(with)
  })
}

pub fn label(known: &Known, with: &With, before: &Begun) -> Option<String> {
  if with.account == before.account {
    return None;
  }
  let settings = known.settings().get();
  let account = settings.account(&with.account)?;
  let agent = account.agent.name();
  let other = if agent == before.agent { &account.name } else { agent };
  Some(format!("Try again with {}", written_out(other)))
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
