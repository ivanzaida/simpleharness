use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};

use simpleharness_link::agent::Model;
use simpleharness_link::settings::{Account, AgentKind, deepseek};
use simpleharness_link::told;

use super::{NotGiven, Order, Seat};
use crate::agent::ModelDefault;

impl Seat {
  pub(super) async fn choose(&mut self, order: &Order, label: &str) -> Result<(), NotGiven> {
    let model = order.model.as_deref();
    let same = model.is_none() || model == self.model.as_deref();
    let mut effort = order.effort.clone();
    if (order.helper.is_some() || order.account.is_some()) && same && effort.is_none() {
      effort.clone_from(&self.effort);
    }
    let validate = model.is_some()
      || effort.is_some()
      || order.account.is_some()
      || (self.model.is_some() && order.helper.is_some());
    let mut from_list = None;
    if self.model.is_none() && model.is_none() {
      match ModelDefault::of(self.listing.as_ref().map(|list| &list.kind)) {
        Ok(ModelDefault::Known(id)) => self.model = Some(id.into()),
        Ok(ModelDefault::Listed(find)) => from_list = Some(find),
        Err(why) if validate => return Err(why.into()),
        Err(_) => return Ok(()),
      }
    }
    if !validate && from_list.is_none() {
      return Ok(());
    }
    let choices = match self.models().await {
      Ok(choices) => choices,
      Err(_) if !validate => return Ok(()),
      Err(why) => return Err(why),
    };
    if let Some(find) = from_list {
      self.model = find(&choices.models).map(|own| own.id.clone());
    }
    if validate && (model.is_some() || self.model.is_some() || effort.is_some()) {
      choices.select(self, label, model, effort.as_deref())?;
    }
    Ok(())
  }

  pub(super) async fn models(&self) -> Result<Choices, NotGiven> {
    let result = self.agent.models().await;
    let Some(list) = &self.listing else {
      return result.map(Choices::listed).map_err(Into::into);
    };
    match result {
      Ok(models) => Ok(
        list
          .update(Some(models))
          .expect("a successful query has a list, even if empty"),
      ),
      Err(error) => {
        list.update(None);
        Err(error.into())
      }
    }
  }
}

const PAGE: usize = 32;
const MOST: usize = 3000;

#[derive(Default)]
pub struct Lists(Mutex<HashMap<String, Arc<Listing>>>);

pub struct Listing {
  kind: AgentKind,
  choices: Mutex<Option<Choices>>,
}

impl Lists {
  // A query keeps its own slot. Once forgotten, even a late reply can only fill that old slot.
  pub fn for_account(&self, account: &Account) -> Arc<Listing> {
    let mut lists = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(list) = lists.get(&account.id)
      && list.kind == account.agent
    {
      return list.clone();
    }
    let list = Arc::new(Listing {
      kind: account.agent.clone(),
      choices: Mutex::default(),
    });
    lists.insert(account.id.clone(), list.clone());
    list
  }

  pub fn forget(&self, id: &str) {
    self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
  }

  pub fn forget_api(&self, name: &str) {
    self
      .0
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .retain(|_, list| list.kind.name() != name);
  }

  pub fn get(&self, account: &Account) -> Option<Choices> {
    let lists = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    let list = lists.get(&account.id).filter(|list| list.kind == account.agent)?;
    list.choices.lock().unwrap_or_else(PoisonError::into_inner).clone()
  }
}

impl Listing {
  pub fn update(&self, models: Option<Vec<Model>>) -> Option<Choices> {
    let list = models.map(|models| Choices::new(&self.kind, models));
    *self.choices.lock().unwrap_or_else(PoisonError::into_inner) = list.clone();
    list
  }
}

#[derive(Clone, Default)]
pub struct Choices {
  models: Arc<[Model]>,
  api: bool,
  typed_effort: bool,
}

impl Choices {
  pub fn new(kind: &AgentKind, models: Vec<Model>) -> Self {
    let api = matches!(kind, AgentKind::Api { .. });
    Self {
      models: models.into(),
      api,
      typed_effort: api && kind.name() != deepseek().name(),
    }
  }

  pub(super) fn listed(models: Vec<Model>) -> Self {
    Self {
      models: models.into(),
      ..Self::default()
    }
  }

