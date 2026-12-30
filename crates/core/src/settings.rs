//! Keys, folders and the database cannot be changed in one step. So the database also lists what is loose: what no
//! setting refers to yet, or any more. If the runner ends in between, the next one removes it.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::{Transaction, params};
use simpleharness_link::chat::Begun;
use simpleharness_link::messages::With;
use simpleharness_link::project::FolderKind;
pub use simpleharness_link::settings::{
  Account, AgentKind, Beginning, Change, General, KeptSecret, NewAccount, NewSecret, Notify, Project, SHORTEST_SECRET,
  ServerForm, Settings, Theme, Typed,
};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::accounts;
use crate::agent::{Agent, Browser};
use crate::conversation::Moved;
use crate::keys::Keys;
use crate::mcp::servers::{self, Hidden};
use crate::mcp::{Client, ServerPlace, SignIn};
use crate::secret::Secret;
use crate::store::{Store, StoreError};
use edit::Edit;
use rows::Rows;

pub(crate) mod edit;
pub(crate) mod folder;
mod rows;
pub(crate) mod secrets;

/// A new one has the sign-ins that may be on the computer already.
pub(crate) const TABLES: &str = r#"
CREATE TABLE setting (
  kind TEXT NOT NULL,
  id TEXT NOT NULL,
  place INTEGER NOT NULL,
  value TEXT NOT NULL,
  PRIMARY KEY (kind, id)
) STRICT, WITHOUT ROWID;
CREATE TABLE setting_loose (
  kind TEXT NOT NULL,
  name TEXT NOT NULL,
  PRIMARY KEY (kind, name)
) STRICT, WITHOUT ROWID;
INSERT INTO setting VALUES
  ('account', 'claude-code', 0, '{"id": "claude-code", "name": "Main", "agent": {"claude_code": {"own_folder": false}}}'),
  ('account', 'codex', 1, '{"id": "codex", "name": "Main", "agent": {"codex": {"own_folder": false}}}');
"#;

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
  #[error("{0}")]
  Refused(Told),
  /// Somebody has removed it by hand, or damaged it.
  #[error("{}", self.told())]
  KeyGone { agent: String, account: String },
  /// It may work the next time.
  #[error("{}", self.told())]
  KeyNotRead {
    agent: String,
    account: String,
    source: io::Error,
  },
  #[error("{}", self.told())]
  Keys(io::Error),
  #[error("{}", self.told())]
  Folder { folder: PathBuf, source: io::Error },
  #[error(transparent)]
  Store(#[from] StoreError),
  #[error("{}", self.told())]
  Broken,
}

impl SettingsError {
  pub fn told(&self) -> Told {
    match self {
      Self::Refused(told) => told.clone(),
      Self::KeyGone { agent, account } => told!("settings.key_gone", agent, account),
      Self::KeyNotRead { agent, account, source } => told!("settings.key_not_read", agent, account, why = source),
      Self::Keys(error) => told!("settings.keys", why = error),
      Self::Folder { folder, source } => {
        told!("settings.folder", folder = folder.display().to_string(), why = source)
      }
      Self::Store(error) => error.told(),
      Self::Broken => told!("settings.fault"),
    }
  }
}

pub(crate) fn refused<T>(why: Told) -> Result<T, SettingsError> {
  Err(SettingsError::Refused(why))
}

/// There is only one for each database.
pub struct SettingsStore {
  orders: mpsc::UnboundedSender<Order>,
  now: watch::Receiver<Arc<Settings>>,
  programs: watch::Receiver<Option<CancellationToken>>,
  changes: Arc<ChangesOfHidden>,
  outside: Outside,
}

enum Order {
  Sent {
    project: String,
    with: With,
  },
  Settle(oneshot::Sender<()>),
  Change {
    change: Box<Change>,
    done: oneshot::Sender<Result<Option<String>, SettingsError>>,
  },
  Agent {
    account: String,
    browser: Browser,
    done: oneshot::Sender<Result<Arc<dyn Agent>, SettingsError>>,
  },
  Used {
    secrets: Vec<String>,
    at: u64,
  },
}

