use lurq::core::Effect;
use simpleharness_link::chat::Begun;
use simpleharness_link::messages::With;
use simpleharness_link::turn::{Ended, Failure, FailureKind};
use simpleharness_link::visible::written_out;
use simpleharness_ui::signals::set;

use crate::known::{AtLimit, Known, OpenChat, Said};
use crate::story::{End, Key};

/// `None` without any account.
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
  if was_at_limit && is_same && limit(known, &shown).is_some() {
    return Some(free(known, &shown).unwrap_or(shown));
  }
  Some(shown)
}

/// Without a model of its own an account takes the first of its list, and that alone can be used up.
pub fn limit(known: &Known, with: &With) -> Option<AtLimit> {
  let model = with.model.clone().or_else(|| known.model_name(&with.account, None));
  known.limit(&with.account, model.as_deref())
}

fn free(known: &Known, before: &With) -> Option<With> {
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
    limit(known, &with).is_none().then_some(with)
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
struct UntilRefused(#[expect(dead_code, reason = "it watches as long as it is kept")] Option<Effect>);

pub fn tries(chat: &OpenChat, key: Key, with: &With) {
  if chat.goes_with().as_ref() != Some(with) {
    chat.chosen.set(Some(with.clone()));
  }
  // An earlier refusal would end this try before it begins.
  set(&chat.refused, None);
  let is_tried = chat.own::<IsTried>(key);
  is_tried.set(IsTried(true));
  // It is kept with the chat: this line can be out of sight when the refusal comes and is closed.
  let until_refused = {
    let refused = chat.refused.clone();
    Effect::new(move || {
      if refused.with(Option::is_some) {
        set(&is_tried, IsTried(false));
      }
    })
  };
  chat.own(key).set(UntilRefused(Some(until_refused)));
  chat.try_again();
}