  fn line(&self, model: &Model) -> String {
    if private(&model.id) {
      return "(private model id omitted)".into();
    }
    let mut line = model.id.clone();
    if model.name != model.id && !private(&model.name) {
      line += &format!(" ({})", model.name);
    }
    let efforts: Vec<_> = model
      .efforts
      .iter()
      .map(String::as_str)
      .filter(|id| !private(id))
      .collect();
    if !efforts.is_empty() {
      line += &format!(" [{}]", efforts.join(","));
    } else if self.typed_effort && model.efforts.is_empty() {
      line += " [any]";
    }
    line
  }

  fn empty(&self) -> &'static str {
    if self.api {
      "No list. Give the exact API model and optional effort."
    } else {
      "No models available."
    }
  }

  pub(super) fn page(&self, agent: &str, account: Option<&str>, start: usize) -> String {
    if self.models.is_empty() {
      return self.empty().into();
    }
    let on = account.map_or(String::new(), |name| format!(" account `{name}`"));
    let mut rows = vec![format!(
      "{agent}{on} model ids and efforts ({} models):",
      self.models.len()
    )];
    for model in self.models.iter().skip(start).take(PAGE) {
      rows.push(self.line(model));
    }
    let next = start.saturating_add(PAGE);
    if next < self.models.len() {
      let account = account.map_or(String::new(), |name| format!(", account=`{name}`"));
      rows.push(format!(
        "For more, call helpers with models=`{agent}`{account} and offset={next}."
      ));
    }
    rows.join("\n")
  }

  fn accepts(&self, model: &Model, effort: &str) -> bool {
    (self.typed_effort && model.efforts.is_empty()) || model.efforts.iter().any(|own| own == effort)
  }

  pub(super) fn select(
    &self,
    seat: &mut Seat,
    agent: &str,
    model: Option<&str>,
    effort: Option<&str>,
  ) -> Result<(), NotGiven> {
    let id = model.or(seat.model.as_deref()).unwrap_or_default();
    if !self.models.is_empty() || !self.api {
      let Some(chosen) = self.models.iter().find(|own| own.id == id) else {
        let models = self
          .models
          .iter()
          .take(PAGE)
          .map(|own| own.id.as_str())
          .collect::<Vec<_>>()
          .join(", ");
        let to_person = if models.is_empty() {
          told!("helper.no_models", agent)
        } else {
          told!("helper.no_model", agent, model = id, models)
        };
        let missing = if private(id) {
          "such model".into()
        } else {
          format!("model `{id}`")
        };
        return Err(NotGiven {
          to_agent: format!(
            "{agent} has no {missing}. {}",
            self.page(agent, seat.account_name.as_deref(), 0)
          ),
          to_person,
        });
      };
      if let Some(effort) = effort {
        if !self.accepts(chosen, effort) {
          let why = if chosen.efforts.is_empty() {
            told!("helper.no_efforts", model = id, effort)
          } else {
            told!(
              "helper.no_effort",
              model = id,
              effort,
              efforts = chosen.efforts.join(", ")
            )
          };
          if private(&why.sentence) {
            return Err(NotGiven {
              to_agent: format!("The requested effort is unavailable. {}", self.line(chosen)),
              to_person: why,
            });
          }
          return Err(why.into());
        }
      } else if model.is_some() {
        seat.effort = seat.effort.take().filter(|old| self.accepts(chosen, old));
      }
    }
    seat.model = Some(id.to_owned());
    if let Some(effort) = effort {
      seat.effort = Some(effort.into());
    }
    Ok(())
  }
}

pub struct Named {
  pub name: String,
  pub choices: Option<Choices>,
}

pub(crate) fn private(text: &str) -> bool {
  if text.contains(['@', '\n', '\r']) || text.contains("://") || text.contains("[private]") {
    return true;
  }
  if !text.contains(['.', ':']) {
    return false;
  }
  text
    .split(|c: char| !c.is_ascii_hexdigit() && !matches!(c, '.' | ':' | '[' | ']'))
    .any(|word| {
      let word = word.trim_matches('.');
      word.parse::<SocketAddr>().is_ok() || word.trim_matches(['[', ']']).parse::<IpAddr>().is_ok()
    })
}

