mod connection;
mod message;
mod program;
mod schema;
mod tool;
mod values;
mod web;
mod words;

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rmcp::model::Tool as Told;
use rmcp::service::ServiceError;
use simpleharness_link::told;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_util::sync::CancellationToken;

use self::connection::{Broken, Connection, Means, Trouble, connect, met, never_begun, sentence, spoken};
pub(super) use self::connection::{Listed, all_pages, short};
pub(super) use self::message::Missing;
pub(super) use self::tool::{LONGEST_ANSWER, Said, cut};
pub(crate) use self::tool::{behind, meant_in_role};
pub(crate) use self::values::{Hidden, opened, percent_decoded};
pub use self::words::ServerWords;
use super::{Field, Lasts, Server, ServerPlace, ServerState, ServerStatus, ServerTool, SignIn, SignInError};
use crate::agent::Browser;
use crate::keys::Keys;
use crate::secret::Secret;
use crate::tools::approval::SetUp;
use crate::tools::path::shortened;
use crate::tools::tool::{Shelf, Tool};

/// A server that ran for so long did work. When it goes, it is tried again as often as the first time.
const WORKED: Duration = Duration::from_secs(60);
/// Some servers say that their tools are others whenever they are asked for them.
const BETWEEN_LISTS: Duration = Duration::from_secs(1);
const LONGEST_BETWEEN_LISTS: Duration = Duration::from_secs(60);
const LONGEST_REFUSAL: usize = 10 * 1024;

#[derive(Clone, Debug)]
pub struct Pace {
  /// A program may have to be downloaded first.
  pub limit: Duration,
  /// After the last one it waits for the person.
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

/// Dropping it closes the connections and ends the programs.
pub struct Servers(Arc<Shared>);

struct Shared {
  keys: Arc<dyn Keys>,
  count: Arc<AtomicU64>,
  pace: Pace,
  links: Mutex<Vec<Arc<Link>>>,
  /// Both are made anew with every change, while `links` is locked, so that a late one never covers a newer one.
  shelf: Mutex<Vec<Arc<tool::ServerTool>>>,
  states: watch::Sender<Vec<ServerStatus>>,
}

/// A server that is changed becomes a new one.
pub(super) struct Link {
  server: Arc<Server>,
  /// `None` for a program, and for a server whose `Authorization` the person has set.
  sign_in: Option<Arc<SignIn>>,
  hidden: Hidden,
  now: Mutex<Now>,
  /// Held while the keys are asked for the sign-in, so that what was read first is not what counts in the end.
  looking: tokio::sync::Mutex<()>,
  again: Notify,
  stop: CancellationToken,
  keeper: Mutex<Option<JoinHandle<()>>>,
}

struct Now {
  stage: Stage,
  /// Whatever comes of a connection that began before this was set has the old key.
  is_outdated: bool,
  /// They stay while it is connected again, so that an agent in the middle of its work reads that it has to wait, and
  /// not that there never was such a tool.
  tools: Arc<Vec<Told>>,
  missing: Missing,
  challenge: Option<String>,
  /// What the keys say, whatever the server thinks of it.
  signed_in: bool,
}

impl Now {
  fn begin(&mut self) {
    self.stage = Stage::Connecting;
    self.is_outdated = false;
  }

  fn connected(&mut self, stage: Stage) {
    if !self.is_outdated {
      self.stage = stage;
    }
  }

  fn broke(&mut self, broken: Broken, again: bool) {
    // The usual case: the server refused the old key, and the person has just given it the new one.
    if self.is_outdated {
      return;
    }
    if !again {
      self.tools = Arc::default();
    }
    self.stage = match broken.trouble {
      Trouble::Passing(why) | Trouble::Busy(why) | Trouble::Lasting(why) => Stage::Failed {
        why,
        output: broken.output,
        again,
      },
      Trouble::NeedsSignIn { challenge } => {
        self.challenge = challenge;
        Stage::NeedsSignIn
      }
    };
  }

  fn take(&mut self, tools: Listed<Told>) {
    self.tools = Arc::new(tools.entries);
    self.missing = tools.missing;
  }
}

enum Stage {
  Off,
  Connecting,
  Ready(Arc<Connection>),
  NeedsSignIn,
  Failed {
    why: told::Told,
    output: String,
    again: bool,
  },
}

impl Servers {
  pub fn new(keys: Arc<dyn Keys>) -> Self {
    Self::with_pace(keys, Pace::default())
  }

