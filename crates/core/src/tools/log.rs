use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::approval::Mode;
use super::replacement::open_alone;
use super::tool::Actions;
use super::{ToolAnswer, ToolCall};
use crate::hands::Did;
use crate::helpers::models::{agent_name, private};
use crate::hidden::Hidden;
use crate::question::Who;

const FROM_THE_CHAT: &str = "[Left out, as it stands in the chat.]";
pub const KEPT_ANSWER: usize = 2 * 1024;

/// What is in a file that is likely to hold keys gets in here only as a hash. The output of a command can hold keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
  /// When the call was answered, in milliseconds since 1970.
  pub time: u64,
  pub agent: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub helper_of: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub account: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub model: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub effort: Option<String>,
  /// As in `/image`, if the agent has called it and it made this call. For one that the person has started, `agent` is its name.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub through_command: Option<String>,
  pub tool: String,
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub through_call_tool: bool,
  pub arguments: Value,
  pub answer: String,
  pub failed: bool,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub changes: Vec<Change>,
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub actions: Vec<Did>,
  /// It has no answer yet. If no other record of the same call follows, simpleharness itself ended before that.
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub begun: bool,
  /// Only in a record between the begin of a call and its end. It has `begun` as well, and never an end of its own.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub needed: Option<String>,
  /// `None` if the tool itself refused it, if it had become another call meanwhile, and in records without this field.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub decided: Option<Decided>,
  #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
  pub parts_us: BTreeMap<String, u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decided {
  Mode(Mode),
  Earlier,
  Person,
  /// Also if nobody was there to be asked.
  Refused,
}

#[derive(Clone)]
pub(crate) struct By {
  pub agent_alias: Option<String>,
  pub account: String,
  pub name: Option<String>,
  pub model: Option<String>,
  pub effort: Option<String>,
}

#[derive(Clone)]
pub(super) struct About {
  pub with: Option<By>,
  pub call: Arc<ToolCall>,
  pub through_call_tool: bool,
  pub decided: Option<Decided>,
  pub keys: BTreeSet<String>,
  pub actions: Actions,
}

impl Record {
  pub(super) fn new(who: &Who, about: &About, answer: &ToolAnswer, changes: Vec<Change>) -> Self {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let mut arguments = about.call.arguments.clone();
    if matches!(about.call.tool.as_str(), super::delegate::NAME | super::helpers::NAME) {
      for field in ["agent", "models", "account", "model", "effort"] {
        if arguments.get(field).and_then(Value::as_str).is_some_and(private) {
          arguments[field] = "[Left out]".into();
        }
      }
    }
    let mut text = if about.call.tool == super::computer::NAME {
      ""
    } else {
      answer.text.as_str()
    };
    let note = left_out(&about.keys);
    if let Some(note) = &note {
      leave_out_texts(&mut arguments);
      text = note;
    }
    if about.call.tool == super::chat_history::NAME {
      if let Some(fields) = arguments.as_object_mut() {
        fields.retain(|name, _| super::chat_history::ARGUMENTS.contains(&name.as_str()));
      }
      leave_out_texts(&mut arguments);
      if !text.is_empty() {
        text = FROM_THE_CHAT;
      }
    }
    Self {
      time: now.unwrap_or_default().as_millis() as u64,
      agent: agent_name(&who.agent, about.with.as_ref().and_then(|by| by.agent_alias.as_deref())),
      helper_of: who.helper_of.as_deref().map(|name| agent_name(name, None)),
      account: about.with.as_ref().and_then(|with| with.name.clone()),
      model: about
        .with
        .as_ref()
        .and_then(|with| with.model.as_deref())
        .filter(|id| !private(id))
        .map(str::to_owned),
      effort: about
        .with
        .as_ref()
        .and_then(|with| with.effort.as_deref())
        .filter(|id| !private(id))
        .map(str::to_owned),
      through_command: who
        .script
        .as_ref()
        .map(|script| format!("/{}", script.name))
        .filter(|command| *command != who.agent),
      tool: about.call.tool.clone(),
      through_call_tool: about.through_call_tool,
      arguments,
      answer: text[..text.floor_char_boundary(KEPT_ANSWER)].into(),
      failed: answer.failed,
      changes,
      actions: about.actions.so_far(),
      begun: false,
      needed: None,
      decided: about.decided,
      parts_us: about.actions.parts_us(),
    }
  }

