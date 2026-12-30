use std::collections::HashMap;

use serde::Deserialize;
use serde_json::json;
use simpleharness_link::visible::written_out;

use super::ToolDefinition;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};

const MOST_STEPS: usize = 50;
/// In characters.
const LONGEST_STEP: usize = 300;
const LONGEST_HEADLINE: usize = 120;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  headline: Option<String>,
  plan: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
  step: String,
  status: Status,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Status {
  Pending,
  InProgress,
  Completed,
}

/// The window shows the plan from the arguments of the call, so there is nothing to keep here.
pub struct UpdatePlan;

impl Tool for UpdatePlan {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "update_plan".into(),
      description: "Shows the user the steps of your work and how far you are. Use it for work of several steps, not for \
                    something quick. Every call gives the whole list in its order, with the steps that are done. Set a \
                    step to `in_progress` when you begin it and to `completed` as soon as it is done, with at most one in \
                    progress. Change the list when the work turns out to be different."
        .into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "headline": {
            "type": "string",
            "description": format!(
              "What the whole plan does, in one short sentence of at most {LONGEST_HEADLINE} characters. It stands above the \
               steps. Give it with every call."
            ),
          },
          "plan": {
            "type": "array",
            "minItems": 1,
            "maxItems": MOST_STEPS,
            "description": "All steps. This list takes the place of the one before.",
            "items": {
              "type": "object",
              "properties": {
                "step": {"type": "string", "description": "What is done in it, in one short sentence."},
                "status": {"type": "string", "enum": ["pending", "in_progress", "completed"]},
              },
              "required": ["step", "status"],
              "additionalProperties": false,
            },
          },
        },
        "required": ["plan"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments { headline, plan } = arguments(call.arguments)?;
    let checked = check_headline(headline.as_deref().unwrap_or_default()).and_then(|()| check(&plan));
    checked.map_err(|why| format!("The plan was not changed: {why}"))?;
    Ok(Plan {
      needs: Vec::new(),
      act: Act::look(|_| Ok("The user sees the plan.".into())),
    })
  }
}

fn check_headline(headline: &str) -> Result<(), String> {
  let length = written_out(headline).trim().chars().count();
  if length > LONGEST_HEADLINE {
    return Err(format!(
      "its headline has {length} characters, and {LONGEST_HEADLINE} is the most. Say in one short sentence what it does."
    ));
  }
  Ok(())
}

fn check(plan: &[Step]) -> Result<(), String> {
  if plan.is_empty() {
    return Err("it has no steps. Give the whole list, with the steps that are done.".into());
  }
  if plan.len() > MOST_STEPS {
    return Err(format!(
      "it has {} steps, and {MOST_STEPS} is the most. Put small ones together.",
      plan.len()
    ));
  }
  let mut in_progress = None;
  let mut seen = HashMap::new();
  for (number, Step { step, status }) in (1..).zip(plan) {
    // Before it is trimmed: a space that is not the one of the keyboard is written out in the window, also at an end.
    let length = written_out(step).trim().chars().count();
    let step = step.trim();
    if step.is_empty() {
      return Err(format!("step {number} is empty. Say what is done in it."));
    }
    if length > LONGEST_STEP {
      return Err(format!(
        "step {number} has {length} characters, and {LONGEST_STEP} is the most. Say it in one short sentence."
      ));
    }
    if let Some(before) = seen.insert(step, number) {
      return Err(format!(
        "step {before} and step {number} are the same. Give each step once, with one status."
      ));
    }
    if *status == Status::InProgress
      && let Some(before) = in_progress.replace(number)
    {
      return Err(format!(
        "step {before} and step {number} are both `in_progress`. Set only the one to it that you are working on."
      ));
    }
  }
  Ok(())
}