  pub fn with_pace(keys: Arc<dyn Keys>, pace: Pace) -> Self {
    Self::with(keys, pace, Arc::default())
  }

  pub fn with_count(keys: Arc<dyn Keys>, count: Arc<AtomicU64>) -> Self {
    Self::with(keys, Pace::default(), count)
  }

  fn with(keys: Arc<dyn Keys>, pace: Pace, count: Arc<AtomicU64>) -> Self {
    Self(Arc::new(Shared {
      keys,
      count,
      pace,
      links: Mutex::default(),
      shelf: Mutex::default(),
      states: watch::Sender::default(),
    }))
  }

  /// Has to be called inside tokio. Of two servers with the same name only the first is taken. A key that was replaced
  /// under its old name is nothing new in this list; [`Self::reconnect`] makes it count.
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
          let link = Arc::new(Link::new(server, &self.0, before.as_deref()));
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
      if let Some(sign_in) = &link.sign_in {
        // It ends with the link.
        tokio::spawn(follow_sign_in(self.0.clone(), link.clone(), sign_in.changes()));
      }
    }
    self.0.publish(&links);
  }

  pub fn states(&self) -> watch::Receiver<Vec<ServerStatus>> {
    self.0.states.subscribe()
  }

  /// No call that begins after this goes out with the old key.
  pub fn reconnect(&self, name: &str) {
    if let Some(link) = self.0.link(name).filter(|link| link.server.on) {
      // Its keeper says so only when it gets to it, and the person is to see at once that something happens.
      self.0.change(&link, |now| {
        now.stage = Stage::Connecting;
        now.is_outdated = true;
      });
      link.again.notify_one();
    }
  }

  /// Dropping it cancels the sign-in.
  pub async fn sign_in(&self, name: &str, browser: &Browser) -> Result<(), SignInError> {
    let (link, sign_in) = self.0.sign_in(name)?;
    let challenge = locked(&link.now).challenge.clone();
    self
      .connect_after(name, sign_in.begin(challenge.as_deref(), browser))
      .await
  }

  pub async fn sign_out(&self, name: &str) -> Result<(), SignInError> {
    let (_, sign_in) = self.0.sign_in(name)?;
    self.connect_after(name, sign_in.sign_out()).await
  }

  /// `step` may take the person minutes. If they have changed the server meanwhile, it is the new one that is
  /// connected.
  async fn connect_after(
    &self,
    name: &str,
    step: impl Future<Output = Result<(), SignInError>>,
  ) -> Result<(), SignInError> {
    step.await?;
    if let Some(link) = self.0.link(name) {
      // Whoever waits for this is to find everything as it is now.
      self.0.look_for_sign_in(&link).await;
    }
    self.reconnect(name);
    Ok(())
  }

  pub fn words(&self) -> Vec<ServerWords> {
    let links = locked(&self.0.links);
    let shelf = locked(&self.0.shelf);
    let words = links.iter().filter_map(|link| {
      let words = link.connection().ok()?.words()?;
      let tools = shelf.iter().filter(|tool| tool.is_of(link));
      let (on_demand, told): (Vec<_>, Vec<_>) = tools.partition(|tool| tool.on_demand());
      Some(ServerWords {
        server: link.server.name.clone(),
        words,
        names_begin_with: tool::names_begin_with(&link.server.name),
        told: told.iter().map(|tool| tool.name().to_owned()).collect(),
        has_more_on_demand: !on_demand.is_empty(),
      })
    });
    let mut words: Vec<_> = words.collect();
    words.sort_by_cached_key(|words| words.server.to_lowercase());
    words
  }

  pub(super) fn with_documents(&self) -> Vec<Arc<Link>> {
    let mut links = locked(&self.0.links).clone();
    links.retain(|link| link.connection().is_ok_and(|connection| connection.has_documents()));
    links
  }

  pub(super) fn connected(&self, name: &str) -> Result<Arc<Link>, String> {
    let Some(link) = self.0.link(name) else {
      let name = shortened(name);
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
    let shelf = locked(&self.0.shelf);
    shelf.iter().map(|tool| tool.clone() as Arc<dyn Tool>).collect()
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
    sign_in.ok_or_else(|| SignInError::Failed(told!("server.has_no_sign_in", name)))
  }

  async fn look_for_sign_in(&self, link: &Arc<Link>) -> Option<Duration> {
    let sign_in = link.sign_in.as_ref()?;
    let _alone = link.looking.lock().await;
    let lasts = match sign_in.lasts().await {
      Ok(lasts) => lasts,
      Err(why) => {
        tracing::warn!(server = link.server.name, %why, "nobody knows whether the person is signed in");
        return None;
      }
    };
    let signed_in = lasts != Lasts::NotAtAll;
    if locked(&link.now).signed_in != signed_in {
      self.change(link, |now| now.signed_in = signed_in);
    }
    match lasts {
      Lasts::For(time) => Some(time),
      Lasts::NotAtAll | Lasts::WithoutEnd => None,
    }
  }

  /// Nothing happens if the server was changed or removed meanwhile.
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

  pub(super) fn set_up(&self) -> SetUp {
    SetUp {
      name: self.server.name.clone(),
      place: Arc::new(self.server.place.clone()),
    }
  }

  fn new(server: Server, shared: &Shared, before: Option<&Self>) -> Self {
    let sign_in = match &server.place {
      ServerPlace::Web { url, headers, client } if !headers.iter().any(signs_in) => {
        let sign_in = SignIn::new(&server.name, url.clone(), client.clone(), shared.keys.clone());
        Some(Arc::new(sign_in.with_count(shared.count.clone())))
      }
      ServerPlace::Web { .. } | ServerPlace::Program { .. } => None,
    };
    let hidden = Hidden::default();
    // An error can name the address or the arguments.
    for secret in server.place.secrets() {
      hidden.add_credential(&Secret::new(percent_decoded(&secret)));
      hidden.add_credential(&Secret::new(secret));
    }
    // Until the keys were asked. Whoever only switches a server off is not to see their sign-in go and come back.
    let signed_in = before.is_some_and(|before| match (&before.sign_in, &sign_in) {
      (Some(known), Some(sign_in)) => known.is(sign_in) && locked(&before.now).signed_in,
      _ => false,
    });
    Self {
      now: Mutex::new(Now {
        stage: if server.on { Stage::Connecting } else { Stage::Off },
        is_outdated: false,
        tools: Arc::default(),
        missing: Missing::default(),
        challenge: None,
        signed_in,
      }),
      looking: tokio::sync::Mutex::default(),
      server: Arc::new(server),
      sign_in,
      hidden,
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
        left_out: left_out(now.missing),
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
      signed_in: now.signed_in,
    }
  }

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

  pub(super) fn time_left(&self, began: Instant) -> Duration {
    self.server.timeout.saturating_sub(began.elapsed())
  }

  /// Dropping it tells the server to stop.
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
      Ok(Err(error)) => Err(cut(self.explain(&connection, error).await, LONGEST_REFUSAL)),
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
      // The server's own words often say which argument is wrong.
      ServiceError::McpError(error) => {
        let more = error.data.filter(|data| !data.is_null()).map(|data| data.to_string());
        let more = more.filter(|more| more.len() <= 2000).map(|more| format!(" {more}"));
        format!(
          "The server `{name}` refused this: {}{}",
          sentence(&error.message),
          more.unwrap_or_default()
        )
      }
      ServiceError::TransportSend(error) => {
        let never_begun = never_begun(&error);
        let advice = match never_begun {
          true => "Try again in a moment, or go on without it.",
          false => "Check whether the call has done something before you repeat it, or go on without the server.",
        };
        let failed = |why: &told::Told| format!("The call to the server `{name}` failed. {why} {advice}");
        match met(&error) {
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
            failed(&why)
          }
          // It is there, so nobody has to look, and the other calls go on.
          Some(Trouble::Busy(why)) => failed(&why),
          Some(Trouble::Lasting(why)) if never_begun => {
            format!("The server `{name}` did not take the call. {why} Go on without it.")
          }
          Some(Trouble::Lasting(why)) => failed(&why),
          None => self.broke_off(connection).await,
        }
      }
      ServiceError::TransportClosed => self.broke_off(connection).await,
      ServiceError::InputRequiredRoundsExceeded { .. } => {
        format!("The server `{name}` keeps asking for something that simpleharness does not give it. Go on without it.")
      }
      ServiceError::Cancelled { .. } => format!("The server `{name}` gave up this call. Go on without it."),
      _ => format!("The server `{name}` answered with something that is not MCP. Go on without it."),
    }
  }

  async fn broke_off(&self, connection: &Connection) -> String {
    let why = if connection.service().is_transport_closed() {
      // How a program ended is known a moment later.
      match timeout(Duration::from_secs(6), connection.over()).await {
        Ok(Broken {
          trouble: Trouble::Passing(why) | Trouble::Busy(why) | Trouble::Lasting(why),
          ..
        }) => why.sentence,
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

fn is_too_narrow(error: &rmcp::transport::DynamicTransportError) -> bool {
  let refusal = error.error.downcast_ref::<web::Refusal>();
  matches!(refusal, Some(web::Refusal::InsufficientScope(_)))
}

fn shown(tool: &Told) -> ServerTool {
  ServerTool {
    name: tool.name.to_string(),
    description: short(tool.description.as_deref().unwrap_or_default()),
  }
}

fn left_out(missing: Missing) -> Vec<told::Told> {
  let mut left_out = Vec::new();
  if missing.entries > 0 {
    left_out.push(told!("server.tools_with_a_locked_value", count = missing.entries));
  }
  if missing.names > 0 {
    left_out.push(told!("server.tools_with_a_hidden_character", count = missing.names));
  }
  if missing.pages {
    left_out.push(told!("server.more_tools"));
  }
  left_out
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whoever has the same sign-in can change it: another server at this address, or the settings when they remove one.
async fn follow_sign_in(shared: Arc<Shared>, link: Arc<Link>, mut changes: watch::Receiver<()>) {
  loop {
    let end = shared.look_for_sign_in(&link).await;
    tokio::select! {
      () = link.stop.cancelled() => return,
      changed = changes.changed() => if changed.is_err() {
        return;
      },
      () = sleep(end.unwrap_or_default()), if end.is_some() => {}
    }
  }
}

enum Ended {
  Stopped,
  Again,
  Broken(Broken),
}

/// The program of `before` has to be gone first, for two of them may want the same port or the same file.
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
  let mut was_asked = false;
  loop {
    shared.change(&link, Now::begin);
    let connected = tokio::select! {
      () = link.stop.cancelled() => return,
      () = link.again.notified() => {
        was_asked = true;
        continue;
      }
      connected = connect(&link.server, &means) => connected,
    };
    let broken = match connected {
      Ok((connection, tools)) => {
        if was_asked {
          tries = 0;
          was_asked = false;
        }
        let since = Instant::now();
        let connection = Arc::new(connection);
        shared.change(&link, |now| {
          now.connected(Stage::Ready(connection.clone()));
          now.take(tools);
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
            was_asked = true;
            continue;
          }
          Ended::Broken(broken) => broken,
        }
      }
      Err(broken) => broken,
    };

    let pause = match broken.trouble {
      // The person is there and presses again once they have mended it.
      _ if was_asked => None,
      Trouble::Passing(_) | Trouble::Busy(_) => shared.pace.pauses.get(tries).copied(),
      Trouble::Lasting(_) | Trouble::NeedsSignIn { .. } => None,
    };
    tries += 1;
    shared.change(&link, |now| now.broke(broken, pause.is_some()));
    tokio::select! {
      () = link.stop.cancelled() => return,
      () = link.again.notified() => was_asked = true,
      () = sleep(pause.unwrap_or_default()), if pause.is_some() => {}
    }
  }
}

async fn follow(shared: &Shared, link: &Arc<Link>, connection: &Connection) -> Ended {
  let mut next = Instant::now();
  let mut pause = BETWEEN_LISTS;
  loop {
    let told = tokio::select! {
      () = link.stop.cancelled() => return Ended::Stopped,
      () = link.again.notified() => return Ended::Again,
      broken = connection.over() => return Ended::Broken(broken),
      told = async {
        connection.changed().await;
        sleep_until(next).await;
        timeout(shared.pace.limit, connection.tools()).await
      } => told,
    };
    // Then a long call was in front of it, and nobody else would ask again for what the server says of its tools now.
    let mut is_busy = connection.take_greeting_timed_out();
    match told {
      Ok(Ok(tools)) => shared.change(link, |now| now.take(tools)),
      Ok(Err(ServiceError::TransportSend(error))) => match met(&error) {
        Some(trouble @ (Trouble::Passing(_) | Trouble::NeedsSignIn { .. })) => return Ended::Broken(trouble.into()),
        // Its calls go on, with the tools that it had.
        Some(Trouble::Busy(_)) => is_busy = true,
        Some(Trouble::Lasting(why)) => {
          tracing::warn!(
            server = link.server.name,
            why = why.sentence,
            "an MCP server did not tell its new tools"
          );
        }
        // Whoever has hung up says so.
        None => {}
      },
      Ok(Err(error)) => {
        let why = short(&link.hidden.in_failures().text(error.to_string()));
        tracing::warn!(
          server = link.server.name,
          why,
          "an MCP server did not tell its new tools"
        );
      }
      Err(_) => tracing::warn!(server = link.server.name, "an MCP server does not tell its new tools"),
    }
    pause = match is_busy {
      true => {
        connection.look_again();
        (pause * 2).min(LONGEST_BETWEEN_LISTS)
      }
      false => BETWEEN_LISTS,
    };
    next = Instant::now() + pause;
  }
}

#[cfg(test)]
mod tests {
  use std::io;
  use std::sync::Arc;
  use std::time::Duration;

  use tokio::time::timeout;

  use super::{Now, Pace, Servers, Stage, Trouble};
  use crate::keys::Keys;
  use crate::mcp::{Server, ServerPlace, ServerState};
  use crate::secret::Secret;

  struct NoKeys;

  impl Keys for NoKeys {
    fn read(&self, _: &str) -> io::Result<Option<Secret>> {
      Ok(None)
    }

    fn write(&self, _: &str, _: &Secret) -> io::Result<()> {
      Ok(())
    }

    fn remove(&self, _: &str) -> io::Result<()> {
      Ok(())
    }
  }

  fn server(command: &str) -> Server {
    Server {
      name: "s".into(),
      on: true,
      place: ServerPlace::Program {
        command: command.into(),
        arguments: Vec::new(),
        folder: None,
        environment: Vec::new(),
      },
      timeout: Duration::from_secs(20),
    }
  }

  fn servers() -> Servers {
    let pace = Pace {
      limit: Duration::from_secs(20),
      pauses: Vec::new(),
    };
    Servers::with_pace(Arc::new(NoKeys), pace)
  }

  /// The person replaces a key when the keeper has just read the old one. It happens once in very many times, so its
  /// steps are done here one by one.
  #[tokio::test]
  async fn servers_take_nothing_that_came_of_an_old_key() {
    let servers = servers();
    servers.set(vec![server("made-up-program")]);
    // Nothing is awaited from here on, so the real keeper does nothing.
    let link = servers.0.link("s").unwrap();
    let state = || servers.states().borrow()[0].state.clone();
    // Every stage will do for that: a real connection needs a server.
    let refused = || {
      servers.0.change(&link, |now| {
        now.broke(Trouble::NeedsSignIn { challenge: None }.into(), false)
      })
    };
    let connected = || servers.0.change(&link, |now| now.connected(Stage::Off));

    for (comes, then) in [
      (&refused as &dyn Fn(), ServerState::NeedsSignIn),
      (&connected, ServerState::Off),
    ] {
      servers.0.change(&link, Now::begin);
      servers.reconnect("s");
      comes();
      assert_eq!(state(), ServerState::Connecting);
      servers.0.change(&link, Now::begin);
      comes();
      assert_eq!(state(), then);
    }
  }

  #[tokio::test]
  async fn servers_that_were_changed_during_a_sign_in_are_connected_after_it() {
    let servers = servers();
    servers.set(vec![server("made-up-program")]);
    let mut states = servers.states();
    let signs_in = async {
      servers.set(vec![server("another-made-up-program")]);
      let failed =
        |state: &ServerState| matches!(state, ServerState::Failed { why, .. } if why.sentence.contains("another-"));
      let waits = states.wait_for(|states| failed(&states[0].state));
      timeout(Duration::from_secs(20), waits).await.unwrap().unwrap();
      Ok(())
    };
    servers.connect_after("s", signs_in).await.unwrap();
    assert_eq!(servers.states().borrow()[0].state, ServerState::Connecting);
  }
}
