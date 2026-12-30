use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use rmcp::service::ServiceError;
use simpleharness_link::chat::ChatId;
use simpleharness_link::server::Switches;
use tokio::runtime::Handle;

use super::connection::Connection;
use super::tool::{self, ServerTool};
use super::{Link, Server, ServerState, ServerWords, Servers, Shared, locked};
use crate::tools::path::shortened;
use crate::tools::tool::{Shelf, Tool};

/// It is locked before the links are.
#[derive(Default)]
pub(super) struct Wanted {
  pub servers: Vec<Server>,
  switched: HashMap<ChatId, Switches>,
  held: HashMap<u64, HeldFor>,
  next: u64,
  /// What was switched could not be read, so no agent gets anything of a server until it is.
  is_unread: bool,
}

enum HeldFor {
  Chat(ChatId),
  NewChat(HashSet<String>),
}

pub struct Hold {
  shared: Weak<Shared>,
  number: u64,
}

impl Drop for Hold {
  fn drop(&mut self) {
    if let Some(shared) = self.shared.upgrade() {
      let mut wanted = locked(&shared.wanted);
      if let Some(held) = wanted.held.remove(&self.number) {
        shared.follow_hold(&wanted, &held);
      }
    }
  }
}

impl Wanted {
  fn is_on_in(&self, chat: ChatId, server: &Server) -> bool {
    match self.switched.get(&chat) {
      Some(switches) => server.is_on_in(switches),
      None => server.on,
    }
  }

  fn offers(&self, chat: ChatId, server: &Server) -> bool {
    !self.is_unread && self.is_on_in(chat, server)
  }

  pub fn connected(&self) -> Vec<Server> {
    let is_held = |server: &Server| {
      self.held.values().any(|held| match held {
        HeldFor::Chat(chat) => self.is_on_in(*chat, server),
        HeldFor::NewChat(servers) => servers.contains(&server.name),
      })
    };
    let servers = self.servers.iter().map(|server| Server {
      on: server.on || is_held(server),
      ..server.clone()
    });
    servers.collect()
  }
}

impl Shared {
  fn follow_hold(self: &Arc<Self>, wanted: &Wanted, held: &HeldFor) {
    let changes_something = match held {
      HeldFor::Chat(chat) => wanted.switched.contains_key(chat),
      HeldFor::NewChat(servers) => !servers.is_empty(),
    };
    // Without a runtime the runner is about to be gone, and its servers with it.
    if changes_something && Handle::try_current().is_ok() {
      self.connect(wanted.connected());
    }
  }

  fn hold(self: &Arc<Self>, held: HeldFor) -> Hold {
    let mut wanted = locked(&self.wanted);
    let number = wanted.next;
    wanted.next += 1;
    wanted.held.insert(number, held);
    self.follow_hold(&wanted, &wanted.held[&number]);
    Hold {
      shared: Arc::downgrade(self),
      number,
    }
  }
}

impl Servers {
  pub fn hold(&self, chat: ChatId) -> Hold {
    self.0.hold(HeldFor::Chat(chat))
  }

  pub fn hold_for_new_chat(&self, servers: Vec<String>) -> Hold {
    self.0.hold(HeldFor::NewChat(servers.into_iter().collect()))
  }

  pub fn switch(&self, servers: Vec<Server>, switched: HashMap<ChatId, Switches>) -> Vec<ChatId> {
    let mut wanted = locked(&self.0.wanted);
    let known: HashSet<_> = wanted.switched.keys().chain(switched.keys()).copied().collect();
    let is_other = |chat: &ChatId| wanted.switched.get(chat) != switched.get(chat);
    let changed = known.into_iter().filter(is_other).collect();
    (wanted.servers, wanted.switched) = (servers, switched);
    wanted.is_unread = false;
    self.0.connect(wanted.connected());
    drop(wanted);
    self.0.forget_shelves();
    self.0.switches.send_replace(());
    changed
  }

  pub(crate) fn offer_nothing(&self) {
    locked(&self.0.wanted).is_unread = true;
    self.0.forget_shelves();
    self.0.switches.send_replace(());
  }

  pub fn of_chat(&self, chat: ChatId) -> Arc<OfChat> {
    Arc::new(OfChat {
      shared: Arc::downgrade(&self.0),
      chat,
    })
  }
}

#[derive(Clone)]
pub struct OfChat {
  shared: Weak<Shared>,
  chat: ChatId,
}

impl OfChat {
  fn is_on(&self, name: &str) -> bool {
    self.shared.upgrade().is_some_and(|shared| {
      let wanted = locked(&shared.wanted);
      let server = wanted.servers.iter().find(|server| server.name == name);
      server.is_some_and(|server| wanted.offers(self.chat, server))
    })
  }

  fn why_off(&self, name: &str) -> String {
    match self.shared.upgrade() {
      Some(shared) if locked(&shared.wanted).is_unread => format!(
        "The server `{name}` cannot be used at the moment: simpleharness could not read which servers the user has switched on. Try \
         again in a moment, or go on without it."
      ),
      _ => is_off(name),
    }
  }

  fn names(&self) -> Vec<(String, bool)> {
    let Some(shared) = self.shared.upgrade() else {
      return Vec::new();
    };
    let wanted = locked(&shared.wanted);
    let names = wanted.servers.iter();
    names
      .map(|server| (server.name.clone(), wanted.offers(self.chat, server)))
      .collect()
  }

