use std::sync::Arc;

use simpleharness_link::agent::Model;
use simpleharness_link::messages::With;
use simpleharness_link::settings::{Account, AgentKind, deepseek};
use simpleharness_link::turn::{Ended, Failure, FailureKind};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;

use crate::known::{AtLimit, Known, OpenChat, Said};
use crate::story::Says;

pub fn is_meant(query: &str, name: &str) -> bool {
  let (query, name) = (query.to_lowercase(), name.to_lowercase());
  query.split_whitespace().all(|word| name.contains(word))
}

pub fn listed(known: &Known, account: &str) -> Option<Arc<[Model]>> {
  match known.models(account).get() {
    Said::Is(models) => Some(models),
    Said::Asking | Said::Refused(_) => None,
  }
}

fn first(known: &Known, account: &str) -> Option<String> {
  listed(known, account)?.first().map(|model| model.id.clone())
}

pub fn default_model(known: &Known, account: &Account) -> Option<String> {
  account.model.clone().or_else(|| first(known, &account.id))
}

/// The effort of an account is only for the model of the account.
pub fn filled(known: &Known, with: With) -> With {
  let settings = known.settings().get();
  match settings.account(&with.account) {
    Some(account) if with.model.is_none() => With {
      model: default_model(known, account),
      effort: with.effort.or_else(|| account.effort.clone()),
      ..with
    },
    _ => with,
  }
}

pub fn ticked(known: &Known, chosen: Option<&With>, account: &Account) -> With {
  let own = chosen.filter(|chosen| chosen.account == account.id).cloned();
  let begins = || With {
    account: account.id.clone(),
    model: None,
    effort: None,
  };
  filled(known, own.unwrap_or_else(begins))
}

/// An API that lists no models has only names that somebody has typed, and what was chosen can have left the list since then.
pub fn names_not_listed(known: &Known, account: &Account, models: &[Model], ticked: Option<&str>) -> Vec<String> {
  let typed = known.remembered().typed.get();
  let (default, typed) = match models.is_empty() {
    true => (account.model.as_deref(), typed.get(&account.id)),
    false => (None, None),
  };
  let typed = typed.into_iter().flatten().map(String::as_str);
  let mut names: Vec<String> = Vec::new();
  for name in default.into_iter().chain(ticked).chain(typed) {
    if !names.iter().any(|own| own == name) && !models.iter().any(|model| model.id == name) {
      names.push(name.to_owned());
    }
  }
  names
}

pub fn has_typed_efforts(account: &Account) -> bool {
  matches!(account.agent, AgentKind::Api { .. }) && account.agent.name() != deepseek().name()
}

pub fn efforts(models: &[Model], model: Option<&str>) -> Vec<String> {
  let own = models.iter().find(|own| Some(&*own.id) == model);
  own.map(|own| own.efforts.clone()).unwrap_or_default()
}

pub fn with_model(known: &Known, account: &Account, before: &With, model: &str) -> With {
  let is_known = |effort: &String| {
    let Some(models) = listed(known, &account.id) else {
      return true;
    };
    let efforts = efforts(&models, Some(model));
    efforts.contains(effort) || (efforts.is_empty() && has_typed_efforts(account))
  };
  With {
    account: account.id.clone(),
    model: Some(model.to_owned()),
    effort: before.effort.clone().filter(is_known),
  }
}

/// What Claude Code takes by itself is "Default" in its list and "Opus" in the limit. That they are the same tells the end of
/// a turn, for the runner makes both of one error.
pub struct Limits<'k> {
  known: &'k Known,
  ended: Vec<Ran>,
}

struct Ran {
  account: String,
  model: Option<String>,
  until: Option<u64>,
}

impl<'k> Limits<'k> {
  pub fn new(known: &'k Known, chat: Option<&OpenChat>) -> Self {
    let ran = |says: &Says| match says {
      Says::End(end) => match &end.how {
        Ended::Failed(Failure {
          kind: FailureKind::AtLimit { until },
          ..
        }) => Some(Ran {
          account: end.by.account.clone(),
          model: end.by.model.clone(),
          until: *until,
        }),
        _ => None,
      },
      _ => None,
    };
    // Untracked, for an agent at work changes the lines with every word. A limit comes with news of its own.
    let ended = chat.map(|chat| {
      let lines = chat.lines.get_untracked();
      lines.iter().rev().filter_map(|line| ran(&line.says)).collect()
    });
    Self {
      known,
      ended: ended.unwrap_or_default(),
    }
  }

  pub fn of_account(&self, account: &str) -> Option<AtLimit> {
    self.known.limit(account, None)
  }

  pub fn of_model(&self, account: &str, model: &str) -> Option<AtLimit> {
    let named = self.known.limit(account, Some(model));
    named.or_else(|| self.of_the_first(account, model))
  }

  fn of_the_first(&self, account: &str, model: &str) -> Option<AtLimit> {
    let first = first(self.known, account).filter(|first| first == model)?;
    let has_run = |ran: &&Ran| ran.account == account && ran.model.as_ref().is_none_or(|own| *own == first);
    let limits = self.known.limits().get();
    let met = |ran: &Ran| {
      let met = limits
        .iter()
        .find(|limit| limit.account == account && limit.until == ran.until)?;
      self.known.limit(account, met.model.as_deref())
    };
    // The one that was met last can be over first, such as that of the whole account.
    self.ended.iter().filter(has_run).find_map(met)
  }
}

pub fn back(words: &Words, clock: &Clock, limit: &AtLimit) -> Arc<str> {
  match limit.until {
    Some(until) => words.back(until, clock.by_the_minute(), &clock.zone()),
    None => words.t("agent_menu.at_its_limit"),
  }
}
