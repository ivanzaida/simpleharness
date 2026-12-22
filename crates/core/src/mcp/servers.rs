//! The connections to the servers, and their tools.
//!
//! Each server that is on has a task that keeps its connection: it connects, asks for the tools, notices when the server
//! is gone, and tries again. Nothing else opens or closes one. A call only borrows the connection that is there, and when
//! there is none it fails with a sentence.

mod connection;
mod message;
mod program;
mod tool;
mod values;
mod web;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rmcp::model::Tool as Told;
use rmcp::service::ServiceError;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;
use url::Url;

use self::connection::{Broken, Connection, Means, Trouble, connect, met, sentence, spoken};
pub(super) use self::tool::{LONGEST_ANSWER, Said};
use self::values::Hidden;
use super::{Field, Server, ServerPlace, ServerState, ServerStatus, ServerTool, SignIn, SignInError};
use crate::keys::Keys;
use crate::tools::tool::{Shelf, Tool};

/// A server that ran for so long did work. When it goes, it is tried again as often as the first time.
const WORKED: Duration = Duration::from_secs(60);

/// How patient we are with a server.
#[derive(Clone, Debug)]
pub struct Pace {
  /// How long it may take until it has told us its tools. A program may have to be downloaded first.
  pub limit: Duration,
  /// Before each time that it is tried again by itself. After that it waits for the person.
  pub pauses: Vec<Duration>,
}

impl Default for Pace {
  fn default() -> Self {
    Self {
      limit: Duration::from_secs(60),
      // The last ones are for a computer that slept and is not in its network yet.
      pauses: [1, 5, 30, 120, 600].map(Duration::from_secs).into(),
    }
  }
}

/// The servers a person has set up, connected once for all chats. As a [`Shelf`] it holds their tools.
///
/// When it is dropped, the connections are closed and the programs end.
pub struct Servers(Arc<Shared>);

struct Shared {
  keys: Arc<dyn Keys>,
  pace: Pace,
  /// In the order of the person's list.
  links: Mutex<Vec<Arc<Link>>>,
  /// Both are made anew with every change, while `links` is locked, so that a late one never covers a newer one.
  shelf: Mutex<Vec<Arc<dyn Tool>>>,
  states: watch::Sender<Vec<ServerStatus>>,
}

/// One server of the list. A server that is changed becomes a new one.
pub(super) struct Link {
  server: Arc<Server>,
  /// `None` for a program, and for a server whose `Authorization` the person has set.
  sign_in: Option<Arc<SignIn>>,
  hidden: Hidden,
  now: Mutex<Now>,
  /// The person wants it to be connected at once.
  again: Notify,
  stop: CancellationToken,
  keeper: Mutex<Option<JoinHandle<()>>>,
}

struct Now {
  stage: Stage,
  /// As the server has told them last. They stay while it is connected again, so that an agent in the middle of its work
  /// reads that it has to wait, and not that there never was such a tool.
  tools: Arc<Vec<Told>>,
  /// Of the last refusal, for the sign-in.
  challenge: Option<String>,
}

enum Stage {
  Off,
  Connecting,
  Ready(Arc<Connection>),
  NeedsSignIn,
  Failed { why: String, output: String, again: bool },
}

impl Servers {
  pub fn new(keys: Arc<dyn Keys>) -> Self {
    Self::with_pace(keys, Pace::default())
  }

  pub fn with_pace(keys: Arc<dyn Keys>, pace: Pace) -> Self {
    Self(Arc::new(Shared {
      keys,
      pace,
      links: Mutex::default(),
      shelf: Mutex::default(),
      states: watch::Sender::default(),
    }))
  }

