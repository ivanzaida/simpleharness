//! One connection to one server, from the greeting until it breaks.

use std::sync::{Arc, PoisonError};
use std::time::Duration;

use rmcp::handler::client::ClientHandler;
use rmcp::model::{
  ClientCapabilities, ClientConfig, ErrorCode, Implementation, MetaObject, PaginatedRequestParams, ProtocolVersion,
  SubscriptionFilter, Tool,
};
use rmcp::service::{
  ClientCacheConfig, ClientInitializeError, ClientLifecycleMode, NotificationContext, Peer, RoleClient, RunningService,
  RxJsonRpcMessage, ServiceError, TxJsonRpcMessage, serve_client_with_lifecycle,
};
use rmcp::transport::streamable_http_client::StreamableHttpError;
use rmcp::transport::{DynamicTransportError, Transport};
use tokio::sync::{Notify, SetOnce};
use tokio::time::{sleep, timeout};
use tokio_util::task::AbortOnDropHandle;

use super::message::Missing;
use super::program::{self, Guard, Launch};
use super::tool;
use super::values::{self, Hidden};
use super::web::{self, Fault, Refusal, Tokens};
use crate::keys::Keys;
use crate::mcp::{Server, ServerPlace, SignIn};

/// A server that always has one more page of tools would keep us for ever.
const MOST_PAGES: usize = 100;
/// In characters, of what a server says in a state or a refusal.
const MOST_SAID: usize = 300;
/// More than a program and its pipes get to end.
const LONGEST_GOODBYE: Duration = Duration::from_secs(8);

/// Why there is no connection. The sentences are for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
  /// It may be gone the next time.
  Passing(String),
  /// The same, and the server is there. What it does already goes on.
  Busy(String),
  /// It stays until somebody changes something.
  Lasting(String),
  NeedsSignIn {
    /// The `WWW-Authenticate` header of the refusal, if there was one.
    challenge: Option<String>,
  },
}

