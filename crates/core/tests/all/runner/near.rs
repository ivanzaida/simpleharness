use std::collections::VecDeque;
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::routing::post;
use futures_util::future::{BoxFuture, FutureExt, join_all};
use futures_util::stream::{self, StreamExt};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use simpleharness_core::agent::{self, Agent, AgentError, ClaudeCode, Ran, Steps, Turn};
use simpleharness_core::settings::{SettingsError, SettingsStore};
use simpleharness_core::work::room::{Agents, OfSettings};
use simpleharness_core::work::{Means, Work};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Now, What};
use simpleharness_link::install::{Install, Installed, Program};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::serve::{Service, serve_one};
use simpleharness_link::server::{Server, ServerPlace, ServerState};
use simpleharness_link::settings::{AgentKind, Change, NewAccount, ServerForm, Theme, Typed};
use simpleharness_link::sign_in::Handed;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, FailureKind};
use tokio::io::{DuplexStream, duplex};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use tokio::sync::{Notify, mpsc};
use tokio::task::unconstrained;
use tokio::time::{sleep, timeout};
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use super::screen::{FOR_THE_LONGEST, Opened, SOON, SaysItWorks, Screen, is_a_sentence, say, soon, with};
use super::{means, project, waits_for, writes};
use crate::sign_in::{World, browse};
use crate::support::model::{Model, Say, serve};
use crate::support::program::{here, install};

pub struct Near {
  pub work: Arc<Work>,
  pub folder: PathBuf,
}

impl Runner for Near {
  fn name(&self) -> &str {
    "Near"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let (ours, theirs) = duplex(64 * 1024);
    tokio::spawn(serve_one(way(theirs), self.work.clone()));
    Box::pin(async { Ok(way(ours)) })
  }
}

fn way(stream: DuplexStream) -> Way {
  let (incoming, outgoing) = tokio::io::split(stream);
  Way {
    incoming: Box::new(incoming),
    outgoing: Box::new(outgoing),
  }
}

impl Near {
  pub fn data(&self) -> PathBuf {
    data(&self.folder)
  }

  pub async fn set_up(&self, script: impl IntoIterator<Item = Say>) -> (Screen, Model, String, String) {
    let model = Model::start(script).await;
    let screen = Screen::following(self).await;
    let account = screen.add_account("Main", &model.url).await;
    let project = screen.add_project(&project(&self.folder)).await;
    (screen, model, account, project)
  }

  pub fn count(&self, table: &str) -> i64 {
    let file = self.data().join("simpleharness.db");
    let database = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let count = format!("SELECT count(*) FROM {table}");
    database.query_row(&count, [], |row| row.get(0)).unwrap()
  }
}

fn data(folder: &Path) -> PathBuf {
  folder.join("data")
}

pub fn near(agents: Arc<dyn Agents>, test: impl AsyncFnOnce(&Near)) {
  let folder = tempfile::tempdir().unwrap();
  near_in(folder.path(), means(agents), test);
}

pub fn near_with_the_longest(agents: Arc<dyn Agents>, test: impl AsyncFnOnce(&Near)) {
  let _says = SaysItWorks::begin();
  let folder = tempfile::tempdir().unwrap();
  near_for(FOR_THE_LONGEST, folder.path(), means(agents), test);
}

pub fn near_in(folder: &Path, means: Means, test: impl AsyncFnOnce(&Near)) {
  near_for(SOON, folder, means, test);
}

fn near_for(patience: Duration, folder: &Path, means: Means, test: impl AsyncFnOnce(&Near)) {
  let runtime = Runtime::new().unwrap();
  runtime.block_on(async {
    std::fs::create_dir_all(data(folder)).unwrap();
    let near = Near {
      work: Arc::new(Work::open(&data(folder), means).await.unwrap()),
      folder: folder.into(),
    };
    test(&near).await;
    timeout(patience, near.work.close()).await.expect("in time");
    // What was said last is still being saved.
    let saved = waits_until(|| !near.work.works());
    timeout(patience, saved).await.expect("in time");
  });
}

pub async fn until(is_so: impl Fn() -> bool) {
  soon(waits_until(is_so)).await;
}

async fn waits_until(is_so: impl Fn() -> bool) {
  while !is_so() {
    sleep(Duration::from_millis(10)).await;
  }
}

#[derive(Default)]
pub struct SigningIn {
  pages: Mutex<VecDeque<&'static str>>,
  signed_in: Notify,
  running: AtomicUsize,
  too_late: AtomicUsize,
}

struct Running {
  shared: Arc<SigningIn>,
  browser: agent::Browser,
}

impl Drop for Running {
  fn drop(&mut self) {
    self.shared.running.fetch_sub(1, Ordering::SeqCst);
    let (shared, browser) = (self.shared.clone(), self.browser.clone());
    tokio::spawn(async move {
      sleep(Duration::from_millis(100)).await;
      if browser.show("https://late.example/".into()).await.is_err() {
        shared.too_late.fetch_add(1, Ordering::SeqCst);
      }
    });
  }
}

impl SigningIn {
  pub fn with(pages: impl IntoIterator<Item = &'static str>) -> Arc<Self> {
    let pages = Mutex::new(pages.into_iter().collect());
    Arc::new(Self {
      pages,
      ..Self::default()
    })
  }

  fn running(&self) -> usize {
    self.running.load(Ordering::SeqCst)
  }
}

pub struct Accounts(pub Arc<SigningIn>);

struct Account {
  shared: Arc<SigningIn>,
  browser: agent::Browser,
}

impl Agents for Accounts {
  fn agent<'a>(
    &'a self,
    _: &'a SettingsStore,
    _: &'a str,
    browser: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let shared = self.0.clone();
    let agent: Arc<dyn Agent> = Arc::new(Account { shared, browser });
    Box::pin(async { Ok(agent) })
  }
}

