//! All that the rooms of a runner have in common, with agents that follow a script and nothing of the person's.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use rusqlite::Connection;
use serde_json::Value;
use simpleharness_core::agent::{self, Agent, AgentError, Ran, Steps, Turn};
use simpleharness_core::browser::{Browser, Options};
use simpleharness_core::conversation::{Chat, Chats, Watch};
use simpleharness_core::event::{Ended, Step};
use simpleharness_core::mcp::{ServerState, Servers};
use simpleharness_core::settings::{Change, Project, SettingsError, SettingsStore};
use simpleharness_core::store::Store;
use simpleharness_core::tasks::Outputs;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::log::Record;
use simpleharness_core::tools::web_search::Engine;
use simpleharness_core::tools::{ToolAnswer, ToolCall};
use simpleharness_core::work::limits::Limits;
use simpleharness_core::work::room::{Agents, Parts, Room};
use simpleharness_link::approval::{Approval, Decision, Offer};
use simpleharness_link::chat::{ChatId, Message, Next, Question, Reply, What};
use simpleharness_link::messages::With;
use tempfile::TempDir;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::support::keys::MemoryKeys;

/// Two accounts that every new database has.
pub const CLAUDE: &str = "claude-code";
pub const CODEX: &str = "codex";

pub async fn in_time<T>(work: impl Future<Output = T>) -> T {
  timeout(Duration::from_secs(60), work).await.expect("in time")
}

/// For what nobody announces.
pub async fn until(so: impl Fn() -> bool) {
  let work = async {
    while !so() {
      tokio::task::yield_now().await;
    }
  };
  in_time(work).await;
}

// --- Agents ---

pub type Scene = Box<dyn FnOnce(Stage) -> BoxFuture<'static, Result<(), AgentError>> + Send>;

pub fn scene<F>(play: impl FnOnce(Stage) -> F + Send + 'static) -> Scene
where
  F: Future<Output = ()> + Send + 'static,
{
  Box::new(|stage| {
    Box::pin(async move {
      play(stage).await;
      Ok(())
    })
  })
}

/// Names its conversation, says this and is done.
pub fn says(session: &'static str, text: &'static str) -> Scene {
  scene(async move |stage: Stage| {
    stage.step(Step::Session(session.into())).await;
    stage.step(Step::Text(text.into())).await;
  })
}

/// One turn, for the scene that is played in it.
pub struct Stage {
  /// Under which the agent calls its tools.
  name: String,
  pub turn: Turn,
  steps: Steps,
  calls: AtomicU32,
}

impl Stage {
  pub async fn step(&self, step: Step) {
    self.steps.send(step).await;
  }

  /// Calls a tool like an agent does, with its steps.
  pub async fn uses(&self, tool: &str, arguments: Value) -> ToolAnswer {
    let id = format!("call_{}", self.calls.fetch_add(1, Ordering::Relaxed));
    let call = ToolCall {
      id: id.clone(),
      tool: tool.into(),
      arguments,
    };
    self.step(Step::ToolCall(call.clone())).await;
    let answer = self.turn.tools.call(&self.name, call).await;
    let result = Step::ToolResult {
      id,
      answer: answer.clone(),
    };
    self.step(result).await;
    answer
  }

  /// What it can use, by the names.
  pub fn offered(&self) -> Vec<String> {
    let tools = self.turn.tools.definitions().into_iter();
    tools.map(|tool| tool.name).collect()
  }
}

/// What an agent was given for a turn. Not its tools: whoever keeps those keeps the room.
#[derive(Clone, Debug)]
pub struct Given {
  pub account: String,
  pub prompt: String,
  pub instructions: String,
  pub model: Option<String>,
  pub effort: Option<String>,
  pub session: Option<String>,
}

/// Plays the agents of all accounts, one scene in each turn.
#[derive(Clone, Default)]
pub struct Cast(Arc<Mutex<Script>>);

#[derive(Default)]
struct Script {
  scenes: HashMap<String, VecDeque<Scene>>,
  given: Vec<Given>,
}

struct Player {
  account: String,
  name: String,
  cast: Cast,
}

impl Cast {
  /// What this account does in its next turn that has no scene yet.
  pub fn plays(&self, account: &str, scene: Scene) {
    let mut script = self.0.lock().unwrap();
    script.scenes.entry(account.into()).or_default().push_back(scene);
  }

  pub fn given(&self) -> Vec<Given> {
    self.0.lock().unwrap().given.clone()
  }

  pub fn last(&self) -> Given {
    self.given().pop().unwrap()
  }
}

impl Agents for Cast {
  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    _browser: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let player = Player {
      account: account.into(),
      name: settings.now().account(account).unwrap().agent.name().into(),
      cast: self.clone(),
    };
    Box::pin(async move { Ok(Arc::new(player) as Arc<dyn Agent>) })
  }
}

