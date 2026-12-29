use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::future::join_all;
use serde_json::Value;
use simpleharness_core::agent::{Fullness, Steps, Turn};
use simpleharness_core::event::{Step, SumsUp, Usage};
use simpleharness_core::tools::{ToolAnswer, ToolCall, Toolbox};
use tokio::time::sleep;

use super::place::{Memory, Place};
use super::site::Site;
use super::told::in_short;

const PIECE: usize = 24;
const PACE: Duration = Duration::from_millis(15);
const TOKENS_BEFORE: u64 = 18_000;
const TOKENS_OF_A_CALL: u64 = 300;

pub struct Scene<'a> {
  pub name: &'a str,
  pub place: &'a Place,
  pub site: &'a Site,
  pub workspace: PathBuf,
  steps: &'a Steps,
  tools: Arc<dyn Toolbox>,
  calls: usize,
  spoke: bool,
  tokens: u64,
  window: u64,
  used: Usage,
}

impl<'a> Scene<'a> {
  pub fn new(
    name: &'a str,
    place: &'a Place,
    site: &'a Site,
    steps: &'a Steps,
    turn: &Turn,
    before: &Memory,
    window: u64,
  ) -> Self {
    Self {
      name,
      place,
      site,
      workspace: turn.workspace.clone(),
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

  pub async fn aloud(&self) {
    let lines = [
      "The import stops at the first blank line.",
      "The reader passes it to the parser.",
      "The parser needs four fields.",
      "An empty line gives it just one.",
      "Should the parser accept fewer fields?",
      "That would hide broken rows too.",
      "The reader can skip empty lines first.",
      "That leaves the parser strict.",
    ];
    for line in lines {
      self.steps.send(Step::Thought(format!("{line}\n"))).await;
      self.think(Duration::from_secs(1)).await;
    }
  }

  pub async fn think(&self, time: Duration) {
    sleep(time).await;
  }

  pub async fn call(&mut self, tool: &str, arguments: Value) -> ToolAnswer {
    let answers = self.call_at_once(tool, vec![arguments]).await;
    answers.into_iter().next().expect("each call has an answer")
  }

  pub async fn call_at_once(&mut self, tool: &str, all: Vec<Value>) -> Vec<ToolAnswer> {
    self.spoke = false;
    let mut calls = Vec::new();
    for arguments in all {
      self.calls += 1;
      let call = ToolCall {
        id: format!("call-{}", self.calls),
        tool: tool.into(),
        arguments,
      };
      let asked = tokens(&call.arguments.to_string());
      self.used.output += asked;
      self.tokens += TOKENS_OF_A_CALL + asked;
      self.steps.send(Step::ToolCall(call.clone())).await;
      calls.push(call);
    }
    let run = async |call: ToolCall| {
      let id = call.id.clone();
      let answer = self.tools.call(self.name, call).await;
      let result = Step::ToolResult {
        id,
        answer: answer.clone(),
      };
      self.steps.send(result).await;
      answer
    };
    let answers = join_all(calls.into_iter().map(run)).await;
    self.tokens += answers.iter().map(|answer| tokens(&answer.text)).sum::<u64>();
    self.tell_tokens().await;
    let full = Fullness {
      holds: Some(self.tokens),
      fits: Some(self.window),
    };
    if self.steps.mail().wants_room(full).await {
      self.steps.mail().make_room().await;
    }
    self.hear().await;
    answers
  }

  async fn hear(&mut self) {
    for message in self.steps.mail().waiting().await {
      self.steps.took(message.number).await;
      self.spoke = false;
      self.tokens += tokens(&message.text);
      if message.is_from_app {
        let short = in_short(&message.text);
        let said = format!("The app has told me this while I worked:\n\n{short}\nI go on.");
        self.say(&said).await;
        continue;
      }
      let quoted: String = message.text.lines().map(|line| format!("> {line}\n")).collect();
      let pictures = match message.images.len() {
        0 => String::new(),
        1 => " There was a picture with it.".into(),
        count => format!(" There were {count} pictures with it."),
      };
      self
        .say(&format!(
          "You wrote this while I worked:\n\n{quoted}\nI go on.{pictures}"
        ))
        .await;
    }
  }

  pub async fn try_to(&mut self, tool: &str, arguments: Value) -> Option<String> {
    let answer = self.call(tool, arguments).await;
    if !answer.failed {
      return Some(answer.text);
    }
    self.say_why(&answer).await;
    None
  }

  pub async fn say_why(&mut self, answer: &ToolAnswer) {
    let inside = answer.text.split_once(" begins -----\n");
    let why = inside
      .map_or(&*answer.text, |(_, inside)| inside)
      .lines()
      .find(|line| !line.trim().is_empty())
      .unwrap_or("Nobody said why.");
    self.say(&format!("That did not go: {why}")).await;
  }

  pub fn has(&self, tool: &str) -> bool {
    self.tools.definitions().iter().any(|offered| offered.name == tool)
  }

  pub fn takes(&self, tool: &str, argument: &str) -> bool {
    let mut all = self.tools.definitions().into_iter();
    let offered = all.find(|offered| offered.name == tool);
    offered.is_some_and(|offered| !offered.parameters["properties"][argument].is_null())
  }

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

  pub fn is_nearly_full(&mut self) {
    self.tokens = self.window / 100 * 95;
  }

  pub async fn sum_up(&mut self, time: Duration) {
    self.tokens = self.window / 10 * 9;
    self.tell_tokens().await;
    self.steps.send(Step::SumsUp(SumsUp::Begun)).await;
    sleep(time).await;
    self.steps.send(Step::SumsUp(SumsUp::Done)).await;
    self.used.input += self.tokens;
    self.tokens = self.window / 5;
  }

  async fn tell_tokens(&mut self) {
    // A real agent shortens its conversation before it is full.
    self.tokens = self.tokens.min(self.window / 100 * 95);
    self.used.input += self.tokens;
    self.used.cached_input += self.tokens / 10 * 9;
    self.steps.send(Step::Context(self.tokens)).await;
  }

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

pub fn unique() -> String {
  let mut bytes = [0; 16];
  getrandom::fill(&mut bytes).expect("Windows always has random numbers");
  bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
