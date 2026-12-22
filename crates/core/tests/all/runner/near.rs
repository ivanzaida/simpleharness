//! What the runner answers and tells, with the runner in the same program.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use futures_util::future::{BoxFuture, join_all};
use futures_util::stream::{self, StreamExt};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use simpleharness_core::agent::{self, Agent, AgentError, Ran, Steps, Turn};
use simpleharness_core::settings::{SettingsError, SettingsStore};
use simpleharness_core::work::room::{Agents, OfSettings};
use simpleharness_core::work::{Means, Work};
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Now, What};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::serve::{Service, serve_one};
use simpleharness_link::server::{Server, ServerPlace, ServerState};
use simpleharness_link::settings::{AgentKind, Change, NewAccount, ServerForm, Theme};
use simpleharness_link::turn::{Ended, FailureKind};
use tokio::io::{DuplexStream, duplex};
use tokio::runtime::Runtime;
use tokio::sync::{Notify, mpsc};
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use super::screen::{Opened, Screen, is_a_sentence, say, soon, with};
use super::{means, project, waits_for, writes};
use crate::sign_in::{World, browse};
use crate::support::model::{Model, Say, serve};

/// A runner in the same program.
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

  /// With an account at a model that follows this script, and a project.
  pub async fn set_up(&self, script: impl IntoIterator<Item = Say>) -> (Screen, Model, String, String) {
    let model = Model::start(script).await;
    let screen = Screen::following(self).await;
    let account = screen.add_account("Main", &model.url).await;
    let project = screen.add_project(&project(&self.folder)).await;
    (screen, model, account, project)
  }

  /// How many rows there are in a table of the database.
  fn count(&self, table: &str) -> i64 {
    let file = self.data().join("simpleharness.db");
    let database = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let count = format!("SELECT count(*) FROM {table}");
    database.query_row(&count, [], |row| row.get(0)).unwrap()
  }
}

fn data(folder: &Path) -> PathBuf {
  folder.join("data")
}

/// Runs a test with a runner that has these agents. Its folder goes last, when nobody works in it any more.
pub fn near(agents: Arc<dyn Agents>, test: impl AsyncFnOnce(&Near)) {
  let folder = tempfile::tempdir().unwrap();
  near_in(folder.path(), means(agents), test);
}

pub fn near_in(folder: &Path, means: Means, test: impl AsyncFnOnce(&Near)) {
  let runtime = Runtime::new().unwrap();
  runtime.block_on(async {
    std::fs::create_dir_all(data(folder)).unwrap();
    let near = Near {
      work: Arc::new(Work::open(&data(folder), means).await.unwrap()),
      folder: folder.into(),
    };
    test(&near).await;
    soon(near.work.close()).await;
    // What was said last is still being saved.
    until(|| !near.work.works()).await;
  });
}

/// Until it is so, for what nobody tells.
pub async fn until(is_so: impl Fn() -> bool) {
  let waits = async {
    while !is_so() {
      sleep(Duration::from_millis(10)).await;
    }
  };
  soon(waits).await;
}

/// Accounts of which each sign-in shows the next of these pages, and then waits.
#[derive(Default)]
pub struct SigningIn {
  pages: Mutex<VecDeque<&'static str>>,
  signed_in: Notify,
  /// The sign-ins that nobody has ended.
  running: AtomicUsize,
  /// How many pages were refused that came after the end.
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
      shown.map_err(|error| AgentError::Failed(format!("the browser did not open: {error}")))?;

      self.shared.signed_in.notified().await;
      Ok(())
    })
  }
}

/// Asks, and hears what is told meanwhile. The window is there for as long as this is.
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
  let asked = tokio::spawn(async move { soon(link.ask(ask)).await.unwrap() });
  Asked(AbortOnDropHandle::new(asked))
}

