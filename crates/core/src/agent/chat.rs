use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesUnordered;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, RETRY_AFTER};
use reqwest::{Client, RequestBuilder, Response, StatusCode, redirect};
use serde_json::{Value, json};
use simpleharness_link::agent::Quota;
use simpleharness_link::settings::base_of_an_api;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::time::sleep;
use url::Url;

use super::{Agent, AgentError, Model, Ran, SIGHT_OF_DEEPSEEK, SIGHT_OF_OPENAI, Source, Standing, Steps, Turn};
use crate::event::{Step, SumsUp, Usage, since_1970};
use crate::halves;
use crate::hands::Largest;
use crate::here::past_proxy;
use crate::reach;
use crate::secret::Secret;
use crate::store::{Store, StoreError};
use crate::tools::delegate::runs_beside_others;
use crate::tools::{ToolCall, Toolbox, computer, find_tools};
use message::{LeaveOut, Message};
pub(super) use models::Maker;
use session::{Session, SessionError};
use shortening::{Context, Weight};
use stream::{Call, Lines, Reply, StreamError, complaint, in_messages, no_money, too_long};

mod message;
mod models;
mod session;
mod shortening;
mod stream;
mod usage;

pub(crate) use session::TABLES;

const MOST_REQUESTS: usize = 200;
const MOST_REPEATS: u32 = 3;
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// A server on this computer says nothing until it has loaded the model.
const LONGEST_SILENCE: Duration = Duration::from_secs(10 * 60);
const SHORT_TIMEOUT: Duration = Duration::from_secs(30);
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

struct Refusal {
  error: AgentError,
  cause: Cause,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
  TooManyTokens,
  TooManyBytes,
  Messages,
  Other,
}

impl Cause {
  fn is_length(self) -> bool {
    matches!(self, Self::TooManyTokens | Self::TooManyBytes)
  }
}

impl From<AgentError> for Refusal {
  fn from(error: AgentError) -> Self {
    Self {
      error,
      cause: Cause::Other,
    }
  }
}

struct Talk<'a> {
  client: Client,
  model: String,
  effort: Option<String>,
  instructions: String,
  tools: Value,
  instructions_and_tools: Weight,
  sees: bool,
  takes_parts: bool,
  session: Session,
  context: Context,
  used: &'a mut Option<Usage>,
  steps: &'a Steps,
}

impl Talk<'_> {
  fn request(&self) -> Value {
    let mut request = self.written(&self.instructions, &self.session.messages);
    request["tools"] = self.tools.clone();
    request
  }

  fn question(&self, text: String) -> Value {
    let question = Message::Person {
      text,
      images: Vec::new(),
    };
    self.written("", &[question])
  }

  fn written(&self, instructions: &str, messages: &[Message]) -> Value {
    let mut request = json!({
      "model": self.model,
      "messages": message::written(instructions, messages, self.sees, self.takes_parts),
      "stream": true,
      "stream_options": {"include_usage": true},
    });
    if let Some(effort) = &self.effort {
      request["reasoning_effort"] = effort.as_str().into();
    }
    request
  }
}

impl ChatApi {
  pub fn new(name: &str, base_url: &str, key: Secret) -> Self {
    let base = Url::parse(base_url).map(|url| base_of_an_api(url).to_string());
    let base_url = base.as_deref().unwrap_or(base_url).trim_end_matches('/');
    Self {
      name: name.into(),
      base_url: base_url.into(),
      maker: Maker::at(base_url),
      sees: false,
      // A space at the end would not be sent, and `without_key` would miss the key when the server repeats it.
      key: Secret::new(key.reveal().trim()),
      first_wait: FIRST_WAIT,
      sessions: None,
    }
  }

  pub fn with_sessions(mut self, store: Arc<Store>) -> Self {
    self.sessions = Some(store);
    self
  }

  /// Does not count for the models of DeepSeek's own API: its documentation says which of them can see.
  pub fn with_sight(mut self, sees: bool) -> Self {
    self.sees = sees;
    self
  }

