use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;
use simpleharness_link::visible::written_out;
use tokio::sync::Mutex;

use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use super::{Desk, ToolDefinition};
use crate::prompts;
use crate::question::{PlanReply, ProposedPlan, Questions};

pub(crate) const NAME: &str = "present_plan";

const MOST_CHARACTERS_OF_TITLE: usize = 200;
const MOST_BYTES_OF_PLAN: usize = 32 * 1024;

pub(crate) mod told {
  use super::{MOST_BYTES_OF_PLAN, MOST_CHARACTERS_OF_TITLE};
  use crate::question::{PlanReply, ProposedPlan};
  use crate::tools::approval::Mode;

  const FIRST: &str = prompt!("plan/first");
  const IF_ASKED: &str = prompt!("plan/if-asked");

  pub fn advice(mode: Mode) -> &'static str {
    match mode {
      Mode::Read => FIRST,
      Mode::Write | Mode::Autopilot => IF_ASKED,
    }
  }

  const APPROVED: &str = prompt!("plan/approved");
  const EDITS_ASK: &str = prompt!("plan/edits-ask");
  const EDITS_RUN: &str = prompt!("plan/edits-run");
  const ALL_RUNS: &str = prompt!("plan/all-runs");

  pub fn approved(mode: Mode) -> String {
    let may = match mode {
      Mode::Read => EDITS_ASK,
      Mode::Write => EDITS_RUN,
      Mode::Autopilot => ALL_RUNS,
    };
    format!("{APPROVED} {may}")
  }

  pub fn sent_back(different: &str) -> String {
    prompt!("plan/send-back", different)
  }

  pub const CLOSED: &str = prompt!("plan/closed");
  pub const ANOTHER: &str = prompt!("plan/another");

  pub const NO_TITLE: &str = "`title` is empty. Say in one line what the plan is for.";
  pub const NO_PLAN: &str = "`plan` is empty. Say in it what you want to do.";

  pub fn long_title(characters: usize) -> String {
    format!(
      "`title` has {characters} characters, and {MOST_CHARACTERS_OF_TITLE} is the most. The rest belongs into `plan`."
    )
  }

  pub fn long_plan(bytes: usize) -> String {
    format!(
      "`plan` has {bytes} bytes, and {MOST_BYTES_OF_PLAN} is the most. Say what will be different, and not every line of it."
    )
  }

  /// It stands below `[User]`, so it does not say who has done it.
  pub fn retold(ProposedPlan { title, plan }: &ProposedPlan, reply: Option<&PlanReply>) -> String {
    match reply {
      Some(PlanReply::Start { .. }) => format!("(approved the plan \"{title}\". This is the plan:)\n\n{plan}"),
      Some(PlanReply::SendBack { different }) => format!(
        "(did not approve the plan \"{title}\". What should be different: {different})\n\n(This is the plan:)\n\n{plan}"
      ),
      None => format!("(closed the plan \"{title}\" without an answer)"),
    }
  }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  title: String,
  plan: String,
}

pub struct PresentPlan {
  questions: Questions,
  desk: Arc<Desk>,
  open: Arc<Mutex<()>>,
}

impl PresentPlan {
  pub fn new(questions: Questions, desk: Arc<Desk>) -> Self {
    Self {
      questions,
      desk,
      open: Arc::default(),
    }
  }
}

impl Tool for PresentPlan {
  fn definition(&self) -> ToolDefinition {
    prompts::told(
      NAME,
      prompt!("tools/present_plan"),
      json!({
        "type": "object",
        "properties": {
          "title": {"type": "string"},
          "plan": {"type": "string"},
        },
        "required": ["title", "plan"],
        "additionalProperties": false,
      }),
    )
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let proposed = proposed(arguments(call.arguments)?).map_err(|why| format!("The plan was not shown: {why}"))?;
    let (questions, who) = (self.questions.clone(), call.who.clone());
    let (desk, open) = (self.desk.clone(), self.open.clone());
    Ok(Plan {
      needs: Vec::new(),
      act: Act::run(async move {
        let _the_only_one = open.try_lock().map_err(|_| told::ANOTHER)?;
        match questions.present(&who, proposed).await {
          Some(PlanReply::Start { .. }) => Ok(told::approved(desk.approval().mode()).into()),
          Some(PlanReply::SendBack { different }) => Ok(told::sent_back(different.trim()).into()),
          None => Err(told::CLOSED.into()),
        }
      }),
    })
  }
}

fn proposed(Arguments { title, plan }: Arguments) -> Result<ProposedPlan, String> {
  let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
  let title = written_out(&title).into_owned();
  let plan = written_out(plan.trim_matches(['\r', '\n']).trim_end()).into_owned();
  if title.is_empty() {
    return Err(told::NO_TITLE.into());
  }
  let characters = title.chars().count();
  if characters > MOST_CHARACTERS_OF_TITLE {
    return Err(told::long_title(characters));
  }
  if plan.is_empty() {
    return Err(told::NO_PLAN.into());
  }
  if plan.len() > MOST_BYTES_OF_PLAN {
    return Err(told::long_plan(plan.len()));
  }
  Ok(ProposedPlan { title, plan })
}