pub const PAGE: &str = "https://sign-in.example/one";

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
    // Nobody but this window would ever have it.
    assert!(!near.work.works());
    shared.signed_in.notify_one();
    assert_eq!(signed_in.reply().await, Ok(Reply::Done));
    assert_eq!(shared.running(), 0);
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
      assert!(refusal.sentence.contains("did not open"), "{page}: {refusal:?}");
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
      assert!(refusal.sentence.contains("cancelled"), "{refusal:?}");
    };

    // The person says so, in any window.
    let first = asks(&one, sign_in());
    one.until(|one| one.pages.len() == 1).await;
    other.done(Ask::CancelSignIn(account.clone())).await;
    assert_eq!(shared.running(), 0);
    cancelled(first.reply().await);
    other.done(Ask::CancelSignIn(account.clone())).await;

    // They begin again, for the page is gone.
    let first = asks(&one, sign_in());
    one.until(|one| one.pages.len() == 2).await;
    let second = asks(&other, sign_in());
    other.until(|other| other.pages.len() == 1).await;
    cancelled(first.reply().await);
    assert_eq!(shared.running(), 1);

    // The window goes.
    drop((other, second));
    until(|| shared.running() == 0).await;

    // The account goes, and so does its folder.
    let last = asks(&one, sign_in());
    one.until(|one| one.pages.len() == 3).await;
    one.change(Change::RemoveAccount(account.clone())).await;
    assert_eq!(shared.running(), 0);
    cancelled(last.reply().await);
    let folders = std::fs::read_dir(near.data().join("accounts"));
    assert_eq!(folders.map_or(0, Iterator::count), 0);

    // Whoever shows a page after that is refused.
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

fn state<'a>(screen: &'a Screen, name: &str) -> Option<&'a ServerState> {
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
    assert!(refusal.sentence.contains("cancelled"), "{refusal:?}");

    let signed_in = asks(&screen, sign_in());
    screen.until(|screen| screen.pages.len() == 2).await;
    let page = screen.pages[1].clone();
    assert_eq!(browse(page).await.0, 200);
    assert_eq!(signed_in.reply().await, Ok(Reply::Done));
    screen.done(Ask::SignOutOfServer("tickets".into())).await;

    // Another one of this name has nothing to do with the sign-in that waits.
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
    // It is no MCP server.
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
    };
    is_a_sentence(&one.refused(elsewhere).await);

    // What is set counts, unless the person has chosen something else.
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

    // One that comes now is told the same at once.
    let third = Screen::following(near).await;
    assert_eq!(third.chats, other.chats);
    assert_eq!(third.settings, other.settings);
    // Once more, and it begins anew.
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

    // While it looks elsewhere, and while it is gone.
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

    // Asked for once more, it begins there and not beside the other. The window knows when it has all that was there.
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

/// A model that says what the test gives it, piece by piece, in one long answer.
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
    let (url, server) = serve(Router::new().fallback(answer)).await;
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
      // What was told to the other one by then is mostly still unread.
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
    // It would have had these twice.
    assert!(one.passed_over > 0);
    assert_eq!(always.passed_over, 0);
  });
}

/// Until it has heard what it was told before this.
async fn hear_all(screen: &mut Screen, chat: ChatId, title: &str) {
  let rename = Ask::Rename {
    chat,
    title: title.into(),
  };
  screen.done(rename).await;
  screen.until(|screen| screen.shown(chat).chat.title == title).await;
}

/// A chat that has to be read first is opened after what the window asked next, and what it meant last counts.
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

      // Nothing is told for one that was closed before it came.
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

    // One that comes now knows of it, too.
    let mut late = Screen::following(near).await;
    assert_eq!(late.commands(chat), Some(1));
    late.open(chat).await;
    late.until(|late| late.open[&chat].tasks.is_some()).await;
    assert_eq!(late.open[&chat].tasks, one.open[&chat].tasks);

    let output = |task, from| Ask::Output { chat, task, from };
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

    // One that waits for more goes with its window, and nothing else does.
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
    assert!(!near.work.works());
    is_a_sentence(&one.refused(say(chat, &account, "still there?")).await);
    let open = Ask::Open {
      chat,
      after: 0,
      look: 1,
    };
    is_a_sentence(&one.refused(open).await);
    is_a_sentence(&one.refused(Ask::Delete(chat)).await);

    // Also one that waits for the person.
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

/// It does not look at it, so it can be anything.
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
  });
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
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
    // These are so already.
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
    ] {
      screen.done(ask).await;
    }
    assert!(!near.work.works());

    // What a turn could not do is in the chat.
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

    // The folder of the project can be gone, and come back.
    let folder = PathBuf::from(&project);
    let other = screen.begin(&project, None).await;
    std::fs::remove_dir(&folder).unwrap();
    let refusal = screen.refused(say(other, &account, "hello")).await;
    is_a_sentence(&refusal);
    std::fs::create_dir(&folder).unwrap();
    screen.say(other, &account, "hello").await;
  });
}

/// A window that has asked does not have to wait for it.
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
  let why = opened.err().unwrap();
  assert!(why.contains("simpleharness.db") && why.ends_with('.'), "{why}");
}
