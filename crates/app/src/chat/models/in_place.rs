use std::collections::HashMap;
use std::mem;
use std::sync::{Arc, Mutex};

use simpleharness_link::agent::Model;
use simpleharness_link::messages::With;
use simpleharness_link::settings::Account;
use simpleharness_ui::menu::Handle;

use crate::chat::models::choice::{filled_by, is_meant, listed, names_not_listed};
use crate::known::{AtLimit, Known, Said, lock};

/// A newer list can come while somebody is about to press a line of the open menu, so none comes, goes or moves for it.
pub struct InPlace {
  known: Known,
  efforts: Handle,
  lists: Mutex<HashMap<String, List>>,
  hits: Mutex<Hits>,
}

#[derive(Clone)]
pub struct List {
  /// Those that are gone stay, and those that are new come last.
  pub models: Arc<[Model]>,
  begun_with: usize,
  newest: Arc<[Model]>,
}

#[derive(Default)]
struct Hits {
  query: String,
  /// By account and model. An account that is missing had not told its models yet.
  places: HashMap<String, HashMap<String, usize>>,
}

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

impl List {
  fn new(models: Arc<[Model]>) -> Self {
    Self {
      begun_with: models.len(),
      newest: models.clone(),
      models,
    }
  }

  pub fn begun(&self) -> &[Model] {
    &self.models[..self.begun_with]
  }

  fn renew(&mut self, newest: Arc<[Model]>) {
    let renewed = self.models.iter().map(|own| {
      let new = newest.iter().find(|new| new.id == own.id).unwrap_or(own);
      // With the first or the last of them a line below the models would come or go.
      let efforts = match new.efforts.is_empty() == own.efforts.is_empty() {
        true => new.efforts.clone(),
        false => own.efforts.clone(),
      };
      Model { efforts, ..new.clone() }
    });
    let is_new = |new: &&Model| self.models.iter().all(|own| own.id != new.id);
    self.models = renewed.chain(newest.iter().filter(is_new).cloned()).collect();
    self.newest = newest;
  }
}

impl InPlace {
  pub fn new(known: &Known, efforts: &Handle) -> Self {
    Self {
      known: known.clone(),
      efforts: efforts.clone(),
      lists: Mutex::default(),
      hits: Mutex::default(),
    }
  }

  pub fn forget(&self) {
    lock(&self.lists).clear();
    self.forget_found();
  }

  pub fn forget_found(&self) {
    *lock(&self.hits) = Hits::default();
  }

  pub fn list(&self, account: &str) -> Option<List> {
    let newest = listed(&self.known, account);
    let mut lists = lock(&self.lists);
    let Some(newest) = newest else {
      lists.remove(account);
      return None;
    };
    let own = lists
      .entry(account.to_owned())
      .or_insert_with(|| List::new(newest.clone()));
    if !Arc::ptr_eq(&own.newest, &newest) && !self.efforts.is_open() {
      own.renew(newest);
    }
    Some(own.clone())
  }

  pub fn name(&self, account: &str, model: &str) -> Option<String> {
    let list = self.list(account);
    let own = list.and_then(|list| Some(list.models.iter().find(|own| own.id == model)?.name.clone()));
    own.or_else(|| self.known.model_name(account, Some(model)))
  }

  pub fn default_model(&self, account: &Account) -> Option<String> {
    let first = || Some(self.list(&account.id)?.models.first()?.id.clone());
    account.model.clone().or_else(first)
  }

  pub fn filled(&self, with: With) -> With {
    filled_by(&self.known, with, |account| self.default_model(account))
  }

  pub fn ticked(&self, chosen: Option<&With>, account: &Account) -> With {
    let own = chosen.filter(|chosen| chosen.account == account.id).cloned();
    let begins = || With {
      account: account.id.clone(),
      model: None,
      effort: None,
    };
    self.filled(own.unwrap_or_else(begins))
  }

  /// What was found stays until another `query` comes. Only an account that tells its models for the first time adds to it.
  pub fn search(
    &self,
    groups: impl IntoIterator<Item = Vec<Account>>,
    chosen: Option<&With>,
    query: &str,
    of: impl Fn(&Account) -> String,
  ) -> Search {
    let mut hits = mem::take(&mut *lock(&self.hits));
    if hits.query != query || hits.places.values().all(HashMap::is_empty) {
      hits = Hits {
        query: query.to_owned(),
        places: HashMap::new(),
      };
    }
    let (mut found, mut told, mut is_asking) = (Vec::new(), Vec::new(), false);
    for accounts in groups {
      let mut of_group = Vec::new();
      for account in accounts {
        is_asking |= self.known.models(&account.id).get() == Said::Asking;
        let Some(list) = self.list(&account.id) else {
          continue;
        };
        let (of, before) = (of(&account), hits.places.get(&account.id));
        let ticked = self.ticked(chosen, &account).model;
        let mut beside = names_not_listed(&self.known, &account, list.begun(), ticked.as_deref());
        beside.retain(|name| list.models.iter().all(|model| model.id != *name));
        let listed = list.models.iter().map(|model| (&model.id, &model.name));
        let own = listed.chain(beside.iter().map(|name| (name, name)));
        let own = own.filter(|(id, name)| match before {
          Some(before) => before.contains_key(*id),
          None => is_meant(query, &format!("{name} {id} {of}")),
        });
        of_group.extend(own.map(|(id, name)| Found {
          limit: self.known.used_up(&account.id, Some(id)),
          model: id.clone(),
          name: name.clone(),
          account: account.clone(),
        }));
        told.push(account.id);
      }
      of_group.sort_by_key(|own| own.limit.is_some());
      found.extend(of_group);
    }
    let place = |own: &Found| hits.places.get(&own.account.id)?.get(&own.model).copied();
    found.sort_by_key(|own| place(own).unwrap_or(usize::MAX));

    hits.places = told.into_iter().map(|account| (account, HashMap::new())).collect();
    for (place, own) in found.iter().enumerate() {
      let of_account = hits.places.entry(own.account.id.clone()).or_default();
      of_account.insert(own.model.clone(), place);
    }
    *lock(&self.hits) = hits;
    Search { found, is_asking }
  }
}
