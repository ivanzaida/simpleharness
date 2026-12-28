use std::collections::BTreeMap;
use std::mem;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::event::Usage;
use crate::halves::{self, Piece};

#[derive(Default)]
pub struct Lines(Vec<u8>);

impl Lines {
  pub fn push(&mut self, bytes: &[u8]) {
    self.0.extend_from_slice(bytes);
  }

  pub fn next(&mut self) -> Option<Vec<u8>> {
    let end = self.0.iter().position(|&byte| byte == b'\n')?;
    Some(self.0.drain(..=end).collect())
  }

  pub fn rest(self) -> Vec<u8> {
    self.0
  }
}

#[derive(Debug, Default)]
pub struct Reply {
  pub text: String,
  pub reasoning: Option<String>,
  pub calls: BTreeMap<u64, Call>,
  pub finish: Option<String>,
  pub usage: Option<Usage>,
  pub done: bool,
  pub begun: bool,
  pub instead: Vec<u8>,
  halves: BTreeMap<Part, u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
  Text,
  Reasoning,
  Call(u64),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Call {
  pub id: String,
  pub tool: String,
  /// As the model wrote them, which is not always JSON.
  pub arguments: String,
}

#[derive(Debug, thiserror::Error)]
pub enum StreamError {
  #[error("not a piece of a chat completion: {0}")]
  Unreadable(#[from] serde_json::Error),
  #[error("an error of the server: {0}")]
  Reported(Value),
}

#[derive(Default)]
pub struct Pieces {
  pub thought: String,
  pub text: String,
}

impl Reply {
  pub fn is_empty(&self) -> bool {
    self.text.is_empty() && self.reasoning.is_none() && self.calls.is_empty()
  }

  pub fn read(&mut self, line: &[u8]) -> Result<Pieces, StreamError> {
    let data = line.strip_prefix(b"data:").map(<[u8]>::trim_ascii);
    // A comment, which begins with `:`, keeps the connection alive while the model has not begun yet.
    self.begun |= data.is_some() || line.starts_with(b":");
    if !self.begun {
      self.instead.extend_from_slice(line);
    }
    let Some(data) = data else {
      return Ok(Pieces::default());
    };
    if data == b"[DONE]" {
      self.done = true;
      return Ok(Pieces::default());
    }
    let chunk: Chunk = halves::read(data)?;
    if let Some(error) = chunk.error {
      return Err(StreamError::Reported(error));
    }
    if let Some(usage) = chunk.usage {
      self.usage = Some(usage.into());
    }
    // OpenAI sends the usage in a chunk of its own, without a choice.
    let Some(choice) = chunk.choices.into_iter().next() else {
      return Ok(Pieces::default());
    };
    let delta = choice.delta.unwrap_or_default();
    let mut thought = String::new();
    if let Some(reasoning) = delta.reasoning_content {
      thought = self.add(Part::Reasoning, reasoning);
    }
    for piece in delta.tool_calls.unwrap_or_default() {
      let call = self.calls.entry(piece.index).or_default();
      let function = piece.function.unwrap_or_default();
      // Some servers repeat the id and the name with every piece.
      if call.id.is_empty() {
        call.id = piece.id.unwrap_or_default();
      }
      if call.tool.is_empty() {
        call.tool = function.name.unwrap_or_default();
      }
      self.add(Part::Call(piece.index), function.arguments.unwrap_or_default());
    }
    let mut text = self.add(Part::Text, delta.content.unwrap_or_default());
    if choice.finish_reason.is_some() {
      self.finish = choice.finish_reason;
      for part in mem::take(&mut self.halves).into_keys() {
        self.whole(part).push(char::REPLACEMENT_CHARACTER);
        if part == Part::Reasoning {
          thought.push(char::REPLACEMENT_CHARACTER);
        } else if part == Part::Text {
          text.push(char::REPLACEMENT_CHARACTER);
        }
      }
    }
    Ok(Pieces { thought, text })
  }

