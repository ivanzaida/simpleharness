use std::collections::HashSet;

use simpleharness_link::messages::With;
use simpleharness_link::settings::Account;

use crate::chat::models::in_place::InPlace;
use crate::known::Known;

pub fn used_last(known: &Known, in_place: &InPlace, most: usize) -> Vec<(Account, String, With)> {
  let settings = known.settings().get();
  let used = known.remembered().used.get();
  let mut seen: HashSet<(String, String)> = HashSet::new();
  let own = used.iter().filter_map(|with| {
    let account = settings.account(&with.account)?;
    let with = in_place.filled(with.clone());
    // What the agent takes by itself is not known before the account has told its models.
    let model = with.model.clone()?;
    let is_new = seen.insert((account.id.clone(), model.clone()));
    let name = in_place.name(&account.id, &model)?;
    is_new.then(|| (account.clone(), name, with))
  });
  own.take(most).collect()
}