  pub fn with_first_wait(mut self, wait: Duration) -> Self {
    self.first_wait = wait;
    self
  }

  async fn work(&self, turn: Turn, steps: &Steps, used: &mut Option<Usage>) -> Result<(), AgentError> {
    let Some(model) = turn.model.or_else(|| self.maker.default_model().map(Into::into)) else {
      return Err(self.failed(told!("chat_api.no_default_model", name = &self.name)));
    };
    let known = self.maker.model(&model);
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
    let tools = Value::Array(tools);
    let mut said: Vec<_> = turn.parts.into_iter().map(Message::from).collect();
    if said.is_empty() {
      said.push(Message::Person {
        text: turn.prompt,
        images: turn.images,
      });
    }
    let (id, no_trace) = (turn.session.as_deref(), turn.leaves_no_trace);
    let session = Session::begin(self.sessions.as_ref(), &self.base_url, id, said, no_trace, turn.covers).await;
    let session = session.map_err(|error| match error {
      SessionError::Gone => AgentError::SessionLost {
        agent: self.name.clone(),
      },
      SessionError::Store(error) => self.not_saved(&error),
    })?;
    let mut context = Context::of(known.map(|known| known.context_window));
    // Of its own accord only if the memory of the chat comes too late, or if that is too long for this model.
    context.is_last_resort = no_trace || steps.mail().can_make_room();
    let mut talk = Talk {
      client,
      model,
      effort: turn.effort,
      instructions_and_tools: Weight::of(&[&turn.instructions, &tools.to_string()]),
      instructions: turn.instructions,
      tools,
      sees: known.map_or(self.sees, |known| known.sees),
      takes_parts: true,
      session,
      context,
      used,
      steps,
    };

    for request in 1..=MOST_REQUESTS {
      self.converse(&mut talk).await?;
      talk.context.has_answered();
      let window = talk.context.window;
      add_up(talk.used, talk.session.coming.usage.as_ref(), window);
      if let Err(error) = self.check_finish(&talk.session.coming, window) {
        tell_context(talk.session.coming.usage.as_ref(), steps).await;
        return Err(error);
      }
      if talk.session.coming.calls.is_empty() {
        self.take_coming(&mut talk.session, steps).await?;
        return Ok(());
      }
      // Nobody would read the answers to the last calls, so they are not run.
      if request < MOST_REQUESTS {
        self.run_calls(&mut talk.session, &*turn.tools, steps).await?;
        if steps.mail().wants_room(talk.fullness()).await {
          steps.mail().make_room().await;
        }
        for message in steps.mail().waiting().await {
          talk.session.untaken_mail.push(message.number);
          talk.session.messages.push(message.into());
        }
      }
    }
    let (name, count) = (&self.name, MOST_REQUESTS);
    Err(self.failed(told!("chat_api.too_many_requests", name, count)))
  }

  async fn converse(&self, talk: &mut Talk<'_>) -> Result<(), AgentError> {
    self.keep_room(talk).await?;
    let Some(mut refusal) = self.ask(talk).await? else {
      return Ok(());
    };
    if refusal.cause == Cause::Messages {
      let in_parts = talk.request();
      talk.takes_parts = false;
      if talk.request() != in_parts {
        match self.ask(talk).await? {
          Some(again) => refusal = again,
          None => return Ok(()),
        }
      }
    }
    // Mostly it is a picture that is too much for a limit in bytes, and that must not cost what was said before.
    if refusal.cause == Cause::TooManyBytes {
      let Some(cause) = self.ask_without(&LeaveOut::PICTURES, talk, refusal.cause).await? else {
        return Ok(());
      };
      // Only those of the new message are still there.
      let count = Self::pictures_shown(talk);
      if cause == Cause::TooManyBytes && count > 0 {
        return Err(self.failed(told!("chat_api.picture_too_large", name = &self.name, count)));
      }
      refusal.cause = cause;
    }
    if refusal.cause.is_length() && self.make_room(talk, refusal.cause).await? {
      match self.ask(talk).await? {
        Some(again) => refusal = again,
        None => return Ok(()),
      }
    }
    let steps = match refusal.cause.is_length() {
      true => &LeaveOut::IF_TOO_LONG[..],
      false => &LeaveOut::STEPS,
    };
    if self.ask_without(steps, talk, refusal.cause).await?.is_none() {
      return Ok(());
    }
    let is_no_room = refusal.cause == Cause::TooManyTokens && Self::is_hardly_more_than_instructions_and_tools(talk);
    Err(match is_no_room {
      true => self.failed(told!("chat_api.no_room", name = &self.name)),
      false => refusal.error,
    })
  }

