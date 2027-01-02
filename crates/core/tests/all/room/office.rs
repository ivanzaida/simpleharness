use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use rusqlite::Connection;
use serde_json::Value;
use simpleharness_core::agent::search::{Found, Hit, Query, SearchError};
use simpleharness_core::agent::{
  self, Agent, AgentError, Fullness, Meanwhile, Ran, Source, Standing, Steps, Turn, UsedUpModel,
};
use simpleharness_core::browser::{Browser, Options};
use simpleharness_core::conversation::{Chat, Chats, Watch};
use simpleharness_core::event::{Ended, Step};
use simpleharness_core::hands::Largest;
use simpleharness_core::mcp::{ServerState, Servers};
use simpleharness_core::scripts::trust::Trust;
use simpleharness_core::settings::{Change, Project, SettingsError, SettingsStore};
use simpleharness_core::store::Store;
use simpleharness_core::tasks::Outputs;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::computer::{Computer, Means};
use simpleharness_core::tools::log::Record;
use simpleharness_core::tools::path::OwnData;
use simpleharness_core::tools::web_search::WebSearch;
use simpleharness_core::tools::{ToolAnswer, ToolCall};
use simpleharness_core::work::limits::Limits;
use simpleharness_core::work::room::{Agents, Parts, Room};
use simpleharness_core::work::searching::Searching;
use simpleharness_core::work::usage::{NOT_TWICE_WITHIN, Usage};
use simpleharness_core::worktrees::Worktrees;
use simpleharness_link::agent::{AccountUsage, Quota};
use simpleharness_link::approval::{Approval, Decision, Offer};
use simpleharness_link::chat::{Begun, ChatId, Message, Next, Question, Reply, Waiting, What};
use simpleharness_link::messages::With;
use simpleharness_link::woken::Untold;
use tempfile::TempDir;
use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::computer::tool::{SCRIPTS, made_up};
use crate::support::clock::Played;
use crate::support::computer::Drawn;
use crate::support::files::either_slash;
use crate::support::keys::MemoryKeys;

pub const CLAUDE: &str = "claude-code";
pub const CODEX: &str = "codex";
/// A model that sees nothing.
pub const BLIND: &str = "blind";
pub const LARGEST: Largest = Largest {
  side: 300,
  pixels: 300 * 200,
};

pub async fn in_time<T>(work: impl Future<Output = T>) -> T {
  timeout(Duration::from_secs(60), work).await.expect("in time")
}

pub async fn until(so: impl Fn() -> bool) {
  let work = async {
    while !so() {
      tokio::task::yield_now().await;
    }
  };
  in_time(work).await;
}

pub async fn steers(room: &Room, by: &Begun, text: &str) {
  let steered = room.chat().wait_for_turn(message(text), by.clone(), None, true);
  assert!(steered.await.unwrap());
}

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

pub fn says(session: &'static str, text: &'static str) -> Scene {
  scene(async move |stage: Stage| {
    stage.step(Step::Session(session.into())).await;
    stage.step(Step::Text(text.into())).await;
  })
}

pub struct Stage {
  name: String,
  pub turn: Turn,
  pub steps: Steps,
  calls: AtomicU32,
}

impl Stage {
  pub async fn step(&self, step: Step) {
    self.steps.send(step).await;
  }

  pub async fn uses(&self, tool: &str, arguments: Value) -> ToolAnswer {
    let id = format!("call_{}", self.calls.fetch_add(1, Ordering::Relaxed));
    self.uses_with(id, tool, arguments).await
  }

