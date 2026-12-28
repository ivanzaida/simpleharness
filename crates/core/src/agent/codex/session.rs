//! The files are `sessions/2026/12/22/rollout-<time>-<id>.jsonl` in Codex's folder.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use super::Tokens;

pub fn is_id(text: &str) -> bool {
  let groups = text.split('-').map(|group| {
    let is_hex = group.bytes().all(|byte| byte.is_ascii_hexdigit());
    if is_hex { group.len() } else { 0 }
  });
  groups.eq([8, 4, 4, 4, 12])
}

pub struct Record {
  file: BufReader<File>,
  line: Vec<u8>,
  /// From here Codex counts on when it takes the conversation up again.
  pub spent: Tokens,
  /// 0.164.0 and 0.180.0 write down at once what a request has cost, and add it to `spent` only before the next one.
  pub not_in_spent: Tokens,
  /// At a call `token_count` still speaks of the request before the one that has made it.
  pub context: Option<u64>,
  pub summaries: u64,
  calls: ModelCalls,
  last_call_is_counted: bool,
  awaited: Option<String>,
  has_begun: bool,
}

impl Record {
  pub fn open(home: &Path, id: &str, awaited: Option<&str>) -> Option<Self> {
    let file = find(&home.join("sessions"), &format!("-{id}.jsonl"))?;
    let mut record = Self {
      file: BufReader::new(File::open(file).ok()?),
      line: Vec::new(),
      spent: Tokens::default(),
      not_in_spent: Tokens::default(),
      context: None,
      summaries: 0,
      calls: ModelCalls::default(),
      last_call_is_counted: false,
      awaited: awaited.map(Into::into),
      has_begun: awaited.is_some(),
    };
    record.read_on().ok()?;
    Some(record)
  }

  /// The same words from an earlier turn do not count, so what is there has to be read before.
  pub fn awaits(&mut self, message: &str) {
    self.awaited = Some(message.into());
    self.has_begun = true;
    self.calls = ModelCalls::default();
    self.not_in_spent = Tokens::default();
  }

  /// What Codex has told of can still be missing here.
  pub fn model_has_all_answers(&self, calls_done: u64) -> bool {
    let calls = &self.calls;
    calls.done >= calls_done && !calls.has_unheard && calls.scripts_left_running.is_empty()
  }

  pub fn has_counted_the_call(&self) -> bool {
    !self.calls.open.is_empty() && self.last_call_is_counted
  }

  pub fn has_message(&self) -> bool {
    self.awaited.is_none()
  }

  /// After an error it can be called again.
  pub fn read_on(&mut self) -> io::Result<()> {
    while self.file.read_until(b'\n', &mut self.line)? > 0 {
      // The last line can be cut off, for now or for good.
      if self.line.ends_with(b"\n") {
        self.take_line();
        self.line.clear();
      }
    }
    Ok(())
  }

  fn take_line(&mut self) {
    // Most lines are something else, and some of those are long.
    let is_wanted = |line: &str| {
      ["\"token_count\"", "\"token_usage_record\"", "\"compacted\""]
        .iter()
        .any(|kind| line.contains(kind))
        || self.awaited.is_some() && line.contains("\"user\"")
        || self.has_begun && (line.contains("\"call_id\"") || line.contains("\"McpToolCall\""))
    };
    let line = str::from_utf8(&self.line).ok().filter(|line| is_wanted(line));
    let Some(line) = line.and_then(|line| serde_json::from_str::<Value>(line).ok()) else {
      return;
    };
    if line["type"] == "compacted" {
      self.summaries += 1;
    }
    let payload = &line["payload"];
    // What the person has for every project comes as a message of the user as well.
    if payload["type"] == "message" && payload["role"] == "user" {
      let parts = payload["content"].as_array().into_iter().flatten();
      let mut texts = parts.filter_map(|part| part["text"].as_str());
      self
        .awaited
        .take_if(|awaited| texts.any(|text| text.trim() == awaited.trim()));
    }
    let kind = payload["type"].as_str().unwrap_or_default();
    if let Some(call) = payload["call_id"].as_str().filter(|_| line["type"] == "response_item") {
      if kind.ends_with("_output") {
        self.calls.has_answer(call, &payload["output"]);
      } else if kind.ends_with("_call") {
        self.calls.begins(call, payload);
        self.last_call_is_counted = false;
      }
    }
    if kind == "item_completed" && payload["item"]["type"] == "McpToolCall" {
      self.calls.done += 1;
      self.calls.has_unheard = true;
    }
    if line["type"] == "token_usage_record"
      && let Ok(request) = Tokens::deserialize(&payload["usage"])
    {
      self.not_in_spent = self.not_in_spent.and(request);
      self.last_call_is_counted = true;
      self.context = payload["usage"]["total_tokens"].as_u64().or(self.context);
    }
    let counted = &payload["info"];
    if payload["type"] == "token_count"
      && let Ok(total) = Tokens::deserialize(&counted["total_token_usage"])
    {
      self.spent = total;
      self.not_in_spent = Tokens::default();
      self.last_call_is_counted = true;
      self.context = context(counted).or(self.context);
    }
  }
}

#[derive(Default)]
struct ModelCalls {
  /// With those of scripts, for which the record has no other line.
  done: u64,
  has_unheard: bool,
  open: HashSet<String>,
  scripts_by_wait: HashMap<String, String>,
  /// After 30 seconds Codex lets the model go on beside its script, which can still make calls.
  scripts_left_running: HashSet<String>,
}

impl ModelCalls {
  fn begins(&mut self, call: &str, item: &Value) {
    self.open.insert(call.into());
    if let Some(script) = awaited_script(item) {
      self.scripts_by_wait.insert(call.into(), script);
    }
  }

  fn has_answer(&mut self, call: &str, output: &Value) {
    self.open.remove(call);
    if let Some(script) = self.scripts_by_wait.remove(call) {
      self.scripts_left_running.remove(&script);
    }
    self.scripts_left_running.extend(script_left_running(output));
    self.has_unheard &= !self.open.is_empty();
  }
}

fn awaited_script(call: &Value) -> Option<String> {
  let arguments = call["arguments"].as_str().filter(|_| call["name"] == "wait")?;
  let arguments: Value = serde_json::from_str(arguments).ok()?;
  Some(arguments["cell_id"].as_str()?.into())
}

/// It is a list of texts as soon as the script has said something itself.
fn script_left_running(output: &Value) -> Option<String> {
  let said = output.as_str().or_else(|| output[0]["text"].as_str())?;
  let script = said.strip_prefix("Script running with cell ID ")?;
  script.lines().next().map(Into::into)
}

/// The numbers beside `total_tokens` are not there after Codex has shortened the conversation.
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
  // Windows gives the folders by name, so the newest comes last.
  deeper.into_iter().rev().find_map(|folder| find(&folder, ending))
}
