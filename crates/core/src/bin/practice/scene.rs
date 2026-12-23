//! What an agent does during a turn, whatever that is: it speaks, thinks and calls tools, and tells of each like a real one.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::Value;
use simpleharness_core::agent::{Steps, Turn};
use simpleharness_core::event::{Step, Usage};
use simpleharness_core::tools::{ToolAnswer, ToolCall, Toolbox};
use tokio::time::sleep;

use super::place::{Memory, Place};

/// How fast an answer comes: so many letters at once, and the time between.
const PIECE: usize = 24;
const PACE: Duration = Duration::from_millis(15);
/// What the instructions and the tools take of the context before anything is said.
const TOKENS_BEFORE: u64 = 18_000;
/// What a request to a model has beside the answer of the tool.
const TOKENS_OF_A_CALL: u64 = 300;

pub struct Scene<'a> {
  /// As the person knows the agent.
  pub name: &'a str,
  pub place: &'a Place,
  steps: &'a Steps,
  tools: Arc<dyn Toolbox>,
  calls: usize,
  /// The last thing was a text, so the next one is a paragraph of its own.
  spoke: bool,
  tokens: u64,
  window: u64,
  used: Usage,
}

impl<'a> Scene<'a> {
  pub fn new(name: &'a str, place: &'a Place, steps: &'a Steps, turn: &Turn, before: &Memory, window: u64) -> Self {
    Self {
      name,
      place,
      steps,
      tools: turn.tools.clone(),
      calls: 0,
      spoke: false,
      tokens: before.tokens.max(TOKENS_BEFORE) + tokens(&turn.prompt),
      window,
      used: Usage::default(),
    }
  }

  pub async fn say(&mut self, text: &str) {
    self.say_slowly(text, PIECE, PACE).await;
  }

  /// In pieces of at least so many letters, each a while after the one before.
  pub async fn say_slowly(&mut self, text: &str, letters: usize, pace: Duration) {
    if self.spoke {
      self.steps.send(Step::Text("\n\n".into())).await;
    }
    self.spoke = true;
    let mut piece = String::new();
    for word in text.split_inclusive(char::is_whitespace) {
      piece.push_str(word);
      if piece.len() >= letters {
        self.steps.send(Step::Text(std::mem::take(&mut piece))).await;
        sleep(pace).await;
      }
    }
    if !piece.is_empty() {
      self.steps.send(Step::Text(piece)).await;
    }
    self.used.output += tokens(text);
    self.tokens += tokens(text);
  }

  pub async fn think(&self, time: Duration) {
    sleep(time).await;
  }

  /// Calls a tool of ours through the door of this turn, which asks whom it has to ask.
  pub async fn call(&mut self, tool: &str, arguments: Value) -> ToolAnswer {
    self.calls += 1;
    self.spoke = false;
    let call = ToolCall {
      id: format!("call-{}", self.calls),
      tool: tool.into(),
      arguments,
    };
    let (id, asked) = (call.id.clone(), call.arguments.to_string());
    self.steps.send(Step::ToolCall(call.clone())).await;
    let answer = self.tools.call(self.name, call).await;
    let result = Step::ToolResult {
      id,
      answer: answer.clone(),
    };
    self.steps.send(result).await;
    self.used.output += tokens(&asked);
    self.tokens += TOKENS_OF_A_CALL + tokens(&asked) + tokens(&answer.text);
    self.tell_tokens().await;
    answer
  }

  /// The same, and says so if it was refused or failed. Only then there is no answer.
  pub async fn try_to(&mut self, tool: &str, arguments: Value) -> Option<String> {
    let answer = self.call(tool, arguments).await;
    if !answer.failed {
      return Some(answer.text);
    }
    self.say_why(&answer).await;
    None
  }

  /// Why a call was refused or failed.
  pub async fn say_why(&mut self, answer: &ToolAnswer) {
    let why = answer
      .text
      .lines()
      .find(|line| !line.trim().is_empty())
      .unwrap_or("Nobody said why.");
    self.say(&format!("That did not go: {why}")).await;
  }

  /// What the agent is offered beside our own tools, or whether one of ours is there.
  pub fn has(&self, tool: &str) -> bool {
    self.tools.definitions().iter().any(|offered| offered.name == tool)
  }

  /// The values that an argument of a tool can have.
  pub fn choices(&self, tool: &str, argument: &str) -> Vec<String> {
    let offered = self
      .tools
      .definitions()
      .into_iter()
      .find(|offered| offered.name == tool);
    let choices = offered.map(|offered| offered.parameters["properties"][argument]["enum"].clone());
    choices
      .and_then(|choices| serde_json::from_value(choices).ok())
      .unwrap_or_default()
  }

  /// The model does not answer, and is asked again after this time.
  pub async fn wait_for_answer(&mut self, attempt: u32, of: u32, wait: Duration) {
    let at = SystemTime::now() + wait;
    let at = at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let retry = Step::Retry {
      attempt,
      of: Some(of),
      at: at.as_millis() as u64,
    };
    self.steps.send(retry).await;
    sleep(wait).await;
  }

  async fn tell_tokens(&mut self) {
    // A real agent shortens its conversation before it is full.
    self.tokens = self.tokens.min(self.window / 10 * 9);
    self.used.input += self.tokens;
    self.used.cached_input += self.tokens / 10 * 9;
    self.steps.send(Step::Context(self.tokens)).await;
  }

  /// The last that is told of a turn, also of one that failed. Gives how large the conversation is.
  pub async fn end(mut self) -> u64 {
    self.tell_tokens().await;
    let used = Usage {
      context_window: Some(self.window),
      ..self.used
    };
    self.steps.send(Step::Usage(used)).await;
    self.tokens
  }
}

/// About as many as a model would count.
fn tokens(text: &str) -> u64 {
  text.len() as u64 / 4
}

/// A name that nothing has had before.
pub fn unique() -> String {
  let mut bytes = [0; 16];
  getrandom::fill(&mut bytes).expect("Windows always has random numbers");
  bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
