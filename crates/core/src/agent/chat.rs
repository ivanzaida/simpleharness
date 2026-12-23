//! Our own loop, for models behind an OpenAI-compatible API such as DeepSeek's.
//!
//! The API remembers nothing, so each request has the whole conversation in it. Checked against DeepSeek's documentation
//! as it was on 2026-12-22.

use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, RETRY_AFTER};
use reqwest::{Client, RequestBuilder, Response, StatusCode, redirect};
use serde_json::{Value, json};
use tokio::time::sleep;
use url::Url;

use super::{Agent, AgentError, Model, Ran, Standing, Steps, Turn};
use crate::event::{Step, Usage, since_1970};
use crate::here::past_proxy;
use crate::secret::Secret;
use crate::store::Store;
use crate::tools::{ToolCall, Toolbox};
use message::{LeaveOut, Message};
use models::Maker;
use session::{Session, SessionError};
use stream::{Call, Lines, Reply, StreamError, complaint, in_messages, no_money, too_long};

mod message;
mod models;
mod session;
mod stream;

/// The tables of the conversations of this loop, for [`Store`]. Other agents keep their own.
pub(crate) use session::TABLES;

/// A model that never comes to an end would otherwise spend money all night.
const MOST_REQUESTS: usize = 200;
/// How often a request is repeated.
const MOST_REPEATS: u32 = 3;
const FIRST_WAIT: Duration = Duration::from_secs(1);
/// If the server wants to be left alone for longer than this, the person hears of it instead.
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the server may be silent. DeepSeek sends something all the while; a server on this computer says nothing
/// until it has loaded the model.
const LONGEST_SILENCE: Duration = Duration::from_secs(10 * 60);
/// For a question that no model has to answer.
const SHORT_TIMEOUT: Duration = Duration::from_secs(30);
/// In characters. A server may answer an error with a whole page.
const LONGEST_SENTENCE: usize = 600;

pub struct ChatApi {
  name: String,
  base_url: String,
  key: Secret,
  maker: Maker,
  sees: bool,
  first_wait: Duration,
  sessions: Option<Arc<Store>>,
}

/// Why a request has no answer.
struct Refusal {
  error: AgentError,
  /// It can lie in the messages that were sent.
  in_messages: bool,
}

impl From<AgentError> for Refusal {
  /// All that is found out on this side.
  fn from(error: AgentError) -> Self {
    Self {
      error,
      in_messages: false,
    }
  }
}

