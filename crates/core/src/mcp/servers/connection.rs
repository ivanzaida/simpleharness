use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use rmcp::handler::client::ClientHandler;
use rmcp::model::{
  ClientCapabilities, ClientConfig, ClientRequest, DiscoverRequest, DiscoverRequestParams, ErrorCode, Implementation,
  MetaObject, PaginatedRequestParams, ProtocolVersion, ServerResult, SubscriptionFilter, Tool,
};
use rmcp::service::{
  ClientCacheConfig, ClientInitializeError, ClientLifecycleMode, NotificationContext, Peer, PeerRequestOptions,
  RoleClient, RunningService, RxJsonRpcMessage, ServiceError, TxJsonRpcMessage, serve_client_with_lifecycle,
};
use rmcp::transport::streamable_http_client::StreamableHttpError;
use rmcp::transport::{DynamicTransportError, Transport};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::sync::{Notify, SetOnce};
use tokio::time::{sleep, timeout};
use tokio_util::task::AbortOnDropHandle;

use super::message::Missing;
use super::program::{self, Guard, Launch};
use super::tool;
use super::values::{self, Hidden, Kind};
use super::web::{self, Fault, Refusal, Tokens};
use super::words::{Heard, Words};
use crate::keys::Keys;
use crate::mcp::{Server, ServerPlace, SignIn};

const MOST_PAGES: usize = 100;
const MOST_SAID: usize = 300;
const LONGEST_GOODBYE: Duration = Duration::from_secs(8);
const LONGEST_GREETING: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
  Passing(Told),
  /// Unlike with `Passing` the server is there, and what it does already goes on.
  Busy(Told),
  /// The server is not tried again until somebody asks for it, so this is not for what may pass.
  Lasting(Told),
  NeedsSignIn {
    challenge: Option<String>,
  },
}

#[derive(Clone, Debug)]
pub struct Broken {
  pub trouble: Trouble,
  pub output: String,
}

impl From<Trouble> for Broken {
  fn from(trouble: Trouble) -> Self {
    Self {
      trouble,
      output: String::new(),
    }
  }
}

pub struct Means {
  pub keys: Arc<dyn Keys>,
  pub sign_in: Option<Arc<SignIn>>,
  pub hidden: Hidden,
  pub limit: Duration,
}

pub struct Connection {
  service: RunningService<RoleClient, Ear>,
  over: Arc<SetOnce<Broken>>,
  changed: Arc<Notify>,
  may_have_restarted: Arc<AtomicBool>,
  greeting_timed_out: AtomicBool,
  heard: Heard,
  _watchers: Vec<AbortOnDropHandle<()>>,
}

pub struct Ear {
  changed: Arc<Notify>,
}

impl ClientHandler for Ear {
  fn get_info(&self) -> ClientConfig {
    let us = Implementation::new("simpleharness", env!("CARGO_PKG_VERSION"));
    let mut info = ClientConfig::new(ClientCapabilities::default(), us);
    info.protocol_version = ProtocolVersion::LATEST_WITH_INITIALIZE;
    info
  }

  async fn on_tool_list_changed(&self, _: NotificationContext<RoleClient>) {
    self.changed.notify_one();
  }
}

pub struct Listed<T> {
  pub entries: Vec<T>,
  pub missing: Missing,
}

impl<T> Default for Listed<T> {
  fn default() -> Self {
    Self {
      entries: Vec::new(),
      missing: Missing::default(),
    }
  }
}

pub async fn connect(server: &Arc<Server>, means: &Means) -> Result<(Connection, Listed<Tool>), Broken> {
  match greet(server, means, ClientLifecycleMode::Initialize).await {
    // The newer way comes second, for some programs end when they are asked something new.
    Err(refused) if refused.greeting => {
      let modern = ClientLifecycleMode::Discover {
        preferred_versions: vec![ProtocolVersion::V_2026_07_28],
      };
      greet(server, means, modern).await.map_err(|_| refused.broken)
    }
    connected => connected.map_err(|refused| refused.broken),
  }
}

struct Refused {
  broken: Broken,
  greeting: bool,
}

impl<T: Into<Broken>> From<T> for Refused {
  fn from(broken: T) -> Self {
    Self {
      broken: broken.into(),
      greeting: false,
    }
  }
}

