use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};

use simpleharness_link::agent::{Limit, Model};
use simpleharness_link::settings::{Account, AgentKind, deepseek};
use simpleharness_link::told;

use super::{NotGiven, Order, Seat};
use crate::agent::{AgentError, ModelDefault};
use crate::tools::log::hash;
use crate::tools::path::shortened;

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
    let changes = !same
      || order
        .effort
        .as_ref()
        .is_some_and(|wanted| Some(wanted) != self.effort.as_ref());
    let (choices, is_certain) = match self.models().await {
      Ok(Known::Listed(choices)) => (choices, true),
      Ok(Known::Documented(choices)) => (choices, false),
      Err(why) if order.is_stopped_by(&why) => return Err(why.into()),
      Err(_) => (Choices::unread(), false),
    };
    if let Some(find) = from_list {
      self.model = find(&choices.models).map(|own| own.id.clone());
    }
    let validate = validate && (is_certain || changes);
    let is_known = |id: &String| choices.models.iter().any(|own| own.id == *id);
    let choices = match !is_certain && same && !self.model.as_ref().is_some_and(is_known) {
      true => Choices::unread(),
      false => choices,
    };
    if validate && (model.is_some() || self.model.is_some() || effort.is_some()) {
      choices.select(self, label, model, effort.as_deref())?;
    }
    Ok(())
  }

  pub(super) fn is_held_by(&self, limit: &Limit) -> bool {
    let Some(limited_as) = &limit.model else { return true };
    let Some(id) = &self.model else { return false };
    let has_it = |name: &str| name.to_lowercase().contains(&limited_as.to_lowercase());
    let is_listed_so = |own: Model| has_it(&own.name) || own.limited_as.as_ref() == Some(limited_as);
    limit.ran_as.contains(id) || has_it(id) || self.listed().is_some_and(is_listed_so)
  }

  pub(super) fn knows_its_model(&self) -> bool {
    self.listed().is_some()
  }

  /// Only the list tells which model an alias such as `default` is, and asking for it can start a program.
  pub(super) async fn learns_its_model(&mut self) {
    let Ok(known) = self.models().await else { return };
    if self.model.is_none() {
      self.model = match ModelDefault::of(self.listing.as_ref().map(|list| &list.kind)) {
        Ok(ModelDefault::Known(id)) => Some(id.into()),
        Ok(ModelDefault::Listed(find)) => find(&known.choices().models).map(|own| own.id.clone()),
        Err(_) => None,
      };
    }
  }

  pub(super) fn surely_lacks_its_model(&self) -> bool {
    let models = self.listing.as_ref().and_then(|list| list.models());
    let is_listed = |id: &String| models.iter().flat_map(|all| all.iter()).any(|own| own.id == *id);
    models.as_ref().is_some_and(|all| !all.is_empty()) && !self.model.as_ref().is_none_or(is_listed)
  }

  fn listed(&self) -> Option<Model> {
    let models = self.listing.as_ref()?.models()?;
    models.iter().find(|own| Some(&own.id) == self.model.as_ref()).cloned()
  }

  pub(super) async fn models(&self) -> Result<Known, AgentError> {
    let result = self.agent.models().await;
    let listed = self
      .listing
      .as_ref()
      .and_then(|list| list.update(result.as_ref().ok().cloned()));
    match result {
      Ok(models) => Ok(Known::Listed(listed.unwrap_or_else(|| Choices::listed(models)))),
      Err(AgentError::ModelsUnsaid { documented, .. }) => Ok(Known::Documented(Choices::listed(documented))),
      Err(error) => Err(error),
    }
  }
}

pub(super) enum Known {
  Listed(Choices),
  /// The account may have others.
  Documented(Choices),
}