impl SettingsStore {
  pub async fn open(store: Arc<Store>, keys: Arc<dyn Keys>, folder: &Path) -> Result<Self, SettingsError> {
    let rows = store.read(Rows::load).await?;
    let outside = Outside {
      keys,
      data: folder.into(),
      accounts: folder.join("accounts"),
      sessions: store.clone(),
    };
    let (said, now) = watch::channel(Arc::new(rows.settings()));
    let (switch, programs) = watch::channel(now.borrow().general.programs.then(CancellationToken::new));
    let changes = Arc::new(ChangesOfHidden::default());
    let keeper = Keeper {
      switch,
      store: store.clone(),
      outside: outside.clone(),
      rows,
      said,
      changes: changes.clone(),
    };
    keeper.clear().await;
    let (ours, accounts) = (outside.clone(), keeper.rows.accounts());
    blocking(move || {
      ours.sweep(&accounts);
      Ok(())
    })
    .await?;
    let (orders, received) = mpsc::unbounded_channel();
    // Nobody waits for this task. If it ever fell over, each change would come back as `Broken`.
    tokio::spawn(keeper.work(received));
    Ok(Self {
      orders,
      now,
      programs,
      changes,
      outside,
    })
  }

  pub(crate) fn programs(&self) -> Option<CancellationToken> {
    self.programs.borrow().clone()
  }

  pub fn now(&self) -> Arc<Settings> {
    self.now.borrow().clone()
  }

  /// How often a value that has to be hidden in this project was added, replaced or removed since the runner began.
  pub fn count_of_hidden(&self, project: &str) -> u64 {
    self.changes.count(project)
  }

  /// For whoever signs in to the servers: their tokens are hidden, and stand in no setting.
  pub fn count_of_tokens(&self) -> Arc<AtomicU64> {
    self.changes.tokens.clone()
  }

  /// It blocks.
  pub(crate) fn has_key_in(&self, text: &str) -> bool {
    let hidden = Hidden::default();
    for loose in Loose::all_of(&self.now()) {
      if let Loose::Key(name) = loose
        && let Ok(Some(key)) = self.outside.keys.read(&name)
      {
        hidden.add(&key);
      }
    }
    hidden.has_key(text)
  }

  /// It blocks. One whose locked values cannot be read stays as it is.
  pub(crate) fn opened_servers(&self) -> Vec<ServerPlace> {
    let settings = self.now();
    let opened = |place: &ServerPlace| servers::opened(place, &*self.outside.keys, &Hidden::default());
    let places = settings.servers.iter().map(|server| &server.place);
    places
      .map(|place| opened(place).unwrap_or_else(|_| place.clone()))
      .collect()
  }

  /// Whoever is slow gets the latest.
  pub fn follow(&self) -> watch::Receiver<Arc<Settings>> {
    let mut now = self.now.clone();
    now.mark_unchanged();
    now
  }

  /// With an error nothing was changed. Whoever stops waiting does not stop it. Gives back the name of what was added
  /// if the runner chose it: the id of an account, or a folder as the disk spells it.
  pub async fn change(&self, change: Change) -> Result<Option<String>, SettingsError> {
    let (done, result) = oneshot::channel();
    let order = Order::Change {
      change: Box::new(change),
      done,
    };
    self.orders.send(order).map_err(|_| SettingsError::Broken)?;
    result.await.map_err(|_| SettingsError::Broken)?
  }

  /// It does not wait: a change before it can ask a server on the web, and the agent works already.
  pub(crate) fn sent(&self, project: &str, by: Begun) {
    let with = With {
      account: by.account,
      model: by.model,
      effort: by.effort,
    };
    let project = project.to_owned();
    if self.orders.send(Order::Sent { project, with }).is_err() {
      tracing::warn!("the last agent could not be saved");
    }
  }

  pub(crate) async fn settle(&self) {
    let (done, settled) = oneshot::channel();
    if self.orders.send(Order::Settle(done)).is_ok() {
      let _ = settled.await;
    }
  }

