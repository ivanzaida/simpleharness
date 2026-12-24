use serde_json::json;
use simpleharness_link::told;

use super::found::{Reader, Said};
use super::{Codex, Files, blocking, broken_off, quoted};
use crate::agent::AgentError;
use crate::agent::search::{Found, Query, SearchError, prompt};

const TOOL: &str = "web.run";

/// Codex offers its search only with a provider of this name.
const PROVIDER: &str = "OpenAI";

impl Codex {
  pub(super) async fn search_the_web(&self, query: &Query) -> Result<Found, SearchError> {
    let program = self.program()?;
    let (catalogue, login) = self.prepare(&program).await?;
    let smallest = catalogue.smallest(self.with_key(&login));
    let entry = smallest.ok_or_else(|| AgentError::Failed(told!("codex.no_model")))?;
    let model = &entry.model.id;
    let Some(instructions) = entry.instructions.clone() else {
      return Err(AgentError::Failed(told!("codex.no_instructions", model)).into());
    };
    let (turns, list) = (self.turns.clone(), catalogue.list.to_string());
    let files = blocking(move || Files::write(&turns, &list, &instructions, &[])).await?;

    let mut search = json!({"q": query.words});
    if !query.sites.is_empty() {
      search["domains"] = json!(query.sites);
    }
    // Codex itself gives the model a skill that the prompt names with a `$`. In JSON this stays the same sign.
    let input = json!({"search_query": [search]}).to_string().replace('$', r"\u0024");
    let least = entry.model.efforts.first();
    let effort = least.map(|effort| format!("model_reasoning_effort={}", quoted(effort)));
    let own = ["web_search='live'".to_owned()].into_iter().chain(effort);
    // Dropped as soon as there are results: what the model makes of them would only cost.
    let mut running = self
      .exec(&program, &files, own.chain(self.provider(PROVIDER)))
      .arg("--ephemeral")
      .args(["-m", model])
      .arg("-")
      .input(prompt(TOOL, &input))
      .start()
      .map_err(AgentError::from)?;
    let mut reader = Reader::new(query);
    while let Some(line) = running.next_line().await.map_err(AgentError::from)? {
      match reader.read(&line)? {
        Said::Nothing => {}
        Said::Found(found) => return Ok(found),
        Said::Failed(message) => return Err(self.failure(&message, model, false).into()),
      }
    }
    let exit = running.finish().await;
    Err(broken_off(&exit, reader.trouble.as_deref()).into())
  }
}