impl Known {
  pub(super) fn choices(self) -> Choices {
    match self {
      Self::Listed(choices) | Self::Documented(choices) => choices,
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
  fn models(&self) -> Option<Arc<[Model]>> {
    let choices = self.choices.lock().unwrap_or_else(PoisonError::into_inner);
    Some(choices.as_ref()?.models.clone())
  }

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

  fn unread() -> Self {
    Self {
      api: true,
      typed_effort: true,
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
          told!("helper.no_model", agent, model = shortened(id), models)
        };
        let missing = if private(id) {
          "such model".into()
        } else {
          format!("model `{}`", shortened(id))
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
            told!("helper.no_efforts", model = id, effort = shortened(effort))
          } else {
            told!(
              "helper.no_effort",
              model = id,
              effort = shortened(effort),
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
    if let Some(model) = model {
      seat.model = Some(model.into());
    }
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
  if text.contains(['\n', '\r']) || text.contains("://") || text.contains("[private]") || has_mail_address(text) {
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

fn has_mail_address(text: &str) -> bool {
  // Something can be stuck to its end, as in `me@example.org-old`.
  let is_end = |part: &str| {
    let end = part.split('-').next().unwrap_or_default();
    end.chars().count() > 1 && end.chars().all(char::is_alphabetic) || part.starts_with("xn--")
  };
  text.match_indices('@').any(|(at, _)| {
    let before = text[..at].chars().next_back();
    let after = &text[at + 1..];
    let domain = after
      .split(|c: char| !c.is_alphanumeric() && !matches!(c, '.' | '-'))
      .next()
      .unwrap_or_default();
    let parts: Vec<_> = domain.split('.').collect();
    before.is_some_and(|c| !c.is_whitespace() && !matches!(c, '/' | '(' | '`' | ','))
      && parts.windows(2).any(|two| !two[0].is_empty() && is_end(two[1]))
  })
}

pub(super) fn choice(field: &str, id: &str) -> String {
  if private(id) {
    format!("{field} id withheld")
  } else {
    format!("{field} `{id}`")
  }
}

#[derive(Default)]
pub(crate) struct Labels {
  pub bindings: Vec<Binding>,
}

pub(crate) struct Binding {
  pub scope: String,
  pub name: String,
  pub owner: String,
}

impl Labels {
  fn owner(&self, scope: &str, name: &str) -> Option<&str> {
    self
      .bindings
      .iter()
      .find(|row| row.scope == scope && row.name == name)
      .map(|row| row.owner.as_str())
  }

  pub(crate) fn reserve(&mut self, scope: &str, name: &str, owner: &str) {
    if !private(name) && self.owner(scope, name).is_none() {
      self.bindings.push(Binding {
        scope: scope.into(),
        name: name.into(),
        owner: owner.into(),
      });
    }
  }

  fn shown(&self, scope: &str, name: &str, owner: &str) -> Option<&str> {
    if let Some(row) = self
      .bindings
      .iter()
      .find(|row| row.scope == scope && row.owner == owner && row.name == name)
    {
      return Some(&row.name);
    }
    self
      .bindings
      .iter()
      .find(|row| row.scope == scope && row.owner == owner)
      .map(|row| row.name.as_str())
  }

  fn assign(&mut self, scope: &str, owner: &str, prefix: &str, digest: &str) {
    if self.bindings.iter().any(|row| row.scope == scope && row.owner == owner) {
      return;
    }
    let base = format!("{prefix} {}", &digest[..12]);
    let mut alias = base.clone();
    let mut suffix = 1;
    while self
      .bindings
      .iter()
      .any(|row| row.scope == scope && row.name.to_lowercase() == alias.to_lowercase())
    {
      suffix += 1;
      alias = format!("{base}-{suffix}");
    }
    self.reserve(scope, &alias, owner);
  }

  pub(crate) fn include(&mut self, accounts: &[Account]) {
    // Previously issued names win, then current literal names, then new aliases.
    for account in accounts {
      let agent = account.agent.name();
      let scope = hash(agent.as_bytes());
      self.reserve("", agent, &scope);
      self.reserve(&scope, &account.name, &account.id);
    }
    for account in accounts {
      let scope = hash(account.agent.name().as_bytes());
      self.assign("", &scope, "API", &scope);
      self.assign(&scope, &account.id, "Account", &hash(account.id.as_bytes()));
    }
  }

  pub(crate) fn agents(&self, accounts: &[Account]) -> Agents {
    let mut names = Vec::new();
    for account in accounts {
      let name = account.agent.name();
      if !names.iter().any(|(known, _)| known == name)
        && let Some(shown) = self.shown("", name, &hash(name.as_bytes()))
      {
        names.push((name.to_owned(), shown.to_owned()));
      }
    }
    Agents(names)
  }

  pub(crate) fn accounts<'a>(&self, accounts: &'a [Account], agent: &str) -> Vec<(&'a Account, String)> {
    let scope = hash(agent.as_bytes());
    accounts
      .iter()
      .filter(|a| a.agent.name() == agent)
      .filter_map(|a| self.shown(&scope, &a.name, &a.id).map(|name| (a, name.to_owned())))
      .collect()
  }

  pub(crate) fn matches(&self, account: &Account, name: &str) -> bool {
    if private(name) {
      return account.name == name;
    }
    self.owner(&hash(account.agent.name().as_bytes()), name) == Some(&account.id)
  }
}

pub(crate) fn agent_name(name: &str, alias: Option<&str>) -> String {
  match alias {
    Some(alias) => alias.into(),
    None if private(name) => format!("API {}", &hash(name.as_bytes())[..12]),
    None => name.into(),
  }
}

pub struct Agents(Vec<(String, String)>);

impl Agents {
  pub fn new(names: Vec<String>) -> Self {
    let mut labels = Labels::default();
    for name in &names {
      labels.reserve("", name, &hash(name.as_bytes()));
    }
    Self(
      names
        .into_iter()
        .map(|name| {
          let scope = hash(name.as_bytes());
          labels.assign("", &scope, "API", &scope);
          let shown = labels.shown("", &name, &scope).expect("just assigned").to_owned();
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
      .find(|(name, shown)| shown == given || (private(given) && name == given))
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
    for shown in [
      "GPT-6.3-Astra",
      "qwen3-8b@q4_k_m",
      "qwen3@v1.5",
      "qwen3-8b@q4_k_m.gguf",
      "Team@A",
      "@cf/meta/llama-3.1-8b",
    ] {
      assert!(!private(shown), "{shown}");
    }
    for hidden in [
      "person@example.org",
      "Work (first.last+tag@mail.example.org).",
      "a@b@example.org",
      "me@example.org-work",
      "me@example.org_old",
      "user:word@example.org:8080/v1",
      "person@xn--e1afmkfd.xn--p1ai",
      "person@192.0.2.80",
    ] {
      assert!(private(hidden), "{hidden}");
    }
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
    let named_accounts = |accounts: &[Account]| {
      let mut labels = Labels::default();
      labels.include(accounts);
      labels
        .accounts(accounts, "Codex")
        .into_iter()
        .map(|(_, name)| name)
        .collect::<Vec<_>>()
    };
    let original = named_accounts(std::slice::from_ref(&masked))[0].clone();
    assert!(!original.contains("example.org"));
    let literal = Account {
      id: "two".into(),
      name: original.clone(),
      ..masked.clone()
    };
    let mut accounts = [masked, literal];
    let alias = named_accounts(&accounts)[0].clone();
    assert_ne!(alias, original);
    accounts.reverse();
    let names = named_accounts(&accounts);
    assert_eq!(names[0], original);
    assert_eq!(names[1], alias);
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
