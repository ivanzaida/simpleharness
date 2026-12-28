use serde_json::{Value, json};
use simpleharness_link::told;
use simpleharness_link::told::Told;

use super::not_kept_from_writing;
use crate::agent::{AgentError, Model, Turn};

/// Every model of 0.164.0 has it, `null` where there is no such tool. So a list without it comes from a Codex that
/// decides this in another way.
const PATCH_TOOL: &str = "apply_patch_tool_type";

/// Not a way to think longer but to work with sub-agents, which we turn off.
const WITH_HELPERS: &str = "ultra";

pub struct Catalogue {
  pub list: Value,
  entries: Vec<Entry>,
}

pub struct Entry {
  pub model: Model,
  pub instructions: Option<String>,
  listed: bool,
  with_key: bool,
  priority: i64,
}

impl Catalogue {
  /// Anything it does not know is an error: Codex would keep its patch tool.
  pub fn read(said: &str) -> Result<Self, AgentError> {
    without_own_tools(said).map_err(not_kept_from_writing)
  }

  pub fn offered(&self, with_key: bool) -> Vec<Model> {
    let offered = self.usable(with_key).into_iter().filter(|entry| entry.listed);
    offered.map(|entry| entry.model.clone()).collect()
  }

  /// Codex itself would make up an entry for an unknown model, send any word as an effort, and leave out pictures.
  pub fn choose(&self, turn: &mut Turn, with_key: bool) -> Result<&Entry, AgentError> {
    let failed = |why: Told| Err(AgentError::Failed(why));
    let entry = match &turn.model {
      Some(model) => self.entries.iter().find(|entry| entry.model.id == *model),
      None => self.default(with_key),
    };
    let Some(entry) = entry else {
      return failed(match &turn.model {
        Some(model) => told!("codex.no_such_model", model),
        None => told!("codex.no_model"),
      });
    };
    let Model { id, efforts, .. } = &entry.model;
    if let Some(effort) = turn.effort.as_ref().filter(|effort| !efforts.contains(effort)) {
      return failed(match &efforts[..] {
        [] => told!("codex.no_efforts", model = id),
        _ => told!("codex.no_such_effort", model = id, effort, efforts = efforts.join(", ")),
      });
    }
    if entry.model.sees_pictures == Some(false) {
      turn.tell_earlier_pictures_in_words();
      if !turn.images.is_empty() {
        return failed(told!("codex.no_pictures", model = id));
      }
    }
    Ok(entry)
  }

  /// The list says nothing of size or price, so it goes by the names that the small ones have had so far. The newest of them
  /// comes first.
  pub fn smallest(&self, with_key: bool) -> Option<&Entry> {
    const SMALL: [&str; 3] = ["luna", "mini", "nano"];
    let is_small = |entry: &&Entry| entry.model.id.split('-').any(|part| SMALL.contains(&part));
    let usable = self.usable(with_key).into_iter();
    let smallest = usable.filter(|entry| entry.listed).find(is_small);
    smallest.or_else(|| self.default(with_key))
  }

  fn default(&self, with_key: bool) -> Option<&Entry> {
    let usable = self.usable(with_key);
    let shown = usable.iter().find(|entry| entry.listed);
    shown.or(usable.first()).copied()
  }

  fn usable(&self, with_key: bool) -> Vec<&Entry> {
    let usable = self.entries.iter().filter(|entry| entry.with_key || !with_key);
    let mut usable: Vec<_> = usable.collect();
    usable.sort_by_key(|entry| entry.priority);
    usable
  }
}

fn without_own_tools(said: &str) -> Result<Catalogue, Told> {
  let mut list: Value =
    serde_json::from_str(said).map_err(|error| told!("codex.list_not_json", why = error.to_string()))?;
  // Not `list["models"]`: that panics where there is no object.
  let models = list
    .get_mut("models")
    .and_then(Value::as_array_mut)
    .filter(|models| !models.is_empty())
    .ok_or_else(|| told!("codex.list_empty"))?;
  let mut entries = Vec::new();
  for model in models {
    let name = model["slug"]
      .as_str()
      .ok_or_else(|| told!("codex.list_unnamed"))?
      .to_owned();
    entries.push(entry(&name, model));
    let entry = model
      .as_object_mut()
      .filter(|entry| entry.contains_key(PATCH_TOOL))
      .ok_or_else(|| told!("codex.list_patch_tool", model = &name))?;
    match entry.get("tool_mode").unwrap_or(&Value::Null) {
      Value::Null => {}
      // `code_mode_only` would leave our tools to scripts, where a long answer is cut and a call that takes long has to
      // be asked for again and again.
      Value::String(mode) if ["code_mode_only", "code_mode"].contains(&mode.as_str()) => {
        entry.insert("tool_mode".into(), json!("code_mode"));
      }
      mode => {
        return Err(told!("codex.list_tool_mode", model = &name, mode = mode.to_string()));
      }
    }
    entry.insert(PATCH_TOOL.into(), Value::Null);
    entry.insert("multi_agent_version".into(), Value::Null);
    entry.insert("experimental_supported_tools".into(), json!([]));
    // With it the model only hears of our tools once it searches for them.
    entry.insert("supports_search_tool".into(), json!(false));
  }
  Ok(Catalogue { list, entries })
}

/// What Codex itself says a model holds. At nine tenths of the whole it sums up by itself, so nine tenths of this come first.
fn usable(window: u64, said: &Value) -> u64 {
  const UNLESS_SAID: u64 = 95;
  let percent = said["effective_context_window_percent"].as_u64();
  let percent = percent.filter(|percent| *percent <= 100).unwrap_or(UNLESS_SAID);
  window / 100 * percent + window % 100 * percent / 100
}

fn entry(name: &str, said: &Value) -> Entry {
  let word = |of: &Value| of.as_str().map(str::to_owned);
  let levels = said["supported_reasoning_levels"].as_array().into_iter().flatten();
  let efforts = levels.filter_map(|level| word(&level["effort"]));
  let kinds = said["input_modalities"].as_array();
  Entry {
    model: Model {
      id: name.into(),
      name: word(&said["display_name"]).unwrap_or_else(|| name.into()),
      efforts: efforts.filter(|effort| effort != WITH_HELPERS).collect(),
      context_window: said["context_window"].as_u64().map(|window| usable(window, said)),
      limited_as: None,
      sees_pictures: kinds.map(|kinds| kinds.iter().any(|kind| kind == "image")),
    },
    // Codex takes the first of the two if there are both.
    instructions: word(&said["model_messages"]["instructions_template"]).or_else(|| word(&said["base_instructions"])),
    listed: said["visibility"] == "list",
    with_key: said["supported_in_api"] == true,
    priority: said["priority"].as_i64().unwrap_or(i64::MAX),
  }
}