  /// One that was made before does not follow later changes.
  pub async fn agent(&self, account: &str, browser: Browser) -> Result<Arc<dyn Agent>, SettingsError> {
    let (outside, wanted) = (self.outside.clone(), of_account(&self.now(), account)?);
    let shows = browser.clone();
    // Mostly everything is there, and nobody has to wait for a change that asks a server on the web.
    let ready = blocking(move || {
      if outside.folder_of(&wanted).is_some_and(|folder| !folder.is_dir()) {
        return Ok(None);
      }
      match outside.agent(&wanted, shows) {
        Err(SettingsError::KeyGone { .. }) => Ok(None),
        agent => agent.map(Some),
      }
    });
    if let Some(agent) = ready.await? {
      return Ok(agent);
    }
    // What is missing may have been replaced or removed just now, by a change that is not over. In turn with the
    // changes the answer is right, and the folder of an account that is gone is not made again.
    let (done, result) = oneshot::channel();
    let order = Order::Agent {
      account: account.into(),
      browser,
      done,
    };
    self.orders.send(order).map_err(|_| SettingsError::Broken)?;
    result.await.map_err(|_| SettingsError::Broken)?
  }

  /// It blocks for a moment. The error names the secret, never its value.
  pub fn value_of(&self, id: &str) -> Result<Secret, Told> {
    let kept = || self.now().secrets.iter().find(|secret| secret.id == id).cloned();
    let mut secret = kept().ok_or_else(|| told!("secret.gone"))?;
    loop {
      let gone = || told!("secret.value_gone", name = &secret.name);
      match self.outside.keys.read(&secret.key) {
        Ok(Some(value)) => return Ok(value),
        Ok(None) => {}
        Err(error) if error.kind() == io::ErrorKind::InvalidData => return Err(gone()),
        Err(error) => return Err(told!("secret.not_read", name = &secret.name, why = &error)),
      }
      // It can have been replaced between the two looks.
      match kept() {
        Some(now) if now.key != secret.key => secret = now,
        _ => return Err(gone()),
      }
    }
  }

  /// Nobody waits for it, and once in a minute is enough.
  pub fn have_been_used(&self, secrets: Vec<String>, at: u64) {
    let settings = self.now();
    let is_old = |id: &String| {
      let secret = settings.secrets.iter().find(|secret| secret.id == *id);
      secret.is_some_and(|secret| secret.used.is_none_or(|used| at.abs_diff(used) >= 60_000))
    };
    let secrets: Vec<_> = secrets.into_iter().filter(is_old).collect();
    if !secrets.is_empty() && self.orders.send(Order::Used { secrets, at }).is_err() {
      tracing::warn!("when a secret was used last is not in the settings");
    }
  }
}

fn of_account(settings: &Settings, id: &str) -> Result<Account, SettingsError> {
  let account = settings.account(id).cloned();
  account.map_or_else(|| refused(told!("account.gone")), Ok)
}

struct Keeper {
  store: Arc<Store>,
  outside: Outside,
  rows: Rows,
  said: watch::Sender<Arc<Settings>>,
  switch: watch::Sender<Option<CancellationToken>>,
  changes: Arc<ChangesOfHidden>,
}

impl Keeper {
  async fn work(mut self, mut orders: mpsc::UnboundedReceiver<Order>) {
    while let Some(order) = orders.recv().await {
      // Without a receiver nobody waits for it any more.
      match order {
        Order::Sent { project, with } => {
          if let Err(error) = self.sent(&project, with).await {
            tracing::warn!(%error, "the last agent could not be saved");
          }
        }
        Order::Settle(done) => {
          let _ = done.send(());
        }
        Order::Change { change, done } => {
          let _ = done.send(self.change(*change).await);
        }
        Order::Agent { account, browser, done } => {
          let _ = done.send(self.agent(&account, browser).await);
        }
        Order::Used { secrets, at } => self.used(&secrets, at).await,
      }
    }
  }

  async fn used(&mut self, secrets: &[String], at: u64) {
    let old = self.said.borrow().clone();
    let mut new = (*old).clone();
    let meant = new.secrets.iter_mut().filter(|secret| secrets.contains(&secret.id));
    meant.for_each(|secret| secret.used = Some(at));
    if new != *old
      && let Err(error) = self.put(&old, new, Vec::new(), Moved::default()).await
    {
      tracing::warn!(%error, "when a secret was used last is not in the settings");
    }
  }

  async fn agent(&self, account: &str, browser: Browser) -> Result<Arc<dyn Agent>, SettingsError> {
    let account = of_account(&self.said.borrow(), account)?;
    let outside = self.outside.clone();
    let agent = blocking(move || {
      if let Some(folder) = outside.folder_of(&account) {
        // Codex does not start without it, and somebody may have removed it by hand.
        make_folder(&folder)?;
      }
      outside.agent(&account, browser)
    });
    agent.await
  }

