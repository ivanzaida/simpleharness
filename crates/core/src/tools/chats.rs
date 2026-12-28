use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::json;
use simpleharness_link::chat::ChatId;

use super::ToolDefinition;
use super::door::Asks;
use super::path::plain;
use super::send_message::checked;
use super::text::arguments;
use super::tool::{Act, Answer, Call, Plan, Tool, Work};
use crate::conversation::ToHold;

const LONGEST_NAME: usize = 100;
const LONGEST_REASON: usize = 300;
const MOST_FILES: usize = 50;

/// The other chats of the project, seen from one.
pub trait Others: Send + Sync + 'static {
  fn list(&self) -> Work;
  fn write(&self, to: ChatId, text: String, call: String, asks: Asks) -> Work;
  fn start(&self, name: String, brief: String, asks: Asks) -> Work;
  fn hold(&self, files: Vec<ToHold>, why: String) -> Work;
  fn release(&self, files: Vec<ToHold>) -> Work;
}

fn does(work: BoxFuture<'static, Result<Answer, String>>) -> Plan {
  Plan {
    needs: Vec::new(),
    act: Act::Run(work),
  }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

pub struct ListChats(pub Arc<dyn Others>);

impl Tool for ListChats {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "list_chats".into(),
      description:
        "Lists the chats of this project with their numbers: their names, which agent works there, whether it works, \
                    what it was last asked, and which files the chat holds. Those that are archived are not on it."
          .into(),
      parameters: json!({"type": "object", "properties": {}, "additionalProperties": false}),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Nothing {} = arguments(call.arguments)?;
    Ok(does(self.0.list()))
  }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewChat {
  name: String,
  brief: String,
}

pub struct StartChat(pub Arc<dyn Others>);

impl Tool for StartChat {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "start_chat".into(),
      description: "Suggests a new chat to the user, for work that does not belong into this one. If they start it, an agent like \
                    you works there beside you, with your account and mode, and has your brief as its task. For a part of your own \
                    task use a helper."
        .into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "name": {"type": "string", "description": "A few words that the user finds it by."},
          "brief": {
            "type": "string",
            "description": "The task, whole: that agent sees nothing of this chat. The user reads it before they say yes.",
          },
        },
        "required": ["name", "brief"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let NewChat { name, brief } = arguments(call.arguments)?;
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > LONGEST_NAME {
      return Err(format!(
        "`name` needs a few words, and {LONGEST_NAME} characters at the most."
      ));
    }
    let brief = checked(brief).map_err(|why| why.replace("`message`", "`brief`"))?;
    let others = self.0.clone();
    Ok(Plan {
      needs: Vec::new(),
      act: Act::asking(move |asks| others.start(name, brief, asks)),
    })
  }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Files {
  files: Vec<String>,
  reason: Option<String>,
  #[serde(default)]
  release: bool,
}

pub struct HoldFile(pub Arc<dyn Others>);

impl Tool for HoldFile {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "hold_file".into(),
      description: "Keeps files for this chat, so that no other chat of the project can change them until you release them. Only for \
                    files that you change over a longer time and that others are likely to need as well, and release them as soon \
                    as you are done. The user sees what is held and can release it too."
        .into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "files": {
            "type": "array",
            "items": {"type": "string"},
            "minItems": 1,
            "maxItems": MOST_FILES,
            "description": "Their paths. They can be files that you are going to make.",
          },
          "reason": {"type": "string", "description": "What you do with them, in a few words that the others are told. Not for `release`."},
          "release": {"type": "boolean", "description": "`true` to give them free again."},
        },
        "required": ["files"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Files { files, reason, release } = arguments(call.arguments)?;
    if files.is_empty() || files.len() > MOST_FILES {
      return Err(format!("`files` needs one path at least and {MOST_FILES} at the most."));
    }
    let found = files.iter().map(|file| {
      let place = call.workspace.find(file)?;
      if place.outside {
        return Err(format!(
          "`{file}` is outside of your workspace. Only files in there can be held."
        ));
      }
      if place.full.is_dir() {
        return Err(format!("`{file}` is a folder. Name the files in it that you need."));
      }
      Ok(ToHold {
        path: match place.shown.is_empty() {
          true => plain(&place.full),
          false => place.shown,
        },
        place: place.full,
      })
    });
    let found = found.collect::<Result<Vec<_>, String>>()?;
    if release {
      return Ok(does(self.0.release(found)));
    }
    let reason = reason
      .unwrap_or_default()
      .split_whitespace()
      .collect::<Vec<_>>()
      .join(" ");
    if reason.is_empty() || reason.chars().count() > LONGEST_REASON {
      return Err(format!(
        "`reason` needs a few words, and {LONGEST_REASON} characters at the most. Whoever is refused the file is told them."
      ));
    }
    Ok(does(self.0.hold(found, reason)))
  }
}