async fn greet(
  server: &Arc<Server>,
  means: &Means,
  lifecycle: ClientLifecycleMode,
) -> Result<(Connection, Listed<Tool>), Refused> {
  let changed = Arc::new(Notify::new());
  let over = Arc::new(SetOnce::new());
  let ear = Ear {
    changed: changed.clone(),
  };
  let heard = Heard::new(means.hidden.clone());
  let begun = prepare(server, means, changed.clone(), heard.clone())
    .await
    .map_err(Trouble::Lasting)?;
  let (greeting, guard, last) = match begun {
    Begun::Program(pipe, guard) => {
      let greeting = timeout(means.limit, greeted(ear, &heard, pipe, lifecycle)).await;
      (greeting, Some(guard), None)
    }
    Begun::Web(transport, last) => {
      let line = Line {
        transport,
        over: over.clone(),
      };
      let greeting = timeout(means.limit, greeted(ear, &heard, line, lifecycle)).await;
      (greeting, None, Some(last))
    }
  };

  let trouble = match greeting {
    Ok(Ok((service, tools))) => {
      let may_have_restarted = Arc::new(AtomicBool::default());
      let mut watchers = Vec::new();
      if let Some(guard) = guard {
        watchers.push(AbortOnDropHandle::new(tokio::spawn(wait(guard, over.clone()))));
      }
      if has_to_be_asked_for_news(&service) {
        let listen = listen(service.peer().clone(), changed.clone(), may_have_restarted.clone());
        watchers.push(AbortOnDropHandle::new(tokio::spawn(listen)));
      }
      let connection = Connection {
        service,
        over,
        changed,
        may_have_restarted,
        greeting_timed_out: AtomicBool::default(),
        heard,
        _watchers: watchers,
      };
      return Ok((connection, tools));
    }
    Ok(Err(error)) => error,
    Err(_) => Unwelcome::Trouble(Trouble::Passing(told!(
      "server.no_answer",
      count = means.limit.as_secs()
    ))),
  };
  // Nothing holds the pipe any more, so the program ends or is ended.
  let end = match guard {
    Some(guard) => guard.await.ok(),
    None => None,
  };
  let last = last.and_then(|last| last.lock().unwrap_or_else(PoisonError::into_inner).take());
  let (ended, output) = end.map_or_else(Default::default, |end| (Some(Trouble::Passing(end.why)), end.output));
  Err(match trouble {
    Unwelcome::Trouble(trouble) => Broken { trouble, output }.into(),
    Unwelcome::Gone => {
      let broke_off = || Trouble::Passing(told!("server.broke_off"));
      let trouble = ended.or(last).unwrap_or_else(broke_off);
      Broken { trouble, output }.into()
    }
    Unwelcome::Greeting(why) => Refused {
      broken: Broken {
        trouble: Trouble::Lasting(why),
        output,
      },
      greeting: true,
    },
  })
}

enum Begun {
  Program(program::Pipe, Guard),
  Web(rmcp::transport::StreamableHttpClientTransport<web::Web>, web::Last),
}

async fn prepare(server: &Arc<Server>, means: &Means, changed: Arc<Notify>, heard: Heard) -> Result<Begun, Told> {
  let (server, keys, hidden) = (server.clone(), means.keys.clone(), means.hidden.clone());
  let tokens = means.sign_in.clone().map(|sign_in| sign_in as Arc<dyn Tokens>);
  let prepare = move || match &values::opened(&server.place, &*keys, &hidden)? {
    ServerPlace::Web { url, headers, .. } => {
      let headers = values::fill(Kind::Header, headers, &*keys, &hidden)?;
      web::transport(&server.name, url, headers, tokens, hidden, changed, heard)
        .map(|(web, last)| Begun::Web(web, last))
    }
    ServerPlace::Program {
      command,
      arguments,
      folder,
      environment,
    } => {
      let launch = Launch {
        command,
        arguments,
        folder: folder.as_deref(),
        environment: values::fill(Kind::Variable, environment, &*keys, &hidden)?,
      };
      program::start(launch, hidden).map(|(pipe, guard)| Begun::Program(pipe, guard))
    }
  };
  // Were this dropped halfway, the program would be dropped with it, and end.
  tokio::task::spawn_blocking(prepare)
    .await
    .unwrap_or_else(|_| Err(told!("server.not_prepared")))
}