  pub async fn uses_with(&self, id: String, tool: &str, arguments: Value) -> ToolAnswer {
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

  pub async fn hears(&self) -> Vec<Meanwhile> {
    let all = self.steps.mail().waiting().await;
    for message in &all {
      self.steps.took(message.number).await;
    }
    all
  }

  /// Comes back only if its context is not full.
  pub async fn is_full(&self) {
    let full = Fullness {
      holds: Some(950),
      fits: Some(1_000),
    };
    if self.steps.mail().wants_room(full).await {
      self.steps.mail().make_room().await;
    }
  }

  pub fn offered(&self) -> Vec<String> {
    let tools = self.turn.tools.definitions().into_iter();
    tools.map(|tool| tool.name).collect()
  }
}

/// Without the tools of the turn: whoever keeps those keeps the room.
#[derive(Clone, Debug)]
pub struct Given {
  pub account: String,
  pub workspace: PathBuf,
  pub prompt: String,
  pub instructions: String,
  pub model: Option<String>,
  pub effort: Option<String>,
  pub session: Option<String>,
}

#[derive(Clone, Default)]
pub struct Cast(Arc<Mutex<Script>>);

#[derive(Default)]
struct Script {
  signed_out: Option<String>,
  tells_balance: Option<String>,
  refused: HashMap<String, AgentError>,
  unreachable: Option<String>,
  unread: HashMap<String, fn() -> AgentError>,
  used: HashMap<String, Quota>,
  models: HashMap<String, Vec<agent::Model>>,
  held: HashMap<String, (oneshot::Sender<()>, oneshot::Receiver<()>)>,
  scenes: HashMap<String, VecDeque<(String, Scene)>>,
  given: Vec<Given>,
}

struct Player {
  account: String,
  name: String,
  cast: Cast,
}

impl Cast {
  pub fn unreachable(&self, account: &str) {
    self.0.lock().unwrap().unreachable = Some(account.into());
  }

  pub fn refuse_once(&self, account: &str, error: AgentError) {
    self.0.lock().unwrap().refused.insert(account.into(), error);
  }

  /// As at an API, whose list of models is also what tells how the account stands.
  pub fn cannot_read_models(&self, account: &str, why: fn() -> AgentError) {
    self.0.lock().unwrap().unread.insert(account.into(), why);
  }

  pub fn sign_out(&self, account: &str) {
    self.0.lock().unwrap().signed_out = Some(account.into());
  }

  /// With a balance that is enough, so that each look at the account takes back a limit without an end.
  pub fn tells_balance(&self, account: &str) {
    self.0.lock().unwrap().tells_balance = Some(account.into());
  }

  pub fn hold_next_list(&self, account: &str) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
    let (asks, asked) = oneshot::channel();
    let (release, released) = oneshot::channel();
    self.0.lock().unwrap().held.insert(account.into(), (asks, released));
    (asked, release)
  }

  pub fn lists(&self, account: &str, models: Vec<agent::Model>) {
    self.0.lock().unwrap().models.insert(account.into(), models);
  }

  pub fn plays(&self, account: &str, scene: Scene) {
    self.plays_for(account, "", scene);
  }

  /// Of several that begin at the same time nobody knows which is the first.
  pub fn plays_for(&self, account: &str, task: &str, scene: Scene) {
    let mut script = self.0.lock().unwrap();
    let scenes = script.scenes.entry(account.into()).or_default();
    scenes.push_back((task.into(), scene));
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

impl Player {
  fn unread(&self) -> Option<AgentError> {
    self.cast.0.lock().unwrap().unread.get(&self.account).map(|why| why())
  }

  fn connected(&self) -> Result<(), AgentError> {
    if self.cast.0.lock().unwrap().unreachable.as_ref() == Some(&self.account) {
      return Err(AgentError::Failed(simpleharness_link::told!(
        "chat_api.not_reached",
        name = &self.name,
        address = "http://127.0.0.1/private",
        why = "private diagnostic"
      )));
    }
    Ok(())
  }
}

impl Agent for Player {
  fn takes_messages(&self) -> bool {
    true
  }

  fn standing_knows_the_balance(&self) -> bool {
    self.cast.0.lock().unwrap().tells_balance.as_ref() == Some(&self.account)
  }

  fn source_of_usage(&self) -> Source {
    Source::Program
  }

  fn usage(&self) -> BoxFuture<'_, Result<Option<Quota>, AgentError>> {
    let used = self.cast.0.lock().unwrap().used.get(&self.account).cloned();
    Box::pin(async { Ok(used) })
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async {
      if let Some(error) = self.cast.0.lock().unwrap().refused.remove(&self.account) {
        return Err(error);
      }
      if self.cast.0.lock().unwrap().signed_out.as_ref() == Some(&self.account) {
        return Err(AgentError::SignedOut {
          agent: "Codex",
          command: "codex login",
        });
      }
      self.connected()?;
      match self.unread() {
        Some(AgentError::ModelsUnsaid { .. }) | None => Ok(Standing::default()),
        Some(why) => Err(why),
      }
    })
  }