impl Agent for Account {
  fn run(&self, _: Turn, _: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    panic!("nobody was to talk to it")
  }

  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async {
      let page = self.shared.pages.lock().unwrap().pop_front().unwrap();
      self.shared.running.fetch_add(1, Ordering::SeqCst);
      let _running = Running {
        shared: self.shared.clone(),
        browser: self.browser.clone(),
      };
      let shown = self.browser.show(page.into()).await;
      shown.map_err(|error| AgentError::Failed(Told::said(format!("the browser did not open: {error}"))))?;

      self.shared.signed_in.notified().await;
      Ok(())
    })
  }
}

pub struct Asked(AbortOnDropHandle<Result<Reply, Refusal>>);

impl Asked {
  pub async fn reply(self) -> Result<Reply, Refusal> {
    self.0.await.unwrap()
  }

  pub fn waits(&self) -> bool {
    !self.0.is_finished()
  }
}

pub fn asks(screen: &Screen, ask: Ask) -> Asked {
  let link = screen.link.clone();
  let mut asked = Box::pin(async move { soon(link.ask(ask)).await.unwrap() });
  // With this it is on its way, so that it comes before what its window asks after it.
  let at_once = unconstrained(asked.as_mut()).now_or_never();
  Asked(AbortOnDropHandle::new(tokio::spawn(async move {
    match at_once {
      Some(reply) => reply,
      None => asked.await,
    }
  })))
}

pub const PAGE: &str = "https://sign-in.example/one";

#[test]
fn settings_follow_sent_messages_in_both_windows_and_after_a_restart() {
  let folder = tempfile::tempdir().unwrap();
  let mut first = String::new();
  let mut second = String::new();
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let (mut one, model, account, project) = near.set_up([Say::text("One"), Say::text("Two")]).await;
    first = project;
    let another = near.folder.join("another");
    std::fs::create_dir(&another).unwrap();
    second = one.add_project(&another).await;
    let mut other = Screen::following(near).await;
    let chat = one.begin(&first, None).await;
    one.open(chat).await;
    one
      .change(Change::AccountModel {
        account: account.clone(),
        model: Some("chosen".into()),
        effort: Some("high".into()),
      })
      .await;
    one.say(chat, &account, "first").await;
    other
      .until(|other| other.settings.as_ref().unwrap().general.last.is_some())
      .await;
    let settings = other.settings.as_ref().unwrap();
    assert_eq!(settings.general.last, settings.project(&first).unwrap().last);
    let last = settings.general.last.as_ref().unwrap();
    assert_eq!(last.account, account);
    assert_eq!(
      (last.model.as_deref(), last.effort.as_deref()),
      (Some("chosen"), Some("high"))
    );
    one.until(|one| one.now(chat).is_some()).await;
    assert_eq!(one.shown(chat).chat.mode, Mode::Autopilot);
    one.until_ended(chat, 1).await;
    one.change(Change::Mode(Mode::Write)).await;
    one.change(Change::StartWithLast { project: None }).await;
    one
      .change(Change::StartWithLast {
        project: Some(first.clone()),
      })
      .await;
    let next = other.begin(&second, None).await;
    let another = other.add_account("Other", &model.url).await;
    other.open(next).await;
    other.say(next, &another, "second").await;
    other.until_ended(next, 1).await;
    one
      .until(|one| {
        one
          .settings
          .as_ref()
          .unwrap()
          .general
          .last
          .as_ref()
          .is_some_and(|last| last.account == another)
      })
      .await;
    one.refused(say(chat, &account, "")).await;
  });
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let screen = Screen::following(near).await;
    let settings = screen.settings.as_ref().unwrap();
    let local = settings.beginning(&first);
    assert_eq!(local.last.unwrap().model.as_deref(), Some("chosen"));
    assert_eq!(local.last.unwrap().effort.as_deref(), Some("high"));
    let global = settings.beginning(&second);
    assert_eq!(global.last.unwrap().model.as_deref(), Some("scripted"));
    assert_ne!(local.account, global.account);
    assert_eq!(local.mode, Mode::Write);
    let chats = screen.chats.as_ref().unwrap();
    for shown in chats.values() {
      let expected = if shown.chat.project == first {
        Mode::Autopilot
      } else {
        Mode::Write
      };
      assert_eq!(shown.chat.mode, expected);
    }
  });
}

#[test]
fn runner_shows_a_page_only_where_the_sign_in_began() {
  let shared = SigningIn::with([PAGE]);
  near(Arc::new(Accounts(shared.clone())), async |near| {
    let (mut one, mut other) = (Screen::following(near).await, Screen::following(near).await);
    let signed_in = asks(&one, Ask::SignIn("a".into()));
    one.until(|one| !one.pages.is_empty()).await;
    assert_eq!(one.pages, [Url::parse(PAGE).unwrap()]);
    // Whatever was told to it before this is here by then.
    other.change(Change::Theme(Theme::Light)).await;
    other
      .until(|other| other.settings.as_ref().unwrap().general.theme == Theme::Light)
      .await;
    assert!(other.pages.is_empty());
    assert_eq!(shared.running(), 1);
    assert!(!near.work.works());
    shared.signed_in.notify_one();
    assert_eq!(signed_in.reply().await, Ok(Reply::Done));
    assert_eq!(shared.running(), 0);
  });
}

struct ClaudeCodeIn(PathBuf);

impl Agents for ClaudeCodeIn {
  fn agent<'a>(
    &'a self,
    _: &'a SettingsStore,
    _: &'a str,
    _: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let agent: Arc<dyn Agent> = Arc::new(ClaudeCode::new(None, &self.0).with_path(&self.0));
    Box::pin(async { Ok(agent) })
  }
}