pub(super) fn choice(field: &str, id: &str) -> String {
  if private(id) {
    format!("{field} id withheld")
  } else {
    format!("{field} `{id}`")
  }
}

// Reserve literal names first, so even a user who names an account like an alias can select it.
fn label(kind: &str, name: &str, id: &str, reserved: &mut HashSet<String>) -> String {
  if !private(name) && name != "[private]" {
    return name.to_owned();
  }
  let hash = crate::tools::log::hash(id.as_bytes());
  let short = &hash[..12];
  let mut alias = format!("{kind} {short}");
  let mut suffix = 1;
  while !reserved.insert(alias.to_lowercase()) {
    suffix += 1;
    alias = format!("{kind} {short}-{suffix}");
  }
  alias
}

pub(crate) fn named_accounts<'a>(accounts: &'a [Account], agent: &str) -> Vec<(&'a Account, String)> {
  let own = accounts.iter().filter(|account| account.agent.name() == agent);
  let mut reserved = own.clone().map(|account| account.name.to_lowercase()).collect();
  own
    .map(|account| (account, label("Account", &account.name, &account.id, &mut reserved)))
    .collect()
}

pub(crate) fn agent_name(name: &str, alias: Option<&str>) -> String {
  // Old notices did not keep the alias.
  alias.map_or_else(|| label("API", name, name, &mut HashSet::new()), str::to_owned)
}

pub(super) struct Agents(Vec<(String, String)>);

impl Agents {
  pub(super) fn new(names: Vec<String>) -> Self {
    let mut reserved = names.iter().map(|name| name.to_lowercase()).collect();
    Self(
      names
        .into_iter()
        .map(|name| {
          let shown = label("API", &name, &name, &mut reserved);
          (name, shown)
        })
        .collect(),
    )
  }

  pub(super) fn names(&self) -> Vec<String> {
    self.0.iter().map(|(_, shown)| shown.clone()).collect()
  }

  pub(super) fn resolve(&self, given: &str) -> Result<&str, String> {
    self
      .0
      .iter()
      .find(|(name, shown)| name == given || shown == given)
      .map(|(name, _)| name.as_str())
      .ok_or_else(|| {
        if self.0.is_empty() {
          "No agent can be given work now. Do the task yourself.".into()
        } else {
          format!(
            "There is no such agent. `agent` has to be one of {}.",
            super::listed(&self.names())
          )
        }
      })
  }

  pub(super) fn alias(&self, agent: &str) -> Option<String> {
    let (_, shown) = self.0.iter().find(|(name, _)| name == agent)?;
    (shown != agent).then(|| shown.clone())
  }

  pub(super) fn shown(&self, agent: &str) -> String {
    agent_name(agent, self.alias(agent).as_deref())
  }
}

pub(super) fn names(accounts: Vec<Named>, include_single: bool) -> Vec<String> {
  if accounts.len() == 1 && !include_single {
    return Vec::new();
  }
  accounts.into_iter().map(|own| own.name).collect()
}

