//! Gives a task to another agent.

use std::path::PathBuf;
use std::sync::Weak;

use serde::Deserialize;
use serde_json::json;

use super::ToolDefinition;
use super::path::plain;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use crate::helpers::{Helpers, Order};

pub(crate) const NAME: &str = "delegate";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  agent: String,
  name: Option<String>,
  task: String,
  helper: Option<u32>,
}

/// `delegate`. The chat owns its helpers, and this only knows them: they have a door each with the chat's tools on it, and
/// would keep themselves, the desk and its log for ever.
pub struct Delegate(pub Weak<Helpers>);

impl Tool for Delegate {
  fn definition(&self) -> ToolDefinition {
    let agents = self.0.upgrade().map(|helpers| helpers.agents()).unwrap_or_default();
    let mut agent = json!({"type": "string", "description": "Who gets the task."});
    // Some APIs refuse the whole request over an empty list.
    if !agents.is_empty() {
      agent["enum"] = json!(agents);
    }
    ToolDefinition {
      name: NAME.into(),
      description: "Gives a task to another agent, a helper, and waits until it is done. The answer is what the helper \
                    said last, with its number.\n\n\
                    The helper works in the same workspace, with the same tools except this one, and asks the user where \
                    you would have to. It knows nothing of this conversation: not what the user said, not what you found \
                    out. So `task` has to hold everything: the goal, the files and what you know about them, what to \
                    leave alone, whether to change files or only to look, and what to answer.\n\n\
                    One helper works at a time; a second call waits for the first. Give the number of an earlier helper \
                    as `helper` to go on with it: it remembers its own work, but still nothing of yours. What a helper \
                    has changed you have to read again before you edit it."
        .into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "agent": agent,
          "name": {
            "type": "string",
            "description": "What the user sees the helper as: one to three words for its task, such as `tests` or `review \
                            of the parser`. One that goes on keeps its name.",
          },
          "task": {"type": "string", "description": "All that the helper has to know, and what it should do and answer."},
          "helper": {
            "type": "integer",
            "minimum": 1,
            "description": "The number of an earlier helper of this agent, to go on with it. Leave it out for a new one.",
          },
        },
        "required": ["agent", "task"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments {
      agent,
      name,
      task,
      helper,
    } = arguments(call.arguments)?;
    let helpers = self.0.upgrade().ok_or("This conversation is closed.")?;
    helpers.check(&agent, helper)?;
    if task.trim().is_empty() {
      return Err("`task` is empty. Say what the helper should do, with all that it has to know.".into());
    }
    let order = Order {
      agent,
      name,
      task,
      helper,
      call: call.id.into(),
      workspace: PathBuf::from(plain(&call.workspace.find(".")?.full)),
      helper_of: call.who.agent.clone(),
    };
    Ok(Plan {
      needs: Vec::new(),
      act: Act::run(helpers.give(order)),
    })
  }
}
