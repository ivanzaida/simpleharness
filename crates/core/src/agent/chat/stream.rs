//! Reads the stream of a chat completion: lines `data: {...}`, each with a piece of the answer.
//!
//! Written after the documentation of DeepSeek's API as it was on 2026-12-22. What only DeepSeek sends is optional.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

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
}

#[derive(Debug, Default)]
pub struct Call {
  pub id: String,
  pub tool: String,
  /// As the model wrote them, which is not always JSON.
  pub arguments: String,
}

/// Each reads on after the provider's name.
#[derive(Debug, thiserror::Error)]
pub enum StreamError {
  #[error("sent something that is not a chat completion: {0}")]
  Unreadable(#[from] serde_json::Error),
  #[error("broke its answer off with an error: {0}")]
  Reported(String),
}

impl Reply {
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
    let chunk: Chunk = serde_json::from_slice(data)?;
    if let Some(error) = chunk.error {
      return Err(StreamError::Reported(complaint(&error)));
    }
    if let Some(usage) = chunk.usage {
      self.usage = Some(usage.into());
    }
    // OpenAI sends the usage in a chunk of its own, without a choice.
    let Some(choice) = chunk.choices.into_iter().next() else {
      return Ok(None);
    };
    if choice.finish_reason.is_some() {
      self.finish = choice.finish_reason;
    }
    let delta = choice.delta.unwrap_or_default();
    if let Some(reasoning) = delta.reasoning_content {
      self.reasoning.get_or_insert_default().push_str(&reasoning);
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
      call.arguments += &function.arguments.unwrap_or_default();
    }
    let text = delta.content.filter(|text| !text.is_empty());
    self.text += text.as_deref().unwrap_or_default();
    Ok(text)
  }
}

/// What a server says about an error: `{"message": "..."}`, or only the text.
pub fn complaint(error: &Value) -> String {
  let message = error["message"].as_str().or(error.as_str());
  message.map_or_else(|| error.to_string(), |message| message.trim().to_owned())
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
  content: Option<String>,
  reasoning_content: Option<String>,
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
  arguments: Option<String>,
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