#[test]
fn runner_tells_a_list_of_claude_code_from_the_documented_models() {
  let program = tempfile::tempdir().unwrap();
  let says = |output: &str| std::fs::write(program.path().join("output"), output).unwrap();
  install(
    program.path(),
    "claude",
    here("@type \"%~dp0output\"\r\n", "cat \"$here/output\"\n"),
  );
  near(Arc::new(ClaudeCodeIn(program.path().into())), async |near| {
    let screen = Screen::following(near).await;
    let models = || screen.ask(Ask::Models("a".into()));
    says(include_str!("../recordings/claude-2.1.358-models.jsonl"));
    let Ok(Reply::Models(listed)) = models().await else {
      panic!("it has said them");
    };
    assert_eq!(listed[1].name, "Opus 5.6");
    says("");
    let Ok(Reply::DocumentedModels(documented)) = models().await else {
      panic!("it has said nothing");
    };
    assert_eq!(documented[1].name, "Opus");
  });
}

#[test]
fn runner_shows_nothing_but_pages_on_the_web() {
  let pages = ["calc.exe", "file:///C:/Windows/System32/calc.exe", "https:"];
  let shared = SigningIn::with(pages);
  near(Arc::new(Accounts(shared)), async |near| {
    let mut screen = Screen::following(near).await;
    for page in pages {
      let refusal = screen.refused(Ask::SignIn("a".into())).await;
      is_a_sentence(&refusal);
      assert!(refusal.told.sentence.contains("did not open"), "{page}: {refusal:?}");
    }
    screen.change(Change::Theme(Theme::Light)).await;
    screen
      .until(|screen| screen.settings.as_ref().unwrap().general.theme == Theme::Light)
      .await;
    assert!(screen.pages.is_empty());
  });
}

#[test]
fn runner_ends_a_sign_in_that_nobody_wants_any_more() {
  let shared = SigningIn::with([PAGE; 4]);

  near(Arc::new(Accounts(shared.clone())), async |near| {
    let (mut one, mut other) = (Screen::following(near).await, Screen::following(near).await);
    let own = async |screen: &Screen, name: &str| {
      let account = NewAccount {
        name: name.into(),
        agent: AgentKind::Codex { own_folder: true },
        key: None,
        model: None,
        effort: None,
      };
      screen.change(Change::AddAccount(account)).await.unwrap()
    };
    let account = own(&one, "Work").await;
    let sign_in = || Ask::SignIn(account.clone());
    let cancelled = |ended: Result<Reply, _>| {
      let refusal = ended.unwrap_err();
      is_a_sentence(&refusal);
      assert!(refusal.told.sentence.contains("cancelled"), "{refusal:?}");
    };

    let first = asks(&one, sign_in());
    one.until(|one| one.pages.len() == 1).await;
    other.done(Ask::CancelSignIn(account.clone())).await;
    assert_eq!(shared.running(), 0);
    cancelled(first.reply().await);
    other.done(Ask::CancelSignIn(account.clone())).await;

    let first = asks(&one, sign_in());
    one.until(|one| one.pages.len() == 2).await;
    let second = asks(&other, sign_in());
    other.until(|other| other.pages.len() == 1).await;
    cancelled(first.reply().await);
    assert_eq!(shared.running(), 1);

    drop((other, second));
    until(|| shared.running() == 0).await;

    let last = asks(&one, sign_in());
    one.until(|one| one.pages.len() == 3).await;
    one.change(Change::RemoveAccount(account.clone())).await;
    assert_eq!(shared.running(), 0);
    cancelled(last.reply().await);
    let folders = std::fs::read_dir(near.data().join("accounts"));
    assert_eq!(folders.map_or(0, Iterator::count), 0);

    until(|| shared.too_late.load(Ordering::SeqCst) == 4).await;
    one.change(Change::Theme(Theme::Light)).await;
    one
      .until(|one| one.settings.as_ref().unwrap().general.theme == Theme::Light)
      .await;
    assert_eq!(one.pages.len(), 3);
  });
}

pub fn web(name: &str, url: &str) -> ServerForm {
  ServerForm {
    server: Server {
      name: name.into(),
      on: true,
      place: ServerPlace::Web {
        url: Url::parse(url).unwrap(),
        headers: Vec::new(),
        client: None,
      },
      timeout: Duration::from_secs(5),
    },
    typed: Default::default(),
  }
}

pub fn state<'a>(screen: &'a Screen, name: &str) -> Option<&'a ServerState> {
  let mut servers = screen.servers.as_ref().unwrap().iter();
  servers.find(|server| server.name == name).map(|server| &server.state)
}

#[test]
fn runner_signs_in_to_a_server() {
  near(Arc::new(OfSettings), async |near| {
    let world = World::new().await;
    let mut screen = Screen::following(near).await;
    screen.change(Change::AddServer(web("tickets", &world.server()))).await;
    let needs = |screen: &Screen| matches!(state(screen, "tickets"), Some(ServerState::NeedsSignIn));
    screen.until(needs).await;

    let sign_in = || Ask::SignInToServer("tickets".into());
    let cancelled = asks(&screen, sign_in());
    screen.until(|screen| screen.pages.len() == 1).await;
    screen.done(Ask::CancelSignInToServer("tickets".into())).await;
    let refusal = cancelled.reply().await.unwrap_err();
    assert!(refusal.told.sentence.contains("cancelled"), "{refusal:?}");

    let signed_in = asks(&screen, sign_in());
    screen.until(|screen| screen.pages.len() == 2).await;
    let page = screen.pages[1].clone();
    assert_eq!(browse(page).await.0, 200);
    assert_eq!(signed_in.reply().await, Ok(Reply::Done));
    screen.done(Ask::SignOutOfServer("tickets".into())).await;

    let gone = asks(&screen, sign_in());
    screen.until(|screen| screen.pages.len() == 3).await;
    screen.change(Change::RemoveServer("tickets".into())).await;
    gone.reply().await.unwrap_err();
    is_a_sentence(&screen.refused(sign_in()).await);
  });
}

