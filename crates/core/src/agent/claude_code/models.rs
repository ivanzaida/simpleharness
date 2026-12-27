use serde::Deserialize;
use serde_json::Value;
use tokio::time::timeout;

use super::{ClaudeCode, PATIENCE, limited};
use crate::agent::{AgentError, Model};
use crate::halves;
use crate::process::ProcessError;

pub(super) const DEFAULT: &str = "default";

const DATE: usize = "20251001".len();

const ASK: &str = r#"{"type":"control_request","request_id":"models","request":{"subtype":"initialize"}}"#;

impl ClaudeCode {
  pub(in crate::agent) fn default_model(listed: &[Model]) -> Option<&Model> {
    listed.iter().find(|model| model.id == DEFAULT)
  }

  pub(super) async fn listed_models(&self) -> Result<Vec<Model>, AgentError> {
    let models = match timeout(PATIENCE, self.ask_for_models()).await {
      Ok(models) => models?,
      Err(_) => None,
    };
    models.ok_or_else(|| AgentError::ModelsUnsaid {
      agent: "Claude Code",
      documented: documented(),
    })
  }

  async fn ask_for_models(&self) -> Result<Option<Vec<Model>>, ProcessError> {
    let mut running = self
      .printing(None)
      .await?
      .args(["-p", "--output-format", "stream-json", "--verbose"])
      .args(["--input-format", "stream-json"])
      .args(["--tools", "", "--strict-mcp-config", "--setting-sources", ""])
      .arg("--disable-slash-commands")
      .input(format!("{ASK}\n"))
      .start()?;
    let mut models = None;
    while let Some(line) = running.next_line().await? {
      let Ok(mut line) = halves::read::<Value>(&line) else {
        continue;
      };
      if line["type"] == "control_response" {
        models = read(line["response"]["response"]["models"].take());
        break;
      }
    }
    // It may still be writing to the account's folder.
    running.finish().await;
    Ok(models)
  }
}

fn read(models: Value) -> Option<Vec<Model>> {
  let models: Vec<Listed> = serde_json::from_value(models).ok()?;
  let models: Vec<_> = models
    .into_iter()
    .filter(|model| !model.disabled)
    .map(|model| Model {
      name: model.name(),
      id: model.value,
      efforts: model.supported_effort_levels,
      // It says so only at the end of a turn.
      context_window: None,
      limited_as: model.resolved_model.as_deref().and_then(limited).map(Into::into),
      sees_pictures: None,
    })
    .collect();
  (!models.is_empty()).then_some(models)
}

fn documented() -> Vec<Model> {
  [
    (DEFAULT, "Default"),
    ("opus", "Opus"),
    ("fable", "Fable"),
    ("sonnet", "Sonnet"),
    ("haiku", "Haiku"),
  ]
  .map(|(id, name)| Model {
    id: id.into(),
    name: name.into(),
    // Where a model does not know one of them, Claude Code takes the next lower one.
    efforts: ["low", "medium", "high", "xhigh", "max"].map(String::from).into(),
    context_window: None,
    limited_as: limited(id).map(Into::into),
    sees_pictures: None,
  })
  .into()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
  value: String,
  resolved_model: Option<String>,
  display_name: String,
  #[serde(default)]
  supported_effort_levels: Vec<String>,
  #[serde(default)]
  disabled: bool,
}

impl Listed {
  /// Claude Code itself writes only "Opus" and "Default (recommended)".
  fn name(&self) -> String {
    let said = &self.display_name;
    let Some((family, version)) = self.resolved_model.as_deref().and_then(family_and_version) else {
      return said.clone();
    };
    if self.value == DEFAULT {
      let default = said.split(" (").next().unwrap_or(said);
      return format!("{default} ({family} {version})");
    }
    match said.strip_prefix(&*family) {
      // Such as "Opus (1M context)". Another name can mean several models, as "Opus Plan" does.
      Some(rest) if rest.is_empty() || rest.starts_with(" (") => format!("{family} {version}{rest}"),
      _ => said.clone(),
    }
  }
}

/// Of `claude-opus-5-6`, `claude-opus-5`, `claude-haiku-4-5-20251001` or `claude-opus-5-6[1m]`, and of nothing else.
fn family_and_version(id: &str) -> Option<(String, String)> {
  let id = id.split('[').next()?;
  let mut parts = id.strip_prefix("claude-")?.split('-');
  let family = parts
    .next()
    .filter(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase()))?;
  let is_number = |part: &&str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
  let mut numbers: Vec<_> = parts.collect();
  if !numbers.iter().all(is_number) {
    return None;
  }
  numbers.pop_if(|last| last.len() == DATE);
  if numbers.is_empty() || numbers.len() > 2 || numbers.iter().any(|number| number.len() > 2) {
    return None;
  }
  let (first, rest) = family.split_at(1);
  Some((first.to_ascii_uppercase() + rest, numbers.join(".")))
}
