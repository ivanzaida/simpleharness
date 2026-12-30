use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::routing::post;
use futures_util::future::join_all;
use serde_json::{Value as Json, json};
use simpleharness_core::agent::{Browser, start};
use simpleharness_core::event::{End, Event};
use simpleharness_core::keys::Keys;
use simpleharness_core::mcp::{Client, Field, Server, ServerPlace, SignIn, SignInError, Value};
use simpleharness_core::secret::Secret;
use simpleharness_core::settings::{
  AgentKind, Change, General, NewAccount, NewSecret, Notify as Notices, Project, ServerForm, Settings, SettingsError,
  SettingsStore, Theme, Typed,
};
use simpleharness_core::store::Store;
use simpleharness_core::tools::Image;
use simpleharness_core::tools::approval::Mode;
use simpleharness_link::settings::CrashReports;
use tempfile::TempDir;
use tokio::sync::{Notify, mpsc};
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::codex::Fake;
use crate::sign_in::{World, signed_in};
use crate::support::files::{junction, native, nobody_opens};
use crate::support::keys::MemoryKeys;
use crate::support::model::{Model, Say, serve};
use crate::support::program::{here, install};
use crate::support::turn;

#[derive(Default)]
struct Fragile {
  kept: MemoryKeys,
  calls: Mutex<usize>,
  failing: Mutex<Range<usize>>,
  how: Mutex<Option<io::ErrorKind>>,
  halt: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
  told: Mutex<Option<mpsc::UnboundedSender<&'static str>>>,
}

impl Fragile {
  fn fail(&self, calls: Range<usize>) {
    *self.calls.lock().unwrap() = 0;
    *self.failing.lock().unwrap() = calls;
  }

  fn calls(&self) -> usize {
    *self.calls.lock().unwrap()
  }

  fn values(&self) -> BTreeMap<String, String> {
    let value = |name: &String| self.kept.read(name).unwrap().unwrap().reveal().to_owned();
    let names = self.kept.names().into_iter();
    names.map(|name| (name.clone(), value(&name))).collect()
  }

  fn tell(&self, what: &'static str) {
    if let Some(told) = &*self.told.lock().unwrap() {
      let _ = told.send(what);
    }
  }

  fn called(&self) -> io::Result<()> {
    let mut calls = self.calls.lock().unwrap();
    *calls += 1;
    let how = self.how.lock().unwrap().unwrap_or(io::ErrorKind::Other);
    match self.failing.lock().unwrap().contains(&(*calls - 1)) {
      true => Err(io::Error::new(how, "on purpose")),
      false => Ok(()),
    }
  }
}

impl Keys for Fragile {
  fn read(&self, name: &str) -> io::Result<Option<Secret>> {
    self.called()?;
    let read = self.kept.read(name);
    self.tell("read");
    read
  }

  fn write(&self, name: &str, secret: &Secret) -> io::Result<()> {
    self.called()?;
    self.kept.write(name, secret)
  }

  fn remove(&self, name: &str) -> io::Result<()> {
    self.called()?;
    self.kept.remove(name)?;
    let halt = self.halt.lock().unwrap().take();
    self.tell("removed");
    if let Some(halt) = halt {
      let _ = halt.recv_timeout(Duration::from_secs(30));
    }
    Ok(())
  }
}

struct Desk {
  folder: TempDir,
  store: Arc<Store>,
  keys: Arc<Fragile>,
  settings: SettingsStore,
}

impl Desk {
  async fn new() -> Self {
    let folder = tempfile::tempdir().unwrap();
    for name in ["data", "app", "shared"] {
      fs::create_dir(folder.path().join(name)).unwrap();
    }
    let store = Arc::new(Store::open(&folder.path().join("data/a.db")).unwrap());
    let keys = Arc::new(Fragile::default());
    let settings = open(&store, &keys, folder.path()).await;
    Self {
      folder,
      store,
      keys,
      settings,
    }
  }

  async fn again(&mut self) {
    self.settings = open(&self.store, &self.keys, self.folder.path()).await;
  }

  async fn change(&self, change: Change) -> Option<String> {
    self.settings.change(change).await.unwrap()
  }

  async fn add(&self, account: NewAccount) -> String {
    self.change(Change::AddAccount(account)).await.unwrap()
  }

  async fn refused(&self, change: Change, because: &str) {
    let before = self.settings.now();
    match self.settings.change(change).await {
      Err(SettingsError::Refused(why)) => assert!(why.sentence.contains(because), "{why}"),
      other => panic!("{because}: {other:?}"),
    }
    assert_eq!(self.settings.now(), before);
  }