  async fn sent(&mut self, project: &str, with: With) -> Result<(), StoreError> {
    let old = self.said.borrow().clone();
    let mut new = (*old).clone();
    if let Some(own) = new.projects.iter_mut().find(|own| own.folder == project) {
      own.last = Some(with.clone());
    }
    new.general.last = Some(with);
    if new != *old {
      let rows = self.rows.changed(&old, &new);
      self.save(&self.rows, &rows, &[], &[]).await?;
      self.rows = rows;
      self.said.send_replace(Arc::new(new));
    }
    Ok(())
  }

  async fn change(&mut self, change: Change) -> Result<Option<String>, SettingsError> {
    let (change, kind) = on_disk(change).await?;
    let old = self.said.borrow().clone();
    let mut edit = Edit {
      settings: (*old).clone(),
      secrets: Vec::new(),
    };
    let server = match &change {
      Change::SwitchServer { server, .. } | Change::RemoveServer(server) => Some((server.clone(), true)),
      Change::ChangeServer { server, .. } => Some((server.clone(), false)),
      _ => None,
    };
    let added = edit.make(change, kind)?;
    let Edit {
      settings: mut new,
      secrets,
    } = edit;
    // Older versions would fall through to General for an unknown project account.
    for project in new.projects.iter_mut().filter(|project| project.start_with_last) {
      project.start_with = new.accounts.first().map(|account| account.id.clone());
    }
    let moved = match server {
      Some((server, true)) => Moved::forgets(&server),
      Some((server, false)) => changed_in_chats(&old, &new, &server),
      None => added_in_chats(&old, &new),
    };
    if new != *old {
      let mut servers = new.servers.iter().map(|server| &server.name);
      if let Some(name) = servers.find(|name| old.server(name).is_none() && self.rows.has_server(name)) {
        return refused(told!("server.of_another_version", name));
      }
      self.put(&old, new, secrets, moved).await?;
    } else if !moved.is_nothing() {
      self.store.write(move |change| moved.make(change)).await?;
    }
    Ok(added)
  }

  async fn put(
    &mut self,
    old: &Settings,
    new: Settings,
    secrets: Vec<(String, Secret)>,
    moved: Moved,
  ) -> Result<(), SettingsError> {
    // First of all, because it cannot be undone. If the rest fails, the server is still there and wants a sign-in.
    self.sign_out(old, &new).await?;

    let rows = self.rows.changed(old, &new);
    let (had, has) = (Loose::all_of(old), Loose::all_of(&new));
    let coming: Vec<_> = has.iter().filter(|thing| !had.contains(thing)).cloned().collect();
    let going: Vec<_> = had.iter().filter(|thing| !has.contains(thing)).cloned().collect();

    self.save(&self.rows, &self.rows, &coming, &[]).await?;
    let (outside, needed) = (self.outside.clone(), coming.clone());
    let made = match blocking(move || outside.make(&needed, &secrets)).await {
      Ok(()) => {
        let moves = moved.clone();
        let save = self.save_with(&self.rows, &rows, &going, &coming, move |change| moves.make(change));
        save.await.map_err(Into::into)
      }
      Err(error) => Err(error),
    };
    let in_chats = match made {
      Ok(before) => before,
      Err(error) => {
        self.clear().await;
        return Err(error);
      }
    };

    let (outside, unused) = (self.outside.clone(), going.clone());
    // Only this error says that all of them are still there.
    if let Err(error @ SettingsError::Keys(_)) = blocking(move || outside.remove_keys(&unused)).await
      && self
        .save_with(&rows, &self.rows, &coming, &going, move |change| {
          moved.undo(change, &in_chats)
        })
        .await
        .is_ok()
    {
      self.clear().await;
      return Err(error);
    }

    // An unknown project mode inherits a stricter General. Keep its original value on disk.
    let new = if old.general.mode == new.general.mode {
      new
    } else {
      rows.settings()
    };
    self.rows = rows;
    // First, so that nobody knows a new value with the old count.
    self.changes.hear(old, &new);
    // A slow watcher can miss Off altogether when the person switches back on.
    if old.general.programs != new.general.programs
      && let Some(previous) = self
        .switch
        .send_replace(new.general.programs.then(CancellationToken::new))
    {
      previous.cancel();
    }
    self.said.send_replace(Arc::new(new));
    self.clear().await;
    Ok(())
  }