  fn models(&self) -> BoxFuture<'_, Result<Vec<agent::Model>, AgentError>> {
    Box::pin(async {
      self.connected()?;
      if let Some(why) = self.unread() {
        return Err(why);
      }
      let held = self.cast.0.lock().unwrap().held.remove(&self.account);
      if let Some((asks, released)) = held {
        asks.send(()).unwrap();
        let _ = released.await;
      }
      Ok(
        self
          .cast
          .0
          .lock()
          .unwrap()
          .models
          .get(&self.account)
          .cloned()
          .unwrap_or_default(),
      )
    })
  }

  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    if let Err(why) = self.connected() {
      return Box::pin(async { Err(why) });
    }
    let mut script = self.cast.0.lock().unwrap();
    script.given.push(Given {
      account: self.account.clone(),
      workspace: turn.workspace.clone(),
      prompt: turn.prompt.clone(),
      instructions: turn.instructions.clone(),
      model: turn.model.clone(),
      effort: turn.effort.clone(),
      session: turn.session.clone(),
    });
    let scenes = script.scenes.entry(self.account.clone()).or_default();
    let next = scenes.iter().position(|(task, _)| turn.prompt.contains(task));
    let scene = next.and_then(|next| scenes.remove(next)).map(|(_, scene)| scene);
    let work = scene.expect("a scene for this turn")(Stage {
      name: self.name.clone(),
      turn,
      steps,
      calls: AtomicU32::new(1),
    });
    Box::pin(async { work.await.map(|()| Ran::default()) })
  }

  fn search<'a>(&'a self, query: &'a Query) -> BoxFuture<'a, Result<Found, SearchError>> {
    let hit = Hit {
      title: format!("{} for {}", query.words, self.account),
      address: "https://ferries.example/".into(),
      piece: String::new(),
    };
    Box::pin(async {
      Ok(Found {
        hits: vec![hit],
        said: String::new(),
      })
    })
  }

  fn tool_name(&self, tool: &str) -> String {
    match &*self.account {
      CLAUDE => format!("mcp__harness__{tool}"),
      _ => tool.into(),
    }
  }

  fn keeps_what_was_cut_off(&self) -> bool {
    self.account != CLAUDE
  }

  fn sight(&self, model: Option<&str>) -> Option<Largest> {
    (model != Some(BLIND)).then_some(LARGEST)
  }
}

