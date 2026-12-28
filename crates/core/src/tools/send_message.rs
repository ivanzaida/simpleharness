use std::path::PathBuf;
use std::sync::Weak;

use serde::Deserialize;
use serde_json::json;

use super::ToolDefinition;
use super::path::plain;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use crate::helpers::Helpers;

pub(crate) const NAME: &str = "send_message";
/// In bytes. The reader has it in its context for as long as it works.
const MOST: usize = 16 * 1024;

pub(crate) struct Writer {
  pub agent: String,
  pub account: Option<String>,
  pub call: String,
  pub workspace: PathBuf,
}

impl Writer {
  fn of(call: &Call) -> Result<Self, String> {
    Ok(Self {
      agent: call.who.agent.clone(),
      account: call.account.map(ToOwned::to_owned),
      call: call.id.into(),
      workspace: PathBuf::from(plain(&call.workspace.find(".")?.full)),
    })
  }
}

fn checked(message: String) -> Result<String, String> {
  if message.trim().is_empty() {
    return Err("`message` is empty. Say what you want to tell or ask.".into());
  }
  if message.len() > MOST {
    return Err(format!(
      "`message` has {} KB, and {} are the most. Say it shorter, or write it to a file and name that.",
      message.len().div_ceil(1024),
      MOST / 1024
    ));
  }
  Ok(message)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  helper: Option<u32>,
  message: String,
}

pub struct SendMessage {
  pub helpers: Weak<Helpers>,
}

impl Tool for SendMessage {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: NAME.into(),
      description: "Write to one of your helpers. One that works gets it before its next step, and one that is done begins again \
                    with it. If it has asked you something, this is the answer, and if you had waited for it you wait again."
        .into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "helper": {"type": "integer", "minimum": 1, "description": "The number of the helper."},
          "message": {"type": "string", "description": "All that it has to know: it sees nothing of this conversation."},
        },
        "required": ["helper", "message"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments { helper, message } = arguments(call.arguments)?;
    let (message, writer) = (checked(message)?, Writer::of(call)?);
    let act = match helper {
      Some(helper) => {
        let helpers = self.helpers.upgrade().ok_or("This conversation is closed.")?;
        Act::run(helpers.write(helper, message, writer))
      }
      None => return Err("Say with `helper` whom it is for.".into()),
    };
    Ok(Plan { needs: Vec::new(), act })
  }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
  message: String,
}

/// The one of a helper, which can write to nobody but the agent that it works for.
pub struct AskAgent {
  pub helpers: Weak<Helpers>,
  pub number: u32,
}

impl Tool for AskAgent {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: NAME.into(),
      description: "Ask the agent that has given you your task, and wait for its answer. Only for what you cannot find out \
                    yourself and what would change your work. If nobody can answer, you are told so and go on alone."
        .into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "message": {
            "type": "string",
            "description": "The question, with all that is needed to answer it: your agent has not seen what you did.",
          },
        },
        "required": ["message"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Asked { message } = arguments(call.arguments)?;
    let message = checked(message)?;
    let helpers = self.helpers.upgrade().ok_or("This conversation is closed.")?;
    Ok(Plan {
      needs: Vec::new(),
      act: Act::run(helpers.ask(self.number, message, call.id.into())),
    })
  }
}