  async fn sign_out(&self, old: &Settings, new: &Settings) -> Result<(), SettingsError> {
    let left = sign_ins(new);
    for (name, url, client) in sign_ins(old) {
      // The tokens belong to a server and a client, and the same two can be set up twice.
      let id = client.map(|client| &client.id);
      if left
        .iter()
        .any(|left| left.1 == url && left.2.map(|client| &client.id) == id)
      {
        continue;
      }
      let sign_in = SignIn::new(name, url.clone(), client.cloned(), self.outside.keys.clone())
        .with_count(self.changes.tokens.clone());
      // How long that may take is up to it: only it knows whether the tokens are gone already.
      if let Err(error) = sign_in.sign_out().await {
        return refused(told!("server.keeps_sign_in", name, why = error.told()));
      }
    }
    Ok(())
  }

  async fn save(&self, from: &Rows, to: &Rows, loose: &[Loose], no_longer_loose: &[Loose]) -> Result<(), StoreError> {
    if from == to && loose.is_empty() && no_longer_loose.is_empty() {
      return Ok(());
    }
    self.save_with(from, to, loose, no_longer_loose, |_| Ok(())).await
  }

  async fn save_with<T: Send + 'static>(
    &self,
    from: &Rows,
    to: &Rows,
    loose: &[Loose],
    no_longer_loose: &[Loose],
    with: impl FnOnce(&Transaction) -> rusqlite::Result<T> + Send + 'static,
  ) -> Result<T, StoreError> {
    let (from, to) = (from.clone(), to.clone());
    let (loose, no_longer_loose) = (loose.to_vec(), no_longer_loose.to_vec());
    let save = self.store.write(move |change| {
      to.save(&from, change)?;
      for (kind, name) in loose.iter().map(Loose::row) {
        change.execute("INSERT OR IGNORE INTO setting_loose VALUES (?, ?)", params![kind, name])?;
      }
      forget(change, &no_longer_loose)?;
      with(change)
    });
    save.await
  }

  /// What cannot be removed now, such as a file in use, is tried again after the next change and with the next start.
  async fn clear(&self) {
    let clear = async {
      let loose = self.store.read(|look| {
        let mut loose = look.prepare("SELECT kind, name FROM setting_loose")?;
        let loose = loose.query_map([], |row| Ok(Loose::from_row(row.get(0)?, row.get(1)?)))?;
        loose.collect::<Result<Vec<_>, _>>()
      });
      let loose: Vec<_> = loose.await?.into_iter().flatten().collect();
      if loose.is_empty() {
        return Ok(());
      }
      let outside = self.outside.clone();
      let gone = blocking(move || {
        Ok(
          loose
            .into_iter()
            .filter(|thing| outside.remove(thing))
            .collect::<Vec<_>>(),
        )
      });
      let gone = gone.await?;
      Ok::<_, SettingsError>(self.store.write(move |change| forget(change, &gone)).await?)
    };
    if let Err(error) = clear.await {
      tracing::warn!(%error, "what the settings no longer need is still there");
    }
  }
}

fn changed_in_chats(old: &Settings, new: &Settings, server: &str) -> Moved {
  let at = old.servers.iter().position(|old| old.name == server);
  let Some((old, new)) = at.and_then(|at| Some((&old.servers[at], new.servers.get(at)?))) else {
    return Moved::default();
  };
  match (old.on == new.on, old.name == new.name) {
    (true, true) => Moved::default(),
    (true, false) => Moved::renames(&old.name, &new.name),
    (false, _) => Moved::forgets_both(&old.name, &new.name),
  }
}

/// Chats can still know a server that had this name and was removed by another version.
fn added_in_chats(old: &Settings, new: &Settings) -> Moved {
  let added = new.servers.iter().find(|server| old.server(&server.name).is_none());
  added.map(|server| Moved::forgets(&server.name)).unwrap_or_default()
}