struct AtLimit(Option<SystemTime>, Option<&'static str>);

impl Agent for AtLimit {
  fn run(&self, _: Turn, _: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    unreachable!("it is only asked how it stands")
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    let error = AgentError::AtLimit {
      agent: "Claude Code".into(),
      model: self.1.map(|name| UsedUpModel {
        name: name.into(),
        ran_as: None,
      }),
      until: self.0,
    };
    Box::pin(async { Err(error) })
  }
}

const UNSIGNED: &str = "app/Unsigned.exe";

pub struct Office {
  pub parts: Arc<Parts>,
  pub cast: Cast,
  pub keys: Arc<MemoryKeys>,
  pub project: String,
  pub clock: Arc<Played>,
  pub drawn: Drawn,
  folder: TempDir,
}

impl Office {
  pub async fn new(files: &[(&str, &str)]) -> Self {
    let cast = Cast::default();
    Self::with(Arc::new(cast.clone()), cast, files).await
  }

  pub async fn with_unsigned_app() -> Self {
    Self::new(&[(UNSIGNED, "first")]).await
  }

  pub async fn with(agents: Arc<dyn Agents>, cast: Cast, files: &[(&str, &str)]) -> Self {
    let folder = tempfile::tempdir().unwrap();
    let path = |path: &str| folder.path().join(path);
    fs::create_dir(path("app")).unwrap();
    fs::create_dir(path("data")).unwrap();
    for (file, text) in files {
      fs::create_dir_all(path(file).parent().unwrap()).unwrap();
      fs::write(path(file), text).unwrap();
    }
    Self::on(folder, agents, cast, Arc::default(), Played::anywhere()).await
  }

  /// Every room of it has to be gone before.
  pub async fn restart(self) -> Self {
    let agents = self.parts.agents.clone();
    drop(self.parts);
    Self::on(self.folder, agents, self.cast, self.keys, self.clock).await
  }

  async fn on(folder: TempDir, agents: Arc<dyn Agents>, cast: Cast, keys: Arc<MemoryKeys>, clock: Arc<Played>) -> Self {
    let path = |path: &str| folder.path().join(path);
    let store = Arc::new(Store::open(&path("a.db")).unwrap());
    let settings = SettingsStore::open(store.clone(), keys.clone(), folder.path());
    let settings = Arc::new(settings.await.unwrap());
    let app = path("app").to_str().unwrap().to_owned();
    let known = settings.now().projects.first().map(|project| project.folder.clone());
    let project = match known {
      Some(project) => project,
      None => settings.change(Change::AddProject(app)).await.unwrap().unwrap(),
    };
    let options = Options {
      program: Some(path("no browser.exe")),
      ..Options::default()
    };
    let limits = Arc::new(Limits::open(store.clone(), settings.clone()).await.unwrap());
    let usage = Usage::open(
      store.clone(),
      settings.clone(),
      agents.clone(),
      limits.clone(),
      NOT_TWICE_WITHIN,
    );
    let usage = Arc::new(usage.await.unwrap());
    let chats = Arc::new(Chats::open_with(store.clone(), clock.clone()).await.unwrap());
    let drawn = Drawn::in_folder(folder.path());
    let means = {
      let mut hands = made_up(SCRIPTS);
      let on_disk = path(UNSIGNED).exists();
      if on_disk {
        // The folder for what is temporary lies behind a link on a Mac.
        let file = if cfg!(target_os = "macos") {
          path(UNSIGNED).canonicalize().unwrap()
        } else {
          path(UNSIGNED)
        };
        let unsigned = format!("unsigned:{}", file.display());
        hands.arguments.push(unsigned.into());
      }
      Means {
        simulated_apps: !on_disk,
        hands,
        screen: drawn.start(),
        ..Means::default()
      }
    };
    let (computer, _) = Computer::new(means, chats.clone(), settings.clone());
    let searching = Searching::new(settings.clone(), agents.clone(), limits.clone(), usage.clone());
    let parts = Parts {
      limits,
      usage,
      worktrees: Arc::new(Worktrees::new(store.clone(), folder.path().join("data"), None)),
      chats,
      servers: Arc::new(Servers::with_count(keys.clone(), settings.count_of_tokens())),
      settings,
      agents,
      browser: Browser::with(options),
      pages: Arc::default(),
      search: Arc::new(WebSearch::new(Arc::new(searching))),
      data: OwnData::new(folder.path().join("data"), Vec::new()),
      logs: path("logs"),
      home: Some(path("home")),
      outputs: Outputs::default(),
      lists: Default::default(),
      models: Default::default(),
      trust: Arc::new(Trust::new(store.clone())),
      clock: clock.clone(),
      rooms: Default::default(),
      computer,
    };
    Self {
      parts: Arc::new(parts),
      cast,
      keys,
      project,
      clock,
      drawn,
      folder,
    }
  }

  pub fn path(&self, path: &str) -> PathBuf {
    self.folder.path().join(either_slash(path))
  }

  pub fn database(&self) -> Connection {
    let database = Connection::open(self.path("a.db")).unwrap();
    database.busy_timeout(Duration::from_secs(10)).unwrap();
    database
  }

  pub fn shown(&self, path: &str) -> String {
    let path = self.path(path).canonicalize().unwrap();
    path.to_str().unwrap().trim_start_matches(r"\\?\").into()
  }

  pub async fn room(&self, mode: Mode) -> Arc<Room> {
    let chat = self.parts.chats.begin(&self.project, mode).await.unwrap();
    self.open(chat.id()).await
  }

  pub async fn open(&self, chat: ChatId) -> Arc<Room> {
    let given_up = CancellationToken::new();
    in_time(Room::open(self.parts.clone(), chat, &given_up)).await.unwrap()
  }

  pub async fn reaches_limit(&self, account: &str, model: Option<&'static str>, until: impl Into<Option<SystemTime>>) {
    let agent = self
      .parts
      .limits
      .watched(account, Arc::new(AtLimit(until.into(), model)));
    agent.standing().await.unwrap_err();
  }

  pub async fn shows_usage(&self, account: &str, quota: Quota) {
    self.cast.0.lock().unwrap().used.insert(account.into(), quota);
    let mut usage = self.parts.usage.follow();
    self.parts.usage.ask(account, true);
    let is_said = |own: &AccountUsage| own.account == account && own.said.is_some();
    in_time(usage.wait_for(|all| all.iter().any(is_said))).await.unwrap();
  }

  pub async fn change(&self, change: Change) {
    self.parts.settings.change(change).await.unwrap();
  }

  pub fn set(&self) -> Project {
    self.parts.settings.now().project(&self.project).unwrap().clone()
  }

  pub fn log(&self, chat: ChatId) -> Vec<Record> {
    let log = fs::read_to_string(self.path(&format!("logs/{chat}.jsonl"))).unwrap();
    log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
  }

  pub async fn connects(&self, server: simpleharness_core::mcp::Server) {
    self.parts.servers.set(vec![server]);
    let mut states = self.parts.servers.states();
    let ready = states.wait_for(|states| matches!(states[0].state, ServerState::Ready { .. }));
    in_time(ready).await.unwrap();
  }
}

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
    command: None,
    device: None,
  }
}