  pub(super) fn begun(who: &Who, about: &About) -> Self {
    Self {
      begun: true,
      ..Self::new(who, about, &ToolAnswer::ok(""), Vec::new())
    }
  }

  /// The arguments are in the record of its begin.
  pub(super) fn on_the_way(who: &Who, about: &About, needed: String) -> Self {
    Self {
      arguments: Value::Null,
      needed: Some(needed),
      ..Self::begun(who, about)
    }
  }

  pub(super) fn covered(mut self, hidden: &Hidden) -> Self {
    hidden.json(&mut self.arguments);
    self.answer = hidden.text(self.answer);
    self.needed = self.needed.map(|needed| hidden.text(needed));
    for change in &mut self.changes {
      change.path = hidden.text(std::mem::take(&mut change.path));
    }
    for did in &mut self.actions {
      did.app = hidden.text(std::mem::take(&mut did.app));
      did.what = hidden.text(std::mem::take(&mut did.what));
    }
    self
  }
}

fn left_out(keys: &BTreeSet<String>) -> Option<String> {
  const TOLD: usize = 3;
  let told: Vec<_> = keys.iter().take(TOLD).map(|file| format!("`{file}`")).collect();
  let more = match keys.len().saturating_sub(TOLD) {
    0 => String::new(),
    more => format!(" and {more} more"),
  };
  let told = told.join(", ");
  (!keys.is_empty()).then(|| format!("[Left out, as it may hold keys from {told}{more}.]"))
}

/// Every tool has names of its own for the texts it takes, so all go but the one that never is a text, `path`.
fn leave_out_texts(arguments: &mut Value) {
  const NOTE: &str = "[Left out]";
  match arguments {
    Value::Object(fields) => {
      let texts = fields.iter_mut().filter(|(name, value)| {
        let is_path = *name == "path" && value.is_string();
        !is_path && !matches!(value, Value::Null | Value::Bool(_) | Value::Number(_))
      });
      texts.for_each(|(_, value)| *value = NOTE.into());
    }
    other => *other = NOTE.into(),
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
  pub path: String,
  /// The [`hash`] of the file, as in `after`.
  pub before: Option<String>,
  pub after: Option<String>,
}

pub fn hash(bytes: &[u8]) -> String {
  Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A power cut or a full disk can leave the beginning of a [`Record`] as a line of its own. What it tells of was never
/// done. It can end inside a character, so read the file as bytes, split it at `\n` and parse each line by itself.
pub struct ToolLog {
  file: File,
}

/// In both cases there is no record and nothing has changed.
pub(super) enum NotDone {
  Record(io::Error),
  Act(String),
}

impl ToolLog {
  pub fn open(path: &Path) -> io::Result<Self> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    let mut file = open_alone(path, &mut options)?;
    if file.seek(SeekFrom::End(0))? > 0 {
      let mut last = [0];
      file.seek(SeekFrom::End(-1))?;
      file.read_exact(&mut last)?;
      if last != *b"\n" {
        file.write_all(b"\n")?;
      }
    }
    Ok(Self { file })
  }

  /// A crash between the record and what it tells of leaves a record of something that was not done, never the reverse.
  pub(super) fn append(&mut self, record: &Record, act: impl FnOnce() -> Result<(), String>) -> Result<(), NotDone> {
    let mut line = serde_json::to_vec(record).map_err(|error| NotDone::Record(error.into()))?;
    line.push(b'\n');
    let end = self.file.seek(SeekFrom::End(0)).map_err(NotDone::Record)?;
    let written = self.file.write_all(&line).and_then(|()| {
      // After a power cut a change must not be there without its record either.
      match record.begun || !record.changes.is_empty() {
        true => self.file.sync_data(),
        false => Ok(()),
      }
    });
    let done = match written {
      Ok(()) => act().map_err(NotDone::Act),
      Err(error) => Err(NotDone::Record(error)),
    };
    if done.is_err()
      && let Err(error) = self.file.set_len(end)
    {
      tracing::error!(%error, "the tool log holds a record of something that was not done");
    }
    done
  }
}
