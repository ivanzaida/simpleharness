use std::path::PathBuf;
use std::sync::{Arc, Weak};

use serde::Deserialize;
use serde_json::json;
use simpleharness_link::chat::ChatId;

use super::ToolDefinition;
use super::chats::Others;
use super::computer::Access;
use super::path::plain;
use super::steered::Steered;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use crate::helpers::Helpers;
use crate::prompts;

pub(crate) const NAME: &str = "send_message";
/// In bytes. The reader has it in its context for as long as it works.
const MOST: usize = 16 * 1024;

pub(crate) struct Writer {
  pub agent: String,
  pub account: Option<String>,
  pub call: String,
  pub workspace: PathBuf,
  pub programs: Option<Access>,
  pub steered: Steered,
}

impl Writer {
  fn of(call: &Call, programs: Option<Access>) -> Result<Self, String> {
    Ok(Self {
      agent: call.who.agent.clone(),
      account: call.account.map(ToOwned::to_owned),
      call: call.id.into(),
      workspace: PathBuf::from(plain(&call.workspace.find(".")?.full)),
      programs,
      steered: call.steered.clone(),
    })
  }
}

pub(super) fn checked(message: String) -> Result<String, String> {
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
  chat: Option<ChatId>,
  message: String,
}

pub struct SendMessage {
  pub helpers: Weak<Helpers>,
  pub others: Arc<dyn Others>,
  pub programs: Option<Access>,
}

impl Tool for SendMessage {
  fn definition(&self) -> ToolDefinition {
    prompts::told(
      NAME,
      prompt!("tools/send_message"),
      json!({
        "type": "object",
        "properties": {
          "helper": {"type": "integer", "minimum": 1},
          "chat": {"type": "integer", "minimum": 1},
          "message": {"type": "string"},
        },
        "required": ["message"],
        "additionalProperties": false,
      }),
    )
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments { helper, chat, message } = arguments(call.arguments)?;
    let (message, writer) = (checked(message)?, Writer::of(call, self.programs.clone())?);
    let act = match (helper, chat) {
      (Some(helper), None) => {
        let helpers = self.helpers.upgrade().ok_or("This conversation is closed.")?;
        Act::run(helpers.write(helper, message, writer))
      }
      (None, Some(chat)) => {
        let others = self.others.clone();
        Act::asking(move |asks| others.write(chat, message, writer.call, asks))
      }
      _ => return Err("Say with either `helper` or `chat` whom it is for.".into()),
    };
    Ok(Plan { needs: Vec::new(), act })
  }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
  message: String,
}

pub struct AskAgent {
  pub helpers: Weak<Helpers>,
  pub number: u32,
}

impl Tool for AskAgent {
  fn definition(&self) -> ToolDefinition {
    prompts::told(
      NAME,
      prompt!("tools/send_message-from-helper"),
      json!({
        "type": "object",
        "properties": {
          "message": {
            "type": "string",
          },
        },
        "required": ["message"],
        "additionalProperties": false,
      }),
    )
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
