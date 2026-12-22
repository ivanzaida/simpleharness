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
const FILE_SHARE_DELETE: u32 = 4;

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
  Act(io::Error),
}

impl ToolLog {
  /// Continues the file, or begins it.
  pub fn open(path: &Path) -> io::Result<Self> {
    let mut file = OpenOptions::new()
      .read(true)
      .write(true)
      .create(true)
      .truncate(false)
      // Others may read it. A second writer would write over our lines.
      .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
      .open(path)?;
    // A power cut or a full disk can leave half a line. What it was to tell of was never done, see `append`.
    let mut written = Vec::new();
    file.read_to_end(&mut written)?;
    let whole = written.iter().rposition(|&byte| byte == b'\n').map_or(0, |end| end + 1);
    file.set_len(whole as u64)?;
    Ok(Self { file })
  }

  /// Writes the record and then does what it tells of. In this order nothing can happen that is not in the log. If
  /// either fails, the record is taken back.
  pub(super) fn append(&mut self, record: &Record, act: impl FnOnce() -> io::Result<()>) -> Result<(), NotDone> {
    let mut line = serde_json::to_vec(record).map_err(|error| NotDone::Record(error.into()))?;
    line.push(b'\n');
    let end = self.file.seek(SeekFrom::End(0)).map_err(NotDone::Record)?;
    let done = match self.file.write_all(&line) {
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