pub struct Screen {
  chat: Arc<Chat>,
  watch: Watch,
  next: VecDeque<(u64, What)>,
  untold: Vec<Untold>,
}

impl Screen {
  pub fn of(room: &Arc<Room>) -> Self {
    Self {
      watch: room.chat().watch(0),
      chat: room.chat().clone(),
      next: VecDeque::new(),
      untold: Vec::new(),
    }
  }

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
      self.hear_of_what_waits().await;
    }
  }

  async fn hear_of_what_waits(&mut self) -> Option<Vec<Waiting>> {
    let (entries, waiting) = match in_time(self.watch.next()).await.unwrap() {
      Next::Entries(entries) => (entries, None),
      Next::Waiting {
        entries,
        waiting,
        untold,
        ..
      } => {
        self.untold = untold;
        (entries, Some(waiting))
      }
      Next::Back(_) => panic!("nothing was lost"),
    };
    let entries = entries.into_iter().map(|entry| (entry.number, entry.what));
    self.next.extend(entries);
    waiting
  }

  pub async fn untold(&mut self, wanted: impl Fn(&Untold) -> bool) -> Vec<Untold> {
    while !self.untold.iter().any(&wanted) {
      self.hear_of_what_waits().await;
    }
    self.untold.clone()
  }

  pub async fn waiting(&mut self) -> Vec<Waiting> {
    loop {
      if let Some(waiting) = self.hear_of_what_waits().await.filter(|waiting| !waiting.is_empty()) {
        return waiting;
      }
    }
  }

  pub async fn done(&mut self) -> Vec<What> {
    let seen = self.until(|what| matches!(what, What::Ended(_))).await;
    let seen: Vec<_> = seen.into_iter().map(|(_, what)| what).collect();
    assert_eq!(seen.last(), Some(&What::Ended(Ended::Done)), "{seen:#?}");
    seen
  }

  pub async fn say(&mut self, room: &Room, text: &str, account: &str) -> Vec<What> {
    room
      .say(message(text), &with(account), None, &CancellationToken::new())
      .await
      .unwrap();
    self.done().await
  }

  pub async fn begun(&mut self) -> Begun {
    let seen = self.until(|what| matches!(what, What::Begun(_))).await;
    match seen.into_iter().last() {
      Some((_, What::Begun(by))) => by,
      other => panic!("{other:?}"),
    }
  }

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

  pub async fn allow(&mut self, picks: impl Fn(&Offer) -> bool) {
    let (number, approval) = self.approval().await;
    let decision = Decision::Allow {
      offer: approval.offers.iter().position(picks),
    };
    self.chat.answer(number, Reply::Decision(decision)).unwrap();
  }
}