#[test]
fn runner_gives_the_servers_what_is_set() {
  near(Arc::new(OfSettings), async |near| {
    let model = Model::start([]).await;
    let (one, mut other) = (Screen::following(near).await, Screen::following(near).await);
    assert_eq!(other.servers, Some(Vec::new()));
    one.change(Change::AddServer(web("a", &model.url))).await;
    one.change(Change::AddServer(web("b", &model.url))).await;
    let failed = |screen: &Screen, name| matches!(state(screen, name), Some(ServerState::Failed { .. }));
    other.until(|other| failed(other, "a") && failed(other, "b")).await;

    let switch = |on| Change::SwitchServer { server: "a".into(), on };
    one.change(switch(false)).await;
    other.until(|other| state(other, "a") == Some(&ServerState::Off)).await;
    one.change(switch(true)).await;
    other.until(|other| failed(other, "a")).await;
    one.change(Change::RemoveServer("a".into())).await;
    other.until(|other| state(other, "a").is_none()).await;
    assert!(failed(&other, "b"));
    one.done(Ask::Reconnect("b".into())).await;
    let names: Vec<_> = other.settings.as_ref().unwrap().servers.iter().collect();
    assert_eq!(names.iter().map(|server| &*server.name).collect::<Vec<_>>(), ["b"]);
  });
}

#[test]
fn runner_keeps_the_list_of_chats_in_every_window() {
  near(Arc::new(OfSettings), async |near| {
    let (one, _, _, project) = near.set_up([]).await;
    let mut other = Screen::following(near).await;
    let elsewhere = Ask::Begin {
      project: r"C:\somewhere\else".into(),
      mode: None,
      servers: Default::default(),
    };
    is_a_sentence(&one.refused(elsewhere).await);

    let mode = Change::ProjectMode {
      project: project.clone(),
      mode: Some(Mode::Read),
    };
    one.change(mode).await;
    let first = one.begin(&project, None).await;
    let second = one.begin(&project, Some(Mode::Autopilot)).await;
    other.until(|other| other.chats.as_ref().unwrap().len() == 2).await;
    assert_eq!(other.shown(first).chat.mode, Mode::Read);
    assert_eq!(other.shown(second).chat.mode, Mode::Autopilot);
    assert_eq!(other.shown(first).chat.project, project);

    let rename = Ask::Rename {
      chat: first,
      title: "Fares".into(),
    };
    one.done(rename).await;
    let away = Ask::PutAway {
      chat: first,
      away: true,
    };
    one.done(away).await;
    let mode = Ask::Mode {
      chat: first,
      mode: Mode::Write,
    };
    one.done(mode).await;
    other
      .until(|other| {
        let chat = &other.shown(first).chat;
        chat.title == "Fares" && chat.put_away && chat.mode == Mode::Write
      })
      .await;
    one.done(Ask::Delete(second)).await;
    other.until(|other| other.chats.as_ref().unwrap().len() == 1).await;

    let third = Screen::following(near).await;
    assert_eq!(third.chats, other.chats);
    assert_eq!(third.settings, other.settings);
    other.chats = None;
    other.done(Ask::Follow).await;
    other.until(|other| other.chats.is_some()).await;
    assert_eq!(third.chats, other.chats);
  });
}

#[test]
fn runner_tells_everything_once() {
  near(Arc::new(OfSettings), async |near| {
    let answers = ["one", "two", "three"].map(Say::text);
    let (mut screen, _model, account, project) = near.set_up(answers).await;
    let mut always = Screen::following(near).await;
    let chat = screen.begin(&project, None).await;
    assert_eq!(screen.open(chat).await, 0);
    always.open(chat).await;
    screen.say(chat, &account, "first").await;
    screen.until_ended(chat, 1).await;

    screen.close(chat).await;
    let before = screen.open[&chat].entries.len();
    screen.say(chat, &account, "second").await;
    always.until_ended(chat, 2).await;
    assert_eq!(screen.open[&chat].entries.len(), before);
    let mut screen = screen.back(near).await;
    screen.until_ended(chat, 2).await;
    screen.say(chat, &account, "third").await;
    screen.until_ended(chat, 3).await;
    always.until_ended(chat, 3).await;
    assert_eq!(screen.open[&chat].told(), always.open[&chat].told());
    assert_eq!(screen.open[&chat].text(), "onetwothree");

    for _ in 0..2 {
      let last = screen.open(chat).await;
      assert_eq!(last, always.open[&chat].last());
      screen.until(|screen| screen.open[&chat].last() >= last).await;
      assert_eq!(screen.open[&chat].told(), always.open[&chat].told());
    }
    let empty = screen.begin(&project, None).await;
    assert_eq!(screen.open(empty).await, 0);
  });
}

struct Speaker {
  url: String,
  says: mpsc::UnboundedSender<String>,
  _server: AbortOnDropHandle<()>,
}

impl Speaker {
  async fn new() -> Self {
    let (says, said) = mpsc::unbounded_channel::<String>();
    let said = Arc::new(Mutex::new(Some(said)));
    let answer = move || {
      let said = said.lock().unwrap().take().expect("it is asked once");
      let pieces = stream::unfold(said, async |mut said| Some((said.recv().await?, said)));
      let headers = [("content-type", "text/event-stream")];
      async move { (headers, Body::from_stream(pieces.map(Ok::<_, Infallible>))) }
    };
    let (url, server) = serve(Router::new().route("/chat/completions", post(answer))).await;
    Self {
      url,
      says,
      _server: server,
    }
  }