  fn links(&self) -> Vec<Arc<Link>> {
    let on: HashSet<_> = self.names().into_iter().filter(|(_, on)| *on).collect();
    let Some(shared) = self.shared.upgrade() else {
      return Vec::new();
    };
    let mut links = locked(&shared.links).clone();
    links.retain(|link| on.contains(&(link.server.name.clone(), true)));
    links
  }

  fn reached(&self, link: Arc<Link>) -> Arc<Reached> {
    Arc::new(Reached { link, of: self.clone() })
  }

  /// What the others have on changes nothing here: neither the names nor how many are told.
  fn shelf(&self) -> Arc<Vec<Arc<ServerTool>>> {
    let Some(shared) = self.shared.upgrade() else {
      return Arc::default();
    };
    if let Some(shelf) = locked(&shared.shelves).get(&self.chat) {
      return shelf.clone();
    }
    let (made, links) = (shared.changes.load(Ordering::SeqCst), self.links());
    let servers = links.into_iter().map(|link| {
      let tools = locked(&link.now).tools.clone();
      (self.reached(link), tools)
    });
    let shelf = Arc::new(tool::shelf(servers.collect()));
    let mut shelves = locked(&shared.shelves);
    if shared.changes.load(Ordering::SeqCst) == made {
      shelves.insert(self.chat, shelf.clone());
    }
    shelf
  }

  pub fn words(&self) -> Vec<ServerWords> {
    let shelf = self.shelf();
    let links = self.links();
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

  pub(in crate::mcp) fn with_documents(&self) -> Vec<Arc<Reached>> {
    let links = self.links().into_iter();
    let links = links.filter(|link| link.connection().is_ok_and(|connection| connection.has_documents()));
    links.map(|link| self.reached(link)).collect()
  }

  pub(in crate::mcp) fn connected(&self, name: &str) -> Result<Arc<Reached>, String> {
    let links = self.links();
    let Some(link) = links.iter().find(|link| link.server.name == name) else {
      if self.names().iter().any(|(known, _)| known == name) {
        return Err(self.why_off(name));
      }
      let name = shortened(name);
      let names: Vec<_> = links.iter().map(|link| &*link.server.name).collect();
      return Err(match &*names {
        [] => format!("There is no MCP server `{name}`. The user has none that is switched on in this chat."),
        names => format!("There is no MCP server `{name}`. There are: `{}`.", names.join("`, `")),
      });
    };
    if !link.connection()?.has_documents() {
      return Err(format!(
        "The server `{name}` has no documents. Use its tools, or go on without it."
      ));
    }
    Ok(self.reached(link.clone()))
  }

  async fn is_switched_off(&self, name: &str) {
    let Some(mut switches) = self.shared.upgrade().map(|shared| shared.switches.subscribe()) else {
      return;
    };
    while self.is_on(name) && switches.changed().await.is_ok() {}
  }

  /// Those that only single chats have on begin to connect when the first of these is needed, and the programs of the agents ask
  /// for the tools only once, as a turn begins.
  pub async fn are_connected(&self) {
    let Some(shared) = self.shared.upgrade() else { return };
    let own: HashSet<_> = {
      let wanted = locked(&shared.wanted);
      let own = wanted.servers.iter().filter(|server| !server.on);
      let own = own.filter(|server| wanted.is_on_in(self.chat, server));
      own.map(|server| server.name.clone()).collect()
    };
    let mut states = shared.states.subscribe();
    drop(shared);
    let connects = |name: &String, state: &ServerState| own.contains(name) && *state == ServerState::Connecting;
    let all = states.wait_for(|all| !all.iter().any(|server| connects(&server.name, &server.state)));
    // It fails only once the runner ends.
    let _ = all.await;
  }
}

fn is_off(name: &str) -> String {
  format!(
    "The server `{name}` is switched off in this chat. Go on without it. Only the user can switch it on, under the message box."
  )
}

impl Shelf for OfChat {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    let shelf = self.shelf();
    shelf.iter().map(|tool| tool.clone() as Arc<dyn Tool>).collect()
  }

  fn why_not(&self, name: &str) -> Option<String> {
    let all = self.names().into_iter();
    let fitting = all.filter(|(server, _)| tool::may_be_of(name, server));
    // `git` and `git__hub` can both be servers.
    let longest = fitting.max_by_key(|(server, on)| (tool::names_begin_with(server).len(), !on));
    longest.filter(|(_, on)| !on).map(|(server, _)| self.why_off(&server))
  }
}

pub(in crate::mcp) struct Reached {
  link: Arc<Link>,
  of: OfChat,
}

impl Deref for Reached {
  type Target = Arc<Link>;

  fn deref(&self) -> &Self::Target {
    &self.link
  }
}

impl Reached {
  /// The switch can have changed since the tool was found, as while the person was asked.
  pub fn can_be_asked(&self) -> Result<(), String> {
    match self.of.is_on(&self.link.server.name) {
      false if !self.link.stop.is_cancelled() => Err(self.of.why_off(&self.link.server.name)),
      _ => self.link.connection().map(drop),
    }
  }

  pub async fn ask<T, A>(&self, ask: impl FnOnce(Arc<Connection>) -> A) -> Result<T, String>
  where
    A: Future<Output = Result<T, ServiceError>>,
  {
    self.can_be_asked()?;
    let name = &self.link.server.name;
    tokio::select! {
      biased;
      () = self.of.is_switched_off(name) => Err(self.link.is_off()),
      answer = self.link.ask(ask) => answer,
    }
  }
}
