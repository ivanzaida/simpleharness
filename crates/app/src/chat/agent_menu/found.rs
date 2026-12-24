use std::collections::HashSet;

use simpleharness_link::messages::With;
use simpleharness_link::settings::Account;

use crate::chat::models::choice::{Limits, filled};
use crate::known::{AtLimit, Known, Said};

pub struct Found {
  pub account: Account,
  pub model: String,
  pub name: String,
  pub limit: Option<AtLimit>,
}

pub struct Search {
  pub found: Vec<Found>,
  pub is_asking: bool,
}

/// What an account has used up comes after what the others of its agent still have.
pub fn search(known: &Known, limits: &Limits, query: &str) -> Search {
  let query = query.to_lowercase();
  let words: Vec<&str> = query.split_whitespace().collect();
  let (mut found, mut is_asking) = (Vec::new(), false);
  for agent in known.agents() {
    let mut of_agent: Vec<Found> = Vec::new();
    for account in agent.accounts {
      let models = match known.models(&account.id).get() {
        Said::Is(models) => models,
        Said::Asking => {
          is_asking = true;
          continue;
        }
        Said::Refused(_) => continue,
      };
      let of = format!("{} {}", account.agent.name(), account.name);
      let is_meant = |own: &str| {
        let own = own.to_lowercase();
        words.iter().all(|word| own.contains(word))
      };
      let own = models
        .iter()
        .filter(|model| is_meant(&format!("{} {} {of}", model.name, model.id)));
      of_agent.extend(own.map(|model| Found {
        limit: limits.of(&account.id, Some(&model.id)),
        model: model.id.clone(),
        name: model.name.clone(),
        account: account.clone(),
      }));
    }
    of_agent.sort_by_key(|own| own.limit.is_some());
    found.extend(of_agent);
  }
  Search { found, is_asking }
}

/// `most` of them, without one whose name nobody knows yet.
pub fn used_last(known: &Known, most: usize) -> Vec<(Account, String, With)> {
  let settings = known.settings().get();
  let used = known.remembered().used.get();
  let mut seen: HashSet<(String, String)> = HashSet::new();
  let own = used.iter().filter_map(|with| {
    let account = settings.account(&with.account)?;
    let with = filled(known, with.clone());
    let model = with.model.clone()?;
    let is_new = seen.insert((account.id.clone(), model.clone()));
    let name = known.model_name(&account.id, Some(&model))?;
    is_new.then(|| (account.clone(), name, with))
  });
  own.take(most).collect()
}