enum Unwelcome {
  Trouble(Trouble),
  Gone,
  Greeting(Told),
}

async fn greeted<T: Transport<RoleClient> + 'static>(
  ear: Ear,
  heard: &Heard,
  transport: T,
  lifecycle: ClientLifecycleMode,
) -> Result<(RunningService<RoleClient, Ear>, Listed<Tool>), Unwelcome> {
  let service = serve_client_with_lifecycle(ear, transport, lifecycle)
    .await
    .map_err(|error| match error {
      ClientInitializeError::JsonRpcError(error) => {
        let why = sentence(&short(&heard.failure(&error.message)));
        Unwelcome::Greeting(told!("server.greeting_refused", why))
      }
      ClientInitializeError::NoCompatibleProtocolVersion { .. } => Unwelcome::Greeting(told!("server.other_version")),
      ClientInitializeError::ConnectionClosed(_) => Unwelcome::Gone,
      ClientInitializeError::TransportError { error, .. } => met(&error).map_or(Unwelcome::Gone, Unwelcome::Trouble),
      _ => Unwelcome::Trouble(Trouble::Lasting(told!("server.greeting_not_mcp"))),
    })?;
  let server = service.peer_info();
  heard.greeted(server.as_ref().and_then(|server| server.instructions.as_deref()));
  // rmcp would give an expired answer once more when the server is gone.
  service.set_response_cache_config(ClientCacheConfig::disabled()).await;
  let tools = tools(&service).await.map_err(|error| match error {
    ServiceError::TransportClosed => Unwelcome::Gone,
    ServiceError::TransportSend(error) => met(&error).map_or(Unwelcome::Gone, Unwelcome::Trouble),
    ServiceError::McpError(error) => {
      let why = sentence(&short(&heard.failure(&error.message)));
      Unwelcome::Trouble(Trouble::Lasting(told!("server.tools_not_told", why)))
    }
    _ => Unwelcome::Trouble(Trouble::Lasting(told!("server.tools_not_mcp"))),
  })?;
  Ok((service, tools))
}

/// `None` if the error says nothing: it comes from a program, or rmcp has hung up before.
pub fn met(error: &DynamicTransportError) -> Option<Trouble> {
  let broke = || Trouble::Passing(told!("server.connection_broke"));
  match error.error.downcast_ref::<Refusal>()? {
    StreamableHttpError::TransportChannelClosed => None,
    refusal => Some(understood(refusal).unwrap_or_else(broke)),
  }
}

pub fn understood(refusal: &Refusal) -> Option<Trouble> {
  let challenge = |challenge: &str| Trouble::NeedsSignIn {
    challenge: Some(challenge.to_owned()).filter(|challenge| !challenge.is_empty()),
  };
  Some(match refusal {
    StreamableHttpError::AuthRequired(error) => challenge(&error.www_authenticate_header),
    StreamableHttpError::InsufficientScope(error) => challenge(&error.www_authenticate_header),
    StreamableHttpError::Client(fault) => match fault {
      Fault::Lost(why) | Fault::Broke(why) => Trouble::Passing(why.clone()),
      Fault::Busy(why) | Fault::Unanswered(why) => Trouble::Busy(why.clone()),
      Fault::Refused(why) | Fault::Unreadable(why) => Trouble::Lasting(why.clone()),
    },
    _ => return None,
  })
}

pub fn never_begun(error: &DynamicTransportError) -> bool {
  let refusal = error.error.downcast_ref::<Refusal>();
  matches!(
    refusal,
    Some(StreamableHttpError::Client(
      Fault::Lost(_) | Fault::Busy(_) | Fault::Refused(_)
    ))
  )
}

/// Keys have to be hidden before this: the beginning of one that is cut would not be known again.
pub fn short(text: &str) -> String {
  let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
  match text.char_indices().nth(MOST_SAID) {
    Some((end, _)) => format!("{} ...", &text[..end]),
    None => text,
  }
}