  fn add(&mut self, part: Part, piece: Piece) -> String {
    let (text, half) = piece.after(self.halves.remove(&part));
    self.halves.extend(half.map(|half| (part, half)));
    self.whole(part).push_str(&text);
    text
  }

  fn whole(&mut self, part: Part) -> &mut String {
    match part {
      Part::Text => &mut self.text,
      Part::Reasoning => self.reasoning.get_or_insert_default(),
      Part::Call(index) => &mut self.calls.entry(index).or_default().arguments,
    }
  }
}

pub fn complaint(error: &Value) -> String {
  let message = error["message"].as_str().or(error.as_str());
  message.map_or_else(|| error.to_string(), |message| message.trim().to_owned())
}

/// An answer that began well can still have an error in it, with a status of its own (OpenRouter).
fn status_of(error: &Value, status: u16) -> u64 {
  match status {
    200..300 => error["code"].as_u64().unwrap_or_default(),
    status => status.into(),
  }
}

/// Few servers say it, so this is every refusal that has no other reason for certain.
pub fn in_messages(status: u16, error: &Value) -> bool {
  match status_of(error, status) {
    401 | 402 | 408 | 429 => false,
    400..500 => true,
    // llama.cpp answers 500 to a picture if its model cannot see.
    _ => too_long(error) || complaint(error).contains("image input"),
  }
}

/// The message does not count: "You exceeded your current quota" is also what Gemini says to somebody who has asked too
/// often within a minute.
pub fn no_money(status: u16, error: &Value) -> bool {
  let names = [&error["code"], &error["type"], error];
  let is_named = names.iter().any(|name| name.as_str() == Some("insufficient_quota"));
  is_named || status_of(error, status) == 402
}

/// The first three are of OpenAI and those who follow it, then come xAI, Anthropic and Google.
const LENGTH: [&str; 6] = [
  "context length",
  "context size",
  "context window",
  "maximum prompt length",
  "prompt is too long",
  "input token count",
];

pub fn too_long(error: &Value) -> bool {
  let names = [&error["code"], &error["type"], &error["metadata"]["error_type"]];
  let names = names.into_iter().filter_map(Value::as_str).map(Into::into);
  names.chain([complaint(error)]).any(|said| {
    let said = said.to_lowercase().replace('_', " ");
    LENGTH.iter().any(|what| said.contains(what))
  })
}

#[derive(Deserialize)]
struct Chunk {
  #[serde(default)]
  choices: Vec<Choice>,
  usage: Option<Tokens>,
  error: Option<Value>,
}

#[derive(Deserialize)]
struct Choice {
  delta: Option<Delta>,
  finish_reason: Option<String>,
}

#[derive(Default, Deserialize)]
struct Delta {
  content: Option<Piece>,
  reasoning_content: Option<Piece>,
  tool_calls: Option<Vec<CallPiece>>,
}

#[derive(Deserialize)]
struct CallPiece {
  index: u64,
  id: Option<String>,
  function: Option<FunctionPiece>,
}

#[derive(Default, Deserialize)]
struct FunctionPiece {
  name: Option<String>,
  arguments: Option<Piece>,
}

#[derive(Deserialize)]
struct Tokens {
  #[serde(default)]
  prompt_tokens: u64,
  #[serde(default)]
  completion_tokens: u64,
  prompt_tokens_details: Option<PromptDetails>,
  prompt_cache_hit_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct PromptDetails {
  cached_tokens: Option<u64>,
}

impl From<Tokens> for Usage {
  fn from(tokens: Tokens) -> Self {
    let cached = tokens.prompt_tokens_details.and_then(|details| details.cached_tokens);
    Self {
      input: tokens.prompt_tokens,
      cached_input: cached.or(tokens.prompt_cache_hit_tokens).unwrap_or_default(),
      output: tokens.completion_tokens,
      context_window: None,
    }
  }
}