impl ChatApi {
  /// `name` is what the person calls it, `DeepSeek`; it goes into errors and the tool log. `base_url` is what comes
  /// before `/chat/completions`. A server that wants no key gets none if `key` is empty.
  pub fn new(name: &str, base_url: &str, key: Secret) -> Self {
    let base_url = base_url.trim_end_matches('/');
    Self {
      name: name.into(),
      base_url: base_url.into(),
      maker: Maker::at(base_url),
      sees: false,
      // `set KEY=sk-1 && ...` leaves a space at the end. The server would not count it, and could then repeat a key that
      // is not the one we look for in `without_key`.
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

  /// Whether the models of this API can look at pictures. Without this they are only told that there was one. For the
  /// models of DeepSeek's own API its documentation decides, since one of them can and the other cannot.
  pub fn with_sight(mut self, sees: bool) -> Self {
    self.sees = sees;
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
    let Some(model) = turn.model.or_else(|| self.maker.default_model().map(Into::into)) else {
      return Err(self.failed(format!("{} has no default model. Choose one.", self.name)));
    };
    let known = self.maker.model(&model);
    let sees = known.map_or(self.sees, |known| known.sees);
    let context_window = known.map(|known| known.context_window);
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
    let said = Message::Person {
      text: turn.prompt,
      images: turn.images,
    };
    let session = Session::begin(self.sessions.as_ref(), &self.base_url, turn.session.as_deref(), said).await;
    let mut session = session.map_err(|error| match error {
      SessionError::Gone => AgentError::SessionLost {
        agent: self.name.clone(),
      },
      error => self.not_saved(error),
    })?;

    let body = |messages: &[Message]| {
      let mut body = json!({
        "model": model,
        "messages": message::written(&turn.instructions, messages, sees),
        "tools": tools,
        "stream": true,
        "stream_options": {"include_usage": true},
      });
      if let Some(effort) = &turn.effort {
        body["reasoning_effort"] = effort.as_str().into();
      }
      body
    };

    for request in 1..=MOST_REQUESTS {
      self.converse(&client, &body, sees, &mut session, steps).await?;
      if let Some(usage) = &session.coming.usage {
        let used = used.get_or_insert_default();
        used.input += usage.input;
        used.cached_input += usage.cached_input;
        used.output += usage.output;
        used.context_window = context_window;
      }
      if let Err(error) = self.check_finish(&session.coming, context_window) {
        // It may be too full, and the person should see that.
        tell_context(session.coming.usage.as_ref(), steps).await;
        return Err(error);
      }
      if session.coming.calls.is_empty() {
        self.take_coming(&mut session, steps).await?;
        return Ok(());
      }
      // Nobody would read the answers to the last calls, so they are not run.
      if request < MOST_REQUESTS {
        self.run_calls(&mut session, &*turn.tools, steps).await?;
      }
    }
    Err(self.failed(format!(
      "{} was stopped after {MOST_REQUESTS} requests for one message, so as not to spend money without an end. It goes on \
       if you write that it should.",
      self.name
    )))
  }

  /// Gets the next answer. What the API refuses does not stay in the conversation.
  async fn converse(
    &self,
    client: &Client,
    body: &(impl Fn(&[Message]) -> Value + Sync),
    sees: bool,
    session: &mut Session,
    steps: &Steps,
  ) -> Result<(), AgentError> {
    let request = body(&session.messages);
    let refused = match self.answer(client, &request, session, steps).await {
      Ok(()) => return Ok(()),
      Err(refusal) if refusal.in_messages => refusal.error,
      Err(refusal) => return Err(refusal.error),
    };
    // It can be a picture or a text that a tool gave, but just as well a model that does not exist, and that must not
    // cost the model what the tools have said. Only if the API takes the rest, it was that.
    let mut tried = vec![session.messages.clone()];
    for what in LeaveOut::STEPS {
      let less = what.of(&tried[0], sees);
      if tried.contains(&less) {
        continue;
      }
      session.put(less.clone());
      tried.push(less);
      tracing::info!(
        provider = self.name,
        ?what,
        "the request was refused, and is repeated without a part of it"
      );
      let request = body(&session.messages);
      match self.answer(client, &request, session, steps).await {
        Ok(()) => return Ok(()),
        Err(refusal) if refusal.in_messages => {}
        Err(refusal) => return Err(refusal.error),
      }
    }
    Err(refused)
  }

  /// Sends one request to the model and reads its answer.
  async fn answer(&self, client: &Client, body: &Value, session: &mut Session, steps: &Steps) -> Result<(), Refusal> {
    let url = format!("{}/chat/completions", self.base_url);
    // An error in an answer that began well has left something here.
    session.coming = Reply::default();
    let response = self.send(|| client.post(&url).json(body), Some(steps)).await?;
    match response.status().is_success() {
      true => self.read(response, session, steps).await,
      false => Err(self.refused(response).await),
    }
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
    let client = Client::builder()
      .default_headers(headers)
      .connect_timeout(CONNECT_TIMEOUT)
      .read_timeout(LONGEST_SILENCE)
      // The project's text goes to the address the person set, and nowhere else.
      .redirect(redirect::Policy::none());
    // What is no address cannot be asked either, and that says more about it.
    let client = match Url::parse(&self.base_url) {
      Ok(server) => past_proxy(client, &server),
      Err(_) => client,
    };
    client.build().map_err(|error| {
      self.failed(format!(
        "Connections to {} cannot be set up: {}.",
        self.name,
        cause(&error)
      ))
    })
  }

  /// Asks for something that costs nothing. `None` if the server does not have it.
  async fn look_up(&self, url: &str) -> Result<Option<Value>, AgentError> {
    let client = self.client()?;
    let response = self.send(|| client.get(url).timeout(SHORT_TIMEOUT), None).await;
    let response = response.map_err(|refusal| refusal.error)?;
    match response.status() {
      StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED | StatusCode::NOT_IMPLEMENTED => Ok(None),
      status if status.is_success() => {
        let body = response.bytes().await.map_err(|error| self.unreachable(&error))?;
        // What is no JSON says nothing either.
        Ok(serde_json::from_slice(&body).ok())
      }
      _ => Err(self.refused(response).await.error),
    }
  }

  /// Sends one request, and repeats it while the server is only busy, which it says if there are `steps`. If it stays so,
  /// that is the refusal; any other one is still in the response.
  async fn send(&self, request: impl Fn() -> RequestBuilder, steps: Option<&Steps>) -> Result<Response, Refusal> {
    let mut repeats = 0;
    loop {
      let response = request().send().await.map_err(|error| self.unreachable(&error))?;
      let status = response.status();
      let times = match status {
        StatusCode::INTERNAL_SERVER_ERROR | StatusCode::SERVICE_UNAVAILABLE => 1,
        StatusCode::TOO_MANY_REQUESTS => 5,
        _ => return Ok(response),
      };
      let now = SystemTime::now();
      let told = back_at(response.headers(), now).and_then(|time| time.duration_since(now).ok());
      let told = told.unwrap_or_default();
      // The status alone does not tell a busy server from an account without money, and waiting brings none.
      let refusal = self.refused(response).await;
      let is_busy = !matches!(refusal.error, AgentError::OutOfMoney { .. });
      if !is_busy || repeats == MOST_REPEATS || told > LONGEST_WAIT {
        return Err(refusal);
      }
      let wait = told.max(self.first_wait * times * 2u32.pow(repeats));
      tracing::info!(provider = self.name, %status, ?wait, "the request is repeated");
      repeats += 1;
      if let (Some(steps), Some(at)) = (steps, since_1970(&(SystemTime::now() + wait))) {
        let retry = Step::Retry {
          attempt: repeats + 1,
          of: Some(MOST_REPEATS + 1),
          at,
        };
        steps.send(retry).await;
      }
      sleep(wait).await;
    }
  }

  fn unreachable(&self, error: &reqwest::Error) -> AgentError {
    self.failed(format!(
      "{} cannot be reached at {}: {}.",
      self.name,
      self.base_url,
      cause(error)
    ))
  }

  async fn refused(&self, response: Response) -> Refusal {
    let status = response.status();
    let name = &self.name;
    let until = back_at(response.headers(), SystemTime::now());
    let what = match status {
      StatusCode::UNAUTHORIZED => return AgentError::KeyRefused { provider: name.clone() }.into(),
      StatusCode::PAYMENT_REQUIRED | StatusCode::TOO_MANY_REQUESTS => {
        // Which limit it is, only the server's own words say.
        let said = self.without_key(response.text().await.unwrap_or_default());
        // It can also be a page of HTML or nothing.
        let body = serde_json::from_str::<Value>(&said).unwrap_or_default();
        let said: String = said.chars().take(LONGEST_SENTENCE).collect();
        tracing::info!(provider = name, %status, said, "the account is at its limit");
        let limit = match no_money(status.as_u16(), body.get("error").unwrap_or(&body)) {
          true => self.out_of_money(),
          false => AgentError::AtLimit {
            agent: name.clone(),
            model: None,
            until,
          },
        };
        return limit.into();
      }
      // DeepSeek takes 48 MB, and pictures are in every request again.
      StatusCode::PAYLOAD_TOO_LARGE => {
        return Refusal {
          error: self.too_long(),
          in_messages: true,
        };
      }
      StatusCode::INTERNAL_SERVER_ERROR | StatusCode::SERVICE_UNAVAILABLE => {
        format!("{name} has a fault or is overloaded. Try again later")
      }
      _ => format!("{name} refused the request"),
    };
    // The status says enough where the text cannot be read.
    let text = response.text().await.unwrap_or_default();
    match serde_json::from_str::<Value>(&text) {
      Ok(body) => self.complained(
        &format!("{what} ({status}):"),
        status,
        body.get("error").unwrap_or(&body),
      ),
      Err(_) => Refusal {
        error: self.failed(format!("{what} ({status}).")),
        in_messages: in_messages(status.as_u16(), &Value::Null),
      },
    }
  }

  /// What the server says about an error, behind what we say about it.
  fn complained(&self, what: &str, status: StatusCode, error: &Value) -> Refusal {
    if no_money(status.as_u16(), error) {
      return self.out_of_money().into();
    }
    Refusal {
      in_messages: in_messages(status.as_u16(), error),
      error: match too_long(error) {
        true => self.too_long(),
        false => self.failed(format!("{what} {}.", complaint(error).trim_end_matches('.'))),
      },
    }
  }

  fn out_of_money(&self) -> AgentError {
    AgentError::OutOfMoney {
      agent: self.name.clone(),
    }
  }

  fn too_long(&self) -> AgentError {
    self.failed(format!(
      "The conversation has become too long for this model of {}. Say less at once, begin a new chat, or go on with a \
       model that holds more.",
      self.name
    ))
  }

  fn not_saved(&self, error: impl Error) -> AgentError {
    self.failed(format!("The conversation with {} cannot be saved: {error}.", self.name))
  }

  /// Reads one answer and sends its text on while it comes.
  async fn read(&self, mut response: Response, session: &mut Session, steps: &Steps) -> Result<(), Refusal> {
    let status = response.status();
    let mut lines = Lines::default();
    let mut lost = false;
    while !session.coming.done {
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
        let read = session.coming.read(&line);
        self.pass_on(status, read, session, steps).await?;
      }
      // After the text a call can come for minutes.
      session.save_coming().await.map_err(|error| self.not_saved(error))?;
    }
    // Not every server ends its last line.
    match session.coming.read(&lines.rest()) {
      // It was cut. Whether anything we need is missing is seen by the reason to finish.
      Err(StreamError::Unreadable(_)) => {}
      read => self.pass_on(status, read, session, steps).await?,
    }
    match session.coming.begun || lost {
      true => Ok(()),
      false => Err(self.no_stream(status, &session.coming.instead)),
    }
  }

  /// A 200 that is something else: the address is wrong, or the server cannot do it.
  fn no_stream(&self, status: StatusCode, body: &[u8]) -> Refusal {
    let body = serde_json::from_slice::<Value>(body).unwrap_or_default();
    let what = format!(
      "The address of {}, {}, did not answer with a chat completion stream.",
      self.name, self.base_url
    );
    match &body["error"] {
      Value::Null => self.failed(what).into(),
      error => self.complained(&format!("{what} It said:"), status, error),
    }
  }

  async fn pass_on(
    &self,
    status: StatusCode,
    read: Result<Option<String>, StreamError>,
    session: &mut Session,
    steps: &Steps,
  ) -> Result<(), Refusal> {
    let name = &self.name;
    match read {
      Ok(Some(text)) => {
        session.save_coming().await.map_err(|error| self.not_saved(error))?;
        self.tell_session(session, steps).await;
        steps.send(Step::Text(text)).await;
      }
      Ok(None) => {}
      Err(StreamError::Reported(error)) => {
        let refusal = self.complained(&format!("{name} broke its answer off with an error:"), status, &error);
        // What the model has begun to answer was not refused.
        return Err(Refusal {
          in_messages: refusal.in_messages && session.coming.is_empty(),
          ..refusal
        });
      }
      Err(StreamError::Unreadable(error)) => {
        let sentence = format!("{name} sent something that is not a chat completion: {error}.");
        return Err(self.failed(sentence).into());
      }
    }
    Ok(())
  }

  /// Lets an answer through that is whole.
  fn check_finish(&self, reply: &Reply, context_window: Option<u64>) -> Result<(), AgentError> {
    let name = &self.name;
    Err(self.failed(match reply.finish.as_deref() {
      // Some servers say `stop` after a call as well.
      Some("stop") => return Ok(()),
      Some("tool_calls") if !reply.calls.is_empty() => return Ok(()),
      Some("tool_calls") => format!("{name} wanted to call a tool but did not say which."),
      Some("length") => {
        // DeepSeek has one word for both. With one part in a hundred to spare, for servers count tokens of their own.
        let used = reply.usage.as_ref().map_or(0, |usage| usage.input + usage.output);
        if context_window.is_some_and(|window| used >= window - window / 100) {
          return Err(self.too_long());
        }
        format!(
          "The answer of {name} was cut off: it was longer than allowed, or the conversation is too long. Ask it to go on, \
           or begin a new chat."
        )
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

  /// Keeps the answer that has come, and gives its calls.
  async fn take_coming(&self, session: &mut Session, steps: &Steps) -> Result<Vec<Call>, AgentError> {
    let usage = session.coming.usage.clone();
    let calls = session.take_coming().await.map_err(|error| self.not_saved(error))?;
    self.tell_session(session, steps).await;
    // Behind the name of the conversation, which is the first thing that a turn tells of it.
    tell_context(usage.as_ref(), steps).await;
    Ok(calls)
  }

  async fn tell_session(&self, session: &mut Session, steps: &Steps) {
    if let Some(id) = session.news() {
      steps.send(Step::Session(id)).await;
    }
  }

  /// Runs the calls of the answer that has come, one after the other.
  async fn run_calls(&self, session: &mut Session, tools: &dyn Toolbox, steps: &Steps) -> Result<(), AgentError> {
    for call in self.take_coming(session, steps).await? {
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
      let saved = session.answer(&call.id, &answer).await;
      steps.send(Step::ToolResult { id: call.id, answer }).await;
      saved.map_err(|error| self.not_saved(error))?;
    }
    Ok(())
  }

  /// A server may repeat the key in what it says.
  fn without_key(&self, said: String) -> String {
    match self.key.reveal() {
      "" => said,
      key => said.replace(key, "<key>"),
    }
  }

  /// All our sentences go through here, so that the key is in none.
  fn failed(&self, sentence: String) -> AgentError {
    let sentence = self.without_key(sentence);
    // Cut last, or half of the key could be left at the end.
    AgentError::Failed(match sentence.char_indices().nth(LONGEST_SENTENCE) {
      Some((end, _)) => format!("{}...", &sentence[..end]),
      None => sentence,
    })
  }
}

impl Agent for ChatApi {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    Box::pin(async move {
      let mut used = None;
      let result = self.work(turn, &steps, &mut used).await;
      // Also after a failure: what was used is paid for.
      if let Some(used) = used {
        steps.send(Step::Usage(used)).await;
      }
      // What can be used up is the balance, and that is one for all models.
      result.map(|()| Ran::default())
    })
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async {
      let account = self.look_up(&self.maker.account_url(&self.base_url)).await?;
      // DeepSeek's word for a balance that is used up.
      match account.unwrap_or_default()["is_available"] {
        Value::Bool(false) => Err(self.out_of_money()),
        // The key has no name and no plan.
        _ => Ok(Standing::default()),
      }
    })
  }

  fn standing_knows_the_balance(&self) -> bool {
    self.maker.tells_balance()
  }

  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(async {
      let list = self.look_up(&models::models_url(&self.base_url)).await?;
      Ok(list.map_or(Vec::new(), |list| self.maker.models(&list)))
    })
  }
}

/// How much the conversation has in it after a request that took this. Some servers send nothing but zeros.
async fn tell_context(usage: Option<&Usage>, steps: &Steps) {
  if let Some(usage) = usage.filter(|usage| usage.input > 0) {
    steps.send(Step::Context(usage.input + usage.output)).await;
  }
}

/// When the server can be asked again, if it says so.
fn back_at(headers: &HeaderMap, now: SystemTime) -> Option<SystemTime> {
  let header = |name: &str| headers.get(name)?.to_str().ok().map(str::trim);
  let after = header(RETRY_AFTER.as_str()).and_then(|after| match after.parse() {
    Ok(seconds) => now.checked_add(Duration::try_from_secs_f64(seconds).ok()?),
    Err(_) => {
      let date = jiff::fmt::rfc2822::DateTimeParser::new().parse_timestamp(after);
      date.ok()?.try_into().ok()
    }
  });
  // OpenRouter's, in milliseconds since 1970.
  let reset = || {
    let reset = header("x-ratelimit-reset")?.parse().ok()?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(reset))
  };
  after.or_else(reset).filter(|time| *time > now)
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
  use std::sync::Mutex;

  use axum::Router;
  use axum::extract::Request;
  use tokio_util::sync::CancellationToken;
  use tokio_util::task::AbortOnDropHandle;

  use super::*;
  use crate::agent::start;
  use crate::event::{End, Event};
  use crate::tools::{Image, ToolAnswer, ToolDefinition};

  struct NoTools;

  impl Toolbox for NoTools {
    fn definitions(&self) -> Vec<ToolDefinition> {
      Vec::new()
    }

    fn call<'a>(&'a self, _: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
      panic!("nobody was to call `{}`", call.tool)
    }
  }

  /// DeepSeek's own API, only that it is on this computer and always gives the same answer.
  struct DeepSeek {
    api: ChatApi,
    asked: Arc<Mutex<Vec<(String, Value)>>>,
    _server: AbortOnDropHandle<()>,
  }

  impl DeepSeek {
    async fn that_answers(body: String) -> Self {
      let asked = Arc::new(Mutex::new(Vec::new()));
      let log = asked.clone();
      let router = Router::new().fallback(move |request: Request| async move {
        let path = request.uri().path().to_owned();
        let sent = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap();
        log
          .lock()
          .unwrap()
          .push((path, serde_json::from_slice(&sent).unwrap_or_default()));
        body
      });
      let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
      let url = format!("http://{}/v1", listener.local_addr().unwrap());
      let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
      let mut api = ChatApi::new("DeepSeek", &url, Secret::new("sk-1"));
      api.maker = Maker::DeepSeek;
      Self {
        api,
        asked,
        _server: AbortOnDropHandle::new(server),
      }
    }

    /// One turn with a picture in it.
    async fn turn(self, model: Option<&str>, effort: Option<&str>) -> (Vec<Step>, End, Value) {
      let turn = Turn {
        prompt: "Look.".into(),
        images: vec![Image {
          media_type: "image/png".into(),
          bytes: b"abc"[..].into(),
        }],
        instructions: String::new(),
        workspace: "".into(),
        tools: Arc::new(NoTools),
        model: model.map(Into::into),
        effort: effort.map(Into::into),
        session: None,
      };
      let mut events = start(Arc::new(self.api), turn, CancellationToken::new());
      let mut steps = Vec::new();
      loop {
        match events.recv().await.unwrap() {
          Event::Step(step) => steps.push(step),
          Event::End(end) => return (steps, end, self.asked.lock().unwrap()[0].1.clone()),
        }
      }
    }
  }

  fn answer(finish: &str, input: u64) -> String {
    let choice = json!({"index": 0, "delta": {"content": "Yes."}, "finish_reason": finish});
    let usage = json!({"prompt_tokens": input, "completion_tokens": 1000});
    format!("data: {}\n\n", json!({"choices": [choice], "usage": usage}))
  }

  #[tokio::test]
  async fn chat_treats_the_models_of_deepseek_as_its_documentation_says() {
    let api = DeepSeek::that_answers(answer("stop", 10)).await;
    let (steps, end, asked) = api.turn(None, None).await;
    assert!(matches!(end, End::Done), "{end:?}");
    assert_eq!(steps[1], Step::Context(1010));
    assert!(matches!(&steps[2], Step::Usage(usage) if usage.context_window == Some(1_048_576)));
    assert_eq!(asked["model"], "deepseek-flash");
    assert_eq!(asked.get("reasoning_effort"), None);
    let picture = json!({"type": "image_url", "image_url": {"url": "data:image/png;base64,YWJj"}});
    assert_eq!(asked["messages"][0]["content"][1], picture);

    // This one is told, even if the person has set that the models of this account can see.
    let mut api = DeepSeek::that_answers(answer("stop", 10)).await;
    api.api = api.api.with_sight(true);
    let (_, _, asked) = api.turn(Some("deepseek-v4-pro"), Some("max")).await;
    assert_eq!(asked["reasoning_effort"], "max");
    assert_eq!(
      asked["messages"][0]["content"],
      "Look.\n\n[There was an image here, image/png, but you cannot look at images.]"
    );
  }

  /// DeepSeek says `length` for both.
  #[tokio::test]
  async fn chat_tells_a_long_answer_from_a_long_conversation() {
    for (input, expected) in [(1_047_000, "has become too long"), (10, "was cut off")] {
      let api = DeepSeek::that_answers(answer("length", input)).await;
      let (_, end, _) = api.turn(None, None).await;
      let End::Failed(error) = end else { panic!("{end:?}") };
      assert!(error.to_string().contains(expected), "{error}");
    }
  }

  #[tokio::test]
  async fn chat_asks_deepseek_for_the_balance() {
    let infos = json!([{"currency": "USD", "total_balance": "0.00"}]);
    for available in [true, false] {
      let balance = json!({"is_available": available, "balance_infos": infos});
      let api = DeepSeek::that_answers(balance.to_string()).await;
      match api.api.standing().await {
        Ok(standing) => assert!(available && standing == Standing::default()),
        Err(AgentError::OutOfMoney { agent }) => assert!(!available && agent == "DeepSeek"),
        Err(error) => panic!("{error:?}"),
      }
      assert_eq!(api.asked.lock().unwrap()[0].0, "/user/balance");
      // Others say nothing of it, and a good answer of theirs is no sign that there is something left.
      assert!(api.api.standing_knows_the_balance());
    }
    for other in ["https://openrouter.ai/api/v1", "http://127.0.0.1:11434/v1"] {
      let api = ChatApi::new("Other", other, Secret::new(""));
      assert!(!api.standing_knows_the_balance(), "{other}");
    }
  }

  #[test]
  fn chat_reads_when_the_server_wants_to_be_asked_again() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_797_897_600);
    let later = |seconds| Some(now + Duration::from_secs(seconds));
    let read = |name: &'static str, value: &str| {
      back_at(
        &HeaderMap::from_iter([(reqwest::header::HeaderName::from_static(name), value.parse().unwrap())]),
        now,
      )
    };
    assert_eq!(read("retry-after", "20"), later(20));
    assert_eq!(read("retry-after", " 1.5 "), Some(now + Duration::from_millis(1500)));
    assert_eq!(read("retry-after", "Tue, 22 Dec 2026 00:01:00 GMT"), later(60));
    assert_eq!(read("x-ratelimit-reset", "1797897660000"), later(60));
    // Not later than now, no time at all, or none that there could be.
    for nonsense in [
      "0",
      "-5",
      "soon",
      "",
      "inf",
      "NaN",
      "1e300",
      "Mon, 21 Dec 2026 00:01:00 GMT",
    ] {
      assert_eq!(read("retry-after", nonsense), None, "{nonsense}");
    }
    assert_eq!(read("x-ratelimit-reset", "60"), None);
    assert_eq!(back_at(&HeaderMap::new(), now), None);
  }
}