  /// Takes the list as it is now. Those that are on are connected, side by side; those that are the same as before are
  /// not touched. Has to be called inside tokio.
  ///
  /// A name is there once: of two servers with the same one, only the first is taken.
  pub fn set(&self, servers: Vec<Server>) {
    let mut links = locked(&self.0.links);
    let mut old = std::mem::take(&mut *links);
    let mut fresh = Vec::new();
    for server in servers {
      if links.iter().any(|link: &Arc<Link>| link.server.name == server.name) {
        tracing::warn!(server = server.name, "two MCP servers have the same name");
        continue;
      }
      let known = old.iter().position(|link| link.server.name == server.name);
      let known = known.map(|known| old.remove(known));
      let link = match known {
        Some(known) if *known.server == server => known,
        before => {
          let link = Arc::new(Link::new(server, &self.0.keys));
          fresh.push((link.clone(), before));
          link
        }
      };
      links.push(link);
    }
    old.iter().for_each(|gone| gone.stop.cancel());
    for (link, before) in fresh {
      let before = before.and_then(|before| {
        before.stop.cancel();
        locked(&before.keeper).take()
      });
      // A server that is off now only remembers what is still ending, for when it is switched on again.
      *locked(&link.keeper) = match link.server.on {
        true => Some(tokio::spawn(keep(self.0.clone(), link.clone(), before))),
        false => before,
      };
    }
    self.0.publish(&links);
  }

  /// How each server is doing, in the order of the list, and every change of it.
  pub fn states(&self) -> watch::Receiver<Vec<ServerStatus>> {
    self.0.states.subscribe()
  }

  /// Connects a server at once: one that has failed, or one that is connected, for example because its key was replaced.
  pub fn reconnect(&self, name: &str) {
    if let Some(link) = self.0.link(name) {
      self.0.anew(&link);
    }
  }

  /// Lets the person sign in to a server, and connects it then. `show` opens an address in their browser. Dropping it
  /// cancels the sign-in.
  pub async fn sign_in(&self, name: &str, show: impl FnOnce(&Url) + Send) -> Result<(), SignInError> {
    let (link, sign_in) = self.0.sign_in(name)?;
    let challenge = locked(&link.now).challenge.clone();
    sign_in.begin(challenge.as_deref(), show).await?;
    self.0.anew(&link);
    Ok(())
  }

  /// Forgets the sign-in to a server.
  pub async fn sign_out(&self, name: &str) -> Result<(), SignInError> {
    let (link, sign_in) = self.0.sign_in(name)?;
    sign_in.sign_out().await?;
    self.0.anew(&link);
    Ok(())
  }

  /// Those that are connected and have documents.
  pub(super) fn with_documents(&self) -> Vec<Arc<Link>> {
    let mut links = locked(&self.0.links).clone();
    links.retain(|link| link.connection().is_ok_and(|connection| connection.has_documents()));
    links
  }

  /// One that is connected. The error is for the model.
  pub(super) fn connected(&self, name: &str) -> Result<Arc<Link>, String> {
    let Some(link) = self.0.link(name) else {
      let links = locked(&self.0.links);
      let names: Vec<_> = links
        .iter()
        .filter(|link| link.server.on)
        .map(|link| &*link.server.name)
        .collect();
      return Err(match &*names {
        [] => format!("There is no MCP server `{name}`. The user has none that is switched on."),
        names => format!("There is no MCP server `{name}`. There are: `{}`.", names.join("`, `")),
      });
    };
    if !link.connection()?.has_documents() {
      return Err(format!(
        "The server `{name}` has no documents. Use its tools, or go on without it."
      ));
    }
    Ok(link)
  }
}

impl Shelf for Servers {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    locked(&self.0.shelf).clone()
  }
}

impl Drop for Servers {
  fn drop(&mut self) {
    locked(&self.0.links).iter().for_each(|link| link.stop.cancel());
  }
}

impl Shared {
  fn link(&self, name: &str) -> Option<Arc<Link>> {
    locked(&self.links)
      .iter()
      .find(|link| link.server.name == name)
      .cloned()
  }

  fn sign_in(&self, name: &str) -> Result<(Arc<Link>, Arc<SignIn>), SignInError> {
    let link = self.link(name);
    let sign_in = link.and_then(|link| Some((link.clone(), link.sign_in.clone()?)));
    sign_in.ok_or_else(|| SignInError::Failed(format!("`{name}` is no server that one signs in to.")))
  }