pub fn sentence(said: &str) -> String {
  let said = said.trim();
  match said.ends_with(['.', '!', '?']) {
    true => said.to_owned(),
    false => format!("{said}."),
  }
}

pub fn spoken(time: Duration) -> String {
  match time.as_secs() {
    1 => "1 second".into(),
    seconds => format!("{seconds} seconds"),
  }
}

fn has_no_session(peer: &Peer<RoleClient>) -> bool {
  let server = peer.peer_info();
  server.is_some_and(|server| server.protocol_version >= ProtocolVersion::V_2026_07_28)
}

fn has_to_be_asked_for_news(peer: &Peer<RoleClient>) -> bool {
  let tells = peer
    .peer_info()
    .and_then(|server| server.capabilities.tools.as_ref()?.list_changed);
  has_no_session(peer) && tells == Some(true)
}

async fn tools(peer: &Peer<RoleClient>) -> Result<Listed<Tool>, ServiceError> {
  if peer
    .peer_info()
    .is_none_or(|server| server.capabilities.tools.is_none())
  {
    return Ok(Listed::default());
  }
  let mut listed = all_pages(MOST_PAGES, |page| async {
    let page = peer.list_tools(page).await?;
    let tools: Vec<_> = page.tools.into_iter().filter_map(tool::told).collect();
    Ok((tools, page.next_cursor, page.meta))
  })
  .await?;
  let all = listed.entries.len();
  listed.entries.retain(tool::is_seen_whole);
  listed.missing.names = all - listed.entries.len();
  Ok(listed)
}

type Page<T> = (Vec<T>, Option<String>, Option<MetaObject>);

/// Not rmcp's own `list_all_...`, which says nothing of what is [`Missing`].
pub async fn all_pages<T, A>(
  most: usize,
  ask: impl Fn(Option<PaginatedRequestParams>) -> A,
) -> Result<Listed<T>, ServiceError>
where
  A: Future<Output = Result<Page<T>, ServiceError>>,
{
  let mut listed = Listed::default();
  let mut cursor = None;
  for _ in 0..most {
    let page = PaginatedRequestParams::default().with_cursor(cursor);
    let (entries, next, meta) = ask(Some(page)).await?;
    listed.entries.extend(entries);
    listed.missing.add(Missing::of(meta.as_ref()));
    cursor = next;
    if cursor.is_none() {
      return Ok(listed);
    }
  }
  Err(ServiceError::ListPaginationExceeded { max_pages: most })
}

async fn wait(guard: Guard, over: Arc<SetOnce<Broken>>) {
  if let Ok(end) = guard.await {
    let _ = over.set(Broken {
      trouble: Trouble::Passing(end.why),
      output: end.output,
    });
  }
}

/// Since 2026-07-28 a server says that its tools are others only to those who listen for it.
async fn listen(peer: Peer<RoleClient>, changed: Arc<Notify>, may_have_restarted: Arc<AtomicBool>) {
  let mut pause = Duration::from_secs(1);
  loop {
    let news = SubscriptionFilter::builder().tools_list_changed().build();
    match peer.listen(news).await {
      Ok(mut news) => {
        // Before it listened, the server may have changed its tools or been started again.
        may_have_restarted.store(true, Ordering::Relaxed);
        changed.notify_one();
        while let Ok(Some(_)) = news.next().await {
          pause = Duration::from_secs(1);
          changed.notify_one();
        }
      }
      Err(ServiceError::McpError(error)) if error.code == ErrorCode::METHOD_NOT_FOUND => return,
      Err(_) => {}
    }
    if peer.is_transport_closed() {
      return;
    }
    sleep(pause).await;
    pause = (pause * 2).min(Duration::from_secs(60));
  }
}

impl Connection {
  pub fn service(&self) -> &RunningService<RoleClient, Ear> {
    &self.service
  }

  pub fn has_documents(&self) -> bool {
    self
      .service
      .peer_info()
      .is_some_and(|server| server.capabilities.resources.is_some())
  }

  pub fn words(&self) -> Option<Words> {
    self.heard.words()
  }

  pub async fn over(&self) -> Broken {
    self.over.wait().await.clone()
  }

