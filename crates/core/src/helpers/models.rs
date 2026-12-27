use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use simpleharness_link::agent::Model;
use simpleharness_link::settings::{Account, AgentKind, deepseek};

use super::Seat;

const PAGE: usize = 32;
const MOST: usize = 3000;

#[derive(Default)]
pub struct Lists(Mutex<HashMap<String, Choices>>);

impl Lists {
  pub fn update(&self, account: &Account, models: Option<&[Model]>) -> Option<Choices> {
    let Some(models) = models else {
      self.forget(&account.id);
      return None;
    };
    let list = Choices::new(&account.agent, models.to_vec());
    self
      .0
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .insert(account.id.clone(), list.clone());
    Some(list)
  }

  pub fn forget(&self, id: &str) {
    self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
  }

  pub fn get(&self, account: &Account) -> Option<Choices> {
    self
      .0
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .get(&account.id)
      .cloned()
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
    let mut line = model.id.clone();
    if model.name != model.id {
      line += &format!(" ({})", model.name);
    }
    if !model.efforts.is_empty() {
      line += &format!(" [{}]", model.efforts.join(","));
    } else if self.typed_effort {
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

  pub(super) fn page(&self, agent: &str, start: usize) -> String {
    if self.models.is_empty() {
      return self.empty().into();
    }
    let mut rows = vec![format!("{agent} model ids and efforts ({} models):", self.models.len())];
    for model in self.models.iter().skip(start).take(PAGE) {
      rows.push(self.line(model));
    }
    let next = start.saturating_add(PAGE);
    if next < self.models.len() {
      rows.push(format!(
        "For more, call helpers with models=`{agent}` and offset={next}."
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
  ) -> Result<(), String> {
    let id = model.or(seat.model.as_deref());
    let chosen = match id {
      Some(id) => self.models.iter().find(|own| own.id == id),
      None => self.models.first(),
    };
    if self.models.is_empty() && self.api {
      if id.is_none() {
        return Err("Give the API model id with `model`.".into());
      }
    } else {
      let Some(chosen) = chosen else {
        return Err(format!(
          "{} has no model `{}`. {}",
          agent,
          id.unwrap_or_default(),
          self.page(agent, 0)
        ));
      };
      if let Some(effort) = effort {
        if !self.accepts(chosen, effort) {
          let available = if chosen.efforts.is_empty() {
            "none (omit effort)".into()
          } else {
            chosen.efforts.join(", ")
          };
          return Err(format!(
            "Model `{}` has no effort `{effort}`. Available efforts: {available}.",
            chosen.id
          ));
        }
      } else if model.is_some() {
        seat.effort = seat.effort.take().filter(|old| self.accepts(chosen, old));
      }
    }
    seat.model = id.map(str::to_owned).or_else(|| chosen.map(|model| model.id.clone()));
    if let Some(effort) = effort {
      seat.effort = Some(effort.into());
    }
    Ok(())
  }
}

pub(crate) fn describe(agents: &[String], known: impl Fn(&str) -> Option<Choices>) -> String {
  let mut text = String::from(
    "Exact model id. For all or unknown ids and [efforts], call helpers with models set to the agent name.\n",
  );
  let room = (MOST - text.len()) / agents.len().max(1);
  for agent in agents {
    let mut row = format!("{agent}: ");
    match known(agent) {
      None => row += "not yet listed",
      Some(list) if list.models.is_empty() => row += list.empty(),
      Some(list) => {
        for model in list.models.iter() {
          let line = list.line(model);
          if row.len() + line.len() + 6 > room {
            row += "...";
            break;
          }
          row += &line;
          row += " ";
        }
      }
    }
    if row.len() < room {
      text += row.trim_end();
      text += "\n";
    }
  }
  text
}

#[cfg(test)]
mod tests {
  use super::*;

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
    let agents = ["One".into(), "Two".into()];
    let text = describe(&agents, |_| Some(list.clone()));
    assert!(text.len() <= MOST && text.contains("helpers") && text.contains("..."));
    assert!(text.contains("One: id-0") && text.contains("Two: id-0") && !text.contains("id-99"));
    assert!(list.page("Two", 0).ends_with("offset=32."));
    let last = list.page("Two", 96);
    assert!(last.contains("id-99 (Model 99) [low,high]") && !last.contains("offset="));
  }
}
