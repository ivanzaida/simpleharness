//! The models Claude Code offers an account. This is the only place that names any.

use serde::Deserialize;
use serde_json::Value;
use tokio::time::timeout;

use super::{ClaudeCode, PATIENCE};
use crate::agent::{AgentError, Model};
use crate::halves;
use crate::process::ProcessError;

/// Its name for the model that it takes by itself for this account.
pub(super) const DEFAULT: &str = "default";

/// What the Agent SDK sends for its `supportedModels()`. No model is asked.
const ASK: &str = r#"{"type":"control_request","request_id":"models","request":{"subtype":"initialize"}}"#;

impl ClaudeCode {
  pub(super) async fn listed_models(&self) -> Result<Vec<Model>, AgentError> {
    let models = match timeout(PATIENCE, self.ask_for_models()).await {
      Ok(models) => models?,
      Err(_) => None,
    };
    Ok(models.unwrap_or_else(|| {
      tracing::warn!("Claude Code did not say which models it has, so these are the documented ones");
      documented()
    }))
  }

  /// `None` if it does not answer in a way that we understand.
  async fn ask_for_models(&self) -> Result<Option<Vec<Model>>, ProcessError> {
    let mut running = self
      .program(None)?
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
    // It ends by itself now that it has nothing more to read, and may still be writing to the account's folder.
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
      id: model.value,
      name: model.display_name,
      efforts: model.supported_effort_levels,
      // It says so only at the end of a turn.
      context_window: None,
    })
    .collect();
  (!models.is_empty()).then_some(models)
}

/// The names that https://code.claude.com/docs/en/model-config had on 2026-12-22, for when the program does not tell.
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
  })
  .into()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
  value: String,
  display_name: String,
  #[serde(default)]
  supported_effort_levels: Vec<String>,
  /// Shown by Claude Code, but not for this account to take.
  #[serde(default)]
  disabled: bool,
}
