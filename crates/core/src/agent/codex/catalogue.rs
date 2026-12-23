use serde_json::{Value, json};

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
  takes_pictures: bool,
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
  pub fn choose(&self, turn: &Turn, with_key: bool) -> Result<&Entry, AgentError> {
    let failed = |why: String| Err(AgentError::Failed(why));
    let entry = match &turn.model {
      Some(model) => self.entries.iter().find(|entry| entry.model.id == *model),
      None => self.default(with_key),
    };
    let Some(entry) = entry else {
      return failed(match &turn.model {
        Some(model) => format!("Codex has no model `{model}`. `codex debug models` lists those it has."),
        None => "Codex has no model for this account in its list.".into(),
      });
    };
    let Model { id, efforts, .. } = &entry.model;
    if let Some(effort) = turn.effort.as_ref().filter(|effort| !efforts.contains(effort)) {
      return failed(match &efforts[..] {
        [] => format!("Codex's model `{id}` leaves no choice of how long it thinks."),
        _ => format!(
          "Codex's model `{id}` has no effort `{effort}`, only {}.",
          efforts.join(", ")
        ),
      });
    }
    if !turn.images.is_empty() && !entry.takes_pictures {
      return failed(format!(
        "Codex's model `{id}` cannot look at pictures. Choose another one."
      ));
    }
    Ok(entry)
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

fn without_own_tools(said: &str) -> Result<Catalogue, String> {
  let mut list: Value =
    serde_json::from_str(said).map_err(|error| format!("its list of models is not JSON ({error})"))?;
  // Not `list["models"]`: that panics where there is no object.
  let models = list
    .get_mut("models")
    .and_then(Value::as_array_mut)
    .filter(|models| !models.is_empty())
    .ok_or("its list of models is empty")?;
  let mut entries = Vec::new();
  for model in models {
    let name = model["slug"]
      .as_str()
      .ok_or("a model in its list has no name")?
      .to_owned();
    entries.push(entry(&name, model));
    let entry = model
      .as_object_mut()
      .filter(|entry| entry.contains_key(PATCH_TOOL))
      .ok_or_else(|| format!("its list does not say whether {name} gets the patch tool"))?;
    match entry.get("tool_mode").unwrap_or(&Value::Null) {
      Value::Null => {}
      // `code_mode_only` would leave our tools to scripts, where a long answer is cut and a call that takes long has to
      // be asked for again and again.
      Value::String(mode) if ["code_mode_only", "code_mode"].contains(&mode.as_str()) => {
        entry.insert("tool_mode".into(), json!("code_mode"));
      }
      mode => {
        return Err(format!(
          "its list offers {name} its tools in a way simpleharness does not know ({mode})"
        ));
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
      context_window: said["context_window"].as_u64(),
    },
    // Codex takes the first of the two if there are both.
    instructions: word(&said["model_messages"]["instructions_template"]).or_else(|| word(&said["base_instructions"])),
    takes_pictures: kinds.is_none_or(|kinds| kinds.iter().any(|kind| kind == "image")),
    listed: said["visibility"] == "list",
    with_key: said["supported_in_api"] == true,
    priority: said["priority"].as_i64().unwrap_or(i64::MAX),
  }
}