#[derive(Clone, Debug)]
pub struct Broken {
  pub trouble: Trouble,
  /// The end of what the program wrote about itself, empty for a server on the web.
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

/// What it takes to connect to a server beside what the person has set.
pub struct Means {
  pub keys: Arc<dyn Keys>,
  pub sign_in: Option<Arc<SignIn>>,
  pub hidden: Hidden,
  /// How long it may take until the server has told us its tools.
  pub limit: Duration,
}

pub struct Connection {
  service: RunningService<RoleClient, Ear>,
  /// Set once it is over, by whoever notices first.
  over: Arc<SetOnce<Broken>>,
  changed: Arc<Notify>,
  /// They wait for the program's end, and for news of a server that has to be asked for them.
  _watchers: Vec<AbortOnDropHandle<()>>,
}

/// Hears what a server says by itself. We offer it neither a model nor the person, and rmcp says so to a server that asks
/// for them all the same.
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

/// A list of a server, from all its pages.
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

/// Connects, and asks for the tools. Dropping it ends what it has started.
pub async fn connect(server: &Arc<Server>, means: &Means) -> Result<(Connection, Listed<Tool>), Broken> {
  match greet(server, means, ClientLifecycleMode::Initialize).await {
    // A server that only knows the protocol of 2026-07-28 has no such greeting. It is asked in its own way, on a new
    // connection. The older way comes first, for nearly all servers still speak it, and some programs end when they
    // are asked something new.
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
  /// The server is there, and does not know the greeting.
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
  let begun = prepare(server, means, changed.clone())
    .await
    .map_err(Trouble::Lasting)?;
  let (greeting, guard, last) = match begun {
    Begun::Program(pipe, guard) => {
      let greeting = timeout(means.limit, greeted(ear, pipe, lifecycle)).await;
      (greeting, Some(guard), None)
    }
    Begun::Web(transport, last) => {
      let line = Line {
        transport,
        over: over.clone(),
      };
      let greeting = timeout(means.limit, greeted(ear, line, lifecycle)).await;
      (greeting, None, Some(last))
    }
  };

  let trouble = match greeting {
    Ok(Ok((service, tools))) => {
      let mut watchers = Vec::new();
      if let Some(guard) = guard {
        watchers.push(AbortOnDropHandle::new(tokio::spawn(wait(guard, over.clone()))));
      }
      if has_to_be_asked_for_news(&service) {
        let listen = listen(service.peer().clone(), changed.clone());
        watchers.push(AbortOnDropHandle::new(tokio::spawn(listen)));
      }
      let connection = Connection {
        service,
        over,
        changed,
        _watchers: watchers,
      };
      return Ok((connection, tools));
    }
    Ok(Err(error)) => error,
    Err(_) => Unwelcome::Trouble(Trouble::Passing(format!(
      "The server did not answer within {}.",
      spoken(means.limit)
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
      let broke_off = || Trouble::Passing("The server broke off the connection.".into());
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

/// Reads the locked values, and starts the program if it is one. The error is for the person.
async fn prepare(server: &Arc<Server>, means: &Means, changed: Arc<Notify>) -> Result<Begun, String> {
  let (server, keys, hidden) = (server.clone(), means.keys.clone(), means.hidden.clone());
  let tokens = means.sign_in.clone().map(|sign_in| sign_in as Arc<dyn Tokens>);
  let prepare = move || match &server.place {
    ServerPlace::Web { url, headers, .. } => {
      let headers = values::fill("header", headers, &*keys, &hidden)?;
      web::transport(url, headers, tokens, hidden, changed).map(|(web, last)| Begun::Web(web, last))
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
        environment: values::fill("variable", environment, &*keys, &hidden)?,
      };
      program::start(launch, hidden).map(|(pipe, guard)| Begun::Program(pipe, guard))
    }
  };
  // Were this dropped halfway, the program would be dropped with it, and end.
  tokio::task::spawn_blocking(prepare)
    .await
    .unwrap_or_else(|_| Err("The connection could not be prepared.".into()))
}

/// Why a server did not take us in.
enum Unwelcome {
  Trouble(Trouble),
  /// It broke off.
  Gone,
  /// It does not know the way we have greeted it.
  Greeting(String),
}

async fn greeted<T: Transport<RoleClient> + 'static>(
  ear: Ear,
  transport: T,
  lifecycle: ClientLifecycleMode,
) -> Result<(RunningService<RoleClient, Ear>, Listed<Tool>), Unwelcome> {
  let service = serve_client_with_lifecycle(ear, transport, lifecycle)
    .await
    .map_err(|error| match error {
      ClientInitializeError::JsonRpcError(error) => Unwelcome::Greeting(format!(
        "The server refused the connection: {}",
        sentence(&short(&error.message))
      )),
      ClientInitializeError::NoCompatibleProtocolVersion { .. } => {
        Unwelcome::Greeting("The server speaks a version of MCP that simpleharness does not know.".into())
      }
      ClientInitializeError::ConnectionClosed(_) => Unwelcome::Gone,
      ClientInitializeError::TransportError { error, .. } => met(&error).map_or(Unwelcome::Gone, Unwelcome::Trouble),
      _ => Unwelcome::Trouble(Trouble::Lasting(
        "The server answered the greeting with something that is not MCP.".into(),
      )),
    })?;
  // It would give an answer once more for as long as the server allows, and an expired one when the server is gone.
  service.set_response_cache_config(ClientCacheConfig::disabled()).await;
  let tools = tools(&service).await.map_err(|error| match error {
    ServiceError::TransportClosed => Unwelcome::Gone,
    ServiceError::TransportSend(error) => met(&error).map_or(Unwelcome::Gone, Unwelcome::Trouble),
    ServiceError::McpError(error) => Unwelcome::Trouble(Trouble::Lasting(format!(
      "The server did not tell its tools: {}",
      sentence(&short(&error.message))
    ))),
    _ => Unwelcome::Trouble(Trouble::Lasting(
      "The server told its tools in a way that is not MCP.".into(),
    )),
  })?;
  Ok((service, tools))
}

/// What stands behind an error of the transport. `None` if that says nothing: it comes from a program, or rmcp has hung up
/// before.
pub fn met(error: &DynamicTransportError) -> Option<Trouble> {
  let broke = || Trouble::Passing("The connection to the server broke.".into());
  match error.error.downcast_ref::<Refusal>()? {
    StreamableHttpError::TransportChannelClosed => None,
    refusal => Some(understood(refusal).unwrap_or_else(broke)),
  }
}

/// `None` for what is only about the way of the messages.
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

/// Whether the server has certainly not begun with what was asked.
pub fn never_begun(error: &DynamicTransportError) -> bool {
  let refusal = error.error.downcast_ref::<Refusal>();
  matches!(
    refusal,
    Some(StreamableHttpError::Client(
      Fault::Lost(_) | Fault::Busy(_) | Fault::Refused(_)
    ))
  )
}

/// On one line, and no more than a person reads. What is hidden has to be so before: the beginning of a key would not be
/// known again.
pub fn short(text: &str) -> String {
  let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
  match text.char_indices().nth(MOST_SAID) {
    Some((end, _)) => format!("{} ...", &text[..end]),
    None => text,
  }
}

/// So that something can follow after it.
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

fn has_to_be_asked_for_news(peer: &Peer<RoleClient>) -> bool {
  peer.peer_info().is_some_and(|server| {
    let tells = server.capabilities.tools.as_ref().and_then(|tools| tools.list_changed);
    server.protocol_version >= ProtocolVersion::V_2026_07_28 && tells == Some(true)
  })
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

/// One page of a list, the mark of the next one, and what was put beside it.
type Page<T> = (Vec<T>, Option<String>, Option<MetaObject>);

/// As rmcp's own `list_all_...` does it, but that only gives the entries, and nothing of what is [`Missing`].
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
async fn listen(peer: Peer<RoleClient>, changed: Arc<Notify>) {
  let mut pause = Duration::from_secs(1);
  loop {
    let news = SubscriptionFilter::builder().tools_list_changed().build();
    match peer.listen(news).await {
      Ok(mut news) => {
        // They may have changed before it listened.
        changed.notify_one();
        while let Ok(Some(_)) = news.next().await {
          pause = Duration::from_secs(1);
          changed.notify_one();
        }
      }
      // It has nothing to tell.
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

  /// Waits until the server is gone.
  pub async fn over(&self) -> Broken {
    self.over.wait().await.clone()
  }

  /// Waits until the server may have other tools, or may be gone.
  pub async fn changed(&self) {
    self.changed.notified().await;
  }

  /// Has somebody look whether the server is still there.
  pub fn look_again(&self) {
    self.changed.notify_one();
  }

  /// Whoever has seen that the server is gone tells it to all others.
  pub fn give_up(&self, trouble: Trouble) {
    let _ = self.over.set(trouble.into());
  }

  pub async fn tools(&self) -> Result<Listed<Tool>, ServiceError> {
    tools(&self.service).await
  }

  /// Hangs up, and waits until the server has let go. A program has ended after this.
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
    let broken = Trouble::Passing("The connection to the server broke.".into());
    let _ = self.over.set(broken.into());
  }
}

#[cfg(test)]
mod tests {
  use rmcp::model::MetaObject;
  use rmcp::service::ServiceError;
  use serde_json::json;

  use super::{Listed, Missing, all_pages};

  /// Three pages with one entry each. What is missing on them is said beside it.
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
