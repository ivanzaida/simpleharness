//! Our own loop, for models behind an OpenAI-compatible API such as DeepSeek's.
//!
//! The API remembers nothing, so each request has the whole turn in it. Checked against DeepSeek's documentation as it
//! was on 2026-12-22.

use std::collections::HashSet;
use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};
use reqwest::{Client, Response, StatusCode, Url, redirect};
use serde_json::{Value, json};
use tokio::time::sleep;

use super::{Agent, AgentError, Steps, Turn};
use crate::event::{Step, Usage};
use crate::secret::Secret;
use crate::store::Store;
use crate::tools::{ToolCall, Toolbox};
use stream::{Lines, Reply, StreamError, complaint};

mod stream;

/// A model that never comes to an end would otherwise spend money all night.
const MOST_REQUESTS: usize = 50;
/// How often a request is repeated.
const MOST_REPEATS: u32 = 3;
const FIRST_WAIT: Duration = Duration::from_secs(1);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the server may be silent. DeepSeek sends something all the while; a server on this computer says nothing
/// until it has loaded the model.
const LONGEST_SILENCE: Duration = Duration::from_secs(10 * 60);
/// In characters. A server may answer an error with a whole page.
const LONGEST_SENTENCE: usize = 600;

pub struct ChatApi {
  name: String,
  base_url: String,
  key: Secret,
  first_wait: Duration,
  sessions: Option<Arc<Store>>,
}

/// The table of the conversations of this loop, for [`Store`]. Other agents keep their own.
pub(crate) const TABLES: &str = "";

impl ChatApi {
  /// `name` is what the person calls it, `DeepSeek`; it goes into errors and the tool log. `base_url` is what comes
  /// before `/chat/completions`. A server that wants no key gets none if `key` is empty.
  pub fn new(name: &str, base_url: &str, key: Secret) -> Self {
    Self {
      name: name.into(),
      base_url: base_url.trim_end_matches('/').into(),
      // `set KEY=sk-1 && ...` leaves a space at the end. The server would not count it, and could then repeat a key that
      // is not the one we look for in `failed`.
      key: Secret::new(key.reveal().trim()),
      first_wait: FIRST_WAIT,
      sessions: None,
    }
  }

  /// Keeps the conversations, so that a later turn can go on with one. Without this each turn begins a new one.
  pub fn with_sessions(mut self, store: Arc<Store>) -> Self {
    self.sessions = Some(store);
    self
  }

  /// How long to wait before a request is repeated for the first time. Each further wait is twice as long, and all are
  /// five times as long if the server was asked too often. Tests take a short one.
  pub fn with_first_wait(mut self, wait: Duration) -> Self {
    self.first_wait = wait;
    self
  }

  /// Asks, runs the tools the model calls, and asks again, until it calls none.
  async fn work(&self, turn: Turn, steps: &Steps, used: &mut Option<Usage>) -> Result<(), AgentError> {
    let Some(model) = turn.model.or_else(|| default_model(&self.base_url).map(Into::into)) else {
      return Err(self.failed(format!("{} has no default model. Choose one.", self.name)));
    };
    let client = self.client()?;
    let tools: Vec<_> = turn
      .tools
      .definitions()
      .into_iter()
      .map(|tool| {
        let function = json!({"name": tool.name, "description": tool.description, "parameters": tool.parameters});
        json!({"type": "function", "function": function})
      })
      .collect();
    let mut messages = vec![json!({"role": "user", "content": turn.prompt})];
    let mut ids = HashSet::new();

    for request in 1..=MOST_REQUESTS {
      let response = self
        .ask(
          &client,
          &json!({
            "model": model,
            "messages": messages,
            "tools": tools,
            "stream": true,
            "stream_options": {"include_usage": true},
          }),
        )
        .await?;
      let reply = self.read(response, steps).await?;
      if let Some(usage) = &reply.usage {
        let used = used.get_or_insert_default();
        used.input += usage.input;
        used.cached_input += usage.cached_input;
        used.output += usage.output;
      }
      self.check_finish(&reply)?;
      if reply.calls.is_empty() {
        return Ok(());
      }
      // Nobody would read the answers to the last calls, so they are not run.
      if request < MOST_REQUESTS {
        self
          .run_calls(reply, &*turn.tools, &mut messages, &mut ids, steps)
          .await;
      }
    }
    Err(self.failed(format!(
      "{} was still calling tools after {MOST_REQUESTS} requests, so the turn was stopped.",
      self.name
    )))
  }