  fn event(&self, delta: Value, reason: Option<&str>) {
    let event = json!({
      "id": "1", "object": "chat.completion.chunk", "model": "scripted",
      "choices": [{"index": 0, "delta": delta, "finish_reason": reason}],
    });
    self.says.send(format!("data: {event}\n\n")).unwrap();
  }

  fn say(&self, piece: &str) {
    self.event(json!({"content": piece}), None);
  }

  fn end(self) -> AbortOnDropHandle<()> {
    self.event(json!({}), Some("stop"));
    self.says.send("data: [DONE]\n\n".into()).unwrap();
    self._server
  }
}

#[test]
fn runner_tells_everything_once_when_a_chat_is_opened_again_in_the_middle() {
  near(Arc::new(OfSettings), async |near| {
    let speaker = Speaker::new().await;
    let mut one = Screen::following(near).await;
    let account = one.add_account("Main", &speaker.url).await;
    let project = one.add_project(&project(&near.folder)).await;
    let mut always = Screen::following(near).await;
    let chat = one.begin(&project, None).await;
    one.open(chat).await;
    always.open(chat).await;
    one.say(chat, &account, "speak").await;
    let mut said = String::new();
    for round in 0..40 {
      let piece = format!("{round} ");
      speaker.say(&piece);
      said.push_str(&piece);
      always.until(|always| always.open[&chat].text() == said).await;
      let known = one.open[&chat].clone();
      match round % 5 {
        0 => _ = one.open(chat).await,
        1 => _ = one.look_at(chat, known).await,
        2 => {
          one.close(chat).await;
          one.open(chat).await;
        }
        3 => {
          one.close(chat).await;
          one.look_at(chat, known).await;
        }
        _ => one.until(|one| one.open[&chat].text() == said).await,
      }
    }
    let _server = speaker.end();
    for screen in [&mut one, &mut always] {
      screen.until_ended(chat, 1).await;
      assert_eq!(screen.open[&chat].text(), said);
    }
    assert_eq!(one.open[&chat].told(), always.open[&chat].told());
    assert!(one.passed_over > 0);
    assert_eq!(always.passed_over, 0);
  });
}

async fn hear_all(screen: &mut Screen, chat: ChatId, title: &str) {
  let rename = Ask::Rename {
    chat,
    title: title.into(),
  };
  screen.done(rename).await;
  screen.until(|screen| screen.shown(chat).chat.title == title).await;
}

#[test]
fn runner_goes_by_the_numbers_when_openings_overtake_each_other() {
  const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
  let folder = tempfile::tempdir().unwrap();
  let real = || means(Arc::new(OfSettings));
  let many = 40;
  near_in(folder.path(), real(), async |near| {
    let (mut screen, _model, account, project) = near.set_up(ORDERS.map(|_| Say::text("Here."))).await;
    for order in ORDERS {
      let chat = screen.begin(&project, None).await;
      let first = screen.turn_to(chat, Opened::default());
      let close = screen.turn_away(chat);
      let second = screen.turn_to(chat, Opened::default());
      let asks = [first, close, second];
      for ask in order {
        screen.ask(asks[ask].clone()).await.unwrap();
      }
      screen.say(chat, &account, "go").await;
      screen.until_ended(chat, 1).await;
      assert_eq!(screen.open[&chat].text(), "Here.", "{order:?}");
      assert_eq!(screen.open[&chat].tasks, Some(Vec::new()));

      let first = screen.turn_to(chat, Opened::default());
      let close = screen.turn_away(chat);
      screen.done(close).await;
      hear_all(&mut screen, chat, "Closed").await;
      let before = screen.passed_over;
      screen.ask(first).await.unwrap();
      hear_all(&mut screen, chat, "Opened too late").await;
      assert_eq!(screen.passed_over, before, "{order:?}");
    }
    for _ in 0..many {
      screen.begin(&project, None).await;
    }
  });

  // The chats are not in memory now, so each opening reads the database first, and all of it at the same time.
  near_in(folder.path(), real(), async |near| {
    let mut screen = Screen::following(near).await;
    let chats: Vec<_> = screen.chats.as_ref().unwrap().keys().copied().collect();
    assert_eq!(chats.len(), many + ORDERS.len());
    let mut asked = Vec::new();
    for chat in &chats {
      let first = screen.turn_to(*chat, Opened::default());
      let close = screen.turn_away(*chat);
      asked.extend([first, close, screen.turn_to(*chat, Opened::default())]);
    }
    let link = screen.link.clone();
    let replies = join_all(asked.into_iter().map(|ask| link.ask(ask)));
    let replies = soon(replies).await;
    assert!(replies.iter().all(|reply| matches!(reply, Ok(Ok(_)))), "{replies:?}");
    screen
      .until(|screen| screen.open.values().all(|open| open.tasks.is_some()))
      .await;
  });
}