  /// `None` if the model has answered, or else why the last request was refused.
  async fn ask_without(
    &self,
    steps: &[LeaveOut],
    talk: &mut Talk<'_>,
    mut cause: Cause,
  ) -> Result<Option<Cause>, AgentError> {
    // The reason can also be a model that does not exist, and that must not cost what the tools have said. Only if the
    // API takes the rest, the messages were to blame.
    let mut tried = vec![talk.session.messages.clone()];
    for what in steps {
      let less = what.of(&tried[0], talk.sees);
      if tried.contains(&less) {
        continue;
      }
      // A retry can remove the very picture in which the next call counts its points.
      talk.steps.tools.context_changed();
      talk.session.put(less.clone());
      tried.push(less);
      tracing::info!(
        provider = self.name,
        ?what,
        "the request was refused, and is repeated without a part of it"
      );
      match self.ask(talk).await? {
        Some(refusal) => cause = refusal.cause,
        None => return Ok(None),
      }
    }
    Ok(Some(cause))
  }

  /// `None` if the model has answered. `Err` is for what no other message would change.
  async fn ask(&self, talk: &mut Talk<'_>) -> Result<Option<Refusal>, AgentError> {
    let request = talk.request();
    let answered = self.answer(&talk.client, &request, &mut talk.session, talk.steps);
    match answered.await {
      Ok(()) => Ok(None),
      Err(refusal) if refusal.cause != Cause::Other => Ok(Some(refusal)),
      Err(refusal) => Err(refusal.error),
    }
  }

  async fn answer(&self, client: &Client, body: &Value, session: &mut Session, steps: &Steps) -> Result<(), Refusal> {
    let url = format!("{}/chat/completions", self.base_url);
    session.coming = Reply::default();
    let (response, repeats) = self.send(|| client.post(&url).json(body), Some(steps)).await?;
    // It was told that nobody answers, and of a summary that is written nothing else is told until it is there.
    if session.is_aside && repeats > 0 {
      steps.send(Step::SumsUp(SumsUp::Begun)).await;
    }
    match response.status().is_success() {
      true => self.read(response, session, steps).await,
      false => Err(self.refused(response).await),
    }
  }

  fn client(&self) -> Result<Client, AgentError> {
    let mut headers = HeaderMap::new();
    let key = self.key.reveal();
    if !key.is_empty() {
      let value = HeaderValue::from_str(&format!("Bearer {key}")).ok();
      let Some(mut value) = value.filter(|_| key.chars().all(|char| char.is_ascii_graphic())) else {
        return Err(self.failed(told!("chat_api.strange_key", name = &self.name)));
      };
      value.set_sensitive(true);
      headers.insert(AUTHORIZATION, value);
    }
    let client = Client::builder()
      .default_headers(headers)
      .connect_timeout(CONNECT_TIMEOUT)
      .read_timeout(LONGEST_SILENCE)
      // A redirect would take the project's text to an address that the person did not set.
      .redirect(redirect::Policy::none());
    let client = match Url::parse(&self.base_url) {
      Ok(server) => past_proxy(client, &server),
      Err(_) => client,
    };
    client.build().map_err(|error| {
      let why = reach::why(&self.name, &error);
      self.failed(told!("chat_api.no_connections", name = &self.name, why))
    })
  }

