//! The log of every tool call: one line of JSON each.

use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

use super::approval::Mode;
use super::{ToolAnswer, ToolCall};
use crate::question::Who;

/// How much of an answer is kept.
pub const KEPT_ANSWER: usize = 2 * 1024;

/// One line of the log. What is in a file that is likely to hold keys is in none of its fields but as a hash; the output
/// of a command can hold anything.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
  /// When the call was answered, in milliseconds since 1970.
  pub time: u64,
  pub agent: String,
  /// The agent that handed it the work, if it is a helper.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub helper_of: Option<String>,
  pub tool: String,
  /// It was called through `call_tool`, and not by its own name.
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub through_call_tool: bool,
  /// As the agent gave them. Of a call that has to do with a file likely to hold keys, only its path and what is no text.
  pub arguments: Value,
  /// The beginning of what the model was told. If that could hold keys, a note instead that names the files.
  pub answer: String,
  pub failed: bool,
  /// What the call did to files.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub changes: Vec<Change>,
  /// It was only about to begin, and has no answer yet. The next record of the same call tells how it ended. If there is
  /// none, simpleharness itself ended before that.
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub begun: bool,
  /// Who let it run, or did not. `None` if the tool itself refused it, or it had become another call while the person
  /// was asked, and in records that are older than this field.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub decided: Option<Decided>,
}

/// Who has decided about a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decided {
  /// In this mode the call does not ask.
  Mode(Mode),
  /// The person, with a yes to something that holds for the rest of the chat.
  Earlier,
  /// The person, when they were asked about this call.
  Person,
  /// They said no, or nobody was there to be asked.
  Refused,
}

/// What the records of a call say of it, whatever comes of it.
#[derive(Clone)]
pub(super) struct About {
  pub call: Arc<ToolCall>,
  pub through_call_tool: bool,
  pub decided: Option<Decided>,
  /// Its files that are likely to hold keys. Nothing that could be from them is logged.
  pub keys: BTreeSet<String>,
}

impl Record {
  pub(super) fn new(who: &Who, about: &About, answer: &ToolAnswer, changes: Vec<Change>) -> Self {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let mut arguments = about.call.arguments.clone();
    let mut text = answer.text.as_str();
    let note = left_out(&about.keys);
    if let Some(note) = &note {
      leave_out_texts(&mut arguments);
      text = note;
    }
    Self {
      time: now.unwrap_or_default().as_millis() as u64,
      agent: who.agent.clone(),
      helper_of: who.helper_of.clone(),
      tool: about.call.tool.clone(),
      through_call_tool: about.through_call_tool,
      arguments,
      answer: text[..text.floor_char_boundary(KEPT_ANSWER)].into(),
      failed: answer.failed,
      changes,
      begun: false,
      decided: about.decided,
    }
  }

  pub(super) fn begun(who: &Who, about: &About) -> Self {
    Self {
      begun: true,
      ..Self::new(who, about, &ToolAnswer::ok(""), Vec::new())
    }
  }
}

/// What stands in place of the answer, if a call has to do with files that are likely to hold keys. A refused call can
/// name thousands, and an agent can repeat it, so only the first ones are told.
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

/// Every tool has names of its own for the texts it takes. So all go but the one that never is a text, `path`. The files
/// are named only once, in the answer: there can be thousands of fields.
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
  /// As [`Place::shown`](super::path::Place::shown).
  pub path: String,
  /// The [`hash`] of the file. `None` where there was none.
  pub before: Option<String>,
  pub after: Option<String>,
}

/// SHA-256 as 64 small hexadecimal digits.
pub fn hash(bytes: &[u8]) -> String {
  Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Where the records go.
///
/// Whoever reads the file has to expect a line that is no [`Record`]: a power cut or a full disk can leave the
/// beginning of one, and it stays there as a line of its own. What it was to tell of was never done. It can also end
/// inside a character, so read the file as bytes, split it at `\n` and parse each line by itself.
pub struct ToolLog {
  file: File,
}

/// Why [`ToolLog::append`] did not do it. In both cases there is no record and nothing has changed.
pub(super) enum NotDone {
  Record(io::Error),
  /// What it was to do has failed, and says why.
  Act(String),
}

impl ToolLog {
  /// Continues the file, or begins it.
  pub fn open(path: &Path) -> io::Result<Self> {
    let mut file = OpenOptions::new()
      .read(true)
      .write(true)
      .create(true)
      .truncate(false)
      // Others may read it. A second writer would write over our lines, and once somebody had deleted it, we would go
      // on writing into a file without a name.
      .share_mode(FILE_SHARE_READ)
      .open(path)?;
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

  /// Writes the record and then does what it tells of. In this order nothing can happen that is not in the log; a crash
  /// right between the two leaves a record of something that was not done. If either fails, the record is taken back.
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