  /// Has a server connected at once. It says so before its keeper gets to it, so that the person sees that something
  /// happens.
  fn anew(&self, link: &Arc<Link>) {
    if link.server.on {
      self.change(link, |now| now.stage = Stage::Connecting);
      link.again.notify_one();
    }
  }

  /// Changes how a server is doing, and tells everybody. Nothing happens if the server was changed or removed meanwhile.
  fn change(&self, link: &Arc<Link>, change: impl FnOnce(&mut Now)) {
    let links = locked(&self.links);
    if links.iter().any(|known| Arc::ptr_eq(known, link)) {
      change(&mut locked(&link.now));
      self.publish(&links);
    }
  }

  fn publish(&self, links: &[Arc<Link>]) {
    let tools = links.iter().map(|link| (link.clone(), locked(&link.now).tools.clone()));
    *locked(&self.shelf) = tool::shelf(tools.collect());
    let states: Vec<_> = links.iter().map(|link| link.status()).collect();
    self.states.send_if_modified(|known| {
      let modified = *known != states;
      *known = states;
      modified
    });
  }
}

impl Link {
  pub(super) fn name(&self) -> &str {
    &self.server.name
  }

  fn new(server: Server, keys: &Arc<dyn Keys>) -> Self {
    let sign_in = match &server.place {
      ServerPlace::Web { url, headers, client } if !headers.iter().any(signs_in) => {
        Some(Arc::new(SignIn::new(url.clone(), client.clone(), keys.clone())))
      }
      ServerPlace::Web { .. } | ServerPlace::Program { .. } => None,
    };
    Self {
      now: Mutex::new(Now {
        stage: if server.on { Stage::Connecting } else { Stage::Off },
        tools: Arc::default(),
        challenge: None,
      }),
      server: Arc::new(server),
      sign_in,
      hidden: Hidden::default(),
      again: Notify::new(),
      stop: CancellationToken::new(),
      keeper: Mutex::default(),
    }
  }

  fn status(&self) -> ServerStatus {
    let now = locked(&self.now);
    let state = match &now.stage {
      Stage::Off => ServerState::Off,
      Stage::Connecting => ServerState::Connecting,
      Stage::Ready(_) => ServerState::Ready {
        tools: now.tools.iter().map(shown).collect(),
      },
      Stage::NeedsSignIn => ServerState::NeedsSignIn,
      Stage::Failed { why, output, again } => ServerState::Failed {
        why: why.clone(),
        output: output.clone(),
        again: *again,
      },
    };
    ServerStatus {
      name: self.server.name.clone(),
      state,
    }
  }

  /// The error is for the model.
  fn connection(&self) -> Result<Arc<Connection>, String> {
    if self.stop.is_cancelled() {
      return Err(self.is_off());
    }
    let name = &self.server.name;
    match &locked(&self.now).stage {
      Stage::Ready(connection) => Ok(connection.clone()),
      Stage::Off => Err(self.is_off()),
      Stage::Connecting => Err(format!(
        "The server `{name}` is being connected. Try again in a moment, or go on without it."
      )),
      Stage::NeedsSignIn => Err(self.wants_sign_in()),
      Stage::Failed { why, again: true, .. } => Err(format!(
        "The server `{name}` is not connected. {why} It is tried again soon; go on without it until then."
      )),
      Stage::Failed { why, again: false, .. } => Err(format!(
        "The server `{name}` is not connected. {why} Go on without it, or ask the user to look at it in the settings \
         of simpleharness."
      )),
    }
  }

  fn is_off(&self) -> String {
    format!(
      "The server `{}` was changed or switched off by the user. Go on without it.",
      self.server.name
    )
  }

  fn wants_sign_in(&self) -> String {
    format!(
      "The server `{}` wants the user to sign in. Ask them to do that in the settings of simpleharness, or go on \
       without it.",
      self.server.name
    )
  }