  async fn look_up(&self, url: &str) -> Result<Option<Value>, AgentError> {
    let client = self.client()?;
    let response = self.send(|| client.get(url).timeout(SHORT_TIMEOUT), None).await;
    let (response, _) = response.map_err(|refusal| refusal.error)?;
    match response.status() {
      StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED | StatusCode::NOT_IMPLEMENTED => Ok(None),
      status if status.is_success() => {
        let body = response.bytes().await.map_err(|error| self.unreachable(&error))?;
        Ok(halves::read(&body).ok())
      }
      _ => Err(self.refused(response).await.error),
    }
  }

  /// A refusal comes back as `Ok` as well, unless its status is one of a busy server. The number is how often the request
  /// was repeated.
  async fn send(
    &self,
    request: impl Fn() -> RequestBuilder,
    steps: Option<&Steps>,
  ) -> Result<(Response, u32), Refusal> {
    let mut repeats = 0;
    loop {
      let response = request().send().await.map_err(|error| self.unreachable(&error))?;
      let status = response.status();
      let times = match status {
        StatusCode::INTERNAL_SERVER_ERROR | StatusCode::SERVICE_UNAVAILABLE => 1,
        StatusCode::TOO_MANY_REQUESTS => 5,
        _ => return Ok((response, repeats)),
      };
      let now = SystemTime::now();
      let told = back_at(response.headers(), now).and_then(|time| time.duration_since(now).ok());
      let told = told.unwrap_or_default();
      // An account without money can have the same status as a busy server.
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
    let (name, address, why) = (&self.name, &self.base_url, reach::why(&self.name, error));
    self.failed(told!("chat_api.not_reached", name, address, why))
  }

  async fn refused(&self, response: Response) -> Refusal {
    let status = response.status();
    let name = &self.name;
    let until = back_at(response.headers(), SystemTime::now());
    match status {
      StatusCode::UNAUTHORIZED => return AgentError::KeyRefused { provider: name.clone() }.into(),
      StatusCode::PAYMENT_REQUIRED | StatusCode::TOO_MANY_REQUESTS => {
        let said = self.without_key(&response.text().await.unwrap_or_default());
        let body = halves::read::<Value>(&said).unwrap_or_default();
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
      StatusCode::PAYLOAD_TOO_LARGE => {
        return Refusal {
          error: self.too_long(),
          cause: Cause::TooManyBytes,
        };
      }
      _ => {}
    }
    let has_fault = matches!(
      status,
      StatusCode::INTERNAL_SERVER_ERROR | StatusCode::SERVICE_UNAVAILABLE
    );
    let code = status.to_string();
    let text = response.text().await.unwrap_or_default();
    match halves::read::<Value>(&text) {
      Ok(body) => {
        let told = |why: &str| match has_fault {
          true => told!("chat_api.overloaded_because", name, status = code, why),
          false => told!("chat_api.refused_because", name, status = code, why),
        };
        self.complained(told, status, body.get("error").unwrap_or(&body))
      }
      Err(_) => Refusal {
        error: self.failed(match has_fault {
          true => told!("chat_api.overloaded", name, status = code),
          false => told!("chat_api.refused", name, status = code),
        }),
        cause: match in_messages(status.as_u16(), &Value::Null) {
          true => Cause::Messages,
          false => Cause::Other,
        },
      },
    }
  }

  fn complained(&self, told: impl FnOnce(&str) -> Told, status: StatusCode, error: &Value) -> Refusal {
    if no_money(status.as_u16(), error) {
      return self.out_of_money().into();
    }
    let is_too_long = too_long(error);
    Refusal {
      cause: match in_messages(status.as_u16(), error) {
        true if is_too_long => Cause::TooManyTokens,
        true => Cause::Messages,
        false => Cause::Other,
      },
      error: match is_too_long {
        true => self.too_long(),
        false => self.failed(told(complaint(error).trim_end_matches('.'))),
      },
    }
  }

  fn out_of_money(&self) -> AgentError {
    AgentError::OutOfMoney {
      agent: self.name.clone(),
    }
  }

  fn too_long(&self) -> AgentError {
    self.failed(told!("chat_api.too_long", name = &self.name))
  }

  fn not_saved(&self, error: &StoreError) -> AgentError {
    self.failed(told!("chat_api.not_saved", name = &self.name, why = error.told()))
  }

  async fn read(&self, mut response: Response, session: &mut Session, steps: &Steps) -> Result<(), Refusal> {
    let status = response.status();
    let mut lines = Lines::default();
    let mut lost = false;
    while !session.coming.done {
      match response.chunk().await {
        Ok(Some(bytes)) => lines.push(&bytes),
        Ok(None) => break,
        Err(error) => {
          tracing::warn!(
            provider = self.name,
            error = reach::words(&error),
            "the connection broke off"
          );
          lost = true;
          break;
        }
      }
      while let Some(line) = lines.next() {
        let read = session.coming.read(&line);
        self.pass_on(status, read, session, steps).await?;
      }
      // The arguments of a call can come for minutes after the text.
      session.save_coming().await.map_err(|error| self.not_saved(&error))?;
    }
    // Not every server ends its last line.
    match session.coming.read(&lines.rest()) {
      // It was cut. `check_finish` sees whether anything is missing.
      Err(StreamError::Unreadable(_)) => {}
      read => self.pass_on(status, read, session, steps).await?,
    }
    match session.coming.begun || lost {
      true => Ok(()),
      false => Err(self.no_stream(status, &session.coming.instead)),
    }
  }

  fn no_stream(&self, status: StatusCode, body: &[u8]) -> Refusal {
    let body = halves::read::<Value>(body).unwrap_or_default();
    let (name, address) = (&self.name, &self.base_url);
    match &body["error"] {
      Value::Null => self.failed(told!("chat_api.no_stream", name, address)).into(),
      error => {
        let told = |said: &str| told!("chat_api.no_stream_because", name, address, said);
        self.complained(told, status, error)
      }
    }
  }

  async fn pass_on(
    &self,
    status: StatusCode,
    read: Result<stream::Pieces, StreamError>,
    session: &mut Session,
    steps: &Steps,
  ) -> Result<(), Refusal> {
    let name = &self.name;
    // Until the model answers, the API can refuse them. Its thinking and its calls are an answer as well.
    if !session.coming.is_empty() {
      steps.took_all(&mut session.untaken_mail).await;
    }
    match read {
      Ok(stream::Pieces { thought, text }) => {
        if !thought.is_empty() && !session.is_aside {
          steps.send(Step::Thought(thought)).await;
        }
        if text.is_empty() {
          return Ok(());
        }
        session.save_coming().await.map_err(|error| self.not_saved(&error))?;
        self.tell_session(session, steps).await;
        if !session.is_aside {
          steps.send(Step::Text(text)).await;
        }
      }
      Err(StreamError::Reported(error)) => {
        let told = |why: &str| told!("chat_api.broke_off_because", name, why);
        let refusal = self.complained(told, status, &error);
        // What the model has begun to answer was not refused.
        return Err(match session.coming.is_empty() {
          true => refusal,
          false => refusal.error.into(),
        });
      }
      Err(StreamError::Unreadable(error)) => {
        let told = told!("chat_api.not_understood", name, why = error.to_string());
        return Err(self.failed(told).into());
      }
    }
    Ok(())
  }

  fn check_finish(&self, reply: &Reply, context_window: Option<u64>) -> Result<(), AgentError> {
    let name = &self.name;
    Err(self.failed(match reply.finish.as_deref() {
      // Some servers say `stop` after a call as well.
      Some("stop") => return Ok(()),
      Some("tool_calls") if !reply.calls.is_empty() => return Ok(()),
      Some("tool_calls") => told!("chat_api.unnamed_tool", name),
      Some("length") => {
        // DeepSeek has one word for both. One part in a hundred is to spare, for servers count tokens of their own.
        let used = reply.usage.as_ref().map_or(0, both_ways);
        if context_window.is_some_and(|window| used >= window - window / 100) {
          return Err(self.too_long());
        }
        told!("chat_api.cut_off", name)
      }
      Some("content_filter") => told!("chat_api.held_back", name),
      Some("insufficient_system_resource") => told!("chat_api.no_capacity", name),
      Some("aborted") => told!("chat_api.broke_off", name),
      Some(other) => told!("chat_api.unknown_end", name, reason = other),
      None => told!("chat_api.lost", name),
    }))
  }

  async fn take_coming(&self, session: &mut Session, steps: &Steps) -> Result<Vec<Call>, AgentError> {
    let usage = session.coming.usage.clone();
    // Before the conversation is saved with them, for what nobody was told of is given a second time.
    steps.took_all(&mut session.untaken_mail).await;
    let calls = session.take_coming().await.map_err(|error| self.not_saved(&error))?;
    self.tell_session(session, steps).await;
    // Behind the name of the conversation, which has to be the first thing that a turn tells of it.
    tell_context(usage.as_ref(), steps).await;
    Ok(calls)
  }

  async fn tell_session(&self, session: &mut Session, steps: &Steps) {
    if let Some(id) = session.news() {
      steps.send(Step::Session(id)).await;
    }
  }

  async fn run_calls(&self, session: &mut Session, tools: &dyn Toolbox, steps: &Steps) -> Result<(), AgentError> {
    let calls = self.take_coming(session, steps).await?;
    // All others in the order in which the model wants them, for one can need what the one before it has done.
    let is_beside = |one: &Call, next: &Call| runs_beside_others(&one.tool) && runs_beside_others(&next.tool);
    let mut used_computer = false;
    for calls in calls.chunk_by(is_beside) {
      self
        .run_at_once(calls, session, tools, steps, &mut used_computer)
        .await?;
    }
    Ok(())
  }

  async fn run_at_once(
    &self,
    calls: &[Call],
    session: &mut Session,
    tools: &dyn Toolbox,
    steps: &Steps,
    used_computer: &mut bool,
  ) -> Result<(), AgentError> {
    let mut running = FuturesUnordered::new();
    for call in calls.iter().cloned() {
      let (arguments, broken) = match serde_json::from_str(&call.arguments) {
        Ok(arguments) => (arguments, None),
        // The tools refuse a text, and log it like any other call.
        Err(error) => (Value::String(call.arguments), Some(error)),
      };
      let step = ToolCall {
        id: call.id.clone(),
        tool: call.tool,
        arguments,
      };
      if find_tools::targets(&step, computer::NAME) {
        // The model wrote the whole batch before seeing the preceding call's new coordinate system.
        if *used_computer {
          tools.context_changed();
        }
        *used_computer = true;
      }
      steps.send(Step::ToolCall(step.clone())).await;
      running.push(async move {
        let mut answer = tools.call(&self.name, step).await;
        if let Some(error) = broken {
          answer.text = format!("The arguments were not valid JSON: {error}. {}", answer.text);
        }
        (call.id, answer)
      });
    }
    while let Some((id, answer)) = running.next().await {
      let saved = session.answer(&id, &answer).await;
      steps.send(Step::ToolResult { id, answer }).await;
      saved.map_err(|error| self.not_saved(&error))?;
    }
    Ok(())
  }

  /// What an API says loses its full stop within a sentence of ours, and so does a key that it ends with.
  fn without_key(&self, said: &str) -> String {
    match self.key.reveal().trim_end_matches('.') {
      "" => said.to_owned(),
      key => said.replace(key, "<key>"),
    }
  }

  /// Every sentence has to go through here, so that the key is in none.
  fn failed(&self, told: Told) -> AgentError {
    AgentError::Failed(told.each(&|text| {
      let text = self.without_key(text);
      // Cut last, or half of the key could be left at the end.
      match text.char_indices().nth(LONGEST_SENTENCE) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text,
      }
    }))
  }
}

impl Agent for ChatApi {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    Box::pin(async move {
      let mut used = None;
      let result = self.work(turn, &steps, &mut used).await;
      if let Some(used) = used {
        steps.send(Step::Usage(used)).await;
      }
      result.map(|()| Ran::default())
    })
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async {
      let account = self.look_up(&self.maker.account_url(&self.base_url)).await?;
      match account.unwrap_or_default()["is_available"] {
        Value::Bool(false) => Err(self.out_of_money()),
        _ => Ok(Standing::default()),
      }
    })
  }

  fn sight(&self, model: Option<&str>) -> Option<Largest> {
    let known = model
      .or(self.maker.default_model())
      .and_then(|model| self.maker.model(model));
    let size = match self.maker {
      Maker::DeepSeek => SIGHT_OF_DEEPSEEK,
      Maker::OpenRouter | Maker::Other => SIGHT_OF_OPENAI,
    };
    known.map_or(self.sees, |known| known.sees).then_some(size)
  }

  fn takes_messages(&self) -> bool {
    true
  }

  fn standing_knows_the_balance(&self) -> bool {
    self.maker.tells_balance()
  }

  fn source_of_usage(&self) -> Source {
    match self.maker {
      Maker::DeepSeek | Maker::OpenRouter => Source::Server,
      Maker::Other => Source::Nobody,
    }
  }

  fn usage(&self) -> BoxFuture<'_, Result<Option<Quota>, AgentError>> {
    Box::pin(self.asked_for_usage())
  }

  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(async {
      let list = self.look_up(&models::models_url(&self.base_url)).await?;
      let mut models = list.map_or(Vec::new(), |list| self.maker.models(&list, self.sees));
      let key = self.key.reveal();
      if !key.is_empty() {
        for model in &mut models {
          // Dropping ids can change the default or make an empty list accept arbitrary ids.
          if model.id.contains(key) || model.efforts.iter().any(|effort| effort.contains(key)) {
            return Err(AgentError::Failed(told!("chat_api.unsafe_models")));
          }
          if model.name.contains(key) {
            model.name.clone_from(&model.id);
          }
        }
      }
      Ok(models)
    })
  }
}

