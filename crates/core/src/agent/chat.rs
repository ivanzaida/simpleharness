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

use super::{Agent, AgentError, Model, Standing, Steps, Turn};
use crate::event::{Step, Usage};
use crate::secret::Secret;
use crate::store::Store;
use crate::tools::{ToolCall, Toolbox};
use message::Message;
use models::Maker;
use session::{Session, SessionError};
use stream::{Lines, Reply, StreamError, complaint, too_long};

mod message;
mod models;
mod session;
mod stream;

/// The tables of the conversations of this loop, for [`Store`]. Other agents keep their own.
pub(crate) use session::TABLES;

/// A model that never comes to an end would otherwise spend money all night.
const MOST_REQUESTS: usize = 50;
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
    if let Some(id) = session.id() {
      steps.send(Step::Session(id)).await;
    }

    for request in 1..=MOST_REQUESTS {
      let mut body = json!({
        "model": model,
        "messages": message::written(&turn.instructions, &session.messages, sees),
        "tools": tools,
        "stream": true,
        "stream_options": {"include_usage": true},
      });
      if let Some(effort) = &turn.effort {
        body["reasoning_effort"] = effort.as_str().into();
      }
      let response = self.ask(&client, &body).await?;
      self.read(response, &mut session, steps).await?;
      if let Some(usage) = &session.coming.usage {
        let used = used.get_or_insert_default();
        used.input += usage.input;
        used.cached_input += usage.cached_input;
        used.output += usage.output;
        used.context_window = context_window;
      }
      self.check_finish(&session.coming, context_window)?;
      if session.coming.calls.is_empty() {
        session.take_coming().await.map_err(|error| self.not_saved(error))?;
        return Ok(());
      }
      // Nobody would read the answers to the last calls, so they are not run.
      if request < MOST_REQUESTS {
        self.run_calls(&mut session, &*turn.tools, steps).await?;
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

  /// Asks the model.
  async fn ask(&self, client: &Client, body: &Value) -> Result<Response, AgentError> {
    let url = format!("{}/chat/completions", self.base_url);
    let response = self.send(|| client.post(&url).json(body)).await?;
    match response.status().is_success() {
      true => Ok(response),
      false => Err(self.refused(response).await),
    }
  }

  /// Asks for something that costs nothing. `None` if the server does not have it.
  async fn look_up(&self, url: &str) -> Result<Option<Value>, AgentError> {
    let client = self.client()?;
    let response = self.send(|| client.get(url).timeout(SHORT_TIMEOUT)).await?;
    match response.status() {
      StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED | StatusCode::NOT_IMPLEMENTED => Ok(None),
      status if status.is_success() => {
        let body = response.bytes().await.map_err(|error| self.unreachable(&error))?;
        // What is no JSON says nothing either.
        Ok(serde_json::from_slice(&body).ok())
      }
      _ => Err(self.refused(response).await),
    }
  }

  /// Sends one request, and repeats it while the server is only busy.
  async fn send(&self, request: impl Fn() -> RequestBuilder) -> Result<Response, AgentError> {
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
      if repeats == MOST_REPEATS || told > LONGEST_WAIT {
        return Ok(response);
      }
      let wait = told.max(self.first_wait * times * 2u32.pow(repeats));
      tracing::info!(provider = self.name, %status, ?wait, "the request is repeated");
      sleep(wait).await;
      repeats += 1;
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

  async fn refused(&self, response: Response) -> AgentError {
    let status = response.status();
    let name = &self.name;
    let until = back_at(response.headers(), SystemTime::now());
    let what = match status {
      StatusCode::UNAUTHORIZED => return AgentError::KeyRefused { provider: name.clone() },
      StatusCode::PAYMENT_REQUIRED | StatusCode::TOO_MANY_REQUESTS => {
        // Which limit it is, only the server's own words say.
        let said = self.without_key(response.text().await.unwrap_or_default());
        let said: String = said.chars().take(LONGEST_SENTENCE).collect();
        tracing::info!(provider = name, %status, said, "the account is at its limit");
        return AgentError::AtLimit {
          agent: name.clone(),
          until,
        };
      }
      // DeepSeek takes 48 MB, and pictures are in every request again.
      StatusCode::PAYLOAD_TOO_LARGE => return self.too_long(),
      StatusCode::INTERNAL_SERVER_ERROR | StatusCode::SERVICE_UNAVAILABLE => {
        format!("{name} has a fault or is overloaded. Try again later")
      }
      _ => format!("{name} refused the request"),
    };
    // The status says enough where the text cannot be read.
    let text = response.text().await.unwrap_or_default();
    match serde_json::from_str::<Value>(&text) {
      Ok(body) => self.complained(&format!("{what} ({status}):"), body.get("error").unwrap_or(&body)),
      Err(_) => self.failed(format!("{what} ({status}).")),
    }
  }

  /// What the server says about an error, behind what we say about it.
  fn complained(&self, what: &str, error: &Value) -> AgentError {
    match too_long(error) {
      true => self.too_long(),
      false => self.failed(format!("{what} {}.", complaint(error).trim_end_matches('.'))),
    }
  }

  fn too_long(&self) -> AgentError {
    self.failed(format!(
      "The conversation has become too long for this model of {}. Begin a new chat, or go on with a model that holds more.",
      self.name
    ))
  }

  fn not_saved(&self, error: impl Error) -> AgentError {
    self.failed(format!("The conversation with {} cannot be saved: {error}.", self.name))
  }

  /// Reads one answer and sends its text on while it comes.
  async fn read(&self, mut response: Response, session: &mut Session, steps: &Steps) -> Result<(), AgentError> {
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
        self.pass_on(session.coming.read(&line), steps).await?;
      }
      session.save_coming().await.map_err(|error| self.not_saved(error))?;
    }
    // Not every server ends its last line.
    match session.coming.read(&lines.rest()) {
      // It was cut. Whether anything we need is missing is seen by the reason to finish.
      Err(StreamError::Unreadable(_)) => {}
      read => self.pass_on(read, steps).await?,
    }
    match session.coming.begun || lost {
      true => Ok(()),
      false => Err(self.no_stream(&session.coming.instead)),
    }
  }

  /// A 200 that is something else: the address is wrong, or the server cannot do it.
  fn no_stream(&self, body: &[u8]) -> AgentError {
    let body = serde_json::from_slice::<Value>(body).unwrap_or_default();
    let what = format!(
      "The address of {}, {}, did not answer with a chat completion stream.",
      self.name, self.base_url
    );
    match &body["error"] {
      Value::Null => self.failed(what),
      error => self.complained(&format!("{what} It said:"), error),
    }
  }

  async fn pass_on(&self, read: Result<Option<String>, StreamError>, steps: &Steps) -> Result<(), AgentError> {
    let name = &self.name;
    match read {
      Ok(Some(text)) => steps.send(Step::Text(text)).await,
      Ok(None) => {}
      Err(StreamError::Reported(error)) => {
        return Err(self.complained(&format!("{name} broke its answer off with an error:"), &error));
      }
      Err(StreamError::Unreadable(error)) => {
        return Err(self.failed(format!("{name} sent something that is not a chat completion: {error}.")));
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

  /// Runs the calls of the answer that has come, one after the other.
  async fn run_calls(&self, session: &mut Session, tools: &dyn Toolbox, steps: &Steps) -> Result<(), AgentError> {
    let calls = session.take_coming().await.map_err(|error| self.not_saved(error))?;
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

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async {
      let account = self.look_up(&self.maker.account_url(&self.base_url)).await?;
      // DeepSeek's word for a balance that is used up.
      match account.unwrap_or_default()["is_available"] {
        Value::Bool(false) => Err(AgentError::AtLimit {
          agent: self.name.clone(),
          until: None,
        }),
        // The key has no name and no plan.
        _ => Ok(Standing::default()),
      }
    })
  }

  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(async {
      let list = self.look_up(&models::models_url(&self.base_url)).await?;
      Ok(list.map_or(Vec::new(), |list| self.maker.models(&list)))
    })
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
    assert!(matches!(&steps[1], Step::Usage(usage) if usage.context_window == Some(1_048_576)));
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
        Err(AgentError::AtLimit { agent, until: None }) => assert!(!available && agent == "DeepSeek"),
        Err(error) => panic!("{error:?}"),
      }
      assert_eq!(api.asked.lock().unwrap()[0].0, "/user/balance");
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
