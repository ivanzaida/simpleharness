//! Reads the stream of a chat completion: lines `data: {...}`, each with a piece of the answer.
//!
//! Written after the documentation of DeepSeek's API as it was on 2026-12-22. What only DeepSeek sends is optional.

use std::collections::BTreeMap;
use std::mem;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::halves::{self, Piece};
use crate::event::Usage;

/// Puts lines together from bytes that come cut anywhere.
#[derive(Default)]
pub struct Lines(Vec<u8>);

impl Lines {
  pub fn push(&mut self, bytes: &[u8]) {
    self.0.extend_from_slice(bytes);
  }

  /// The next whole line, with its end.
  pub fn next(&mut self) -> Option<Vec<u8>> {
    let end = self.0.iter().position(|&byte| byte == b'\n')?;
    Some(self.0.drain(..=end).collect())
  }

  /// What came after the last whole line.
  pub fn rest(self) -> Vec<u8> {
    self.0
  }
}

/// One answer of the model, as far as it has been read.
#[derive(Debug, Default)]
pub struct Reply {
  pub text: String,
  /// The model's thinking, if the server sends any. DeepSeek wants it back.
  pub reasoning: Option<String>,
  /// By the index that joins the pieces of a call.
  pub calls: BTreeMap<u64, Call>,
  /// Why the model stopped. Without it the answer is not whole.
  pub finish: Option<String>,
  pub usage: Option<Usage>,
  /// The server has said that nothing more comes.
  pub done: bool,
  /// This is a stream at all: it had a line that only a stream has.
  pub begun: bool,
  /// What came as long as it was none: an error, a web page, a completion in one piece.
  pub instead: Vec<u8>,
  /// The half of an emoji that a text ends with so far. The next piece of it has to have the other half.
  halves: BTreeMap<Part, u16>,
}

/// A text that comes in pieces of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
  Text,
  Reasoning,
  /// The arguments of the call with this index.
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
  /// By the server, in the middle of its answer.
  #[error("an error of the server: {0}")]
  Reported(Value),
}

impl Reply {
  /// The model has not begun yet.
  pub fn is_empty(&self) -> bool {
    self.text.is_empty() && self.reasoning.is_none() && self.calls.is_empty()
  }

  /// Takes the next line, and gives what it adds to the text.
  pub fn read(&mut self, line: &[u8]) -> Result<Option<String>, StreamError> {
    let data = line.strip_prefix(b"data:").map(<[u8]>::trim_ascii);
    // A comment, which begins with `:`, keeps the connection alive while the model has not begun yet.
    self.begun |= data.is_some() || line.starts_with(b":");
    if !self.begun {
      self.instead.extend_from_slice(line);
    }
    // The rest are empty lines, comments, and fields of the format nobody uses here.
    let Some(data) = data else {
      return Ok(None);
    };
    if data == b"[DONE]" {
      self.done = true;
      return Ok(None);
    }
    let chunk = read(data)?;
    if let Some(error) = chunk.error {
      return Err(StreamError::Reported(error));
    }
    if let Some(usage) = chunk.usage {
      self.usage = Some(usage.into());
    }
    // OpenAI sends the usage in a chunk of its own, without a choice.
    let Some(choice) = chunk.choices.into_iter().next() else {
      return Ok(None);
    };
    let delta = choice.delta.unwrap_or_default();
    if let Some(reasoning) = delta.reasoning_content {
      self.add(Part::Reasoning, reasoning);
    }
    for piece in delta.tool_calls.unwrap_or_default() {
      let call = self.calls.entry(piece.index).or_default();
      let function = piece.function.unwrap_or_default();
      // Only the first piece has the id and the name. Some servers repeat them.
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
        if part == Part::Text {
          text.push(char::REPLACEMENT_CHARACTER);
        }
      }
    }
    Ok(Some(text).filter(|text| !text.is_empty()))
  }

  /// Gives what the piece adds to its text.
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

/// A text keeps half an emoji for the next piece of it. Anywhere else that is only a letter that is missing.
fn read(data: &[u8]) -> Result<Chunk, serde_json::Error> {
  serde_json::from_slice(data).or_else(|error| match str::from_utf8(data) {
    Ok(data) => halves::read(data),
    Err(_) => Err(error),
  })
}

/// What a server says about an error: `{"message": "..."}`, or only the text.
pub fn complaint(error: &Value) -> String {
  let message = error["message"].as_str().or(error.as_str());
  message.map_or_else(|| error.to_string(), |message| message.trim().to_owned())
}

/// The status of an error, if `status` is that of the answer: one that began well can still have an error in it, with a
/// status of its own (OpenRouter).
fn status_of(error: &Value, status: u16) -> u64 {
  match status {
    200..300 => error["code"].as_u64().unwrap_or_default(),
    status => status.into(),
  }
}

/// Whether an error can lie in the messages that were sent. Few servers say it, so this is every refusal that has no other
/// reason for certain. `status` is that of the answer.
pub fn in_messages(status: u16, error: &Value) -> bool {
  match status_of(error, status) {
    // The key, the balance, the time, and too many requests.
    401 | 402 | 408 | 429 => false,
    400..500 => true,
    // llama.cpp answers 500 to a picture if its model cannot see: "image input is not supported".
    _ => too_long(error) || complaint(error).contains("image input"),
  }
}

/// Whether an error says that the account has no money left. Only the status and the name of the error count: "You exceeded
/// your current quota, please check your plan and billing details" is what OpenAI says then, and just as well what Gemini
/// says to somebody who has asked too often within a minute.
pub fn no_money(status: u16, error: &Value) -> bool {
  let names = [&error["code"], &error["type"], error];
  let is_named = names.iter().any(|name| name.as_str() == Some("insufficient_quota"));
  is_named || status_of(error, status) == 402
}

/// Whether an error says that the conversation is longer than the model can hold. No two servers say it alike:
/// `context_length_exceeded` (OpenAI, OpenRouter), "maximum context length" (DeepSeek, vLLM), `exceed_context_size_error`
/// (llama.cpp).
pub fn too_long(error: &Value) -> bool {
  let names = [&error["code"], &error["type"], &error["metadata"]["error_type"]];
  let names = names.into_iter().filter_map(Value::as_str).map(Into::into);
  names.chain([complaint(error)]).any(|said| {
    let said = said.to_lowercase().replace('_', " ");
    ["context length", "context size", "context window"]
      .iter()
      .any(|what| said.contains(what))
  })
}

#[derive(Deserialize)]
struct Chunk {
  #[serde(default)]
  choices: Vec<Choice>,
  usage: Option<Tokens>,
  /// Not in DeepSeek's documentation; OpenRouter and vLLM report an error in the middle of an answer like this.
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