fn sign_ins(settings: &Settings) -> Vec<(&str, &Url, Option<&Client>)> {
  let servers = settings.servers.iter().filter_map(|server| match &server.place {
    ServerPlace::Web { url, client, .. } => Some((&*server.name, url, client.as_ref())),
    ServerPlace::Program { .. } => None,
  });
  servers.collect()
}

fn forget(change: &Transaction, no_longer_loose: &[Loose]) -> rusqlite::Result<()> {
  for (kind, name) in no_longer_loose.iter().map(Loose::row) {
    let delete = "DELETE FROM setting_loose WHERE kind = ? AND name = ?";
    change.execute(delete, params![kind, name])?;
  }
  Ok(())
}

#[derive(Default)]
struct ChangesOfHidden {
  /// By project, and under `None` for what counts in every one.
  settings: Mutex<HashMap<Option<String>, u64>>,
  tokens: Arc<AtomicU64>,
}

impl ChangesOfHidden {
  fn hear(&self, old: &Settings, new: &Settings) {
    let (had, has) = (hidden_of(old), hidden_of(new));
    let changed: HashSet<_> = had.symmetric_difference(&has).map(|(project, _)| project).collect();
    let mut counts = self.settings.lock().unwrap_or_else(PoisonError::into_inner);
    for project in changed {
      *counts.entry(project.clone()).or_default() += 1;
    }
  }

  fn count(&self, project: &str) -> u64 {
    let counts = self.settings.lock().unwrap_or_else(PoisonError::into_inner);
    let of = |project: Option<String>| counts.get(&project).copied().unwrap_or_default();
    of(None) + of(Some(project.to_owned())) + self.tokens.load(Ordering::Relaxed)
  }
}