impl Agent for Player {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    let mut script = self.cast.0.lock().unwrap();
    script.given.push(Given {
      account: self.account.clone(),
      prompt: turn.prompt.clone(),
      instructions: turn.instructions.clone(),
      model: turn.model.clone(),
      effort: turn.effort.clone(),
      session: turn.session.clone(),
    });
    let scene = script.scenes.get_mut(&self.account).and_then(VecDeque::pop_front);
    let work = scene.expect("a scene for this turn")(Stage {
      name: self.name.clone(),
      turn,
      steps,
      calls: AtomicU32::new(1),
    });
    Box::pin(async { work.await.map(|()| Ran::default()) })
  }

  /// As the real one does.
  fn tool_name(&self, tool: &str) -> String {
    match &*self.account {
      CLAUDE => format!("mcp__harness__{tool}"),
      _ => tool.into(),
    }
  }
}

// --- The runner around the rooms ---

pub struct Office {
  pub parts: Arc<Parts>,
  pub cast: Cast,
  pub keys: Arc<MemoryKeys>,
  /// Of the project, as the settings have it.
  pub project: String,
  folder: TempDir,
}

impl Office {
  /// With these files, by their path from the runner's folder. The project is in `app`, the person's own folder is `home`.
  pub async fn new(files: &[(&str, &str)]) -> Self {
    let cast = Cast::default();
    Self::with(Arc::new(cast.clone()), cast, files).await
  }

  pub async fn with(agents: Arc<dyn Agents>, cast: Cast, files: &[(&str, &str)]) -> Self {
    let folder = tempfile::tempdir().unwrap();
    let path = |path: &str| folder.path().join(path);
    fs::create_dir(path("app")).unwrap();
    for (file, text) in files {
      fs::create_dir_all(path(file).parent().unwrap()).unwrap();
      fs::write(path(file), text).unwrap();
    }
    let keys = Arc::<MemoryKeys>::default();
    let store = Arc::new(Store::open(&path("a.db")).unwrap());
    let settings = SettingsStore::open(store.clone(), keys.clone(), folder.path());
    let settings = Arc::new(settings.await.unwrap());
    let app = path("app").to_str().unwrap().to_owned();
    let project = settings.change(Change::AddProject(app)).await.unwrap().unwrap();
    let options = Options {
      program: Some(path("no browser.exe")),
      ..Options::default()
    };
    let engine = Engine {
      name: "The engine of the test".into(),
      address: "http://127.0.0.1:9/search".parse().unwrap(),
      asks_first: None,
      nothing: Vec::new(),
    };
    let parts = Parts {
      limits: Limits::open(store.clone(), settings.clone()).await.unwrap(),
      chats: Arc::new(Chats::open(store).await.unwrap()),
      settings,
      agents,
      servers: Arc::new(Servers::new(keys.clone())),
      browser: Browser::with(options),
      engine,
      data: folder.path().join("data"),
      logs: path("logs"),
      home: Some(path("home")),
      outputs: Outputs::default(),
    };
    Self {
      parts: Arc::new(parts),
      cast,
      keys,
      project,
      folder,
    }
  }

  pub fn path(&self, path: &str) -> PathBuf {
    self.folder.path().join(path)
  }

  /// The database, as another program would see it.
  pub fn database(&self) -> Connection {
    let database = Connection::open(self.path("a.db")).unwrap();
    database.busy_timeout(Duration::from_secs(10)).unwrap();
    database
  }

