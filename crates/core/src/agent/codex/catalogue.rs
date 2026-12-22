//! The list of models we give Codex, without its own way to write.
//!
//! What Codex offers a model follows from that model's entry in a list, and `model_catalog_json` puts another list in
//! its place. Checked against Codex 0.164.0: with ours it asks nobody for a newer one.

use std::path::PathBuf;

use serde_json::{Value, json};
use tempfile::TempDir;

use crate::agent::AgentError;

/// It names the patch tool. Every model of 0.164.0 has it, `null` where there is no such tool; so a list without it
/// comes from a Codex that decides this in another way.
const PATCH_TOOL: &str = "apply_patch_tool_type";

/// A list in a folder of its own, which goes with this.
pub struct Catalogue {
  folder: TempDir,
  models: Vec<String>,
}

impl Catalogue {
  /// Takes what `codex debug models` said. Anything it does not know is an error: Codex would keep its patch tool.
  pub fn write(said: &str) -> Result<Self, AgentError> {
    let (list, models) = without_own_tools(said).map_err(|why| {
      AgentError::Failed(format!(
        "Codex cannot be kept from writing by itself, so the turn did not begin: {why}."
      ))
    })?;
    let folder = tempfile::Builder::new()
      .prefix("simpleharness-codex-")
      .tempdir()
      .and_then(|folder| std::fs::write(folder.path().join(FILE), list.to_string()).map(|()| folder))
      .map_err(|error| AgentError::Failed(format!("The list of models for Codex could not be saved: {error}.")))?;
    Ok(Self { folder, models })
  }

  pub fn path(&self) -> PathBuf {
    self.folder.path().join(FILE)
  }

  /// For a model it does not find here, Codex makes up an entry of its own.
  pub fn has(&self, model: &str) -> bool {
    self.models.iter().any(|known| known == model)
  }
}

const FILE: &str = "models.json";

/// The changed list and the names in it, or why it cannot be changed.
fn without_own_tools(said: &str) -> Result<(Value, Vec<String>), String> {
  let mut list: Value =
    serde_json::from_str(said).map_err(|error| format!("its list of models is not JSON ({error})"))?;
  // Not `list["models"]`: that panics where there is no object.
  let models = list
    .get_mut("models")
    .and_then(Value::as_array_mut)
    .filter(|models| !models.is_empty())
    .ok_or("its list of models is empty")?;
  let mut names = Vec::new();
  for model in models {
    let name = model["slug"]
      .as_str()
      .ok_or("a model in its list has no name")?
      .to_owned();
    let entry = model
      .as_object_mut()
      .filter(|entry| entry.contains_key(PATCH_TOOL))
      .ok_or_else(|| format!("its list does not say whether {name} gets the patch tool"))?;
    match entry.get("tool_mode").unwrap_or(&Value::Null) {
      // It has no `exec` and calls every tool directly.
      Value::Null => {}
      // It writes scripts for `exec`. "Only" would leave our tools to those, where a long answer is cut and a call that
      // takes long has to be asked for again and again. Now it can call them directly as well.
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
    names.push(name);
  }
  Ok((list, names))
}