  /// Also when the server may be gone, not only when it may have other tools.
  pub async fn changed(&self) {
    self.changed.notified().await;
  }

  pub fn look_again(&self) {
    self.may_have_restarted.store(true, Ordering::Relaxed);
    self.changed.notify_one();
  }

  pub fn take_greeting_timed_out(&self) -> bool {
    self.greeting_timed_out.swap(false, Ordering::Relaxed)
  }

  pub fn give_up(&self, trouble: Trouble) {
    let _ = self.over.set(trouble.into());
  }

  pub async fn tools(&self) -> Result<Listed<Tool>, ServiceError> {
    // Only a server that has forgotten our session is greeted anew by rmcp itself.
    if has_no_session(&self.service) && self.may_have_restarted.swap(false, Ordering::Relaxed) {
      self.hear_anew().await;
    }
    tools(&self.service).await
  }

  async fn hear_anew(&self) {
    let greeting = ClientRequest::DiscoverRequest(DiscoverRequest::new(DiscoverRequestParams {}));
    // rmcp lets this wait for the calls that are under way, and all newer ones wait for this.
    let options = PeerRequestOptions::with_timeout(LONGEST_GREETING);
    let answer = match self.service.send_cancellable_request(greeting, options).await {
      Ok(asked) => asked.await_response().await,
      Err(error) => Err(error),
    };
    match answer {
      Ok(ServerResult::DiscoverResult(server)) => self.heard.greeted(server.instructions.as_deref()),
      Ok(_) => {}
      Err(error) => {
        self.may_have_restarted.store(true, Ordering::Relaxed);
        let timed_out = matches!(error, ServiceError::Timeout { .. });
        self.greeting_timed_out.store(timed_out, Ordering::Relaxed);
        let why = short(&self.heard.failure(&error.to_string()));
        tracing::debug!(why, "an MCP server was not heard anew");
      }
    }
  }

  pub async fn close(&self) {
    let given_up = self.over.get().is_some();
    self.service.cancellation_token().cancel();
    if !given_up && timeout(LONGEST_GOODBYE, self.over.wait()).await.is_err() {
      tracing::warn!("an MCP server did not let go of the connection");
    }
  }
}

/// Tells when rmcp lets go of the transport, which it does not say in any other way.
struct Line<T> {
  transport: T,
  over: Arc<SetOnce<Broken>>,
}

impl<T: Transport<RoleClient>> Transport<RoleClient> for Line<T> {
  type Error = T::Error;

  fn send(
    &mut self,
    message: TxJsonRpcMessage<RoleClient>,
  ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
    self.transport.send(message)
  }

  fn receive(&mut self) -> impl Future<Output = Option<RxJsonRpcMessage<RoleClient>>> + Send {
    self.transport.receive()
  }

  fn close(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send {
    self.transport.close()
  }
}

impl<T> Drop for Line<T> {
  fn drop(&mut self) {
    let broken = Trouble::Passing(told!("server.connection_broke"));
    let _ = self.over.set(broken.into());
  }
}

#[cfg(test)]
mod tests {
  use rmcp::model::MetaObject;
  use rmcp::service::ServiceError;
  use serde_json::json;

  use super::{Listed, Missing, all_pages};

  async fn listed(most: usize) -> Result<Listed<usize>, ServiceError> {
    all_pages(most, |page| async {
      let number = page.unwrap().cursor.map_or(0, |cursor| cursor.parse().unwrap());
      let missing = json!({"simpleharness/missing": {"entries": number, "pages": number == 1}});
      let next = (number < 2).then(|| (number + 1).to_string());
      Ok((
        vec![number],
        next,
        serde_json::from_value::<Option<MetaObject>>(missing).unwrap(),
      ))
    })
    .await
  }

  #[tokio::test]
  async fn servers_have_lists_of_several_pages_but_not_of_endless_ones() {
    let all = listed(3).await.unwrap();
    assert_eq!(all.entries, [0, 1, 2]);
    assert_eq!(
      all.missing,
      Missing {
        entries: 3,
        names: 0,
        pages: true
      }
    );
    let endless = listed(2).await;
    assert!(matches!(
      endless,
      Err(ServiceError::ListPaginationExceeded { max_pages: 2 })
    ));
  }
}
