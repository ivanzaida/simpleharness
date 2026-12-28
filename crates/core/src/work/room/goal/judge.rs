use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::json;
use simpleharness_link::goal::{By, Checked, Why};
use simpleharness_link::told;
use tokio_util::sync::CancellationToken;

use crate::agent::{self, Agent, Turn};
use crate::conversation::{Due, why_of};
use crate::event::{End, Event, Failure, FailureKind, Step};
use crate::tools::web_fetch::from_outside;
use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

const TOOL: &str = "judge";
const LONGEST_WHY: usize = 500;

const INSTRUCTIONS: &str = "\
You judge whether a goal is reached. An agent works on it for a user, and you get the goal and what stands in their chat since it was \
given. Go only by what the chat shows, such as what a command has printed. That the agent says it is done is no proof if it has shown \
nothing. If the chat does not show that the goal holds now, it is not reached. You cannot look at files or run anything, and you do \
not work on the goal yourself.

Answer with one call of the tool `judge` and nothing else. If you cannot call it, answer with nothing but its arguments as JSON: \
{\"holds\": false, \"why\": \"...\"}. `why` is one short sentence for the agent and the user: what shows that the goal is reached, or \
what is still missing.";

struct Judge {
  model: Option<String>,
  effort: Option<String>,
  name: String,
}

/// Who judges is decided here and nowhere else: the small model of the agent, on the account of the chat, else the model of the chat.
async fn who_judges(agent: &dyn Agent, due: &Due) -> Judge {
  if let Some(small) = agent.small_model().await {
    return Judge {
      model: Some(small.id),
      effort: None,
      name: small.name,
    };
  }
  let models = agent.models().await.unwrap_or_default();
  let own = match &due.by.model {
    Some(id) => models.iter().find(|model| model.id == *id),
    None => models.first(),
  };
  let name = own.map(|model| model.name.clone()).or(due.by.model.clone());
  Judge {
    model: due.by.model.clone(),
    effort: due.by.effort.clone(),
    name: name.unwrap_or_else(|| due.by.agent.clone()),
  }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Verdict {
  holds: bool,
  why: String,
}

#[derive(Default)]
struct Bench(Mutex<Option<Verdict>>);

impl Bench {
  fn verdict(&self) -> Option<Verdict> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
  }
}

impl Toolbox for Bench {
  fn definitions(&self) -> Vec<ToolDefinition> {
    vec![ToolDefinition {
      name: TOOL.into(),
      description: "Says whether the goal is reached.".into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "holds": {"type": "boolean", "description": "Whether the chat shows that the goal is reached."},
          "why": {"type": "string", "description": "One short sentence."},
        },
        "required": ["holds", "why"],
        "additionalProperties": false,
      }),
    }]
  }

  fn call<'a>(&'a self, _: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      match serde_json::from_value(call.arguments) {
        Ok(verdict) if call.tool == TOOL => {
          *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(verdict);
          ToolAnswer {
            text: "Thank you. Nothing else is to be done.".into(),
            ..ToolAnswer::default()
          }
        }
        _ => ToolAnswer::failed("There is only `judge`, with `holds` and `why`."),
      }
    })
  }
}

fn written(answer: &str) -> Option<Verdict> {
  let (from, to) = (answer.find('{')?, answer.rfind('}')?);
  serde_json::from_str(answer.get(from..=to)?).ok()
}

fn prompt(due: &Due, transcript: &str) -> Result<String, String> {
  let chat = from_outside("the chat that you judge", transcript)?;
  let before = due.said_last.as_ref().map(|before| {
    format!(
      "\n\nThe last time you said that this was missing:\n\n{before}\n\nIf nothing of that has changed, say it again in the same words: \
       by that the app sees that the agent gets no further."
    )
  });
  Ok(format!(
    "This is the goal:\n\n{}\n\n{chat}{}\n\nIs the goal reached?",
    due.condition,
    before.unwrap_or_default()
  ))
}

pub async fn asks(agent: Arc<dyn Agent>, due: &Due, transcript: &str, workspace: &Path) -> Result<Checked, Why> {
  let begun = Instant::now();
  let Judge { model, effort, name } = who_judges(&*agent, due).await;
  let cannot = |why: String| Why::CannotCheck(told!("goal.not_judged", model = &name, why));
  let bench = Arc::new(Bench::default());
  let turn = Turn {
    prompt: prompt(due, transcript).map_err(cannot)?,
    images: Vec::new(),
    instructions: INSTRUCTIONS.into(),
    workspace: workspace.into(),
    tools: bench.clone(),
    model,
    effort,
    session: None,
    leaves_no_trace: true,
    in_words: None,
    parts: Vec::new(),
  };
  let stop = CancellationToken::new();
  let _stops = stop.clone().drop_guard();
  let mut events = agent::start(agent, turn, stop);
  let (mut answer, mut tokens) = (String::new(), 0);
  let mut end = None;
  while let Some(event) = events.recv().await {
    match event {
      Event::Step(Step::Text(piece)) => answer.push_str(&piece),
      Event::Step(Step::Usage(usage)) => tokens = usage.input + usage.output,
      Event::Step(_) | Event::Took(_) => {}
      Event::End(ended) => end = Some(ended),
    }
  }
  let Verdict { holds, why } = match (bench.verdict().or_else(|| written(&answer)), end) {
    (Some(verdict), _) => verdict,
    (None, Some(End::Failed(error))) => {
      let failure = Failure::from(&error);
      return Err(match failure.kind {
        FailureKind::AtLimit { .. } => why_of(&due.by.account, &failure),
        _ => cannot(failure.told.sentence),
      });
    }
    (None, _) => return Err(Why::CannotCheck(told!("goal.no_verdict", model = name))),
  };
  Ok(Checked {
    condition: due.condition.clone(),
    by: By::Model { name, tokens },
    holds,
    said: why.trim().chars().take(LONGEST_WHY).collect(),
    took: begun.elapsed().as_millis() as u64,
  })
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn goal_takes_a_verdict_also_from_words() {
    let verdict = |holds| {
      Some(Verdict {
        holds,
        why: "Two tests fail.".into(),
      })
    };
    for (answer, is) in [
      (r#"{"holds": false, "why": "Two tests fail."}"#, verdict(false)),
      ("So:\n```json\n{\"why\": \"Two tests fail.\", \"holds\": true}\n```", verdict(true)),
      ("It holds.", None),
      ("}{", None),
      ("{}", None),
    ] {
      assert_eq!(written(answer), is, "{answer}");
    }
  }
}
