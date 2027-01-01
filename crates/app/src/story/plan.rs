use serde_json::Value;
use simpleharness_link::turn::Ended;
use simpleharness_link::visible::written_out;
use simpleharness_ui::plan::{PlanState, PlanStep};

use crate::story::Plan;

pub fn is_empty(arguments: &Value) -> bool {
  steps(arguments).is_empty()
}

fn steps(arguments: &Value) -> &[Value] {
  arguments
    .get("plan")
    .and_then(Value::as_array)
    .map_or(&[], Vec::as_slice)
}

impl Plan {
  pub(super) fn last_seen(mut self) -> Self {
    let steps = self.steps.iter().cloned().map(|mut step| {
      if step.state == PlanState::AtWork {
        step.state = PlanState::LastSeen;
      }
      step
    });
    self.steps = steps.collect();
    self
  }
}

pub fn shown(arguments: &Value, over: Option<&Ended>) -> Plan {
  let steps = steps(arguments).iter().map(|step| {
    let text = |name: &str| step.get(name).and_then(Value::as_str).unwrap_or_default();
    PlanStep {
      words: written_out(text("step")).into_owned(),
      state: match text("status") {
        "completed" => PlanState::Done,
        "in_progress" if over.is_some() => PlanState::StoppedHere,
        "in_progress" => PlanState::AtWork,
        _ => PlanState::ToCome,
      },
    }
  });
  let mut steps: Vec<PlanStep> = steps.collect();
  // One that is done can still have steps to come: then the agent has left them out and not stopped at one.
  let broke_off = over.is_some_and(|how| *how != Ended::Done);
  if broke_off
    && steps.iter().all(|step| step.state != PlanState::StoppedHere)
    && let Some(next) = steps.iter_mut().find(|step| step.state == PlanState::ToCome)
  {
    next.state = PlanState::StoppedHere;
  }
  let headline = arguments.get("headline").and_then(Value::as_str).map(str::trim);
  Plan {
    headline: headline
      .filter(|headline| !headline.is_empty())
      .map(|headline| written_out(headline).into_owned()),
    steps: steps.into(),
    works: over.is_none(),
  }
}