  fn path(&self, name: &str) -> String {
    let path = self.folder.path().join(name).canonicalize().unwrap();
    path.to_str().unwrap().trim_start_matches(r"\\?\").to_owned()
  }

  fn own_folder(&self, account: &str) -> PathBuf {
    self.folder.path().join("data").join("accounts").join(account)
  }

  #[track_caller]
  fn fits(&self, when: &str) {
    let there: BTreeSet<_> = self.keys.kept.names().into_iter().collect();
    assert_eq!(there, referred(&self.settings.now()), "{when}");
  }

  async fn sql(&self, sql: &'static str) {
    self.store.write(move |change| change.execute_batch(sql)).await.unwrap();
  }

  async fn rows(&self, kind: &'static str) -> Vec<(String, Json)> {
    let rows = self.store.read(move |look| {
      let mut rows = look.prepare("SELECT id, value FROM setting WHERE kind = ? ORDER BY place")?;
      let rows = rows.query_map([kind], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
      rows.collect::<Result<Vec<_>, _>>()
    });
    let rows = rows.await.unwrap().into_iter();
    rows
      .map(|(id, value)| (id, serde_json::from_str(&value).unwrap_or(Json::String(value))))
      .collect()
  }
}

async fn open(store: &Arc<Store>, keys: &Arc<Fragile>, folder: &Path) -> SettingsStore {
  let data = folder.join("data");
  SettingsStore::open(store.clone(), keys.clone(), &data).await.unwrap()
}

fn no_browser() -> Browser {
  Browser::new(|address| panic!("{address} was opened"))
}

fn referred(settings: &Settings) -> BTreeSet<String> {
  let mut names: BTreeSet<_> = settings
    .accounts
    .iter()
    .filter_map(|account| account.key.clone())
    .collect();
  for server in &settings.servers {
    names.extend(server.place.marked());
    names.extend(fields(server).iter().filter_map(|field| match &field.value {
      Value::Locked(name) => Some(name.clone()),
      Value::Open(_) => None,
    }));
    if let ServerPlace::Web {
      client: Some(client), ..
    } = &server.place
    {
      names.extend(client.secret.clone());
    }
  }
  names.extend(settings.secrets.iter().map(|secret| secret.key.clone()));
  names
}

fn secret(name: &str, value: &str, project: Option<&str>) -> Change {
  Change::AddSecret(NewSecret {
    name: name.into(),
    value: Typed::new(value),
    purpose: "publishes\n releases ".into(),
    project: project.map(Into::into),
  })
}

fn fields(server: &Server) -> &[Field] {
  match &server.place {
    ServerPlace::Web { headers, .. } => headers,
    ServerPlace::Program { environment, .. } => environment,
  }
}

fn claude(name: &str, own_folder: bool) -> NewAccount {
  NewAccount {
    name: name.into(),
    agent: AgentKind::ClaudeCode { own_folder },
    key: None,
    model: None,
    effort: None,
  }
}

fn api(api: &str, name: &str, key: Option<&str>) -> NewAccount {
  NewAccount {
    agent: AgentKind::Api {
      name: api.into(),
      address: "http://127.0.0.1:9/v1".parse().unwrap(),
      images: false,
    },
    key: key.map(Typed::new),
    ..claude(name, false)
  }
}

fn web(name: &str, headers: &[(&str, Value)], client: &str) -> Server {
  let headers = headers.iter().map(|(name, value)| Field {
    name: (*name).into(),
    value: value.clone(),
  });
  Server {
    name: name.into(),
    on: true,
    place: ServerPlace::Web {
      url: "https://mcp.example.com/mcp".parse().unwrap(),
      headers: headers.collect(),
      client: (!client.is_empty()).then(|| Client {
        id: "me".into(),
        secret: Some(client.into()),
        scopes: Vec::new(),
      }),
    },
    timeout: Duration::from_secs(60),
  }
}

fn locked(name: &str) -> Value {
  Value::Locked(name.into())
}

fn form(server: Server, typed: &[(&str, &str)]) -> ServerForm {
  let typed = typed.iter();
  ServerForm {
    server,
    typed: typed
      .map(|(name, value)| ((*name).into(), Typed::new(*value)))
      .collect(),
  }
}

fn names(settings: &Settings) -> Vec<&str> {
  settings.accounts.iter().map(|account| &*account.name).collect()
}

#[tokio::test]
async fn settings_only_default_to_autopilot_when_no_mode_was_saved() {
  let mut desk = Desk::new().await;
  desk.change(Change::Theme(Theme::Light)).await;
  desk.again().await;
  assert_eq!(desk.settings.now().general.mode, Mode::Autopilot);
  desk.change(Change::Mode(Mode::Write)).await;
  desk.again().await;
  assert_eq!(desk.settings.now().general.mode, Mode::Write);
  desk
    .sql(r#"UPDATE setting SET value = '"future"' WHERE kind = 'general' AND id = 'mode'"#)
    .await;
  desk.again().await;
  assert_eq!(desk.settings.now().general.mode, Mode::Write);
  desk
    .sql("UPDATE setting SET value = 'broken' WHERE kind = 'general' AND id = 'mode'")
    .await;
  desk.again().await;
  assert_eq!(desk.settings.now().general.mode, Mode::Write);
  assert_eq!(desk.settings.now().general.theme, Theme::Light);

  let folder = desk.path("app");
  desk.change(Change::AddProject(folder.clone())).await;
  desk
    .sql(r#"UPDATE setting SET value = json_set(value, '$.mode', 'future') WHERE kind = 'project'"#)
    .await;
  desk.again().await;
  for (mode, expected) in [
    (Mode::Autopilot, Mode::Write),
    (Mode::Read, Mode::Read),
    (Mode::Autopilot, Mode::Write),
  ] {
    desk.change(Change::Mode(mode)).await;
    assert_eq!(desk.settings.now().beginning(&folder).mode, expected);
    assert_eq!(desk.rows("project").await[0].1["mode"], "future");
    desk.again().await;
    assert_eq!(desk.settings.now().beginning(&folder).mode, expected);
  }
}

#[tokio::test]
async fn settings_last_without_a_message_and_older_versions_use_the_first_account() {
  let mut desk = Desk::new().await;
  let folder = desk.path("app");
  desk.change(Change::AddProject(folder.clone())).await;
  desk.change(Change::StartWith(Some("codex".into()))).await;
  desk
    .change(Change::StartWithLast {
      project: Some(folder.clone()),
    })
    .await;
  desk.again().await;
  assert_eq!(
    desk.settings.now().beginning(&folder).account.unwrap().id,
    "claude-code"
  );
  assert_eq!(desk.rows("project").await[0].1["start_with"], "claude-code");
  desk.change(Change::StartWithLast { project: None }).await;
  desk.change(Change::RemoveAccount("claude-code".into())).await;
  desk.again().await;
  assert_eq!(desk.rows("project").await[0].1["start_with"], "codex");
  assert!(desk.settings.now().general.start_with.is_none());
  desk
    .change(Change::ProjectStartWith {
      project: folder.clone(),
      account: None,
    })
    .await;
  desk.change(Change::StartWith(Some("codex".into()))).await;
  let settings = desk.settings.now();
  assert!(!settings.general.start_with_last && !settings.project(&folder).unwrap().start_with_last);
}

#[tokio::test]
async fn settings_of_a_new_database_are_ready_to_use() {
  let mut desk = Desk::new().await;
  let settings = desk.settings.now();
  assert_eq!(settings.general, General::default());
  assert_eq!(
    (settings.general.mode, settings.general.theme),
    (Mode::Autopilot, Theme::Dark)
  );
  assert!(settings.general.delegation && settings.servers.is_empty() && settings.projects.is_empty());
  let kinds: Vec<_> = settings
    .accounts
    .iter()
    .map(|account| (account.agent.name(), account.agent.has_own_folder()))
    .collect();
  assert_eq!(kinds, [("Claude Code", false), ("Codex", false)]);
  let begins = settings.beginning("anywhere");
  assert_eq!(begins.account.unwrap().agent.name(), "Claude Code");

  for account in &settings.accounts {
    desk.change(Change::RemoveAccount(account.id.clone())).await;
  }
  desk.again().await;
  assert!(desk.settings.now().accounts.is_empty());
}

#[tokio::test]
async fn settings_change_one_by_one_and_are_there_the_next_time() {
  let mut desk = Desk::new().await;
  let work = desk.add(claude("Work", true)).await;
  desk.change(Change::StartWith(Some(work.clone()))).await;
  desk.change(Change::Mode(Mode::Read)).await;
  desk.change(Change::Theme(Theme::Light)).await;
  desk.change(Change::Delegation(false)).await;
  desk.change(Change::SuggestNext(false)).await;
  desk.change(Change::SearchWith(Some(work.clone()))).await;
  desk.change(Change::Notify(Notices::OnlyNeeds)).await;
  desk.change(Change::Programs(true)).await;
  desk.change(Change::LooksForUpdates(false)).await;
  desk.change(Change::CrashReports(CrashReports::Never)).await;
  let model = Change::AccountModel {
    account: work.clone(),
    model: Some("opus".into()),
    effort: Some(" ".into()),
  };
  desk.change(model).await;
  let rename = Change::RenameAccount {
    account: work.clone(),
    name: " Office ".into(),
  };
  desk.change(rename).await;
  desk.change(Change::AddServer(form(web("Tickets", &[], ""), &[]))).await;
  let off = Change::SwitchServer {
    server: "Tickets".into(),
    on: false,
  };
  desk.change(off).await;

  let app = desk.path("app");
  for spelled in [
    app.clone(),
    app.to_uppercase().replace('\\', "/"),
    native(&format!("{app}/../app/")),
  ] {
    assert_eq!(desk.change(Change::AddProject(spelled)).await.as_ref(), Some(&app));
  }
  let shared = desk.path("shared");
  let trust = |folder: &str| Change::Trust {
    project: app.clone(),
    folder: folder.into(),
  };
  desk.change(trust(&shared.to_lowercase())).await;
  desk.change(trust(&shared)).await;
  let mode = Change::ProjectMode {
    project: app.clone(),
    mode: Some(Mode::Autopilot),
  };
  desk.change(mode).await;
  let begins = Change::ProjectStartWith {
    project: app.clone(),
    account: Some("codex".into()),
  };
  desk.change(begins).await;

  let settings = desk.settings.now();
  let general = General {
    start_with: Some(work.clone()),
    start_with_last: false,
    last: None,
    mode: Mode::Read,
    theme: Theme::Light,
    delegation: false,
    search_with: Some(work.clone()),
    notify: Notices::OnlyNeeds,
    looks_for_updates: false,
    crash_reports: CrashReports::Never,
    suggest_next: false,
    programs: true,
  };
  assert_eq!(settings.general, general);
  let account = settings.account(&work).unwrap();
  assert_eq!(
    (&*account.name, account.model.as_deref(), &account.effort),
    ("Office", Some("opus"), &None)
  );
  assert!(!settings.server("Tickets").unwrap().on);
  let project = Project {
    folder: app.clone(),
    trusted: vec![shared.clone()],
    start_with: Some("codex".into()),
    mode: Some(Mode::Autopilot),
    ..Project::default()
  };
  assert_eq!(settings.projects, [project]);
  desk.again().await;
  assert_eq!(desk.settings.now(), settings);

  desk.change(Change::RemoveAccount("codex".into())).await;
  desk.change(Change::RemoveAccount(work)).await;
  let distrust = Change::Distrust {
    project: app.clone(),
    folder: shared,
  };
  desk.change(distrust).await;
  let settings = desk.settings.now();
  assert_eq!(
    (&settings.general.start_with, &settings.general.search_with),
    (&None, &None)
  );
  let project = settings.project(&app).unwrap();
  assert!(project.start_with.is_none() && project.trusted.is_empty());
  desk.change(Change::RemoveProject(app)).await;
  desk.change(Change::RemoveServer("Tickets".into())).await;
  desk.again().await;
  let settings = desk.settings.now();
  assert!(settings.projects.is_empty() && settings.servers.is_empty());
  assert_eq!(names(&settings), ["Main"]);
}

#[tokio::test]
async fn settings_begin_with_reading_in_a_folder_with_too_much_in_it() {
  let mut desk = Desk::new().await;
  let home = env::home_dir().unwrap().canonicalize().unwrap();
  let home = home.to_str().unwrap().trim_start_matches(r"\\?\").to_owned();
  let drive = home[..if cfg!(windows) { 3 } else { 1 }].to_owned();
  #[cfg(windows)]
  let name = home.rsplit('\\').next().unwrap();
  let mode = |desk: &Desk, folder: &str| desk.settings.now().project(folder).unwrap().mode;
  for (spelled, folder) in [
    (home.clone(), &home),
    (home.to_uppercase(), &home),
    (home.to_lowercase().replace('\\', "/"), &home),
    (native(&format!("{home}/")), &home),
    // Elsewhere a folder that is not there leads nowhere.
    #[cfg(windows)]
    (format!(r"{home}\..\none\..\{name}"), &home),
    #[cfg(windows)]
    (format!(r"\\?\{home}"), &home),
    (drive.clone(), &drive),
    (drive.to_lowercase().replace('\\', "/"), &drive),
    #[cfg(windows)]
    (format!(r"\\?\{drive}"), &drive),
  ] {
    let added = desk.change(Change::AddProject(spelled.clone())).await;
    assert_eq!(added.as_ref(), Some(folder), "{spelled}");
    assert_eq!(mode(&desk, folder), Some(Mode::Read), "{spelled}");
    assert_eq!(desk.settings.now().beginning(folder).mode, Mode::Read);
    desk.change(Change::RemoveProject(folder.clone())).await;
  }
  // Windows has this link to the folders of all people. A test makes none of its own to a folder of the person's.
  let link = format!("{drive}Documents and Settings");
  if let Some(Ok(users)) = Path::new(&home).parent().map(Path::canonicalize)
    && Path::new(&link).canonicalize().is_ok_and(|behind| behind == users)
  {
    let folder = desk.change(Change::AddProject(link)).await.unwrap();
    assert_eq!(Path::new(&home).parent(), Some(Path::new(&folder)));
    assert_eq!(mode(&desk, &folder), Some(Mode::Read));
    desk.change(Change::RemoveProject(folder)).await;
  } else {
    eprintln!("skipped: {link} does not lead to the folders of all people here");
  }

  desk.change(Change::AddProject(home.clone())).await;
  for chosen in [Some(Mode::Autopilot), None] {
    let choose = Change::ProjectMode {
      project: home.clone(),
      mode: chosen,
    };
    desk.change(choose).await;
    desk.change(Change::AddProject(home.to_uppercase())).await;
    assert_eq!(mode(&desk, &home), chosen);
  }

  let app = desk.path("app");
  desk.change(Change::AddProject(app.clone())).await;
  let before = desk.settings.now();
  let trust = Change::Trust {
    project: app.clone(),
    folder: home.to_lowercase(),
  };
  assert_eq!(desk.change(trust).await.as_ref(), Some(&home));
  let mut expected = (*before).clone();
  let project = expected.projects.iter_mut().find(|project| project.folder == app);
  project.unwrap().trusted.push(home.clone());
  assert_eq!(*desk.settings.now(), expected);
  assert_eq!(mode(&desk, &app), None);
  desk.again().await;
  assert_eq!(*desk.settings.now(), expected);
}

#[tokio::test]
async fn settings_refuse_what_does_not_fit() {
  let desk = Desk::new().await;
  let app = desk.path("app");
  desk.change(Change::AddProject(app.clone())).await;
  desk.add(api("DeepSeek", "Main key", Some("sk-1"))).await;
  desk.change(Change::AddServer(form(web("GitHub", &[], ""), &[]))).await;
  let add = Change::AddAccount;

  desk.refused(add(claude(" ", true)), "name is missing").await;
  desk.refused(add(claude("main", true)), "already").await;
  desk
    .refused(add(claude("Other", false)), "in the list already, as `Main`")
    .await;
  let with_key = NewAccount {
    key: Some(Typed::new("sk-2")),
    ..claude("Other", true)
  };
  desk.refused(add(with_key), "no key").await;
  desk
    .refused(add(api("codex", "Main key", None)), "agent of its own")
    .await;
  desk.refused(add(api("deepseek", "main KEY", None)), "already").await;
  desk
    .refused(add(api("Other", "Main key", Some(" \n"))), "cannot be empty")
    .await;
  for (address, because) in [
    ("https://other.example.com", "already"),
    ("file:///c:/keys", "`https://`"),
    ("https://me:sk-3@example.com", "password"),
    ("https://example.com/v1?key=1", "/chat/completions"),
  ] {
    let mut account = api("DeepSeek", "Other", None);
    if let AgentKind::Api { address: its, .. } = &mut account.agent {
      *its = address.parse().unwrap();
    }
    desk.refused(add(account), because).await;
  }
  desk
    .refused(Change::StartWith(Some("nobody".into())), "no longer there")
    .await;
  desk
    .refused(Change::SearchWith(Some("nobody".into())), "no longer there")
    .await;
  let accounts = desk.settings.now().accounts.clone();
  let deepseek = accounts
    .into_iter()
    .find(|account| !account.agent.can_search())
    .unwrap();
  desk
    .refused(Change::SearchWith(Some(deepseek.id)), "DeepSeek can’t search the web")
    .await;
  desk
    .refused(Change::RemoveAccount("../../app".into()), "no longer there")
    .await;

  let server = |server: Server| Change::AddServer(form(server, &[]));
  desk
    .refused(server(web("github", &[], "")), "`github` already. Take another name")
    .await;
  let nameless = web("Other", &[("", Value::Open("x".into()))], "");
  desk.refused(server(nameless), "no name").await;
  let day = Duration::from_hours(24);
  let times = [
    (Duration::ZERO, "a second at least"),
    (Duration::from_millis(999), "a second at least"),
    (day + Duration::from_secs(1), "24 hours at most"),
  ];
  for (timeout, because) in times {
    let timed = Server {
      timeout,
      ..web("Other", &[], "")
    };
    desk.refused(server(timed), because).await;
  }
  let empty = Server {
    place: ServerPlace::Program {
      command: " ".into(),
      arguments: Vec::new(),
      folder: None,
      environment: Vec::new(),
    },
    ..web("Other", &[], "")
  };
  desk.refused(server(empty), "command is missing").await;
  desk.refused(Change::RemoveServer("Other".into()), "no server").await;

  for folder in [
    "app",
    r"C:app",
    &native(&format!("{app}/none")),
    &desk.path("data/a.db"),
  ] {
    desk
      .refused(Change::AddProject(folder.into()), "There is no folder")
      .await;
  }
  fs::create_dir(desk.folder.path().join("app/src")).unwrap();
  for folder in [app.clone(), native(&format!("{app}/src"))] {
    let trust = Change::Trust {
      project: app.clone(),
      folder,
    };
    desk.refused(trust, "in the project already").await;
  }
  desk.fits("after all refusals");
}

#[tokio::test]
async fn settings_tell_whoever_follows() {
  let desk = Desk::new().await;
  desk.change(Change::Delegation(false)).await;
  let mut follower = desk.settings.follow();
  assert!(!follower.has_changed().unwrap() && !follower.borrow().general.delegation);
  desk.change(Change::Mode(Mode::Read)).await;
  desk.change(Change::Theme(Theme::Light)).await;
  timeout(Duration::from_secs(10), follower.changed())
    .await
    .unwrap()
    .unwrap();
  let general = follower.borrow_and_update().general.clone();
  assert_eq!((general.mode, general.theme), (Mode::Read, Theme::Light));
  desk.change(Change::Mode(Mode::Read)).await;
  assert!(!follower.has_changed().unwrap());

  let account = desk.add(api("DeepSeek", "Main key", Some("sk-1"))).await;
  let before = follower.borrow_and_update().account(&account).unwrap().clone();
  let key = Change::AccountKey {
    account: account.clone(),
    key: Some(Typed::new("sk-2")),
  };
  desk.change(key).await;
  assert_ne!(follower.borrow_and_update().account(&account).unwrap(), &before);
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_changed_by_many_at_once_lose_nothing() {
  let desk = Arc::new(Desk::new().await);
  let adding = (0..20).map(|number| {
    let desk = desk.clone();
    tokio::spawn(async move {
      let account = desk.add(api("Ollama", &format!("{number}"), Some("sk-1"))).await;
      if number % 2 == 0 {
        desk.change(Change::RemoveAccount(account)).await;
      }
    })
  });
  for added in join_all(adding.collect::<Vec<_>>()).await {
    added.unwrap();
  }
  assert_eq!(desk.settings.now().accounts.len(), 2 + 10);
  desk.fits("after all of them");

  let mut follower = desk.settings.follow();
  let mut change = Box::pin(desk.settings.change(Change::Mode(Mode::Read)));
  assert!(futures_util::poll!(&mut change).is_pending());
  drop(change);
  timeout(Duration::from_secs(10), follower.changed())
    .await
    .unwrap()
    .unwrap();
  assert_eq!(desk.settings.now().general.mode, Mode::Read);
}

#[tokio::test]
async fn settings_have_no_secret_in_them() {
  let desk = Desk::new().await;
  desk.add(api("DeepSeek", "Main key", Some(" sk-first\r\n"))).await;
  let account = desk.settings.now().accounts[2].clone();
  let key = account.key.clone().unwrap();
  assert_eq!(desk.keys.values(), [(key, "sk-first".into())].into());

  let headers = [
    ("Authorization", locked("1")),
    ("X-Team", Value::Open("${TEAM}".into())),
  ];
  let add = form(
    web("Tickets", &headers, "2"),
    &[("1", "Bearer first"), ("2", "sk-client")],
  );
  let shown = format!("{add:?}");
  desk.change(Change::AddServer(add)).await;
  let key = Change::AccountKey {
    account: account.id.clone(),
    key: Some(Typed::new("sk-second")),
  };
  let shown = format!("{shown}{key:?}");
  desk.change(key).await;
  desk.fits("after a new key");
  let mut values: Vec<_> = desk.keys.values().into_values().collect();
  values.sort();
  assert_eq!(values, ["Bearer first", "sk-client", "sk-second"]);

  let settings = desk.settings.now();
  let shown = format!("{shown}{settings:?}{}", serde_json::to_string(&*settings).unwrap());
  let mut files = shown.into_bytes();
  for name in ["a.db", "a.db-wal"] {
    files.extend(fs::read(desk.folder.path().join("data").join(name)).unwrap());
  }
  let has = |text: &str| files.windows(text.len()).any(|part| part == text.as_bytes());
  assert!(has("X-Team") && has("${TEAM}"));
  for secret in ["sk-first", "sk-second", "Bearer first", "sk-client"] {
    assert!(!has(secret), "{secret}");
  }

  let none = Change::AccountKey {
    account: account.id,
    key: None,
  };
  desk.change(none).await;
  desk.fits("without a key");
  desk.change(Change::RemoveServer("Tickets".into())).await;
  assert!(desk.keys.kept.names().is_empty());
}

#[tokio::test]
async fn settings_of_a_server_keep_its_locked_values_until_they_go() {
  let desk = Desk::new().await;
  let deepseek = desk.add(api("DeepSeek", "Main key", Some("sk-1"))).await;
  let headers = [("A", locked("a")), ("B", locked("b"))];
  let add = form(web("Tickets", &headers, "c"), &[("a", "1"), ("b", "2"), ("c", "3")]);
  desk.change(Change::AddServer(add)).await;
  let first = desk.settings.now().server("Tickets").unwrap().clone();
  let name_of = |server: &Server, at: usize| match &fields(server)[at].value {
    Value::Locked(name) => name.clone(),
    Value::Open(value) => panic!("{value} is open"),
  };

  let its_key = desk.settings.now().account(&deepseek).unwrap().key.clone().unwrap();
  for sly in [&*its_key, "b"] {
    let change = Change::ChangeServer {
      server: "Tickets".into(),
      form: form(web("Tickets", &[("A", locked(sly))], ""), &[]),
    };
    desk.refused(change, "no longer there").await;
  }
  let sly = form(web("Other", &[("A", locked(&name_of(&first, 0)))], ""), &[]);
  desk.refused(Change::AddServer(sly), "no longer there").await;

  let headers = [("A", locked(&name_of(&first, 0))), ("B", locked("new"))];
  let change = Change::ChangeServer {
    server: "Tickets".into(),
    form: form(web("Issues", &headers, ""), &[("new", "4")]),
  };
  desk.change(change).await;
  let settings = desk.settings.now();
  assert_eq!(settings.servers.len(), 1);
  let second = settings.server("Issues").unwrap();
  assert_eq!(name_of(second, 0), name_of(&first, 0));
  assert_ne!(name_of(second, 1), name_of(&first, 1));
  desk.fits("after the change");
  let value = |name: String| desk.keys.values()[&name].clone();
  assert_eq!(
    (value(name_of(second, 0)), value(name_of(second, 1))),
    ("1".into(), "4".into())
  );

  let bare = Change::ChangeServer {
    server: "Issues".into(),
    form: form(web("Issues", &[("A", Value::Open("open".into()))], ""), &[]),
  };
  desk.change(bare).await;
  desk.fits("without locked values");
  assert_eq!(desk.keys.kept.names(), [its_key]);
}

#[tokio::test]
async fn settings_let_no_server_take_the_name_of_our_own() {
  let desk = Desk::new().await;
  desk.change(Change::AddServer(form(web("Tickets", &[], ""), &[]))).await;
  for name in ["harness", "Harness", " HARNESS "] {
    let taken = || form(web(name, &[], ""), &[]);
    desk.refused(Change::AddServer(taken()), "Take another name").await;
    let rename = Change::ChangeServer {
      server: "Tickets".into(),
      form: taken(),
    };
    desk.refused(rename, "Take another name").await;
  }
  let close = Change::ChangeServer {
    server: "Tickets".into(),
    form: form(web("harness 2", &[], ""), &[]),
  };
  desk.change(close).await;
  assert!(desk.settings.now().server("harness 2").is_some());
}

#[tokio::test]
async fn settings_let_no_locked_value_follow_a_server_elsewhere() {
  let desk = Desk::new().await;
  let headers = [("Authorization", locked("a")), ("X-Team", Value::Open("t".into()))];
  let add = form(web("Tickets", &headers, "c"), &[("a", "1"), ("c", "2")]);
  desk.change(Change::AddServer(add)).await;
  let saved = desk.settings.now().server("Tickets").unwrap().clone();
  let values = desk.keys.values();
  let change = |place: ServerPlace, typed: &[(&str, &str)]| Change::ChangeServer {
    server: "Tickets".into(),
    form: form(Server { place, ..saved.clone() }, typed),
  };
  let at = |address: &str, keeps_headers: bool| {
    let mut place = saved.place.clone();
    if let ServerPlace::Web { url, headers, .. } = &mut place {
      *url = address.parse().unwrap();
      headers.retain(|_| keeps_headers);
    }
    place
  };
  for address in [
    "https://mcp.exmaple.com/mcp",
    "http://mcp.example.com/mcp",
    "https://mcp.example.com:8443/mcp",
  ] {
    for keeps_headers in [true, false] {
      desk
        .refused(change(at(address, keeps_headers), &[]), "Type them in again")
        .await;
    }
  }
  let program = |command: &str, arguments: &[&str], folder: Option<&str>, environment: &[Field]| ServerPlace::Program {
    command: command.into(),
    arguments: arguments.iter().map(|argument| (*argument).into()).collect(),
    folder: folder.map(Into::into),
    environment: environment.to_vec(),
  };
  let its_fields = fields(&saved);
  desk
    .refused(
      change(program("uvx", &["some"], None, its_fields), &[]),
      "Type them in again",
    )
    .await;
  assert_eq!(desk.keys.values(), values);

  desk.change(change(at("https://mcp.example.com/v2", true), &[])).await;
  assert_eq!(desk.keys.values(), values);
  let mut elsewhere = at("https://other.example.com/mcp", true);
  if let ServerPlace::Web { headers, client, .. } = &mut elsewhere {
    headers[0].value = locked("new");
    *client = None;
  }
  desk.change(change(elsewhere, &[("new", "3")])).await;
  desk.fits("at another address");

  let token = |value: Value| Field {
    name: "TOKEN".into(),
    value,
  };
  let first = program("npx", &["-y", "some-server"], None, &[token(locked("t"))]);
  desk.change(change(first, &[("t", "4")])).await;
  let its_fields = fields(&desk.settings.now().servers[0]).to_vec();
  for other in [
    program("npm", &["-y", "some-server"], None, &its_fields),
    program("npx", &["-y", "some-sevrer"], None, &its_fields),
    program("npx", &["-y", "some-server"], Some(here(r"C:\", "/")), &its_fields),
    at("https://mcp.example.com/mcp", false),
  ] {
    let mut other = other;
    if let ServerPlace::Web { headers, client, .. } = &mut other {
      (*headers, *client) = (its_fields.clone(), None);
    }
    desk.refused(change(other, &[]), "Type them in again").await;
  }
  let values = desk.keys.values();
  let more = [its_fields[0].clone(), token(Value::Open("x".into()))];
  desk
    .change(change(program("npx", &["-y", "some-server"], None, &more), &[]))
    .await;
  assert_eq!(desk.keys.values(), values);
  desk.fits("with one more variable");
}

#[tokio::test]
async fn settings_keep_what_is_locked_in_an_address_and_in_arguments() {
  let desk = Desk::new().await;
  let mut tickets = web("Tickets", &[], "");
  let address = |server: &mut Server, address: &str| {
    if let ServerPlace::Web { url, .. } = &mut server.place {
      *url = address.parse().unwrap();
    }
  };
  address(&mut tickets, "https://mcp.example.com/mcp?key=(locked:new)");
  desk
    .refused(Change::AddServer(form(tickets.clone(), &[])), "no longer there")
    .await;
  desk
    .change(Change::AddServer(form(tickets, &[("server/new", "made-up")])))
    .await;
  desk.fits("a value in an address");
  let saved = desk.settings.now().servers[0].clone();
  let names = saved.place.marked();
  assert_eq!(desk.keys.values()[&names[0]], "made-up");
  let change = |server: &Server| Change::ChangeServer {
    server: "Tickets".into(),
    form: form(server.clone(), &[]),
  };
  let ServerPlace::Web { url, .. } = &saved.place else {
    panic!()
  };
  let query = url.query().unwrap();

  let mut other = saved.clone();
  address(&mut other, &format!("https://mcp.exmaple.com/mcp?{query}"));
  desk.refused(change(&other), "Type them in again").await;
  address(&mut other, &format!("https://mcp.example.com/v2?{query}"));
  desk.change(change(&other)).await;
  desk.fits("at another path");
  assert_eq!(desk.settings.now().servers[0].place.marked(), names);

  let program = |arguments: &[&str]| Server {
    place: ServerPlace::Program {
      command: "npx".into(),
      arguments: arguments.iter().map(|argument| (*argument).into()).collect(),
      folder: None,
      environment: Vec::new(),
    },
    ..saved.clone()
  };
  let mut first = change(&program(&["some-server", "--key", "(locked:new)"]));
  if let Change::ChangeServer { form, .. } = &mut first {
    form.typed.insert("server/new".into(), Typed::new("other"));
  }
  desk.change(first).await;
  desk.fits("a value in an argument");
  let name = desk.settings.now().servers[0].place.marked().remove(0);
  assert_eq!(desk.keys.values()[&name], "other");
  let mark = simpleharness_link::server::mark(&name);
  desk
    .refused(
      change(&program(&["other-server", "--key", &mark])),
      "Type them in again",
    )
    .await;
  desk.change(change(&program(&["other-server"]))).await;
  assert!(desk.keys.kept.names().is_empty());
}

#[tokio::test]
async fn settings_let_no_key_follow_an_api_elsewhere() {
  let desk = Desk::new().await;
  let first = desk.add(api("DeepSeek", "Main key", Some("sk-1"))).await;
  let second = desk.add(api("DeepSeek", "Team key", Some("sk-2"))).await;
  desk.add(api("DeepSeek", "Without", None)).await;
  let to = |address: &str| Change::Api {
    name: "DeepSeek".into(),
    address: address.parse().unwrap(),
    images: true,
  };
  let take_away = |account: &str| Change::AccountKey {
    account: account.into(),
    key: None,
  };
  for address in [
    "http://127.0.0.2:9/v1",
    "https://127.0.0.1:9/v1",
    "http://127.0.0.1:99/v1",
  ] {
    desk.refused(to(address), "`Main key`, `Team key`").await;
  }
  desk.change(to("http://127.0.0.1:9/v2")).await;
  desk.change(take_away(&first)).await;
  desk.refused(to("http://127.0.0.2:9/v1"), ": `Team key`.").await;
  desk.change(take_away(&second)).await;
  desk.change(to("http://127.0.0.2:9/v1")).await;
  desk.fits("at another address");
}

#[tokio::test]
async fn settings_give_an_agent_its_new_key_in_the_middle_of_the_change() {
  let desk = Arc::new(Desk::new().await);
  let id = desk.add(api("DeepSeek", "Main key", Some("sk-1"))).await;
  let (told, mut heard) = mpsc::unbounded_channel();
  let (let_go, halt) = std::sync::mpsc::channel();
  *desk.keys.halt.lock().unwrap() = Some(halt);
  *desk.keys.told.lock().unwrap() = Some(told);
  let mut hear = async |what| {
    let heard = async { while heard.recv().await.unwrap() != what {} };
    timeout(Duration::from_secs(20), heard).await.unwrap();
  };

  let key = Change::AccountKey {
    account: id.clone(),
    key: Some(Typed::new("sk-2")),
  };
  let (changing, asking) = (desk.clone(), desk.clone());
  let change = tokio::spawn(async move { changing.settings.change(key).await });
  hear("removed").await;
  let agent = tokio::spawn(async move { asking.settings.agent(&id, no_browser()).await.map(|_| ()) });
  hear("read").await;
  let_go.send(()).unwrap();
  change.await.unwrap().unwrap();
  let agent = timeout(Duration::from_secs(20), agent).await.unwrap().unwrap();
  assert!(agent.is_ok(), "{agent:?}");
}

#[tokio::test]
async fn settings_and_keys_fit_together_whenever_the_key_store_fails() {
  type Make = fn(&Settings) -> Change;
  let changes: [(&str, Make); 12] = [
    ("add an account", |_| {
      Change::AddAccount(api("OpenRouter", "Main key", Some("new")))
    }),
    ("replace a key", |settings| Change::AccountKey {
      account: settings.accounts[2].id.clone(),
      key: Some(Typed::new("new")),
    }),
    ("take a key away", |settings| Change::AccountKey {
      account: settings.accounts[2].id.clone(),
      key: None,
    }),
    ("remove an account", |settings| {
      Change::RemoveAccount(settings.accounts[2].id.clone())
    }),
    ("add a server", |_| {
      let server = web("Other", &[("A", locked("a")), ("B", locked("b"))], "c");
      Change::AddServer(form(server, &[("a", "new"), ("b", "new"), ("c", "new")]))
    }),
    ("change a server", |settings| {
      let Value::Locked(kept) = &fields(&settings.servers[0])[0].value else {
        panic!("it is locked")
      };
      let headers = [("A", locked(kept)), ("B", locked("b")), ("C", locked("c"))];
      Change::ChangeServer {
        server: "Tickets".into(),
        form: form(web("Tickets", &headers, ""), &[("b", "new"), ("c", "new")]),
      }
    }),
    ("remove a server", |_| Change::RemoveServer("Tickets".into())),
    ("add a secret", |_| secret("OTHER_TOKEN", "a new one", None)),
    ("replace a secret", |settings| Change::ReplaceSecret {
      secret: settings.secrets[0].id.clone(),
      value: Typed::new("a new one"),
    }),
    ("remove a secret", |settings| {
      Change::RemoveSecret(settings.secrets[0].id.clone())
    }),
    ("remove a project", |settings| {
      Change::RemoveProject(settings.projects[0].folder.clone())
    }),
    ("rename an account", |settings| Change::RenameAccount {
      account: settings.accounts[2].id.clone(),
      name: "Other".into(),
    }),
  ];
  for (what, make) in changes {
    for lasts in [false, true] {
      let mut failed = 0;
      for call in 0.. {
        let when = format!("{what}, call {call} fails, for good: {lasts}");
        let mut desk = Desk::new().await;
        desk.add(api("DeepSeek", "Main key", Some("old"))).await;
        let server = web("Tickets", &[("A", locked("a")), ("B", locked("b"))], "c");
        let add = form(server, &[("a", "old a"), ("b", "old b"), ("c", "old c")]);
        desk.change(Change::AddServer(add)).await;
        let app = desk.change(Change::AddProject(desk.path("app"))).await.unwrap();
        for name in ["TOKEN", "KEY"] {
          desk.change(secret(name, "an old one", Some(&app))).await;
        }
        let (before, values) = (desk.settings.now(), desk.keys.values());

        desk.keys.fail(call..if lasts { usize::MAX } else { call + 1 });
        let result = desk.settings.change(make(&before)).await;
        let was_reached = desk.keys.calls() > call;
        desk.keys.fail(0..0);
        let after = desk.settings.now();
        match &result {
          Ok(_) => assert_ne!(after, before, "{when}"),
          Err(_) => {
            failed += 1;
            assert_eq!(after, before, "{when}");
          }
        }
        if !lasts {
          desk.fits(&when);
        }
        desk.again().await;
        assert_eq!(desk.settings.now(), after, "{when}");
        desk.fits(&when);
        if result.is_err() {
          assert_eq!(desk.keys.values(), values, "{when}");
        }
        if !was_reached {
          assert!(result.is_ok(), "{when}");
          break;
        }
      }
      assert_eq!(failed > 0, what != "rename an account", "{what}");
    }
  }
}

#[tokio::test]
async fn settings_left_loose_by_a_crash_go_with_the_next_start() {
  let mut desk = Desk::new().await;
  let own = desk.add(claude("Work", true)).await;
  desk.keys.kept.write("server/1", &Secret::new("loose")).unwrap();
  desk.keys.kept.write("server/2", &Secret::new("not ours")).unwrap();
  fs::create_dir_all(desk.own_folder("codex-00000000000000a1").join("a")).unwrap();
  desk
    .sql(
      "INSERT INTO setting_loose VALUES ('key', 'server/1'), ('key', 'server/none'), ('folder', 'codex-00000000000000a1'),
        ('folder', 'codex-00000000000000a2'), ('folder', '../../shared'), ('folder', ''), ('other', 'x');",
    )
    .await;
  desk.again().await;
  assert_eq!(desk.keys.kept.names(), ["server/2"]);
  assert!(!desk.own_folder("codex-00000000000000a1").exists());
  assert!(desk.own_folder(&own).is_dir() && desk.folder.path().join("shared").is_dir());
  let left = desk
    .store
    .read(|look| look.query_row("SELECT count(*) FROM setting_loose", [], |row| row.get::<_, u32>(0)));
  // What this version does not know, or would never have written, it leaves alone.
  assert_eq!(left.await.unwrap(), 3);
}

#[tokio::test]
async fn settings_sweep_folders_that_belong_to_no_account_and_nothing_else() {
  let mut desk = Desk::new().await;
  let own = desk.add(claude("Work", true)).await;
  let gone = desk.add(claude("Gone", true)).await;
  desk.change(Change::RemoveAccount(gone.clone())).await;
  desk
    .sql(
      r#"INSERT INTO setting VALUES ('account', 'gemini-00000000000000a1', 9, '{"agent": "gemini"}'),
        ('account', 'codex-00000000000000a2', 9, 'no JSON');"#,
    )
    .await;
  let kept = [
    own.as_str(),
    "gemini-00000000000000a1",
    "codex-00000000000000a2",
    "projects",
    "codex-1",
    "Codex-00000000000000A3",
  ];
  for name in kept.iter().chain(&[gone.as_str()]) {
    fs::create_dir_all(desk.own_folder(name).join("a")).unwrap();
  }
  let shared = desk.folder.path().join("shared");
  let theirs = shared.join("codex-00000000000000a4");
  fs::create_dir_all(theirs.join("a")).unwrap();
  let link = desk.own_folder("codex-00000000000000a4");
  junction(&link, &theirs);

  desk.sql("ALTER TABLE setting RENAME TO elsewhere;").await;
  let data = desk.folder.path().join("data");
  let blind = SettingsStore::open(desk.store.clone(), desk.keys.clone(), &data).await;
  assert!(blind.is_err() && desk.own_folder(&gone).exists());
  desk.sql("ALTER TABLE elsewhere RENAME TO setting;").await;

  desk.again().await;
  assert!(!desk.own_folder(&gone).exists());
  for name in kept {
    assert!(desk.own_folder(name).join("a").is_dir(), "{name}");
  }
  assert!(link.join("a").is_dir() && theirs.join("a").is_dir());

  let accounts = desk.own_folder("");
  fs::rename(&accounts, desk.folder.path().join("moved")).unwrap();
  junction(&data.join("accounts"), &shared);
  desk.again().await;
  assert!(theirs.join("a").is_dir());
}

#[tokio::test]
async fn settings_leave_no_key_and_no_folder_when_the_database_fails() {
  let mut desk = Desk::new().await;
  let account = desk.add(api("DeepSeek", "Main key", Some("old"))).await;
  let own = desk.add(claude("Work", true)).await;
  let (before, values) = (desk.settings.now(), desk.keys.values());
  let full = "CREATE TRIGGER full_1 BEFORE INSERT ON setting BEGIN SELECT RAISE(ABORT, 'full'); END;
    CREATE TRIGGER full_2 BEFORE DELETE ON setting BEGIN SELECT RAISE(ABORT, 'full'); END;";
  desk.sql(full).await;
  let key = Change::AccountKey {
    account: account.clone(),
    key: Some(Typed::new("new")),
  };
  for change in [
    Change::AddAccount(api("OpenRouter", "Main key", Some("new"))),
    Change::AddAccount(claude("Other", true)),
    key,
    Change::RemoveAccount(account),
    Change::RemoveAccount(own.clone()),
    Change::Mode(Mode::Read),
  ] {
    let what = format!("{change:?}");
    let result = desk.settings.change(change).await;
    assert!(matches!(result, Err(SettingsError::Store(_))), "{what}: {result:?}");
    assert_eq!(desk.settings.now(), before, "{what}");
    assert_eq!(desk.keys.values(), values, "{what}");
    let folders = fs::read_dir(desk.own_folder("")).unwrap();
    let folders: Vec<_> = folders.map(|folder| folder.unwrap().file_name()).collect();
    assert_eq!(folders, [&*own], "{what}");
  }
  desk.sql("DROP TRIGGER full_1; DROP TRIGGER full_2;").await;
  desk.again().await;
  assert_eq!(desk.settings.now(), before);
}

#[tokio::test]
async fn settings_give_an_account_its_own_folder_and_take_only_that_away() {
  let mut desk = Desk::new().await;
  let ours = desk.folder.path().join("shared/theirs.txt");
  fs::write(&ours, "theirs").unwrap();
  let id = desk.add(claude("Work", true)).await;
  let folder = desk.own_folder(&id);
  assert!(folder.is_dir());
  fs::create_dir_all(folder.join("projects/a")).unwrap();
  fs::write(folder.join(".credentials.json"), "{}").unwrap();
  junction(&folder.join("link"), &desk.folder.path().join("shared"));

  let codex = NewAccount {
    agent: AgentKind::Codex { own_folder: true },
    ..claude("Work", true)
  };
  let codex = desk.add(codex).await;
  fs::remove_dir(desk.own_folder(&codex)).unwrap();
  desk.settings.agent(&codex, no_browser()).await.unwrap();
  assert!(desk.own_folder(&codex).is_dir());

  desk.change(Change::RemoveAccount("claude-code".into())).await;
  desk.change(Change::RemoveAccount("codex".into())).await;
  assert!(folder.join(".credentials.json").exists());

  let in_use = nobody_opens(&folder.join(".credentials.json"));
  desk.change(Change::RemoveAccount(id.clone())).await;
  assert!(desk.settings.now().account(&id).is_none());
  assert!(folder.exists());
  drop(in_use);
  desk.again().await;
  assert!(!folder.exists());
  assert!(desk.own_folder(&codex).is_dir());
  assert_eq!(fs::read_to_string(&ours).unwrap(), "theirs");
  assert!(desk.settings.agent(&id, no_browser()).await.is_err());
}

#[tokio::test]
async fn settings_put_the_accounts_of_an_agent_in_order() {
  let desk = Desk::new().await;
  let mut ids = Vec::new();
  for (agent, name) in [("A", "1"), ("B", "x"), ("A", "2"), ("A", "3")] {
    ids.push(desk.add(api(agent, name, None)).await);
  }
  let order = || names(&desk.settings.now()).join(" ").replace("Main Main ", "");
  let to = |at: usize, to: usize| Change::MoveAccount {
    account: ids[at].clone(),
    to,
  };
  for (change, expected) in [
    (to(3, 0), "3 1 x 2"),
    (to(3, 1), "1 x 3 2"),
    (to(3, 9), "1 x 2 3"),
    (to(1, 0), "1 x 2 3"),
    (to(0, 2), "x 2 3 1"),
  ] {
    desk.change(change).await;
    assert_eq!(order(), expected);
  }

  let change = Change::Api {
    name: "A".into(),
    address: "https://a.example.com/v1".parse().unwrap(),
    images: true,
  };
  desk.change(change).await;
  let settings = desk.settings.now();
  let addresses = settings.accounts[2..].iter().map(|account| match &account.agent {
    AgentKind::Api { address, images, .. } => (address.host_str().unwrap(), *images),
    other => panic!("{other:?}"),
  });
  let (a, b) = (("a.example.com", true), ("127.0.0.1", false));
  assert_eq!(addresses.collect::<Vec<_>>(), [b, a, a, a]);
}

#[tokio::test]
async fn settings_that_this_version_does_not_know_stay_as_they_are() {
  let mut desk = Desk::new().await;
  let app = desk.path("app");
  desk.change(Change::AddProject(app.clone())).await;
  desk.add(api("DeepSeek", "Main key", None)).await;
  desk.change(Change::AddServer(form(web("Tickets", &[], ""), &[]))).await;
  desk
    .sql(
      r#"
      INSERT INTO setting VALUES ('general', 'theme', 9, '"sepia"'), ('general', 'sound', 8, '{"volume": 3}'),
        ('plugin', 'a', 0, '[1, 2]'), ('account', 'gemini', 9, '{"agent": "gemini"}'), ('account', 'broken', 8, 'no JSON'),
        ('server', 'Old', 9, '{"name": "Old", "place": {"socket": 1}}');
      UPDATE setting SET value = json_set(value, '$.color', 'red', '$.agent.api.speed', 2) WHERE id LIKE 'api-%';
      UPDATE setting SET value = json_set(value, '$.icon', 'x', '$.place.web.proxy', 'p') WHERE id = 'Tickets';
      UPDATE setting SET value = json_set(value, '$.mode', 'careful', '$.color', 'blue') WHERE kind = 'project';
      "#,
    )
    .await;
  desk.again().await;
  let settings = desk.settings.now();
  assert_eq!(settings.general.theme, Theme::Dark);
  assert_eq!(names(&settings), ["Main", "Main", "Main key"]);
  assert_eq!((settings.servers.len(), settings.projects.len()), (1, 1));
  assert_eq!(settings.projects[0].mode, Some(Mode::Write));

  let account = settings.accounts[2].id.clone();
  let rename = Change::RenameAccount {
    account: account.clone(),
    name: "Other".into(),
  };
  desk.change(rename).await;
  desk.change(Change::MoveAccount { account, to: 0 }).await;
  desk.add(claude("Work", true)).await;
  desk.change(Change::RemoveAccount("codex".into())).await;
  desk.change(Change::Mode(Mode::Read)).await;
  let trust = Change::Trust {
    project: app.clone(),
    folder: desk.path("shared"),
  };
  desk.change(trust).await;
  let rename = Change::ChangeServer {
    server: "Tickets".into(),
    form: form(web("Issues", &[("A", Value::Open("a".into()))], ""), &[]),
  };
  desk.change(rename).await;
  desk
    .refused(
      Change::AddServer(form(web("Old", &[], ""), &[])),
      "Another version of simpleharness",
    )
    .await;

  let rows = desk.rows("account").await;
  let saved = |id: &str| rows.iter().find(|(its, _)| its.starts_with(id)).unwrap().1.clone();
  assert_eq!(saved("gemini"), json!({"agent": "gemini"}));
  assert_eq!(saved("broken"), json!("no JSON"));
  let api = saved("api-");
  assert_eq!((&api["name"], &api["color"]), (&json!("Other"), &json!("red")));
  assert_eq!(api["agent"]["api"]["speed"], json!(2));
  let servers = desk.rows("server").await;
  let (name, server) = &servers[0];
  assert_eq!((&**name, &server["icon"]), ("Issues", &json!("x")));
  assert_eq!(server["place"]["web"]["proxy"], json!("p"));
  assert_eq!(server["place"]["web"]["headers"][0]["name"], json!("A"));
  assert_eq!(servers[1].1["place"], json!({"socket": 1}));
  let project = &desk.rows("project").await[0].1;
  assert_eq!(
    (&project["mode"], &project["color"]),
    (&json!("careful"), &json!("blue"))
  );
  assert_eq!(project["trusted"], json!([desk.path("shared")]));
  let general: BTreeMap<_, _> = desk.rows("general").await.into_iter().collect();
  assert_eq!(general["theme"], json!("sepia"));
  assert_eq!(
    (&general["sound"], &general["mode"]),
    (&json!({"volume": 3}), &json!("read"))
  );
  assert_eq!(desk.rows("plugin").await, [("a".into(), json!([1, 2]))]);
}

#[tokio::test]
async fn settings_make_an_agent_of_an_account() {
  let desk = Desk::new().await;
  let model = Model::start([Say::text("Hello."), Say::text("Hello again.")]).await;
  let mut account = api("Studio", "Main key", Some("sk-studio"));
  if let AgentKind::Api { address, .. } = &mut account.agent {
    *address = format!("{}/v1/", model.url).parse().unwrap();
  }
  let id = desk.add(account).await;
  let key = desk.settings.now().account(&id).unwrap().key.clone().unwrap();
  let ask = async || {
    let agent = desk.settings.agent(&id, no_browser()).await?;
    let mut turn = turn("Hello?", desk.folder.path());
    turn.model = Some("small".into());
    let mut events = start(agent, turn, CancellationToken::new());
    let mut last = None;
    while let Some(event) = timeout(Duration::from_secs(60), events.recv()).await.unwrap() {
      last = Some(event);
    }
    assert!(matches!(last, Some(Event::End(End::Done))), "{last:?}");
    Ok::<_, SettingsError>(())
  };
  ask().await.unwrap();
  let change = Change::AccountKey {
    account: id.clone(),
    key: Some(Typed::new("sk-new")),
  };
  desk.change(change).await;
  ask().await.unwrap();
  let asked = model.asked();
  let keys: Vec<_> = asked.iter().map(|asked| &asked.headers["authorization"]).collect();
  assert_eq!(keys, ["Bearer sk-studio", "Bearer sk-new"]);
  assert_eq!(asked[0].path, "/v1/chat/completions");
  assert!(!desk.keys.kept.names().contains(&key));

  desk.keys.fail(0..usize::MAX);
  let not_now = ask().await.unwrap_err();
  assert!(matches!(not_now, SettingsError::KeyNotRead { .. }), "{not_now}");
  let sentence = "the key of Studio, Main key, cannot be read now: on purpose";
  assert_eq!(not_now.to_string(), sentence);
  *desk.keys.how.lock().unwrap() = Some(io::ErrorKind::InvalidData);
  let damaged = ask().await.unwrap_err();
  assert!(matches!(damaged, SettingsError::KeyGone { .. }), "{damaged}");
  desk.keys.fail(0..0);
  for name in desk.keys.kept.names() {
    desk.keys.kept.remove(&name).unwrap();
  }
  let gone = ask().await.unwrap_err();
  assert!(matches!(gone, SettingsError::KeyGone { .. }), "{gone}");
  desk.change(Change::RemoveAccount(id)).await;
  for account in &desk.settings.now().accounts {
    desk.settings.agent(&account.id, no_browser()).await.unwrap();
  }
}

#[tokio::test]
async fn settings_let_an_api_see_pictures_if_they_say_that_it_can() {
  let desk = Desk::new().await;
  let model = Model::start([Say::text("A picture."), Say::text("A cat.")]).await;
  let address: url::Url = format!("{}/v1", model.url).parse().unwrap();
  let set = |images| Change::Api {
    name: "Studio".into(),
    address: address.clone(),
    images,
  };
  let id = desk.add(api("Studio", "Main key", None)).await;
  for sees in [false, true] {
    desk.change(set(sees)).await;
    let mut turn = turn("What is this?", desk.folder.path());
    turn.model = Some("small".into());
    turn.images.push(Image {
      media_type: "image/png".into(),
      bytes: Arc::from(*b"a picture"),
    });
    let agent = desk.settings.agent(&id, no_browser()).await.unwrap();
    let mut events = start(agent, turn, CancellationToken::new());
    while let Some(event) = timeout(Duration::from_secs(60), events.recv()).await.unwrap() {
      assert!(!matches!(event, Event::End(End::Failed(_))), "{event:?}");
    }
  }
  let sent = model.asked().into_iter();
  let sent = sent.map(|asked| asked.body["messages"].to_string().contains("data:image/png"));
  assert_eq!(sent.collect::<Vec<_>>(), [false, true]);
}

const IN_ITS_PATH: &str = "SIMPLEHARNESS_TEST_PROGRAMS_IN_THE_PATH";

#[tokio::test]
#[ignore = "started by settings_give_an_agent_the_browser_to_sign_in_with"]
async fn settings_sign_in_with_the_programs_in_the_path() {
  // Without them it would find the person's own.
  if env::var_os(IN_ITS_PATH).is_none() {
    return;
  }
  let desk = Desk::new().await;
  let claude_code = desk.add(claude("Work", true)).await;
  let codex = NewAccount {
    agent: AgentKind::Codex { own_folder: true },
    ..claude("Work", true)
  };
  let codex = desk.add(codex).await;
  // Without its folder the agent comes out of the queue of the changes.
  fs::remove_dir_all(desk.own_folder(&codex)).unwrap();
  let shown = Arc::new(Mutex::new(Vec::new()));
  for account in [claude_code, codex] {
    let seen = shown.clone();
    let browser = Browser::new(move |address| {
      seen.lock().unwrap().push(address.to_owned());
      Err(io::Error::other("no window is open"))
    });
    let agent = desk.settings.agent(&account, browser).await.unwrap();
    let ended = timeout(Duration::from_secs(60), agent.sign_in()).await.unwrap();
    let said = ended.unwrap_err().to_string();
    assert!(
      said.ends_with("the browser did not open (no window is open)."),
      "{said}"
    );
  }
  let addresses = ["https://claude.example/", "https://codex.example/"];
  assert_eq!(*shown.lock().unwrap(), addresses);
}

#[tokio::test]
async fn settings_give_an_agent_the_browser_to_sign_in_with() {
  let folder = tempfile::tempdir().unwrap();
  let claude = here(
    "@echo off\r\nif not \"%*\"==\"auth login\" exit 9\r\n\
     call \"%BROWSER%\" \"https://claude.example/\"\r\nping -n 60 127.0.0.1 >nul\r\n",
    "[ \"$*\" = 'auth login' ] || exit 9\n\"$BROWSER\" https://claude.example/\nexec sleep 60\n",
  );
  let codex = here(
    "@echo off\r\nif \"%~1\"==\"--version\" echo codex-cli 0.164.0& exit /b 0\r\n\
     type \"%~dp0address.json\"\r\nping -n 60 127.0.0.1 >nul\r\n",
    "[ \"$1\" = --version ] && echo codex-cli 0.164.0 && exit\ncat \"$here/address.json\"\nexec sleep 60\n",
  );
  let address = json!({"id": 2, "result": {"authUrl": "https://codex.example/"}});
  install(folder.path(), "claude", claude);
  install(folder.path(), "codex", codex);
  fs::write(folder.path().join("address.json"), format!("{address}\n")).unwrap();

  passes_in_the_path_of(
    folder.path(),
    "settings::settings_sign_in_with_the_programs_in_the_path",
  )
  .await;
}

/// An environment belongs to a whole process, so the test runs in one of its own.
async fn passes_in_the_path_of(folder: &Path, test: &str) {
  let system = match env::var_os("SystemRoot") {
    Some(windows) => vec![PathBuf::from(windows).join("System32")],
    None => vec!["/usr/bin".into(), "/bin".into()],
  };
  let path = env::join_paths([vec![folder.to_owned()], system].concat()).unwrap();
  let mut again = Command::new(env::current_exe().unwrap());
  again
    .args(["--exact", "--ignored", test])
    .env("PATH", path)
    .env(IN_ITS_PATH, folder);
  let ran = spawn_blocking(move || again.output().unwrap()).await.unwrap();
  let said = String::from_utf8_lossy(&ran.stdout);
  assert!(ran.status.success() && said.contains("1 passed"), "{said}");
}

#[tokio::test]
#[ignore = "started by settings_give_every_agent_the_data_folder"]
async fn settings_run_the_programs_in_the_path() {
  let Some(programs) = env::var_os(IN_ITS_PATH).map(PathBuf::from) else {
    return;
  };
  let desk = Desk::new().await;
  let codex = NewAccount {
    agent: AgentKind::Codex { own_folder: true },
    ..claude("Work", true)
  };
  // Of its own folder a program is told the name behind all links.
  let data = desk.folder.path().join("data");
  let (turns, no_project) = (data.join("turns"), data.join("not-the-project"));
  let behind_links = |folder: &Path| match cfg!(windows) {
    true => folder.to_owned(),
    false => folder.canonicalize().unwrap(),
  };
  for account in [claude("Work", true), codex] {
    let account = desk.add(account).await;
    let agent = desk.settings.agent(&account, no_browser()).await.unwrap();
    let mut events = start(agent, turn("Hello?", desk.folder.path()), CancellationToken::new());
    while timeout(Duration::from_secs(60), events.recv()).await.unwrap().is_some() {}
    assert_eq!(fs::read_dir(&turns).unwrap().count(), 0, "{account}");
  }
  let wrote = |file: &str| {
    let text = fs::read_to_string(programs.join(file)).unwrap();
    PathBuf::from(text.trim())
  };
  assert_eq!(wrote("claude-works.txt"), behind_links(&no_project));
  assert_eq!(wrote("claude-given.txt").parent(), Some(&*turns));
  assert_eq!(wrote("codex-works.txt"), behind_links(&turns));
  fs::write(programs.join("turns.txt"), turns.to_str().unwrap()).unwrap();
}

#[tokio::test]
async fn settings_give_every_agent_the_data_folder() {
  let fake = Fake::new();
  // The ninth argument is a file that it is given.
  let claude = here(
    "@echo off\r\ncd>\"%~dp0claude-works.txt\"\r\necho %~dp9>\"%~dp0claude-given.txt\"\r\n",
    "pwd >\"$here/claude-works.txt\"\necho \"$given\" >\"$here/claude-given.txt\"\n",
  );
  install(fake.folder.path(), "claude", claude);
  let codex = here("cd>\"%~dp0codex-works.txt\"\r\n", "pwd >\"$here/codex-works.txt\"\n");
  fake.script(codex, 0);
  passes_in_the_path_of(fake.folder.path(), "settings::settings_run_the_programs_in_the_path").await;
  let turns = fs::read_to_string(fake.file("turns.txt")).unwrap();
  for setting in ["model_catalog_json", "model_instructions_file"] {
    let given = fake.given(setting);
    assert_eq!(
      given.parent().and_then(Path::parent),
      Some(Path::new(&turns)),
      "{given:?}"
    );
  }
}

#[tokio::test]
async fn settings_say_why_a_sign_in_cannot_be_removed() {
  let desk = Desk::new().await;
  let server = web("Tickets", &[], "");
  desk.change(Change::AddServer(form(server, &[]))).await;
  desk.keys.fail(0..usize::MAX);
  let sentence = "The sign-in to Tickets cannot be removed, so the server stays as it is: The place where sign-ins are \
                  kept cannot be used: on purpose. Try again.";
  desk.refused(Change::RemoveServer("Tickets".into()), sentence).await;
}

fn at(name: &str, address: &str) -> ServerForm {
  let mut server = web(name, &[], "");
  if let ServerPlace::Web { url, .. } = &mut server.place {
    *url = address.parse().unwrap();
  }
  form(server, &[])
}

#[tokio::test]
async fn settings_end_a_sign_in_with_the_last_server_it_is_for() {
  let world = World::new().await;
  let desk = Desk::new().await;
  desk.change(Change::AddServer(at("Tickets", &world.server()))).await;
  let sign_in = SignIn::new("web", world.server().parse().unwrap(), None, desk.keys.clone());
  signed_in(&sign_in).await;
  desk.change(Change::AddServer(at("Twin", &world.server()))).await;
  let renamed = Change::ChangeServer {
    server: "Tickets".into(),
    form: at("Issues", &world.server()),
  };
  for change in [renamed, Change::RemoveServer("Issues".into())] {
    desk.change(change).await;
    assert_eq!(sign_in.token().await.unwrap().reveal(), "access-1");
  }
  assert!(world.script().revoked.is_empty());

  let moved = Change::ChangeServer {
    server: "Twin".into(),
    form: at("Twin", "https://other.example.com/mcp"),
  };
  desk.change(moved).await;
  assert!(matches!(sign_in.token().await, Err(SignInError::Needed)));
  assert_eq!(world.script().revoked, ["refresh-1", "access-1"]);
  assert!(desk.keys.values().is_empty());
}

#[tokio::test]
async fn settings_let_a_server_go_that_does_not_answer_a_sign_out() {
  let world = World::new().await;
  let told = Arc::new(Notify::new());
  let hears = told.clone();
  let silent = post(move || {
    hears.notify_one();
    std::future::pending::<()>()
  });
  let (silent, _served) = serve(Router::new().route("/revoke", silent)).await;
  world.set("revocation_endpoint", json!(format!("{silent}/revoke")));
  let desk = Desk::new().await;
  desk.change(Change::AddServer(at("Tickets", &world.server()))).await;
  let sign_in = SignIn::new("web", world.server().parse().unwrap(), None, desk.keys.clone());
  signed_in(&sign_in).await;
  assert_eq!(desk.keys.values().len(), 1);

  let mut going = Box::pin(desk.change(Change::RemoveServer("Tickets".into())));
  tokio::select! {
    _ = &mut going => panic!("the server has not heard of it"),
    told = timeout(Duration::from_secs(20), told.notified()) => told.expect("it is told"),
  }
  assert!(desk.keys.values().is_empty());
  timeout(Duration::from_secs(20), going).await.expect("it ends");
  assert!(desk.settings.now().servers.is_empty());
  assert!(matches!(sign_in.token().await, Err(SignInError::Needed)));
}

#[tokio::test]
async fn secrets_are_kept_replaced_and_removed_and_never_told() {
  let mut desk = Desk::new().await;
  let app = desk.change(Change::AddProject(desk.path("app"))).await.unwrap();
  let shared = desk.change(Change::AddProject(desk.path("shared"))).await.unwrap();
  let own = desk
    .change(secret("GITHUB_TOKEN", "made-up-1", Some(&app)))
    .await
    .unwrap();
  let every = desk.change(secret("GITHUB_TOKEN", "made-up-2", None)).await.unwrap();
  desk.change(secret("OTHER_KEY", "made-up-3", Some(&shared))).await;

  let settings = desk.settings.now();
  let first = settings.secrets[0].clone();
  assert_eq!((&*first.name, &*first.purpose), ("GITHUB_TOKEN", "publishes releases"));
  assert_eq!(
    (&first.id, &first.project, first.used),
    (&own, &Some(app.clone()), None)
  );
  let of = |project: &str| -> Vec<_> {
    settings
      .secrets_of(project)
      .iter()
      .map(|secret| secret.id.clone())
      .collect()
  };
  assert_eq!(of(&app), [&*own]);
  assert_eq!(of(&shared).last(), Some(&every));
  assert_eq!(desk.settings.value_of(&own).unwrap().reveal(), "made-up-1");

  let replace = Change::ReplaceSecret {
    secret: own.clone(),
    value: Typed::new("made-up-4"),
  };
  desk.change(replace).await;
  desk.fits("after a new value");
  let replaced = desk.settings.now().secrets[0].clone();
  assert_ne!(replaced.key, first.key);
  assert_eq!((&replaced.id, &replaced.name), (&own, &first.name));
  assert_eq!(desk.settings.value_of(&own).unwrap().reveal(), "made-up-4");

  desk.again().await;
  let settings = desk.settings.now();
  assert_eq!(settings.secrets[0], replaced);
  let mut shown = format!("{settings:?}{}", serde_json::to_string(&*settings).unwrap()).into_bytes();
  for name in ["a.db", "a.db-wal"] {
    shown.extend(fs::read(desk.folder.path().join("data").join(name)).unwrap());
  }
  let has = |text: &str| shown.windows(text.len()).any(|part| part == text.as_bytes());
  assert!(has("GITHUB_TOKEN") && has("publishes releases"));
  assert!(!has("made-up-"));

  desk.change(Change::RemoveProject(app)).await;
  desk.fits("without the project");
  assert_eq!(desk.settings.now().secrets.len(), 2);
  assert_eq!(desk.settings.value_of(&own).unwrap_err().key, "secret.gone");
  desk.change(Change::RemoveSecret(every)).await;
  desk.change(Change::RemoveProject(shared)).await;
  assert!(desk.keys.kept.names().is_empty() && desk.settings.now().secrets.is_empty());
}

#[tokio::test]
async fn secrets_that_do_not_fit_are_refused() {
  let desk = Desk::new().await;
  let app = desk.change(Change::AddProject(desk.path("app"))).await.unwrap();
  desk.change(secret("TOKEN", "made-up-1", Some(&app))).await;
  desk.change(secret("TOKEN", "made-up-1", None)).await;
  for (change, because) in [
    (secret("TOKEN", "made-up-2", Some(&app)), "a secret `TOKEN`"),
    (secret("TOKEN", "made-up-2", None), "a secret `TOKEN`"),
    (secret("OTHER", "made-up-2", Some("nowhere")), "no project"),
    (secret("OTHER", " 12345 ", None), "6 characters at least"),
    (secret("Path", "made-up-2", None), "how programs start"),
    (secret("A-B", "made-up-2", None), "only letters"),
    (Change::RemoveSecret("1".into()), "no longer there"),
  ] {
    desk.refused(change, because).await;
  }
  let same = desk.settings.change(secret("token", "made-up-2", Some(&app))).await;
  assert_eq!(same.is_err(), cfg!(windows));
  let id = desk.settings.now().secrets[0].id.clone();
  let short = Change::ReplaceSecret {
    secret: id.clone(),
    value: Typed::new("short"),
  };
  desk.refused(short, "6 characters at least").await;
  assert_eq!(desk.settings.value_of(&id).unwrap().reveal(), "made-up-1");

  let key = desk.settings.now().secrets[0].key.clone();
  desk.keys.kept.remove(&key).unwrap();
  let gone = desk.settings.value_of(&id).unwrap_err();
  assert_eq!(gone.key, "secret.value_gone");
}

#[tokio::test]
async fn secrets_say_when_they_were_used_last() {
  let desk = Desk::new().await;
  let id = desk.change(secret("TOKEN", "made-up-1", None)).await.unwrap();
  let used = || desk.settings.now().secrets[0].used;
  let mut follows = desk.settings.follow();
  desk.settings.have_been_used(vec![id.clone(), "gone".into()], 100_000);
  timeout(Duration::from_secs(30), follows.changed())
    .await
    .unwrap()
    .unwrap();
  assert_eq!(used(), Some(100_000));
  desk.settings.have_been_used(vec![id.clone()], 159_999);
  desk.settings.have_been_used(vec![id], 160_000);
  timeout(Duration::from_secs(30), follows.changed())
    .await
    .unwrap()
    .unwrap();
  assert_eq!(used(), Some(160_000));
}
