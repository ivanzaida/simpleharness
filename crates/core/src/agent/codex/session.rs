//! The conversations Codex keeps in its folder, each in a file of its own:
//! `sessions/2026/12/22/rollout-<time>-<id>.jsonl`. Codex 0.164.0 writes them itself; we only look.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use super::Tokens;

/// Whether this can name a conversation: 32 hexadecimal digits in groups of 8, 4, 4, 4 and 12.
pub fn is_id(text: &str) -> bool {
  let groups = text.split('-').map(|group| {
    let is_hex = group.bytes().all(|byte| byte.is_ascii_hexdigit());
    if is_hex { group.len() } else { 0 }
  });
  groups.eq([8, 4, 4, 4, 12])
}

/// The file of one conversation, as far as it was read. Codex goes on writing in it while we look, and what was read once
/// is not read again.
pub struct Record {
  file: BufReader<File>,
  /// The last line, until its end is there too.
  line: Vec<u8>,
  /// All tokens this conversation has taken up to now.
  pub spent: Tokens,
  /// How many it has in it, once Codex has said so.
  pub context: Option<u64>,
}

impl Record {
  /// `None` if there is no such conversation, or it cannot be read.
  pub fn open(home: &Path, id: &str) -> Option<Self> {
    let file = find(&home.join("sessions"), &format!("-{id}.jsonl"))?;
    let mut record = Self {
      file: BufReader::new(File::open(file).ok()?),
      line: Vec::new(),
      spent: Tokens::default(),
      context: None,
    };
    record.read_on().ok()?;
    Some(record)
  }

  /// Reads what has come since. After an error it can be called again.
  pub fn read_on(&mut self) -> io::Result<()> {
    while self.file.read_until(b'\n', &mut self.line)? > 0 {
      // The last line can be cut off, for now or for good. Codex skips it as well.
      if self.line.ends_with(b"\n") {
        self.take_line();
        self.line.clear();
      }
    }
    Ok(())
  }

  fn take_line(&mut self) {
    // Most lines are something else, and some of those are long.
    let is_count = |line: &str| line.contains("\"token_count\"");
    let line = str::from_utf8(&self.line).ok().filter(|line| is_count(line));
    let Some(line) = line.and_then(|line| serde_json::from_str::<Value>(line).ok()) else {
      return;
    };
    let counted = &line["payload"]["info"];
    if line["payload"]["type"] == "token_count"
      && let Ok(total) = Tokens::deserialize(&counted["total_token_usage"])
    {
      self.spent = total;
      self.context = context(counted).or(self.context);
    }
  }
}

/// How many tokens the conversation has, as Codex itself reads it out of this. The numbers beside `total_tokens` are only
/// there for a request, and not after it has shortened the conversation.
fn context(counted: &Value) -> Option<u64> {
  let of = |usage: &str| counted[usage]["total_tokens"].as_u64();
  let (total, last) = (of("total_token_usage"), of("last_token_usage")?);
  // When the model says that the conversation is too long, Codex puts the whole window here in the place of the sum, and
  // the last number is then only how much was missing to it.
  let is_full = total == counted["model_context_window"].as_u64() && counted["total_token_usage"]["input_tokens"] == 0;
  match is_full {
    true => total,
    false => Some(last),
  }
}

fn find(folder: &Path, ending: &str) -> Option<PathBuf> {
  let mut deeper = Vec::new();
  for entry in fs::read_dir(folder).ok()?.flatten() {
    // Not true for a link to a folder, which could lead back here.
    if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
      deeper.push(entry.path());
    } else if entry.file_name().to_string_lossy().ends_with(ending) {
      return Some(entry.path());
    }
  }
  // Windows gives the folders by name, so the newest comes last. A conversation that has just begun is in there.
  deeper.into_iter().rev().find_map(|folder| find(&folder, ending))
}