fn add_up(used: &mut Option<Usage>, new: Option<&Usage>, context_window: Option<u64>) {
  if let Some(new) = new {
    let used = used.get_or_insert_default();
    used.input = used.input.saturating_add(new.input);
    used.cached_input = used.cached_input.saturating_add(new.cached_input);
    used.output = used.output.saturating_add(new.output);
    used.context_window = context_window;
  }
}

/// Some servers send nothing but zeros.
async fn tell_context(usage: Option<&Usage>, steps: &Steps) {
  if let Some(usage) = usage.filter(|usage| usage.input > 0) {
    steps.send(Step::Context(both_ways(usage))).await;
  }
}

fn both_ways(usage: &Usage) -> u64 {
  usage.input.saturating_add(usage.output)
}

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
        leaves_no_trace: false,
        covers: None,
        in_words: None,
        parts: Vec::new(),
      };
      let mut events = start(Arc::new(self.api), turn, CancellationToken::new());
      let mut steps = Vec::new();
      loop {
        match events.recv().await.unwrap() {
          Event::Step(step) => steps.push(step),
          Event::Took(message) => panic!("{message} was given to nobody"),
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

    let mut api = DeepSeek::that_answers(answer("stop", 10)).await;
    api.api = api.api.with_sight(true);
    let (_, _, asked) = api.turn(Some("deepseek-v4-pro"), Some("max")).await;
    assert_eq!(asked["reasoning_effort"], "max");
    assert_eq!(
      asked["messages"][0]["content"],
      "Look.\n\n[There was an image here, image/png, but you cannot look at images.]"
    );
  }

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