  fn client(&self) -> Result<Client, AgentError> {
    let mut headers = HeaderMap::new();
    let key = self.key.reveal();
    if !key.is_empty() {
      // A header may have a space in it, a key may not: the server would take only a part of it for the key.
      let value = HeaderValue::from_str(&format!("Bearer {key}")).ok();
      let Some(mut value) = value.filter(|_| key.chars().all(|char| char.is_ascii_graphic())) else {
        return Err(self.failed(format!(
          "The key for {} has characters in it that no key has. Check that it was copied whole and alone.",
          self.name
        )));
      };
      // Keeps it out of what the HTTP library logs.
      value.set_sensitive(true);
      headers.insert(AUTHORIZATION, value);
    }
    Client::builder()
      .default_headers(headers)
      .connect_timeout(CONNECT_TIMEOUT)
      .read_timeout(LONGEST_SILENCE)
      // The project's text goes to the address the person set, and nowhere else.
      .redirect(redirect::Policy::none())
      .build()
      .map_err(|error| self.failed(format!("Connections to {} cannot be set up: {}.", self.name, cause(&error))))
  }

  /// Sends one request, and repeats it while the server is only busy.
  async fn ask(&self, client: &Client, body: &Value) -> Result<Response, AgentError> {
    let url = format!("{}/chat/completions", self.base_url);
    let mut repeats = 0;
    loop {
      let response = client.post(&url).json(body).send().await.map_err(|error| {
        self.failed(format!(
          "{} cannot be reached at {}: {}.",
          self.name,
          self.base_url,
          cause(&error)
        ))
      })?;
      let status = response.status();
      if status.is_success() {
        return Ok(response);
      }
      let times = match status {
        StatusCode::INTERNAL_SERVER_ERROR | StatusCode::SERVICE_UNAVAILABLE => 1,
        StatusCode::TOO_MANY_REQUESTS => 5,
        _ => return Err(self.refused(response).await),
      };
      if repeats == MOST_REPEATS {
        return Err(self.refused(response).await);
      }
      let wait = self.first_wait * times * 2u32.pow(repeats);
      tracing::info!(provider = self.name, %status, ?wait, "the request is repeated");
      sleep(wait).await;
      repeats += 1;
    }
  }

  async fn refused(&self, response: Response) -> AgentError {
    let status = response.status();
    let name = &self.name;
    let what = match status {
      StatusCode::UNAUTHORIZED => return AgentError::KeyRefused { provider: name.clone() },
      StatusCode::PAYMENT_REQUIRED => {
        return self.failed(format!(
          "The balance of the {name} account is used up. Add to it and try again."
        ));
      }
      StatusCode::TOO_MANY_REQUESTS => format!("{name} is asked too often. Try again later"),
      StatusCode::INTERNAL_SERVER_ERROR | StatusCode::SERVICE_UNAVAILABLE => {
        format!("{name} has a fault or is overloaded. Try again later")
      }
      _ => format!("{name} refused the request"),
    };
    // The status says enough where the text cannot be read.
    let text = response.text().await.unwrap_or_default();
    let said = serde_json::from_str::<Value>(&text)
      .ok()
      .map(|body| complaint(body.get("error").unwrap_or(&body)));
    self.failed(match said {
      Some(said) => format!("{what} ({status}): {}.", said.trim_end_matches('.')),
      None => format!("{what} ({status})."),
    })
  }

  /// Reads one answer and sends its text on while it comes.
  async fn read(&self, mut response: Response, steps: &Steps) -> Result<Reply, AgentError> {
    let mut reply = Reply::default();
    let mut lines = Lines::default();
    let mut lost = false;
    while !reply.done {
      match response.chunk().await {
        Ok(Some(bytes)) => lines.push(&bytes),
        Ok(None) => break,
        Err(error) => {
          tracing::warn!(provider = self.name, error = cause(&error), "the connection broke off");
          lost = true;
          break;
        }
      }
      while let Some(line) = lines.next() {
        self.pass_on(reply.read(&line), steps).await?;
      }
    }
    // Not every server ends its last line.
    match reply.read(&lines.rest()) {
      // It was cut. Whether anything we need is missing is seen by the reason to finish.
      Err(StreamError::Unreadable(_)) => {}
      read => self.pass_on(read, steps).await?,
    }
    if !reply.begun && !lost {
      return Err(self.no_stream(&reply.instead));
    }
    Ok(reply)
  }

  /// A 200 that is something else: the address is wrong, or the server cannot do it.
  fn no_stream(&self, body: &[u8]) -> AgentError {
    let body = serde_json::from_slice::<Value>(body).unwrap_or_default();
    let said = match &body["error"] {
      Value::Null => String::new(),
      error => format!(" It said: {}.", complaint(error).trim_end_matches('.')),
    };
    self.failed(format!(
      "The address of {}, {}, did not answer with a chat completion stream.{said}",
      self.name, self.base_url
    ))
  }

  async fn pass_on(&self, read: Result<Option<String>, StreamError>, steps: &Steps) -> Result<(), AgentError> {
    match read {
      Ok(Some(text)) => steps.send(Step::Text(text)).await,
      Ok(None) => {}
      Err(error) => {
        let error = error.to_string();
        return Err(self.failed(format!("{} {}.", self.name, error.trim_end_matches('.'))));
      }
    }
    Ok(())
  }

