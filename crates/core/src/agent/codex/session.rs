//! The conversations Codex keeps in its folder, each in a file of its own:
//! `sessions/2026/12/22/rollout-<time>-<id>.jsonl`. Codex 0.164.0 writes them itself; we only look.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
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

/// All tokens this conversation has taken up to now, or `None` if that cannot be found out.
pub fn spent(home: &Path, id: &str) -> Option<Tokens> {
  let file = find(&home.join("sessions"), &format!("-{id}.jsonl"))?;
  let mut spent = Tokens::default();
  for line in BufReader::new(File::open(file).ok()?).split(b'\n') {
    let line = String::from_utf8_lossy(&line.ok()?).into_owned();
    // Most lines are something else, and some of those are long.
    if !line.contains("\"token_count\"") {
      continue;
    }
    // The last line can be cut off. Codex skips it as well.
    let Ok(line) = serde_json::from_str::<Value>(&line) else {
      continue;
    };
    if line["payload"]["type"] == "token_count"
      && let Ok(total) = Tokens::deserialize(&line["payload"]["info"]["total_token_usage"])
    {
      spent = total;
    }
  }
  Some(spent)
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
  deeper.into_iter().find_map(|folder| find(&folder, ending))
}