#[test]
fn runner_counts_the_commands_of_every_chat() {
  near(Arc::new(OfSettings), async |near| {
    let script = [waits_for("never", true), Say::text("It runs.")];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let mut other = Screen::following(near).await;
    let chat = one.begin(&project, Some(Mode::Autopilot)).await;
    one.open(chat).await;
    one.until(|one| one.open[&chat].tasks == Some(Vec::new())).await;
    one.say(chat, &account, "run it").await;
    one.until_ended(chat, 1).await;
    other
      .until(|other| other.commands(chat) == Some(1) && other.now(chat) == Some(Now::Idle))
      .await;
    assert!(near.work.works(), "it would end now, and the command with it");
    one
      .until(|one| one.open[&chat].tasks.as_ref().is_some_and(|tasks| tasks.len() == 1))
      .await;
    let task = one.open[&chat].tasks.as_ref().unwrap()[0].id;

    let mut late = Screen::following(near).await;
    assert_eq!(late.commands(chat), Some(1));
    late.open(chat).await;
    late.until(|late| late.open[&chat].tasks.is_some()).await;
    assert_eq!(late.open[&chat].tasks, one.open[&chat].tasks);

    let begun = Some(one.open[&chat].tasks.as_ref().unwrap()[0].begun);
    let output = |task, from| Ask::Output {
      chat,
      task,
      begun,
      from,
    };
    let mut printed = String::new();
    let mut from = 0;
    while !printed.contains("ready") {
      let Ok(Reply::Output(Some(piece))) = one.ask(output(task, from)).await else {
        panic!("{printed}")
      };
      printed.push_str(&piece.text);
      from = piece.next;
    }
    assert_eq!(one.ask(output(task + 1, 0)).await, Ok(Reply::Output(None)));
    let of = |begun| Ask::Output {
      chat,
      task,
      begun,
      from: 0,
    };
    let of_an_earlier_runner = of(begun.map(|begun| begun - 1));
    assert_eq!(one.ask(of_an_earlier_runner).await, Ok(Reply::Output(None)));
    let for_an_older_window = one.ask(of(None)).await;
    assert!(matches!(for_an_older_window, Ok(Reply::Output(Some(_)))));

    let waits = asks(&late, output(task, from));
    let windows = Arc::strong_count(&near.work);
    drop((late, waits));
    until(|| Arc::strong_count(&near.work) < windows).await;
    assert!(near.work.works());

    let stop = Ask::StopTask { chat, task };
    one.done(stop.clone()).await;
    other.until(|other| other.commands(chat) == Some(0)).await;
    assert!(!near.work.works());
    one.done(stop).await;
  });
}

#[test]
fn runner_deletes_a_chat_with_all_that_it_left() {
  near(Arc::new(OfSettings), async |near| {
    let script = [
      waits_for("never", true),
      Say::text("It runs."),
      Say::text("I am the other."),
      writes("late.txt", "x"),
    ];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let mut other = Screen::following(near).await;
    let chats = [
      one.begin(&project, Some(Mode::Autopilot)).await,
      one.begin(&project, Some(Mode::Read)).await,
    ];
    for chat in chats {
      one.open(chat).await;
      one.say(chat, &account, "go").await;
      one.until_ended(chat, 1).await;
    }
    let [chat, kept] = chats;
    let log = |chat: ChatId| near.data().join("calls").join(format!("{chat}.jsonl"));
    assert!(log(chat).exists() && log(kept).exists());
    assert_eq!(near.count("api_session"), 2);
    let is_written = |words: &str| {
      let files = ["simpleharness.db", "simpleharness.db-wal"].map(|name| near.data().join(name));
      let has = |bytes: Vec<u8>| bytes.windows(words.len()).any(|found| found == words.as_bytes());
      files.into_iter().any(|file| std::fs::read(file).is_ok_and(has))
    };
    assert!(is_written("It runs.") && is_written("I am the other."));

    one.done(Ask::Delete(chat)).await;
    other
      .until(|other| !other.chats.as_ref().unwrap().contains_key(&chat))
      .await;
    one.until(|one| one.open[&chat].lost.is_some()).await;
    assert!(!log(chat).exists() && log(kept).exists());
    assert_eq!(near.count("api_session"), 1);
    assert_eq!(near.count("(SELECT DISTINCT session FROM api_message)"), 1);
    assert!(!is_written("It runs.") && is_written("I am the other."));
    // The end of the other one may still have to be saved.
    until(|| !near.work.works()).await;
    is_a_sentence(&one.refused(say(chat, &account, "still there?")).await);
    let open = Ask::Open {
      chat,
      after: 0,
      look: 1,
    };
    is_a_sentence(&one.refused(open).await);
    is_a_sentence(&one.refused(Ask::Delete(chat)).await);

    one.say(kept, &account, "write").await;
    one.until_asked(kept).await;
    one.done(Ask::Delete(kept)).await;
    assert!(!near.work.works());
    assert_eq!(near.count("api_session"), 0);
    assert_eq!(near.count("chat_entries"), 0);
    assert!(!log(kept).exists());
  });
}

#[test]
fn runner_sweeps_up_the_logs_of_chats_that_are_gone() {
  let folder = tempfile::tempdir().unwrap();
  let calls = data(folder.path()).join("calls");
  std::fs::create_dir_all(&calls).unwrap();
  let files = ["77.jsonl", "077.jsonl", "77.txt", "notes.jsonl"];
  for file in files {
    std::fs::write(calls.join(file), "x").unwrap();
  }
  near_in(folder.path(), means(Arc::new(OfSettings)), async |_| {});
  let left = files.map(|file| calls.join(file).exists());
  assert_eq!(left, [false, true, true, true]);
}