  /// Asks the server something, for as long as the person lets a call take. The error is for the model. Dropping it tells
  /// the server to stop.
  pub(super) async fn ask<T, A>(&self, ask: impl FnOnce(Arc<Connection>) -> A) -> Result<T, String>
  where
    A: Future<Output = Result<T, ServiceError>>,
  {
    let connection = self.connection()?;
    let asked = timeout(self.server.timeout, ask(connection.clone()));
    let answer = tokio::select! {
      answer = asked => answer,
      () = self.stop.cancelled() => return Err(self.is_off()),
    };
    match answer {
      Ok(Ok(answer)) => Ok(answer),
      Ok(Err(error)) => Err(self.explain(&connection, error).await),
      Err(_) => Err(format!(
        "The server `{}` did not answer within {} and was told to stop. Ask for less at once, or go on without \
         it. Check whether the call has done something before you repeat it.",
        self.server.name,
        spoken(self.server.timeout)
      )),
    }
  }

  async fn explain(&self, connection: &Connection, error: ServiceError) -> String {
    let name = &self.server.name;
    match error {
      // The server's own words. They often say which argument is wrong.
      ServiceError::McpError(error) => {
        let more = error.data.filter(|data| !data.is_null()).map(|data| data.to_string());
        let more = more.filter(|more| more.len() <= 2000).map(|more| format!(" {more}"));
        format!(
          "The server `{name}` refused this: {}{}",
          sentence(&error.message),
          more.unwrap_or_default()
        )
      }
      ServiceError::TransportSend(error) => match met(&error) {
        Some(Trouble::NeedsSignIn { challenge }) if is_too_narrow(&error) => {
          // Everything else still works with this sign-in.
          locked(&self.now).challenge = challenge;
          format!(
            "The server `{name}` does not allow this with the present sign-in. Ask the user to sign in to it again in \
             the settings of simpleharness, or go on without it."
          )
        }
        Some(trouble @ Trouble::NeedsSignIn { .. }) => {
          connection.give_up(trouble);
          self.wants_sign_in()
        }
        Some(Trouble::Passing(why)) => {
          connection.look_again();
          format!("The call to the server `{name}` failed. {why} Try again in a moment, or go on without it.")
        }
        Some(Trouble::Lasting(why)) => format!("The server `{name}` did not take the call. {why} Go on without it."),
        None => self.broke_off(connection).await,
      },
      ServiceError::TransportClosed => self.broke_off(connection).await,
      ServiceError::InputRequiredRoundsExceeded { .. } => {
        format!("The server `{name}` keeps asking for something that simpleharness does not give it. Go on without it.")
      }
      ServiceError::Cancelled { .. } => format!("The server `{name}` gave up this call. Go on without it."),
      _ => format!("The server `{name}` answered with something that is not MCP. Go on without it."),
    }
  }

  /// Something was on its way when the connection broke. Nobody knows how far it came.
  async fn broke_off(&self, connection: &Connection) -> String {
    let why = if connection.service().is_transport_closed() {
      // How a program ended is known a moment later.
      match timeout(Duration::from_secs(6), connection.over()).await {
        Ok(Broken {
          trouble: Trouble::Passing(why) | Trouble::Lasting(why),
          ..
        }) => why,
        _ => "The connection broke.".into(),
      }
    } else {
      connection.look_again();
      "The connection broke.".into()
    };
    if self.stop.is_cancelled() {
      return self.is_off();
    }
    format!(
      "The server `{}` was gone before it answered. {why} Check whether the call has done something before you repeat it, \
       or go on without the server.",
      self.server.name
    )
  }
}

fn signs_in(header: &Field) -> bool {
  header.name.trim().eq_ignore_ascii_case("authorization")
}

/// A sign-in that is good, but not for this call.
fn is_too_narrow(error: &rmcp::transport::DynamicTransportError) -> bool {
  use rmcp::transport::streamable_http_client::StreamableHttpError;
  let error = error.error.downcast_ref::<StreamableHttpError<web::Fault>>();
  matches!(error, Some(StreamableHttpError::InsufficientScope(_)))
}