  /// As the settings write it.
  pub fn shown(&self, path: &str) -> String {
    let path = self.path(path).canonicalize().unwrap();
    path.to_str().unwrap().trim_start_matches(r"\\?\").into()
  }

  /// A room for a new chat.
  pub async fn room(&self, mode: Mode) -> Arc<Room> {
    let chat = self.parts.chats.begin(&self.project, mode).await.unwrap();
    self.open(chat.id()).await
  }

  pub async fn open(&self, chat: ChatId) -> Arc<Room> {
    let room = Room::open(self.parts.clone(), chat);
    in_time(room).await.unwrap()
  }

  pub async fn change(&self, change: Change) {
    self.parts.settings.change(change).await.unwrap();
  }

  /// The project as it is set.
  pub fn set(&self) -> Project {
    self.parts.settings.now().project(&self.project).unwrap().clone()
  }

  pub fn log(&self, chat: ChatId) -> Vec<Record> {
    let log = fs::read_to_string(self.path(&format!("logs/{chat}.jsonl"))).unwrap();
    log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
  }

  /// Connects this server, which has to have tools.
  pub async fn connects(&self, server: simpleharness_core::mcp::Server) {
    self.parts.servers.set(vec![server]);
    let mut states = self.parts.servers.states();
    let ready = states.wait_for(|states| matches!(states[0].state, ServerState::Ready { .. }));
    in_time(ready).await.unwrap();
  }
}

// --- What the person sees and does ---

pub fn with(account: &str) -> With {
  With {
    account: account.into(),
    model: None,
    effort: None,
  }
}

pub fn message(text: &str) -> Message {
  Message {
    text: text.into(),
    images: Vec::new(),
  }
}

/// Follows a chat from its beginning. It holds no room, like a window.
pub struct Screen {
  chat: Arc<Chat>,
  watch: Watch,
  /// Not looked at yet.
  next: VecDeque<(u64, What)>,
}

impl Screen {
  pub fn of(room: &Arc<Room>) -> Self {
    Self {
      watch: room.chat().watch(0),
      chat: room.chat().clone(),
      next: VecDeque::new(),
    }
  }

  /// Everything up to the first that is wanted, and this too.
  pub async fn until(&mut self, wanted: impl Fn(&What) -> bool) -> Vec<(u64, What)> {
    let mut seen = Vec::new();
    loop {
      while let Some(next) = self.next.pop_front() {
        let found = wanted(&next.1);
        seen.push(next);
        if found {
          return seen;
        }
      }
      match in_time(self.watch.next()).await.unwrap() {
        Next::Entries(entries) => self
          .next
          .extend(entries.into_iter().map(|entry| (entry.number, entry.what))),
        Next::Back(_) => panic!("nothing was lost"),
      }
    }
  }

  /// Until the agent is done, which it has to be without a failure.
  pub async fn done(&mut self) -> Vec<What> {
    let seen = self.until(|what| matches!(what, What::Ended(_))).await;
    let seen: Vec<_> = seen.into_iter().map(|(_, what)| what).collect();
    assert_eq!(seen.last(), Some(&What::Ended(Ended::Done)), "{seen:#?}");
    seen
  }

  /// Has an agent answer this, and gives all that happened.
  pub async fn say(&mut self, room: &Room, text: &str, account: &str) -> Vec<What> {
    room
      .say(message(text), &with(account), &CancellationToken::new())
      .await
      .unwrap();
    self.done().await
  }

  /// The next question and its number.
  pub async fn asked(&mut self) -> (u64, Question) {
    let seen = self.until(|what| matches!(what, What::Asked { .. })).await;
    match seen.into_iter().last() {
      Some((number, What::Asked { question, .. })) => (number, question),
      other => panic!("{other:?}"),
    }
  }

  pub async fn approval(&mut self) -> (u64, Approval) {
    match self.asked().await {
      (number, Question::Approval(approval)) => (number, approval),
      other => panic!("{other:?}"),
    }
  }

  /// Allows the next call, and with it what this picks among the offers.
  pub async fn allow(&mut self, picks: impl Fn(&Offer) -> bool) {
    let (number, approval) = self.approval().await;
    let decision = Decision::Allow {
      offer: approval.offers.iter().position(picks),
    };
    self.chat.answer(number, Reply::Decision(decision)).unwrap();
  }
}
