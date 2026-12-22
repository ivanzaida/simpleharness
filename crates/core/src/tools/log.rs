//! The log of every tool call: one line of JSON each.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{ToolAnswer, ToolCall};

/// How much of an answer is kept.
const KEPT_ANSWER: usize = 2 * 1024;
const FILE_SHARE_READ: u32 = 1;
/// How much is read at once to find the end of the log.
const BLOCK: usize = 64 * 1024;

/// One line of the log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
  /// When the call was answered, in milliseconds since 1970.
  pub time: u64,
  pub agent: String,
  pub tool: String,
  pub arguments: Value,
  /// The beginning of what the model was told.
  pub answer: String,
  pub failed: bool,
  /// What the call did to a file, if it did.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub change: Option<Change>,
}

impl Record {
  pub(super) fn new(agent: &str, call: &ToolCall, answer: &ToolAnswer, change: Option<Change>) -> Self {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    Self {
      time: now.unwrap_or_default().as_millis() as u64,
      agent: agent.into(),
      tool: call.tool.clone(),
      arguments: call.arguments.clone(),
      answer: answer.text[..answer.text.floor_char_boundary(KEPT_ANSWER)].into(),
      failed: answer.failed,
      change,
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
  /// From the workspace, with `/` between the parts and the letter case of the disk.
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
    // A power cut or a full disk can leave half a line. What it was to tell of was never done, see `append`.
    let length = file.seek(SeekFrom::End(0))?;
    let end = end_of_lines(&mut file, length)?;
    if end < length {
      file.set_len(end)?;
    }
    Ok(Self { file })
  }

  /// Writes the record and then does what it tells of. In this order nothing can happen that is not in the log. If
  /// either fails, the record is taken back.
  pub(super) fn append(&mut self, record: &Record, act: impl FnOnce() -> Result<(), String>) -> Result<(), NotDone> {
    let mut line = serde_json::to_vec(record).map_err(|error| NotDone::Record(error.into()))?;
    line.push(b'\n');
    let end = self.file.seek(SeekFrom::End(0)).map_err(NotDone::Record)?;
    let written = self.file.write_all(&line).and_then(|()| match record.change {
      // After a power cut a change must not be there without its record either.
      Some(_) => self.file.sync_data(),
      None => Ok(()),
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

/// Where the last whole line ends. Read from the back, because a log grows long.
fn end_of_lines(file: &mut File, length: u64) -> io::Result<u64> {
  let mut block = vec![0; BLOCK];
  let mut end = length;
  while end > 0 {
    let begin = end.saturating_sub(BLOCK as u64);
    let read = &mut block[..(end - begin) as usize];
    file.seek(SeekFrom::Start(begin))?;
    file.read_exact(read)?;
    if let Some(at) = read.iter().rposition(|&byte| byte == b'\n') {
      return Ok(begin + at as u64 + 1);
    }
    end = begin;
  }
  Ok(0)
}
