use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;
use simpleharness_link::visible::written_out;
use tokio::sync::Mutex;

use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use super::{Desk, ToolDefinition};
use crate::question::{PlanReply, ProposedPlan, Questions};

pub(crate) const NAME: &str = "present_plan";

const MOST_CHARACTERS_OF_TITLE: usize = 200;
const MOST_BYTES_OF_PLAN: usize = 32 * 1024;

pub(crate) mod told {
  use super::{MOST_BYTES_OF_PLAN, MOST_CHARACTERS_OF_TITLE};
  use crate::question::{PlanReply, ProposedPlan};
  use crate::tools::approval::Mode;

  const FIRST: &str = "Before you change anything, a file or something else, look at what it depends on, show a plan \
                       with `present_plan` and wait for the yes. An answer to a question needs no plan, and what the \
                       user has approved needs no second one.";
  const IF_ASKED: &str = "If the user asks for a plan, show it with `present_plan`, and change nothing before they say \
                          yes. Otherwise begin without one.";

  pub fn advice(mode: Mode) -> &'static str {
    match mode {
      Mode::Read => FIRST,
      Mode::Write | Mode::Autopilot => IF_ASKED,
    }
  }

  pub const TOOL: &str = "Shows the user a plan and waits for their answer, however long that takes. First look at all \
                          that it depends on. Then say what will be different afterwards, in which files, and how you \
                          will check it. Nothing in it is approved before they say yes. If they want something \
                          different, show the whole changed plan again. To have them decide between several ways, use \
                          `ask_user`.";
  pub const TITLE: &str = "What the plan is for, in one line.";
  pub const PLAN: &str = "The whole plan in Markdown, without its title. The user may not have read what you did.";

  const APPROVED: &str = "The user approved the plan. Carry it out, and show no other one for it.";
  const EDITS_ASK: &str = "Each change of a file still asks them. That happens by itself when you make the call.";
  const EDITS_RUN: &str = "You may change the files in the workspace now without asking.";
  const ALL_RUNS: &str = "Whatever you call runs without asking.";

  pub fn approved(mode: Mode) -> String {
    let may = match mode {
      Mode::Read => EDITS_ASK,
      Mode::Write => EDITS_RUN,
      Mode::Autopilot => ALL_RUNS,
    };
    format!("{APPROVED} {may}")
  }

  pub fn sent_back(different: &str) -> String {
    format!(
      "The user has not approved the plan. This is what should be different:\n\n{different}\n\nChange the plan and show the \
       whole of it again. Until they say yes, change nothing else."
    )
  }

  pub const CLOSED: &str = "The user closed the plan without an answer. That is no yes: carry out nothing of it, and do \
                            not show the same plan again. End your turn and leave it to them how to go on.";
  pub const ANOTHER: &str = "The user has not answered your last plan yet, and sees only one at a time. Wait for that \
                             answer before you show another one.";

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
    ToolDefinition {
      name: NAME.into(),
      description: told::TOOL.into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "title": {"type": "string", "description": told::TITLE},
          "plan": {"type": "string", "description": told::PLAN},
        },
        "required": ["title", "plan"],
        "additionalProperties": false,
      }),
    }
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
  let plan = plan.trim_matches('\n').trim_end();
  if title.is_empty() {
    return Err(told::NO_TITLE.into());
  }
  let characters = title.chars().count();
  if characters > MOST_CHARACTERS_OF_TITLE {
    return Err(told::long_title(characters));
  }
  if plan.trim().is_empty() {
    return Err(told::NO_PLAN.into());
  }
  if plan.len() > MOST_BYTES_OF_PLAN {
    return Err(told::long_plan(plan.len()));
  }
  Ok(ProposedPlan {
    title: written_out(&title).into_owned(),
    plan: written_out(plan).into_owned(),
  })
}