  /// Lets an answer through that is whole.
  fn check_finish(&self, reply: &Reply) -> Result<(), AgentError> {
    let name = &self.name;
    Err(self.failed(match reply.finish.as_deref() {
      // Some servers say `stop` after a call as well.
      Some("stop") => return Ok(()),
      Some("tool_calls") if !reply.calls.is_empty() => return Ok(()),
      Some("tool_calls") => format!("{name} wanted to call a tool but did not say which."),
      Some("length") => {
        format!("The answer of {name} was cut off: it was longer than allowed, or the conversation is too long.")
      }
      Some("content_filter") => format!("The content filter of {name} held the answer back."),
      Some("insufficient_system_resource") => {
        format!("{name} did not have the capacity to finish its answer. Try again later.")
      }
      Some("aborted") => format!("{name} broke its answer off. Try again."),
      Some(other) => format!("{name} ended its answer for a reason we do not know: {other}."),
      None => format!("The connection to {name} broke off in the middle of the answer. Try again."),
    }))
  }

  /// Runs the calls of an answer one after the other, and adds the answer and what came back to the messages.
  async fn run_calls(
    &self,
    reply: Reply,
    tools: &dyn Toolbox,
    messages: &mut Vec<Value>,
    ids: &mut HashSet<String>,
    steps: &Steps,
  ) {
    let mut calls: Vec<_> = reply.calls.into_values().collect();
    for call in &mut calls {
      // Some servers give no ids or begin again with every answer. DeepSeek refuses a request with an id twice.
      if call.id.is_empty() || ids.contains(&call.id) {
        call.id = (ids.len()..)
          .map(|n| format!("harness_{n}"))
          .find(|id| !ids.contains(id))
          .unwrap_or_default();
      }
      ids.insert(call.id.clone());
      // How some servers write a call without arguments.
      if call.arguments.trim().is_empty() {
        call.arguments = "{}".into();
      }
    }

    let asked: Vec<_> = calls
      .iter()
      .map(|call| {
        let function = json!({"name": call.tool, "arguments": call.arguments});
        json!({"id": call.id, "type": "function", "function": function})
      })
      .collect();
    let content = Some(reply.text).filter(|text| !text.is_empty());
    let mut message = json!({"role": "assistant", "content": content, "tool_calls": asked});
    // DeepSeek answers 400 if it is missing where there was one. Others need not know the field.
    if let Some(reasoning) = reply.reasoning {
      message["reasoning_content"] = reasoning.into();
    }
    messages.push(message);

    for call in calls {
      let (arguments, broken) = match serde_json::from_str(&call.arguments) {
        Ok(arguments) => (arguments, None),
        // The tools refuse a text and log it, like any other call.
        Err(error) => (Value::String(call.arguments), Some(error)),
      };
      let step = ToolCall {
        id: call.id.clone(),
        tool: call.tool,
        arguments,
      };
      steps.send(Step::ToolCall(step.clone())).await;
      let mut answer = tools.call(&self.name, step).await;
      if let Some(error) = broken {
        // The tools cannot know that it was meant to be an object, nor where it broke.
        answer.text = format!("The arguments were not valid JSON: {error}. {}", answer.text);
      }
      messages.push(json!({"role": "tool", "tool_call_id": call.id, "content": answer.text}));
      steps.send(Step::ToolResult { id: call.id, answer }).await;
    }
  }

  /// All our sentences go through here: a server may repeat the key in what it says.
  fn failed(&self, sentence: String) -> AgentError {
    let sentence = match self.key.reveal() {
      "" => sentence,
      key => sentence.replace(key, "<key>"),
    };
    // Cut last, or half of the key could be left at the end.
    AgentError::Failed(match sentence.char_indices().nth(LONGEST_SENTENCE) {
      Some((end, _)) => format!("{}...", &sentence[..end]),
      None => sentence,
    })
  }
}

impl Agent for ChatApi {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async move {
      let mut used = None;
      let result = self.work(turn, &steps, &mut used).await;
      // Also after a failure: what was used is paid for.
      if let Some(used) = used {
        steps.send(Step::Usage(used)).await;
      }
      result
    })
  }
}

/// Only DeepSeek's own API is sure to have its model.
fn default_model(base_url: &str) -> Option<&'static str> {
  let url = Url::parse(base_url).ok()?;
  (url.host_str() == Some("api.deepseek.com")).then_some("deepseek-flash")
}

/// What is at the bottom of an error. The HTTP library only says "error sending request".
fn cause(error: &reqwest::Error) -> String {
  let mut deepest: &dyn Error = error;
  while let Some(source) = deepest.source() {
    deepest = source;
  }
  deepest.to_string().trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
  use super::default_model;

  #[test]
  fn only_the_address_of_deepseek_has_a_default_model() {
    assert_eq!(default_model("https://api.deepseek.com"), Some("deepseek-flash"));
    assert_eq!(default_model("https://API.deepseek.com/v1"), Some("deepseek-flash"));
    assert_eq!(default_model("https://api.deepseek.com.example.org"), None);
    assert_eq!(default_model("http://127.0.0.1:11434/v1"), None);
    assert_eq!(default_model("api.deepseek.com"), None);
  }
}
