use serde_json::json;
use simpleharness_link::told;

use super::found::{Missed, Reader, TOOL};
use super::{ClaudeCode, last_words, models, unwritten, with_nothing_of_its_own};
use crate::agent::{AgentError, Model};
use crate::agent::search::{Found, Query, SearchError, prompt};

/// Claude Code knows each family by this name, whatever its newest model is called.
const FAMILIES_BY_SIZE: [&str; 4] = ["haiku", "sonnet", "opus", "fable"];

impl ClaudeCode {
  pub(super) async fn search_the_web(&self, query: &Query) -> Result<Found, SearchError> {
    let [smallest, ..] = FAMILIES_BY_SIZE;
    let mut model = smallest.to_owned();
    let mut done = self.search_with(&model, query).await;
    if let Err(Missed::NoSuchModel) = done {
      model = self.smallest_there_is().await?;
      done = self.search_with(&model, query).await;
    }
    done.map_err(|missed| match missed {
      Missed::NoSuchModel => AgentError::Failed(told!("claude_code.no_model", model)).into(),
      Missed::Failure(failure) => self.explain(failure, None, model).into(),
      Missed::Search(error) => error,
    })
  }

  pub(super) async fn smallest_listed(&self) -> Option<Model> {
    let mut models = self.listed_models().await.ok()?;
    let mut families = FAMILIES_BY_SIZE.into_iter();
    let at = families.find_map(|family| models.iter().position(|model| model.id == family))?;
    Some(models.swap_remove(at))
  }

  /// An organization can have taken a model away from its accounts.
  async fn smallest_there_is(&self) -> Result<String, AgentError> {
    let models = match self.listed_models().await {
      Err(AgentError::ModelsUnsaid { documented, .. }) => documented,
      models => models?,
    };
    let is_there = |family: &&str| models.iter().any(|model| model.id == **family);
    let smallest = FAMILIES_BY_SIZE.into_iter().skip(1).find(is_there);
    Ok(smallest.unwrap_or(models::DEFAULT).into())
  }

  async fn search_with(&self, model: &str, query: &Query) -> Result<Found, Missed> {
    let folder = self.turns.begin().map_err(unwritten)?;
    tokio::fs::create_dir_all(&self.empty).await.map_err(unwritten)?;
    let launch = self
      .printing(Some(&self.empty))
      .await
      .map_err(AgentError::from)?
      .args(["-p", "--output-format", "stream-json", "--verbose"])
      .args(["--tools", TOOL, "--allowedTools", TOOL])
      .args(["--strict-mcp-config", "--setting-sources", ""]);
    let mut input = json!({"query": query.words});
    if !query.sites.is_empty() {
      input["allowed_domains"] = json!(query.sites);
    }
    // Dropped as soon as there are results: what the model makes of them would only cost.
    let mut running = with_nothing_of_its_own(launch, folder.path())
      .arg("--no-session-persistence")
      .args(["--model", model])
      .input(prompt(TOOL, &input.to_string()))
      .start()
      .map_err(AgentError::from)?;
    let mut reader = Reader::new(query);
    while let Some(line) = running.next_line().await.map_err(AgentError::from)? {
      if let Some(found) = reader.read(&line)? {
        return Ok(found);
      }
    }
    let exit = running.finish().await;
    let words = last_words(&exit.errors);
    Err(Missed::from(AgentError::Failed(match exit.code {
      Some(code) => told!("claude_code.ended_with", code = code.to_string(), words),
      None => told!("claude_code.ended", words),
    })))
  }
}