#[test]
fn runner_remembers_something_for_the_window() {
  let folder = tempfile::tempdir().unwrap();
  let value = json!({"size": [1280, 800], "pinned": ["changes"], "last": "ä \u{0} \""});
  let remembers = async |near: &Near, expected: Option<&Value>| {
    let screen = Screen::new(near).await;
    let expected = Reply::Remembered(expected.cloned());
    assert_eq!(screen.ask(Ask::Remembered).await, Ok(expected));
    screen
  };
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let screen = remembers(near, None).await;
    screen.done(Ask::Remember(json!("first"))).await;
    screen.done(Ask::Remember(value.clone())).await;
    let too_much = json!("x".repeat(64 * 1024));
    is_a_sentence(&screen.refused(Ask::Remember(too_much)).await);
    remembers(near, Some(&value)).await;
    for (computer, value) in [("mini", json!(1)), ("laptop", json!(2))] {
      let computer = computer.to_owned();
      screen
        .done(Ask::RememberWith {
          computer,
          value: Some(value),
        })
        .await;
    }
  });
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let screen = remembers(near, Some(&value)).await;
    let is_kept = async |computer: &str, expected: Option<Value>| {
      let kept = screen.ask(Ask::RememberedWith(computer.to_owned())).await;
      assert_eq!(kept, Ok(Reply::Remembered(expected)), "{computer}");
    };
    is_kept("mini", Some(json!(1))).await;
    let computer = "mini".to_owned();
    screen.done(Ask::RememberWith { computer, value: None }).await;
    is_kept("mini", None).await;
    is_kept("laptop", Some(json!(2))).await;
    screen.done(Ask::ForgetOthers).await;
    is_kept("laptop", None).await;
    remembers(near, Some(&value)).await;
  });
}

#[test]
fn runner_says_what_does_not_work_and_goes_on() {
  near(Arc::new(OfSettings), async |near| {
    let (mut screen, _model, account, project) = near.set_up([Say::text("fine")]).await;
    let chat = screen.begin(&project, None).await;
    screen.open(chat).await;
    let try_again = || Ask::TryAgain {
      chat,
      with: with(&account),
    };
    let server = || "nobody".to_owned();
    for ask in [
      say(chat, "nobody", "hello"),
      say(chat + 1, &account, "hello"),
      try_again(),
      Ask::Standing(server()),
      Ask::Models(server()),
      Ask::SignIn(server()),
      Ask::SignIn(account.clone()),
      Ask::SignInToServer(server()),
      Ask::SignOutOfServer(server()),
      Ask::Change(Change::RemoveAccount(server())),
      Ask::Stop(chat + 1),
      Ask::Rename {
        chat: chat + 1,
        title: "x".into(),
      },
      Ask::Answer {
        chat,
        question: 1,
        reply: simpleharness_link::chat::Reply::Dropped,
      },
    ] {
      let what = format!("{ask:?}");
      let refusal = screen.ask(ask).await.expect_err(&what);
      is_a_sentence(&refusal);
      assert_eq!(refusal.kind, FailureKind::Other, "{what}");
    }
    for ask in [
      Ask::Stop(chat),
      Ask::StopHelper { chat, helper: 7 },
      Ask::StopTask { chat, task: 7 },
      Ask::CancelSignIn(server()),
      Ask::CancelSignInToServer(server()),
      Ask::Reconnect(server()),
      Ask::Close {
        chat: chat + 1,
        look: 1,
      },
      Ask::StopAll,
      Ask::KeepWorking,
    ] {
      screen.done(ask).await;
    }
    assert!(!near.work.works());

    screen.say(chat, &account, "hello").await;
    screen.until_ended(chat, 1).await;
    screen.say(chat, &account, "and now?").await;
    screen.until_ended(chat, 2).await;
    let ends = screen.open[&chat].ends();
    assert!(matches!(ends[..], [Ended::Done, Ended::Failed(_)]), "{ends:?}");
    assert_eq!(
      screen.ask(Ask::Models(account.clone())).await,
      Ok(Reply::Models(Vec::new()))
    );

    let folder = PathBuf::from(&project);
    let other = screen.begin(&project, None).await;
    std::fs::remove_dir(&folder).unwrap();
    let refusal = screen.refused(say(other, &account, "hello")).await;
    is_a_sentence(&refusal);
    std::fs::create_dir(&folder).unwrap();
    screen.say(other, &account, "hello").await;
  });
}

#[test]
fn runner_does_what_was_asked_by_a_window_that_is_gone() {
  near(Arc::new(OfSettings), async |near| {
    let (screen, _model, account, project) = near.set_up([Say::text("done")]).await;
    let chat = screen.begin(&project, None).await;
    let asked = asks(&screen, say(chat, &account, "go"));
    let mut other = Screen::following(near).await;
    other.open(chat).await;
    other.until(|other| !other.open[&chat].entries.is_empty()).await;
    drop((screen, asked));
    other.until_ended(chat, 1).await;
    assert_eq!(other.open[&chat].text(), "done");
    let said = other.open[&chat].entries.iter().map(|entry| &entry.what);
    assert_eq!(said.filter(|what| matches!(what, What::Said(_))).count(), 1);
  });
}

#[test]
fn runner_cannot_open_what_is_no_database() {
  let folder = tempfile::tempdir().unwrap();
  std::fs::write(
    folder.path().join("simpleharness.db"),
    "this is no database".repeat(100),
  )
  .unwrap();
  let runtime = Runtime::new().unwrap();
  let opened = runtime.block_on(Work::open(folder.path(), means(Arc::new(OfSettings))));
  let why = opened.err().unwrap().sentence;
  assert!(why.contains("simpleharness.db") && why.ends_with('.'), "{why}");
}

#[derive(Default)]
pub(super) struct Installer {
  begun: AtomicUsize,
  pub(super) goes: Arc<Notify>,
}

impl Agents for Installer {
  fn installs(&self, _: Install, _: PathBuf) -> BoxFuture<'static, Result<Installed, Refusal>> {
    self.begun.fetch_add(1, Ordering::SeqCst);
    let goes = self.goes.clone();
    Box::pin(async move {
      goes.notified().await;
      Ok(Installed {
        has_worked: true,
        is_late: false,
        output: String::new(),
      })
    })
  }

  fn agent<'a>(
    &'a self,
    _: &'a SettingsStore,
    _: &'a str,
    _: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    panic!("nobody was to talk to one")
  }
}

