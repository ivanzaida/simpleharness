//! The log of every tool call: one line of JSON each.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

use super::approval::Mode;
use super::{ToolAnswer, ToolCall};
use crate::question::Who;

/// How much of an answer is kept.
const KEPT_ANSWER: usize = 2 * 1024;

/// One line of the log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
  /// When the call was answered, in milliseconds since 1970.
  pub time: u64,
  pub agent: String,
  /// The agent that handed it the work, if it is a helper.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub helper_of: Option<String>,
  pub tool: String,
  pub arguments: Value,
  /// The beginning of what the model was told.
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

impl Record {
  pub(super) fn new(
    who: &Who,
    call: &ToolCall,
    answer: &ToolAnswer,
    changes: Vec<Change>,
    decided: Option<Decided>,
  ) -> Self {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    Self {
      time: now.unwrap_or_default().as_millis() as u64,
      agent: who.agent.clone(),
      helper_of: who.helper_of.clone(),
      tool: call.tool.clone(),
      arguments: call.arguments.clone(),
      answer: answer.text[..answer.text.floor_char_boundary(KEPT_ANSWER)].into(),
      failed: answer.failed,
      changes,
      begun: false,
      decided,
    }
  }

  pub(super) fn begun(who: &Who, call: &ToolCall, decided: Decided) -> Self {
    Self {
      begun: true,
      ..Self::new(who, call, &ToolAnswer::ok(""), Vec::new(), Some(decided))
    }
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