pub(super) fn describe(agents: &Agents, accounts: impl Fn(&str) -> Vec<Named>) -> String {
  let mut text = String::from(
    "Exact model id. For all names, ids and [efforts], call helpers with models set to the agent name and optionally account. First account is the default.\n",
  );
  let room = (MOST - text.len()) / agents.0.len().max(1);
  for (name, agent) in &agents.0 {
    let mut own = accounts(name);
    if own.is_empty() {
      own.push(Named {
        name: String::new(),
        choices: None,
      });
    }
    let several = own.len() > 1;
    let space = room / own.len();
    for account in own {
      let mut row = if several {
        format!("{agent} / `{}`: ", account.name)
      } else {
        format!("{agent}: ")
      };
      match account.choices {
        None => row += "not yet listed",
        Some(list) if list.models.is_empty() => row += list.empty(),
        Some(list) => {
          for model in list.models.iter() {
            let line = list.line(model);
            if row.len() + line.len() + 6 > space {
              row += "...";
              break;
            }
            row += &line;
            row += " ";
          }
        }
      }
      if row.len() < space {
        text += row.trim_end();
        text += "\n";
      }
    }
  }
  text
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn delegate_forgets_the_lists_of_an_api_even_if_an_old_query_finishes_late() {
    let lists = Lists::default();
    let api = |path: &str| AgentKind::Api {
      name: "Review".into(),
      address: format!("https://example.org/{path}").parse().unwrap(),
      images: false,
    };
    let mut account = Account {
      id: "one".into(),
      name: "One".into(),
      agent: api("v1"),
      key: None,
      model: None,
      effort: None,
    };
    let other = Account {
      id: "two".into(),
      ..account.clone()
    };
    let old = lists.for_account(&account);
    old.update(Some(vec![]));
    lists.for_account(&other).update(Some(vec![]));
    assert!(lists.get(&account).is_some());
    account.agent = api("v2");
    assert!(lists.get(&account).is_none());
    lists.forget_api("Review");
    assert!(lists.get(&other).is_none());
    let current = lists.for_account(&account);
    old.update(Some(vec![]));
    assert!(lists.get(&account).is_none());
    current.update(Some(vec![]));
    old.update(None);
    assert!(lists.get(&account).is_some());
  }

  #[test]
  fn delegate_resolves_private_agents_without_shadowing_literal_names() {
    let api = "https://example.org/";
    let first = Agents::new(vec![api.into()]);
    let literal = first.shown(api);
    let second = format!("{}-2", literal.to_lowercase());
    let agents = Agents::new(vec![
      api.into(),
      literal.clone(),
      second.clone(),
      "[2001:db8::1]:8080".into(),
    ]);
    assert_ne!(agents.shown(api), literal);
    assert_ne!(agents.shown(api).to_lowercase(), second);
    assert_eq!(agents.resolve(&second).unwrap(), second);
    assert_eq!(agents.resolve(&literal).unwrap(), literal);
    for actual in [api, "[2001:db8::1]:8080"] {
      let alias = agents.shown(actual);
      assert_ne!(alias, actual);
      assert_eq!(agents.resolve(&alias).unwrap(), actual);
    }
    assert!(private("Review (127.0.0.1:8080)"));
    assert!(private("192.0.2.80"));
    assert!(private("2001:db8::1"));
    assert!(!private("GPT-6.3-Astra"));
  }

  #[test]
  fn delegate_reserves_literal_account_names_before_assigning_private_aliases() {
    let masked = Account {
      id: "one".into(),
      name: "https://example.org".into(),
      agent: AgentKind::Codex { own_folder: true },
      key: None,
      model: None,
      effort: None,
    };
    let original = named_accounts(std::slice::from_ref(&masked), "Codex")[0].1.clone();
    assert!(!original.contains("example.org"));
    let literal = Account {
      id: "two".into(),
      name: original.clone(),
      ..masked.clone()
    };
    let mut accounts = [masked, literal];
    let alias = named_accounts(&accounts, "Codex")[0].1.clone();
    assert_ne!(alias, original);
    accounts.reverse();
    let names = named_accounts(&accounts, "Codex");
    assert_eq!(names[0].1, original);
    assert_eq!(names[1].1, alias);
  }

  #[test]
  fn delegate_bounds_its_description_and_lists_the_rest_in_pages() {
    let models = (0..100)
      .map(|n| Model {
        id: format!("id-{n}"),
        name: format!("Model {n}"),
        efforts: vec!["low".into(), "high".into()],
        context_window: None,
        limited_as: None,
        sees_pictures: None,
      })
      .collect();
    let list = Choices::listed(models);
    let agents = Agents::new(vec!["One".into(), "Two".into()]);
    let text = describe(&agents, |_| {
      vec![Named {
        name: "Private".into(),
        choices: Some(list.clone()),
      }]
    });
    assert!(text.len() <= MOST && text.contains("helpers") && text.contains("..."));
    assert!(!text.contains("Private"));
    let many = describe(&agents, |_| {
      ["Main", "Work"]
        .map(|name| Named {
          name: name.into(),
          choices: Some(list.clone()),
        })
        .into()
    });
    assert!(many.len() <= MOST && many.contains("Work"));
    assert!(text.contains("One: id-0") && text.contains("Two: id-0") && !text.contains("id-99"));
    assert!(list.page("Two", None, 0).ends_with("offset=32."));
    let last = list.page("Two", None, 96);
    assert!(last.contains("id-99 (Model 99) [low,high]") && !last.contains("offset="));
  }
}