/// By the names in [`Keys`]: a value that is replaced gets another one.
fn hidden_of(settings: &Settings) -> HashSet<(Option<String>, String)> {
  let accounts = settings.accounts.iter().filter_map(|account| account.key.clone());
  let servers = settings.servers.iter().flat_map(edit::locked);
  let secrets = settings.secrets.iter();
  let secrets = secrets.map(|secret| (secret.project.clone(), secret.key.clone()));
  accounts.chain(servers).map(|key| (None, key)).chain(secrets).collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Loose {
  /// By its name in [`Keys`].
  Key(String),
  /// By the id of its account.
  Folder(String),
}

impl Loose {
  fn all_of(settings: &Settings) -> Vec<Self> {
    let accounts = settings.accounts.iter();
    let folders = accounts.clone().filter(|account| account.agent.has_own_folder());
    let folders = folders.map(|account| Self::Folder(account.id.clone()));
    let servers = settings.servers.iter().flat_map(edit::locked);
    let keys = accounts.filter_map(|account| account.key.clone()).chain(servers);
    let secrets = settings.secrets.iter().map(|secret| secret.key.clone());
    folders.chain(keys.chain(secrets).map(Self::Key)).collect()
  }

  fn row(&self) -> (&'static str, &str) {
    match self {
      Self::Key(name) => ("key", name),
      Self::Folder(id) => ("folder", id),
    }
  }

  fn from_row(kind: String, name: String) -> Option<Self> {
    match &*kind {
      "key" => Some(Self::Key(name)),
      "folder" if accounts::is_id(&name) => Some(Self::Folder(name)),
      _ => None,
    }
  }
}

#[derive(Clone)]
struct Outside {
  keys: Arc<dyn Keys>,
  data: PathBuf,
  accounts: PathBuf,
  sessions: Arc<Store>,
}

impl Outside {
  /// The person's own folders, such as `~/.claude`, are never in here.
  fn folder(&self, account: &str) -> PathBuf {
    self.accounts.join(account)
  }

  fn folder_of(&self, account: &Account) -> Option<PathBuf> {
    account.agent.has_own_folder().then(|| self.folder(&account.id))
  }

  fn agent(&self, account: &Account, browser: Browser) -> Result<Arc<dyn Agent>, SettingsError> {
    let whose = || (account.agent.name().to_owned(), account.name.clone());
    let gone = || {
      let (agent, account) = whose();
      SettingsError::KeyGone { agent, account }
    };
    let key = match account.key.as_ref().map(|name| self.keys.read(name)) {
      None => None,
      Some(Ok(key)) => Some(key.ok_or_else(gone)?),
      Some(Err(error)) if error.kind() == io::ErrorKind::InvalidData => return Err(gone()),
      Some(Err(source)) => {
        let (agent, account) = whose();
        return Err(SettingsError::KeyNotRead { agent, account, source });
      }
    };
    let folder = self.folder_of(account);
    let sessions = self.sessions.clone();
    Ok(accounts::agent(account, folder, &self.data, key, browser, sessions))
  }

  /// An agent that was at work while its account was removed can have made its folder again. What we cannot have made
  /// stays, and so does every link and what is behind it.
  fn sweep(&self, accounts: &[String]) {
    // Without it there is nothing to do, and behind a link it would not be ours.
    if !fs::symlink_metadata(&self.accounts).is_ok_and(|folder| folder.is_dir()) {
      return;
    }
    let swept = fs::read_dir(&self.accounts).and_then(|folders| {
      for folder in folders {
        let folder = folder?;
        let name = folder.file_name().to_string_lossy().into_owned();
        if folder.file_type()?.is_dir() && accounts::is_id(&name) && !accounts.contains(&name) {
          self.remove(&Loose::Folder(name));
        }
      }
      Ok(())
    });
    if let Err(error) = swept {
      tracing::warn!(%error, "the folders of the accounts cannot be looked through now");
    }
  }

  fn make(&self, needed: &[Loose], secrets: &[(String, Secret)]) -> Result<(), SettingsError> {
    for thing in needed {
      if let Loose::Folder(account) = thing {
        make_folder(&self.folder(account))?;
      }
    }
    let mut secrets = secrets.iter();
    let written = secrets.try_for_each(|(name, secret)| self.keys.write(name, secret));
    written.map_err(SettingsError::Keys)
  }

  /// All of them, or none if one cannot be removed.
  fn remove_keys(&self, going: &[Loose]) -> Result<(), SettingsError> {
    let names = going.iter().filter_map(|thing| match thing {
      Loose::Key(name) => Some(name),
      Loose::Folder(_) => None,
    });
    let mut gone = Vec::new();
    // One that cannot be read can still be removed, but nobody can bring it back.
    let mut lost = false;
    for name in names {
      let value = self.keys.read(name);
      let removed = self.keys.remove(name);
      lost |= removed.is_ok() && value.is_err();
      // The one that failed may be gone in part.
      gone.extend(value.ok().flatten().map(|value| (name, value)));
      if let Err(error) = removed {
        let back = || gone.iter().all(|(name, value)| self.keys.write(name, value).is_ok());
        if !lost && back() {
          return Err(SettingsError::Keys(error));
        }
        // There is no way back, so the change stays, and the rest is removed with what is loose.
        return Ok(());
      }
    }
    Ok(())
  }

  fn remove(&self, thing: &Loose) -> bool {
    let removed = match thing {
      Loose::Key(name) => self.keys.remove(name),
      // A link in it is removed, and what is behind the link stays.
      Loose::Folder(account) => fs::remove_dir_all(self.folder(account)),
    };
    let removed = removed.or_else(|error| match error.kind() {
      io::ErrorKind::NotFound => Ok(()),
      _ => Err(error),
    });
    if let Err(error) = &removed {
      let (kind, name) = thing.row();
      tracing::warn!(%error, kind, name, "this cannot be removed now");
    }
    removed.is_ok()
  }
}

fn make_folder(folder: &Path) -> Result<(), SettingsError> {
  fs::create_dir_all(folder).map_err(|source| SettingsError::Folder {
    folder: folder.into(),
    source,
  })
}

/// With a new folder as the disk spells it, so that none is in the list twice.
async fn on_disk(change: Change) -> Result<(Change, FolderKind), SettingsError> {
  Ok(match change {
    Change::AddProject(folder) => {
      let found = folder::find(folder).await?;
      (Change::AddProject(found.path), found.kind)
    }
    Change::Trust { project, folder } => {
      let found = folder::find(folder).await?;
      let folder = found.path;
      (Change::Trust { project, folder }, found.kind)
    }
    other => (other, FolderKind::Ordinary),
  })
}

async fn blocking<T: Send + 'static>(
  work: impl FnOnce() -> Result<T, SettingsError> + Send + 'static,
) -> Result<T, SettingsError> {
  tokio::task::spawn_blocking(work)
    .await
    .map_err(|_| SettingsError::Broken)?
}