#[test]
fn runner_installs_an_agent_once_and_to_its_end() {
  let installer = Arc::new(Installer::default());
  let codex = || {
    Ask::Install(Install {
      program: Program::Codex,
      is_update: false,
    })
  };

  near(installer.clone(), async |near| {
    let (one, other) = (Screen::following(near).await, Screen::following(near).await);
    let first = asks(&one, codex());
    until(|| near.work.works()).await;
    let refusal = asks(&other, codex()).reply().await.unwrap_err();
    is_a_sentence(&refusal);

    drop((one, first));
    assert!(near.work.works(), "it goes on without the window that wanted it");
    installer.goes.notify_one();
    until(|| !near.work.works()).await;

    let again = asks(&other, codex());
    installer.goes.notify_one();
    let Ok(Reply::Installed(installed)) = again.reply().await else {
      panic!("it says how it ended");
    };
    assert!(installed.has_worked);
  });
}

#[test]
fn runner_hands_the_browser_on_only_to_what_waits_for_this_sign_in() {
  let runtime = Runtime::new().unwrap();
  let asked = Arc::new(Mutex::new(Vec::new()));
  let (port, _served) = runtime.block_on(async {
    let heard = asked.clone();
    let router = Router::new().fallback(move |request: axum::extract::Request| {
      heard.lock().unwrap().push(request.uri().to_string());
      async { ([("Location", "/done")], "You are signed in") }
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = AbortOnDropHandle::new(tokio::spawn(axum::serve(listener, router).into_future()));
    (port, served)
  });
  let page = format!("https://sign-in.example/?redirect_uri=http%3A%2F%2F127.0.0.1%3A{port}%2Fcallback");
  let shared = SigningIn::with([&*page.leak()]);

  near(Arc::new(Accounts(shared.clone())), async |near| {
    let (mut one, other) = (Screen::following(near).await, Screen::following(near).await);
    let account = one.add_account("Main", "http://127.0.0.1:9").await;
    let comes = |port: u16, path: &str| Ask::BrowserCameBack {
      port,
      path: path.into(),
    };
    let refused = async |screen: &Screen, ask: Ask| {
      is_a_sentence(&asks(screen, ask).reply().await.unwrap_err());
    };
    refused(&one, comes(port, "/callback?code=1")).await;

    let signs_in = asks(&one, Ask::SignIn(account));
    one.until(|one| one.pages.len() == 1).await;
    refused(&other, comes(port, "/callback?code=2")).await;
    refused(&one, comes(port.wrapping_add(1), "/callback?code=3")).await;
    assert!(asked.lock().unwrap().is_empty());

    let Ok(Reply::Handed(page)) = asks(&one, comes(port, "//elsewhere.example/?code=4")).reply().await else {
      panic!("it is asked");
    };
    assert_eq!((page.status, &*page.text), (200, "You are signed in"));
    assert_eq!(page.location.unwrap().as_str(), format!("http://127.0.0.1:{port}/done"));
    assert_eq!(*asked.lock().unwrap(), ["//elsewhere.example/?code=4"]);

    shared.signed_in.notify_one();
    signs_in.reply().await.unwrap();
    refused(&one, comes(port, "/callback?code=5")).await;
  });
}

#[test]
fn runner_takes_the_browser_in_for_a_sign_in_on_another_computer() {
  near(Arc::new(OfSettings), async |near| {
    let mut one = Screen::following(near).await;
    let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = free.local_addr().unwrap().port();
    let taken = asks(&one, Ask::Receive(port)).reply().await.unwrap_err();
    is_a_sentence(&taken);
    assert!(taken.told.sentence.contains(&port.to_string()), "{taken:?}");
    drop(free);

    let Ok(Reply::Receives(reception)) = asks(&one, Ask::Receive(port)).reply().await else {
      panic!("nobody else has the port now");
    };
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let address = format!("http://127.0.0.1:{port}/callback?code=7");
    let strange = client
      .get(&address)
      .header("Host", "evil.example")
      .send()
      .await
      .unwrap();
    assert_eq!(strange.status(), 400);

    let browser = tokio::spawn(client.get(&address).header("Cookie", "of=another").send());
    one.until(|one| !one.came_back.is_empty()).await;
    let (visit, path) = one.came_back.remove(0);
    assert_eq!(path, "/callback?code=7");
    let page = Some(Handed {
      status: 200,
      location: None,
      kind: Some("text/html".into()),
      text: "You are signed in".into(),
    });
    one.done(Ask::ShowBrowser { visit, page }).await;
    let shown = browser.await.unwrap().unwrap().text().await.unwrap();
    assert_eq!(shown, "You are signed in");

    one.done(Ask::StopReceiving(reception)).await;
    let is_over = async || TcpListener::bind(("127.0.0.1", port)).await.is_ok();
    soon(async {
      while !is_over().await {
        sleep(Duration::from_millis(10)).await;
      }
    })
    .await;
  });
}

#[test]
fn runner_tells_no_window_the_key_that_one_has_typed() {
  const KEY: &str = "sk-typed-in-another-window";
  near(Arc::new(OfSettings), async |near| {
    let (one, mut other) = (Screen::following(near).await, Screen::following(near).await);
    let account = one.add_account("Main", "http://127.0.0.1:9").await;
    let change = Change::AccountKey {
      account: account.clone(),
      key: Some(Typed::new(KEY)),
    };
    let reply = asks(&one, Ask::Change(change)).reply().await;
    assert!(!serde_json::to_string(&reply).unwrap().contains(KEY));
    let has_it = |screen: &Screen| {
      let settings = screen.settings.as_ref().unwrap();
      settings.account(&account).is_some_and(|own| own.key.is_some())
    };
    other.until(has_it).await;
    let told = serde_json::to_string(other.settings.as_ref().unwrap()).unwrap();
    assert!(!told.contains(KEY));
  });
}