fn shown(tool: &Told) -> ServerTool {
  let said = tool.description.as_deref().or(tool.title.as_deref());
  ServerTool {
    name: tool.name.to_string(),
    description: said.unwrap_or_default().trim().to_owned(),
  }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How a connection came to its end.
enum Ended {
  Stopped,
  /// The person wants a new one.
  Again,
  Broken(Broken),
}

/// Keeps one server connected until it is changed, removed or switched off. `before` keeps the same server as it was set
/// before: its program has to be gone first, for two of them may want the same port or the same file.
async fn keep(shared: Arc<Shared>, link: Arc<Link>, before: Option<JoinHandle<()>>) {
  if let Some(before) = before {
    let _ = before.await;
  }
  let means = Means {
    keys: shared.keys.clone(),
    sign_in: link.sign_in.clone(),
    hidden: link.hidden.clone(),
    limit: shared.pace.limit,
  };
  let mut tries = 0;
  loop {
    shared.change(&link, |now| now.stage = Stage::Connecting);
    let connected = tokio::select! {
      () = link.stop.cancelled() => return,
      () = link.again.notified() => {
        tries = 0;
        continue;
      }
      connected = connect(&link.server, &means) => connected,
    };
    let broken = match connected {
      Ok((connection, tools)) => {
        let since = Instant::now();
        let connection = Arc::new(connection);
        shared.change(&link, |now| {
          now.stage = Stage::Ready(connection.clone());
          now.tools = Arc::new(tools);
          now.challenge = None;
        });
        let ended = follow(&shared, &link, &connection).await;
        match &ended {
          Ended::Stopped => {}
          Ended::Again => shared.change(&link, |now| now.stage = Stage::Connecting),
          // Whoever still waits for an answer hears it from this.
          Ended::Broken(broken) => connection.give_up(broken.trouble.clone()),
        }
        connection.close().await;
        if since.elapsed() >= WORKED {
          tries = 0;
        }
        match ended {
          Ended::Stopped => return,
          Ended::Again => {
            tries = 0;
            continue;
          }
          Ended::Broken(broken) => broken,
        }
      }
      Err(broken) => broken,
    };

    let pause = match broken.trouble {
      Trouble::Passing(_) => shared.pace.pauses.get(tries).copied(),
      Trouble::Lasting(_) | Trouble::NeedsSignIn { .. } => None,
    };
    tries += 1;
    shared.change(&link, |now| {
      if pause.is_none() {
        now.tools = Arc::default();
      }
      now.stage = match broken.trouble {
        Trouble::Passing(why) | Trouble::Lasting(why) => Stage::Failed {
          why,
          output: broken.output,
          again: pause.is_some(),
        },
        Trouble::NeedsSignIn { challenge } => {
          now.challenge = challenge;
          Stage::NeedsSignIn
        }
      };
    });
    tokio::select! {
      () = link.stop.cancelled() => return,
      () = link.again.notified() => tries = 0,
      () = sleep(pause.unwrap_or_default()), if pause.is_some() => {}
    }
  }
}

/// Stays with a connection until it ends, and asks for the tools whenever they may be others.
async fn follow(shared: &Shared, link: &Arc<Link>, connection: &Connection) -> Ended {
  loop {
    tokio::select! {
      () = link.stop.cancelled() => return Ended::Stopped,
      () = link.again.notified() => return Ended::Again,
      broken = connection.over() => return Ended::Broken(broken),
      told = async {
        connection.changed().await;
        timeout(shared.pace.limit, connection.tools()).await
      } => match told {
        Ok(Ok(tools)) => shared.change(link, |now| now.tools = Arc::new(tools)),
        Ok(Err(ServiceError::TransportSend(error))) => {
          if let Some(trouble @ (Trouble::Passing(_) | Trouble::NeedsSignIn { .. })) = met(&error) {
            return Ended::Broken(trouble.into());
          }
        }
        // It is gone, and says so itself; or it still has the tools that it had.
        Ok(Err(error)) => tracing::warn!(server = link.server.name, %error, "an MCP server did not tell its new tools"),
        Err(_) => tracing::warn!(server = link.server.name, "an MCP server does not tell its new tools"),
      }
    }
  }
}
