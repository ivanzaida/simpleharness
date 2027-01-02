use std::collections::{HashMap, VecDeque};
use std::env;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, join_all};
use rusqlite::{Connection, TransactionBehavior};
use serde_json::json;
use simpleharness_core::agent::{Agent, AgentError, Ran, Steps, Turn};
use simpleharness_core::conversation::{Answerer, Chat, ChatError, Chats, ListNews, ListWatch, Watch};
use simpleharness_core::event::{Ended, Failure, FailureKind, Step};
use simpleharness_core::question::{Choice, ChoiceOption, Picked, Questions, Who};
use simpleharness_core::store::Store;
use simpleharness_core::tools::approval::{Decision, Grant, Mode, Need, Request};
use simpleharness_core::tools::{Image, ToolAnswer, ToolCall};
use simpleharness_link::approval as shown;
use simpleharness_link::chat::{Begun, ChatId, Entry, Listed, Message, Next, Now, Outcome, Question, Reply, What};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Helped, HelperNews};
use tempfile::TempDir;
use tokio::sync::oneshot;
use tokio::time::timeout;

use crate::support::{NoCommands, NoTools};

mod back;
mod by_itself;
mod compacting;
mod copy;
mod each;
mod in_page;
mod instead;
mod later;
mod long;
mod meanwhile;
mod memory;
mod picked;
mod shortened;
mod suggesting;
mod together;
mod told;
mod waiting;
mod without_secrets;
mod woken;

const PROJECT: &str = r"C:\code\app";

type Work = BoxFuture<'static, Result<(), AgentError>>;
type Part = Box<dyn FnOnce(Steps) -> Work + Send>;

struct Script {
  parts: Mutex<VecDeque<Part>>,
  turns: Mutex<Vec<Turn>>,
  forgets: bool,
  takes: bool,
}

impl Script {
  fn new(parts: impl IntoIterator<Item = Part>) -> Arc<Self> {
    Self::with(parts, false, false)
  }

  fn forgetful(parts: impl IntoIterator<Item = Part>) -> Arc<Self> {
    Self::with(parts, true, false)
  }

  fn taking(parts: impl IntoIterator<Item = Part>) -> Arc<Self> {
    Self::with(parts, false, true)
  }

  fn with(parts: impl IntoIterator<Item = Part>, forgets: bool, takes: bool) -> Arc<Self> {
    Arc::new(Self {
      parts: Mutex::new(parts.into_iter().collect()),
      turns: Mutex::default(),
      forgets,
      takes,
    })
  }

  fn turns(&self) -> Vec<Turn> {
    self.turns.lock().unwrap().clone()
  }

  fn prompts(&self) -> Vec<String> {
    self.turns().into_iter().map(|turn| turn.prompt).collect()
  }

  fn sessions(&self) -> Vec<Option<String>> {
    self.turns().into_iter().map(|turn| turn.session).collect()
  }
}

impl Agent for Script {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    self.turns.lock().unwrap().push(turn);
    let part = self.parts.lock().unwrap().pop_front().expect("the script is over");
    let work = part(steps);
    Box::pin(async { work.await.map(|()| Ran::default()) })
  }

  fn takes_messages(&self) -> bool {
    self.takes
  }

  fn keeps_what_was_cut_off(&self) -> bool {
    !self.forgets
  }
}

fn part<W>(work: impl FnOnce(Steps) -> W + Send + 'static) -> Part
where
  W: Future<Output = Result<(), AgentError>> + Send + 'static,
{
  Box::new(|steps| Box::pin(work(steps)))
}

fn does(all: Vec<Step>) -> Part {
  part(async move |steps: Steps| {
    for step in all {
      steps.send(step).await;
    }
    Ok(())
  })
}

fn fails(all: Vec<Step>, error: AgentError) -> Part {
  part(async move |steps: Steps| {
    for step in all {
      steps.send(step).await;
    }
    Err(error)
  })
}

fn hangs(all: Vec<Step>) -> Part {
  part(async move |steps: Steps| {
    for step in all {
      steps.send(step).await;
    }
    std::future::pending().await
  })
}

fn text(text: &str) -> Step {
  Step::Text(text.into())
}

fn session(name: &str) -> Step {
  Step::Session(name.into())
}

fn call(id: &str, tool: &str, path: &str) -> Step {
  Step::ToolCall(ToolCall {
    id: id.into(),
    tool: tool.into(),
    arguments: json!({"path": path}),
  })
}

fn result(id: &str, answer: ToolAnswer) -> Step {
  Step::ToolResult { id: id.into(), answer }
}

fn by(name: &str, agent: &Arc<Script>) -> Answerer {
  Answerer {
    agent: agent.clone(),
    name: name.into(),
    account: "main".into(),
    model: None,
    effort: None,
    instructions: String::new(),
    workspace: PathBuf::new(),
    tools: Arc::new(NoTools),
    commands: Arc::new(NoCommands),
    around: Arc::new(()),
  }
}

fn message(text: &str) -> Message {
  Message {
    text: text.into(),
    images: Vec::new(),
    command: None,
    device: None,
  }
}

fn image(bytes: &[u8]) -> Image {
  Image {
    media_type: "image/png".into(),
    bytes: bytes.into(),
  }
}

fn with_image(image: Image) -> ToolAnswer {
  ToolAnswer {
    images: vec![image],
    ..ToolAnswer::ok("a picture")
  }
}

struct Runner {
  store: Arc<Store>,
  chats: Chats,
  folder: TempDir,
}

impl Runner {
  async fn new() -> Self {
    Self::on(tempfile::tempdir().unwrap()).await
  }

  async fn on(folder: TempDir) -> Self {
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let chats = Chats::open(store.clone()).await.unwrap();
    Self { store, chats, folder }
  }

  async fn chat(&self) -> Arc<Chat> {
    self.chats.begin(PROJECT, Mode::Write).await.unwrap()
  }

  fn look(&self) -> Connection {
    Connection::open(self.folder.path().join("a.db")).unwrap()
  }

  async fn is_quiet(&self) {
    let quiet = async {
      while !self.chats.working().is_empty() {
        tokio::task::yield_now().await;
      }
    };
    in_time(quiet).await;
  }

  async fn restart(self) -> Self {
    self.is_quiet().await;
    self.crash().await
  }

  async fn has_saved(&self, words: &str) {
    let look = self.look();
    let find = "SELECT count(*) FROM chat_entries WHERE instr(entry, ?) > 0";
    let count = || -> u32 { look.query_row(find, [words], |row| row.get(0)).unwrap() };
    let saved = async {
      while count() == 0 {
        tokio::task::yield_now().await;
      }
    };
    in_time(saved).await;
  }

  fn last_saved(&self, chat: &Chat) -> Entry {
    let find = "SELECT entry FROM chat_entries WHERE chat = ? ORDER BY number DESC LIMIT 1";
    let last: String = self
      .look()
      .query_row(find, [chat.id() as i64], |row| row.get(0))
      .unwrap();
    serde_json::from_str(&last).unwrap()
  }

  fn refuse(&self, words: &str) {
    let trigger = format!(
      "CREATE TRIGGER full BEFORE INSERT ON chat_entries WHEN instr(NEW.entry, '{words}') > 0
       BEGIN SELECT RAISE(ABORT, 'the disk is full'); END"
    );
    self.look().execute_batch(&trigger).unwrap();
  }

  fn take_all_again(&self) {
    self.look().execute_batch("DROP TRIGGER full").unwrap();
  }

  /// It waits until nobody else has the store, so no chat may be held any more.
  async fn crash(self) -> Self {
    let Self { store, chats, folder } = self;
    drop(chats);
    let alone = async {
      while Arc::strong_count(&store) > 1 {
        tokio::task::yield_now().await;
      }
    };
    in_time(alone).await;
    drop(store);
    Self::on(folder).await
  }
}

async fn in_time<T>(work: impl Future<Output = T>) -> T {
  timeout(Duration::from_secs(30), work).await.expect("in time")
}

async fn next(watch: &mut Watch) -> Vec<Entry> {
  loop {
    match in_time(watch.next()).await.unwrap() {
      Next::Waiting { entries, .. } if entries.is_empty() => {}
      Next::Entries(entries) | Next::Waiting { entries, .. } => return entries,
      Next::Back(number) => panic!("everything after {number} was lost"),
    }
  }
}

/// Each watch says once what waits, also that it is nothing.
fn says_no_more(watch: &mut Watch) -> bool {
  loop {
    match watch.next().now_or_never() {
      Some(Ok(Next::Waiting { entries, .. })) if entries.is_empty() => {}
      said => return said.is_none(),
    }
  }
}

async fn back(watch: &mut Watch) -> u64 {
  loop {
    match in_time(watch.next()).await.unwrap() {
      Next::Waiting { entries, .. } if entries.is_empty() => {}
      Next::Entries(entries) | Next::Waiting { entries, .. } => panic!("nothing was lost, but there is {entries:?}"),
      Next::Back(number) => return number,
    }
  }
}

async fn to_the_end(watch: &mut Watch) -> Vec<Entry> {
  let mut entries = Vec::new();
  while !matches!(
    entries.last(),
    Some(Entry {
      what: What::Ended(_),
      ..
    })
  ) {
    entries.extend(next(watch).await);
  }
  entries
}

async fn up_to(watch: &mut Watch, wanted: impl Fn(&What) -> bool) -> Vec<Entry> {
  let mut entries = Vec::new();
  while !entries.iter().any(|entry: &Entry| wanted(&entry.what)) {
    entries.extend(next(watch).await);
  }
  entries
}

struct Window {
  chat: Arc<Chat>,
  watch: Watch,
  last: u64,
}

impl Window {
  fn new(chat: Arc<Chat>, last: u64) -> Self {
    let watch = chat.watch(last);
    Self { chat, watch, last }
  }

  async fn ask(&mut self, words: &str, by: Answerer) -> Vec<Entry> {
    self.say(message(words), by).await
  }

  async fn say(&mut self, message: Message, by: Answerer) -> Vec<Entry> {
    self.chat.say(message, by).await.unwrap();
    self.see().await
  }

  async fn again(&mut self, by: Answerer) -> Vec<Entry> {
    self.chat.try_again(by).await.unwrap();
    self.see().await
  }

  async fn see(&mut self) -> Vec<Entry> {
    let entries = to_the_end(&mut self.watch).await;
    self.last = entries.last().unwrap().number;
    entries
  }
}

fn story(entries: &[Entry]) -> Vec<What> {
  let mut story: Vec<What> = Vec::new();
  for entry in entries {
    match (story.last_mut(), &entry.what) {
      (Some(What::Step(Step::Text(text))), What::Step(Step::Text(more))) => text.push_str(more),
      (
        Some(What::Helped(Helped {
          what: HelperNews::Step(Step::Text(text)),
          ..
        })),
        What::Helped(Helped {
          what: HelperNews::Step(Step::Text(more)),
          ..
        }),
      ) => text.push_str(more),
      (_, what) => story.push(what.clone()),
    }
  }
  story
}

fn assert_numbers_grow(entries: &[Entry]) {
  assert!(entries.is_sorted_by(|one, next| one.number < next.number));
}

fn begun(agent: &str) -> What {
  What::Begun(Begun {
    agent: agent.into(),
    account: "main".into(),
    model: None,
    effort: None,
  })
}

fn milliseconds() -> u128 {
  let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
  now.unwrap().as_millis()
}

fn clock_moves_on() {
  let now = milliseconds();
  while milliseconds() == now {
    std::hint::spin_loop();
  }
}

#[tokio::test]
async fn conversation_chats_are_listed_renamed_put_away_and_deleted() {
  let runner = Runner::new().await;
  let chats = &runner.chats;
  let mut first = Window::new(runner.chat().await, 0);
  let second = runner.chat().await;
  chats.begin(r"C:\code\app-old", Mode::Write).await.unwrap();
  clock_moves_on();
  let agent = Script::new([does(vec![]), does(vec![])]);
  first.ask("\nFix the login\nIt is broken.", by("Codex", &agent)).await;
  let id = first.chat.id();

  let listed = chats.list(PROJECT).await.unwrap();
  let titles: Vec<_> = listed.iter().map(|chat| (chat.id, chat.title.as_str())).collect();
  assert_eq!(titles, [(id, "Fix the login"), (second.id(), "")]);
  assert!(listed[0].changed > listed[0].begun);
  assert_eq!(listed[0].project, PROJECT);

  chats.rename(id, " Login ").await.unwrap();
  chats.put_away(id, true).await.unwrap();
  first.ask("And the logout.", by("Codex", &agent)).await;
  let listed = chats.list(PROJECT).await.unwrap();
  assert_eq!((listed[0].title.as_str(), listed[0].put_away), ("Login", true));
  chats.put_away(id, false).await.unwrap();
  assert!(!chats.list(PROJECT).await.unwrap()[0].put_away);

  // It has to be the last one, for by itself SQLite would give only the highest number again.
  let old = chats.list(r"C:\code\app-old").await.unwrap()[0].id;
  chats.delete(old).await.unwrap();
  assert!(chats.list(r"C:\code\app-old").await.unwrap().is_empty());
  assert!(runner.chat().await.id() > old);
  for gone in [old, 1000] {
    assert!(matches!(chats.chat(gone).await, Err(ChatError::Gone)));
    assert!(matches!(chats.rename(gone, "a").await, Err(ChatError::Gone)));
    assert!(matches!(chats.put_away(gone, true).await, Err(ChatError::Gone)));
    assert!(matches!(chats.mode(gone).await, Err(ChatError::Gone)));
    assert!(matches!(chats.set_mode(gone, Mode::Read).await, Err(ChatError::Gone)));
    assert!(matches!(chats.delete(gone).await, Err(ChatError::Gone)));
  }
}

#[tokio::test]
async fn conversation_title_is_one_line_from_the_first_words() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  let title = async || runner.chats.listed(id).await.unwrap().title;
  let agent = Script::new([(); 3].map(|()| does(vec![])));
  let picture = |text: &str| Message {
    text: text.into(),
    images: vec![image(b"png")],
    command: None,
    device: None,
  };
  for text in ["", "\u{200b}\n"] {
    window.say(picture(text), by("Codex", &agent)).await;
    assert_eq!(title().await, "");
  }
  window
    .ask("\nOpen\tit\u{202e}:\u{a0} gpj.exe\nNow.", by("Codex", &agent))
    .await;
  runner.is_quiet().await;
  assert_eq!(title().await, "Open it: gpj.exe");

  let given = "\r\nFares\u{2028}of the\u{200d}\n\n\u{2066}ferry\u{2069} ";
  runner.chats.rename(id, given).await.unwrap();
  assert_eq!(title().await, "Fares of the ferry");
  runner.chats.rename(id, &"ü ".repeat(300)).await.unwrap();
  assert_eq!(title().await, "ü ".repeat(100).trim_end());

  for whole in [
    "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
    "\u{645}\u{6cc}\u{200c}\u{62e}\u{648}\u{627}\u{647}\u{645}",
    "\u{2764}\u{fe0f}",
  ] {
    runner.chats.rename(id, whole).await.unwrap();
    assert_eq!(title().await, whole);
  }

  runner.chats.rename(id, "Ferry").await.unwrap();
  for nothing in ["", "  ", "\u{200b}", "\u{2800}"] {
    runner.chats.rename(id, nothing).await.unwrap();
    assert_eq!(title().await, "Ferry");
  }
  let nobody = runner.chats.rename(id + 1, "").await;
  assert!(matches!(nobody, Err(ChatError::Gone)));
}

#[tokio::test]
async fn conversation_that_is_deleted_ends_its_agent_and_leaves_nothing() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let agent = Script::new([hangs(vec![
    text("I look."),
    result("1", with_image(image(b"png"))),
    session("a"),
  ])]);
  let mut watch = chat.watch(0);
  chat.say(message("Fix it."), by("Codex", &agent)).await.unwrap();
  up_to(&mut watch, |what| matches!(what, What::Step(Step::Session(_)))).await;
  assert_eq!(runner.chats.working().len(), 1);

  in_time(runner.chats.delete(chat.id())).await.unwrap();
  assert!(runner.chats.working().is_empty());
  assert!(matches!(in_time(watch.next()).await, Err(ChatError::Gone)));
  let refused = chat.say(message("Hello?"), by("Codex", &agent)).await;
  assert!(matches!(refused, Err(ChatError::Gone)));
  for table in ["chats", "chat_entries", "chat_pictures", "chat_sessions"] {
    let count = format!("SELECT count(*) FROM {table}");
    let left: u32 = runner.look().query_row(&count, [], |row| row.get(0)).unwrap();
    assert_eq!(left, 0, "{table}");
  }
}

#[tokio::test]
async fn conversation_is_a_list_that_can_be_followed_from_any_point() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let steps = vec![
    session("a"),
    text("Grü"),
    text(""),
    text("ße"),
    call("1", "read_file", "a.rs"),
    result("1", ToolAnswer::ok("fn main() {}")),
    text("It is"),
    text(" fine."),
  ];
  let mut watch = chat.watch(0);
  let agent = by("Codex", &Script::new([does(steps)]));
  chat.say(message("Look."), agent.clone()).await.unwrap();
  let live = to_the_end(&mut watch).await;
  let whole = [
    What::Said("Look.".into()),
    begun("Codex"),
    What::Step(session("a")),
    What::Step(text("Grüße")),
    What::Step(call("1", "read_file", "a.rs")),
    What::Step(result("1", ToolAnswer::ok("fn main() {}"))),
    What::Step(text("It is fine.")),
    What::Ended(Ended::Done),
  ];
  assert_eq!(story(&live), whole);
  assert_numbers_grow(&live);

  let id = chat.id();
  drop((chat, watch, agent));
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  for seen in 0..live.len() {
    let after = seen.checked_sub(1).map_or(0, |last| live[last].number);
    let mut all = live[..seen].to_vec();
    all.extend(to_the_end(&mut chat.watch(after)).await);
    assert_eq!(story(&all), whole, "after {seen}");
    assert_numbers_grow(&all);
  }
  let last = live.last().unwrap().number;
  for made_up in [last + 1, u64::MAX] {
    assert_eq!(back(&mut chat.watch(made_up)).await, last);
  }
}

#[tokio::test]
async fn conversation_keeps_a_picture_once_and_beside_the_list() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let (cat, dog) = (image(b"a cat, really"), image(b"a dog, really"));
  let helped = HelperNews::Step(result("1", with_image(dog.clone())));
  let news = chat.helped();
  let agent = Script::new([part({
    let cat = cat.clone();
    async move |steps: Steps| {
      steps.send(result("1", with_image(cat))).await;
      let helped = Helped {
        helper: 1,
        what: helped,
      };
      news.send(helped).await.unwrap();
      Ok(())
    }
  })]);
  let said = Message {
    text: "What is it?".into(),
    images: vec![cat.clone(), dog.clone()],
    command: None,
    device: None,
  };
  let mut watch = chat.watch(0);
  chat.say(said, by("Codex", &agent)).await.unwrap();
  let entries = to_the_end(&mut watch).await;
  assert_eq!(agent.turns()[0].images, [cat.clone(), dog.clone()]);

  let pictures: Vec<_> = entries
    .iter()
    .filter(|entry| !entry.pictures.is_empty())
    .map(|entry| (&entry.what, entry.pictures.clone()))
    .collect();
  let [(What::Said(_), said), (tool, shown), (helper, shown_to_helper)] = &pictures[..] else {
    panic!("{pictures:?}")
  };
  assert_eq!(**tool, What::Step(result("1", ToolAnswer::ok("a picture"))));
  assert!(matches!(helper, What::Helped(_)));
  assert_eq!([&shown[0], &shown_to_helper[0]], [&said[0], &said[1]]);
  assert_eq!(chat.picture(&said[0].name).await.unwrap(), Some(cat));
  assert_eq!(chat.picture("another").await.unwrap(), None);

  runner.is_quiet().await;
  let count = |sql: &str| -> u32 { runner.look().query_row(sql, [], |row| row.get(0)).unwrap() };
  assert_eq!(count("SELECT count(*) FROM chat_pictures"), 2);
  // `YSBjYXQs` is what the cat begins with in base64.
  assert_eq!(
    count("SELECT count(*) FROM chat_entries WHERE entry LIKE '%YSBjYXQs%'"),
    0
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn thought_survives_a_restart_apart_from_the_reply() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let thought = Step::Thought("Private preview.".into());
  let agent = by("Codex", &Script::new([does(vec![thought.clone(), text("Reply.")])]));
  chat.say_at(message("Go."), agent, Some(4567), None).await.unwrap();
  let live = to_the_end(&mut chat.watch(0)).await;
  assert_eq!(live[1].thinking_since, Some(4567));
  let id = chat.id();
  drop(chat);
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let saved = to_the_end(&mut chat.watch(0)).await;
  assert_eq!(story(&saved), story(&live));
  assert_eq!(saved[1].thinking_since, Some(4567));
  assert_eq!(
    story(&saved)[2..],
    [
      What::Step(thought),
      What::Step(text("Reply.")),
      What::Ended(Ended::Done)
    ]
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn conversation_waits_for_no_window_and_every_window_gets_all() {
  const PIECES: usize = 5000;
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let pieces: Vec<_> = (0..PIECES).map(|number| text(&format!("{number} "))).collect();
  let expected: String = (0..PIECES).map(|number| format!("{number} ")).collect();
  let agent = by("Codex", &Script::new([does(pieces)]));

  let _asleep = chat.watch(0);
  let watching = (0..8).map(|watcher| {
    let mut watch = chat.watch(0);
    tokio::spawn(async move {
      let mut entries = Vec::new();
      while !matches!(
        entries.last(),
        Some(Entry {
          what: What::Ended(_),
          ..
        })
      ) {
        entries.extend(next(&mut watch).await);
        if watcher == 0 {
          tokio::time::sleep(Duration::from_millis(30)).await;
        }
      }
      entries
    })
  });
  let watching: Vec<_> = watching.collect();
  chat.say(message("Count."), agent).await.unwrap();
  for entries in join_all(watching).await {
    let entries = entries.unwrap();
    assert_numbers_grow(&entries);
    let story = story(&entries);
    assert_eq!(
      story[2..],
      [What::Step(Step::Text(expected.clone())), What::Ended(Ended::Done)]
    );
  }
  runner.is_quiet().await;
  let rows: i64 = runner
    .look()
    .query_row("SELECT count(*) FROM chat_entries", [], |row| row.get(0))
    .unwrap();
  assert!(rows < PIECES as i64 / 10, "{rows} rows");
}

#[tokio::test(flavor = "multi_thread")]
async fn conversation_of_ten_chats_at_once_stays_whole() {
  const TURNS: usize = 3;
  const PIECES: usize = 1000;
  let runner = Runner::new().await;
  let piece = |chat: usize, turn: usize, number: usize| match number % 10 {
    9 => result("1", ToolAnswer::ok(format!("answer {number}"))),
    8 => call("1", "read_file", &format!("{number}.rs")),
    _ => text(&format!("{chat}.{turn}.{number} ")),
  };
  let work = (0..10).map(|number| {
    let chats = &runner.chats;
    async move {
      let chat = chats.begin(PROJECT, Mode::Write).await.unwrap();
      let parts = (0..TURNS).map(|turn| does((0..PIECES).map(|index| piece(number, turn, index)).collect()));
      let agent = by("Codex", &Script::new(parts));
      let mut watch = chat.watch(0);
      let mut entries = Vec::new();
      for _ in 0..TURNS {
        chat.say(message("Go on."), agent.clone()).await.unwrap();
        entries.extend(to_the_end(&mut watch).await);
      }
      let mut expected = Vec::new();
      for turn in 0..TURNS {
        expected.extend([What::Said("Go on.".into()), begun("Codex")]);
        expected.extend((0..PIECES).map(|index| What::Step(piece(number, turn, index))));
        expected.push(What::Ended(Ended::Done));
      }
      let at = 0;
      let pictures = Vec::new();
      let expected: Vec<_> = (1..)
        .zip(expected)
        .map(|(number, what)| Entry {
          thinking_since: None,
          number,
          at,
          what,
          pictures: pictures.clone(),
          planned_by: None,
          was_planned: false,
          command: None,
          device: None,
        })
        .collect();
      assert_eq!(story(&entries), story(&expected));
      (chat.id(), entries)
    }
  });
  let chats = join_all(work).await;
  let runner = runner.restart().await;
  for (id, live) in chats {
    let mut watch = runner.chats.chat(id).await.unwrap().watch(0);
    let mut saved = Vec::new();
    for _ in 0..TURNS {
      saved.extend(up_to(&mut watch, |what| matches!(what, What::Ended(_))).await);
      if saved.last().map(|entry| entry.number) == live.last().map(|entry| entry.number) {
        break;
      }
    }
    assert_eq!(story(&saved), story(&live));
  }
}

#[tokio::test]
async fn conversation_that_was_cut_off_is_ended_when_the_runner_starts_again() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let (last_words, hear) = oneshot::channel();
  let questions = chat.questions();
  let helped = chat.helped();
  let agent = Script::new([part(async move |steps: Steps| {
    let what = begins("Codex", "Test it.");
    helped.send(Helped { helper: 1, what }).await.unwrap();
    steps.send(session("a")).await;
    steps.send(call("1", "ask_user", "")).await;
    let _question = tokio::spawn(async move { questions.choose(&who(), vec![choice()]).await });
    hear.await.unwrap();
    steps.send(text("These are my last words.")).await;
    std::future::pending().await
  })]);
  let mut watch = chat.watch(0);
  chat.say(message("Fix it."), by("Claude Code", &agent)).await.unwrap();
  let mut seen = up_to(&mut watch, |what| matches!(what, What::Asked { .. })).await;
  let asked = seen
    .iter()
    .find(|entry| matches!(entry.what, What::Asked { .. }))
    .unwrap()
    .number;
  runner.has_saved(&format!(r#""number":{asked},"#)).await;
  runner.refuse("last words");
  last_words.send(()).unwrap();
  seen.extend(up_to(&mut watch, |what| matches!(what, What::Step(Step::Text(_)))).await);
  let id = chat.id();
  drop((watch, chat));

  let runner = runner.crash().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let mut watch = chat.watch(seen.last().unwrap().number);
  assert_eq!(back(&mut watch).await, asked);
  let missed = to_the_end(&mut watch).await;
  let helper = HelperNews::Ended(Ended::Interrupted);
  let ends = [
    What::Withdrawn { question: asked },
    What::Helped(Helped {
      helper: 1,
      what: helper,
    }),
    What::Ended(Ended::Interrupted),
  ];
  assert_eq!(story(&missed), ends);
  let whole = story(&to_the_end(&mut chat.watch(0)).await);
  assert_eq!(whole[whole.len() - 3..], ends);
  assert!(matches!(chat.answer(asked, Reply::Dropped), Err(ChatError::Answered)));

  let agent = Script::new([does(vec![text("Done.")])]);
  let mut window = Window::new(chat, missed.last().unwrap().number);
  assert_eq!(
    story(&window.again(by("Claude Code", &agent)).await)[0],
    begun("Claude Code")
  );
  drop((window, watch));
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let whole = up_to(&mut chat.watch(0), |what| matches!(what, What::Ended(Ended::Done))).await;
  let ends = whole.iter().filter(|entry| matches!(entry.what, What::Ended(_)));
  assert_eq!(ends.count(), 2);
}

#[tokio::test]
async fn conversation_that_was_cut_off_has_ended_when_it_was_last_heard_of() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let (questions, helped) = (chat.questions(), chat.helped());
  let agent = Script::new([part(async move |steps: Steps| {
    let news = [
      (1, begins("Codex", "Test it.")),
      (2, begins("DeepSeek", "Read it.")),
      (1, HelperNews::Step(call("1", "read_file", "a.rs"))),
    ];
    for (helper, what) in news {
      helped.send(Helped { helper, what }).await.unwrap();
    }
    steps.send(call("1", "ask_user", "")).await;
    let _question = tokio::spawn(async move { questions.choose(&who(), vec![choice()]).await });
    std::future::pending().await
  })]);
  chat.say(message("Fix it."), by("Claude Code", &agent)).await.unwrap();
  let is_asked = |what: &What| matches!(what, What::Asked { .. });
  let asked = up_to(&mut chat.watch(0), is_asked).await.last().unwrap().number;
  runner.has_saved(&format!(r#""number":{asked},"#)).await;
  let look = runner.look();
  let long_ago = "UPDATE chat_entries SET entry = json_set(entry, '$.at', number * 1000)";
  look.execute(long_ago, []).unwrap();
  let id = chat.id();
  drop((look, chat));

  let runner = runner.crash().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let whole = to_the_end(&mut chat.watch(0)).await;
  let of = |helper: u32| {
    let of = move |entry: &&Entry| matches!(&entry.what, What::Helped(helped) if helped.helper == helper);
    whole.iter().filter(of).map(|entry| entry.at).collect::<Vec<_>>()
  };
  let (first, second) = (of(1), of(2));
  assert!(first.is_sorted() && second[0] < first[1], "{first:?} {second:?}");
  assert_eq!(first, [first[0], first[1], first[1]]);
  assert_eq!(second, [second[0]; 2]);
  let [withdrawn, .., end] = &whole[whole.len() - 4..] else {
    unreachable!()
  };
  assert_eq!(withdrawn.what, What::Withdrawn { question: asked });
  assert_eq!((withdrawn.at, end.at), (asked * 1000, asked * 1000));
}

const KILLED: &str = "SIMPLEHARNESS_TEST_KILLED_DATABASE";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "started by conversation_loses_at_most_a_second_when_the_runner_is_killed"]
async fn conversation_runner_to_be_killed() {
  let Some(file) = env::var_os(KILLED) else { return };
  let store = Arc::new(Store::open(Path::new(&file)).unwrap());
  let chats = Chats::open(store).await.unwrap();
  let chat = chats.begin(PROJECT, Mode::Write).await.unwrap();
  let agent = Script::new([part(async move |steps: Steps| {
    for number in 0.. {
      steps.send(text(&format!("{number} "))).await;
      tokio::time::sleep(Duration::from_millis(5)).await;
    }
    Ok(())
  })]);
  let mut watch = chat.watch(0);
  chat.say(message("Count."), by("Codex", &agent)).await.unwrap();
  loop {
    for entry in next(&mut watch).await {
      if let What::Step(Step::Text(text)) = entry.what {
        println!("\nshown {text}");
      }
    }
  }
}

#[tokio::test]
async fn conversation_loses_at_most_a_second_when_the_runner_is_killed() {
  let folder = tempfile::tempdir().unwrap();
  let mut runner = Command::new(env::current_exe().unwrap())
    .args([
      "--exact",
      "conversation::conversation_runner_to_be_killed",
      "--ignored",
      "--nocapture",
    ])
    .env(KILLED, folder.path().join("a.db"))
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
  let shown = BufReader::new(runner.stdout.take().unwrap()).lines();
  let begun = Instant::now();
  let mut seen: Vec<(Instant, u32)> = Vec::new();
  for line in shown {
    if let Some(number) = line.unwrap().strip_prefix("shown ") {
      seen.push((Instant::now(), number.trim().parse().unwrap()));
    }
    let long_enough = seen
      .first()
      .is_some_and(|(first, _)| first.elapsed() > Duration::from_secs(4));
    if long_enough || begun.elapsed() > Duration::from_secs(60) {
      break;
    }
  }
  runner.kill().unwrap();
  let killed = Instant::now();
  runner.wait().unwrap();

  let runner = Runner::on(folder).await;
  let id = runner.chats.list(PROJECT).await.unwrap()[0].id;
  let chat = runner.chats.chat(id).await.unwrap();
  let story = story(&to_the_end(&mut chat.watch(0)).await);
  assert_eq!(story[3], What::Ended(Ended::Interrupted));
  let What::Step(Step::Text(saved)) = &story[2] else {
    panic!("{story:?}")
  };
  let saved: Vec<u32> = saved.split_whitespace().map(|number| number.parse().unwrap()).collect();
  assert!(saved.iter().copied().eq(0..saved.len() as u32), "in order and whole");
  // A second, and another one because this computer may have a lot to do.
  let old = seen
    .iter()
    .filter(|(at, _)| killed - *at > Duration::from_secs(2))
    .map(|(_, number)| *number);
  let must_be_there = old.max().expect("it ran long enough");
  assert!(
    saved.last() >= Some(&must_be_there),
    "{:?} is saved, {must_be_there} was shown long before",
    saved.last()
  );
}

#[tokio::test]
async fn conversation_saves_text_while_the_agent_thinks_about_the_next_word() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  chat
    .say(message("Think."), by("Codex", &Script::new([hangs(vec![text("Hm.")])])))
    .await
    .unwrap();
  runner.has_saved("Hm.").await;
  in_time(chat.stop()).await;
}

#[tokio::test]
async fn conversation_leaves_out_what_a_newer_version_has_added() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([does(vec![text("Hi.")]), does(vec![text("Yes?")])]);
  window.ask("Hello.", by("Codex", &agent)).await;
  let id = window.chat.id();
  drop(window);
  let look = runner.look();
  for (number, what) in [
    (100, r#"{"dreamed":"of sheep"}"#),
    (101, r#"{"step":{"dreamed":"hm"}}"#),
  ] {
    let entry = format!(r#"{{"number":{number},"at":1,"what":{what}}}"#);
    look
      .execute("INSERT INTO chat_entries VALUES (?, ?, ?)", (id as i64, number, entry))
      .unwrap();
  }
  drop(look);
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let newest = chat.newest();
  let mut window = Window::new(chat, 0);
  assert_eq!(window.see().await.len(), 4);
  assert_eq!(newest, window.last);
  let new = window.ask("Still there?", by("Codex", &agent)).await;
  assert_eq!(story(&new)[0], What::Said("Still there?".into()));
  assert!(new[0].number > 101);
  assert_eq!(window.chat.newest(), window.last);
}

#[tokio::test]
async fn conversation_shows_a_failure_that_was_saved_before_failures_had_keys() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([does(vec![text("Hi.")]), does(vec![text("Yes?")])]);
  window.ask("Hello.", by("Codex", &agent)).await;
  let id = window.chat.id();
  drop(window);
  let entry = r#"{"number":100,"at":1,"what":{"ended":{"failed":
    {"kind":{"at_limit":{"until":7}},"sentence":"Codex is at its limit until 18:40. {{count}}"}}}}"#;
  runner
    .look()
    .execute("INSERT INTO chat_entries VALUES (?, ?, ?)", (id as i64, 100, entry))
    .unwrap();
  let runner = runner.restart().await;
  let mut window = Window::new(runner.chats.chat(id).await.unwrap(), 0);
  let failure = Failure {
    kind: FailureKind::AtLimit { until: Some(7) },
    told: Told::said("Codex is at its limit until 18:40. {{count}}"),
  };
  let seen = window.see().await;
  assert_eq!(story(&seen).last(), Some(&What::Ended(Ended::Failed(failure))));
  window.ask("Still there?", by("Codex", &agent)).await;
}

#[tokio::test]
async fn conversation_keeps_the_order_in_which_a_tool_was_sent_what_it_was() {
  let sent = |arguments: &str| {
    Step::ToolCall(ToolCall {
      id: "1".into(),
      tool: "create_issue".into(),
      arguments: arguments.parse().unwrap(),
    })
  };
  let arguments = |entries: &[Entry]| -> Vec<String> {
    let calls = entries.iter().filter_map(|entry| match &entry.what {
      What::Step(Step::ToolCall(call)) => Some(call.arguments.to_string()),
      _ => None,
    });
    calls.collect()
  };
  let written = r#"{"title":"Import stops","labels":["bug"]}"#;
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([does(vec![sent(written), sent(r#"{"title":"Old","labels":[]}"#)])]);
  window.ask("Go.", by("Codex", &agent)).await;
  let id = window.chat.id();
  drop(window);
  runner.is_quiet().await;

  let saved_while_names_were_sorted = r#"{"labels":[],"title":"Old"}"#;
  let sort = "UPDATE chat_entries SET entry = replace(entry, ?, ?)";
  let old = (r#"{"title":"Old","labels":[]}"#, saved_while_names_were_sorted);
  runner.look().execute(sort, old).unwrap();
  let runner = runner.restart().await;
  let mut window = Window::new(runner.chats.chat(id).await.unwrap(), 0);
  assert_eq!(arguments(&window.see().await), [written, saved_while_names_were_sorted]);
}

fn who() -> Who {
  Who {
    agent: "Codex".into(),
    helper_of: None,
    helper: None,
    script: None,
  }
}

fn begins(agent: &str, task: &str) -> HelperNews {
  HelperNews::Begun {
    by: Begun {
      agent: agent.into(),
      account: "main".into(),
      model: None,
      effort: None,
    },
    name: "tests".into(),
    task: task.into(),
    call: "1".into(),
    terms: Default::default(),
  }
}

fn choice() -> Choice {
  Choice {
    question: "Which one?".into(),
    options: Vec::new(),
    several: false,
  }
}

fn request() -> Request {
  let call = ToolCall {
    id: "1".into(),
    tool: "web_search".into(),
    arguments: json!({"query": "rust"}),
  };
  let needs = vec![Need::Search {
    query: "rust".into(),
    with: "Codex, Work".into(),
  }];
  let offers = vec![Grant::Tool("web_search".into())];
  Request::new(call, needs, Arc::default(), offers, Path::new("."))
}

fn asks<F>(questions: Questions, question: impl FnOnce(Questions) -> F + Send + 'static) -> Part
where
  F: Future<Output = String> + Send + 'static,
{
  part(async move |steps: Steps| {
    steps.send(text("I ask.")).await;
    let answer = question(questions).await;
    steps.send(Step::Text(answer)).await;
    Ok(())
  })
}

fn asked(entries: &[Entry]) -> &Entry {
  let mut asked = entries.iter().filter(|entry| matches!(entry.what, What::Asked { .. }));
  asked.next().unwrap()
}

#[tokio::test]
async fn conversation_takes_only_an_answer_that_was_offered() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let option = |label: &str| ChoiceOption {
    label: label.into(),
    description: String::new(),
  };
  let choice = |several: bool| Choice {
    question: "Which?".into(),
    options: ["Left", "Right"].map(option).into(),
    several,
  };
  let choices = vec![choice(false), choice(true)];
  let choose = async |questions: Questions| format!("{:?}", questions.choose(&who(), choices).await);
  let agent = Script::new([asks(chat.questions(), choose)]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let mut watch = chat.watch(0);
  let entries = up_to(&mut watch, |what| matches!(what, What::Asked { .. })).await;
  let question = asked(&entries).number;

  let picked = |labels: &[&str], words: Option<&str>| Picked {
    labels: labels.iter().map(|label| (*label).into()).collect(),
    words: words.map(Into::into),
  };
  let nothing = || picked(&[], None);
  for wrong in [
    vec![picked(&["Up"], None), nothing()],
    vec![picked(&["left"], None), nothing()],
    vec![picked(&[""], Some("Neither.")), nothing()],
    vec![picked(&["Left", "Right"], None), nothing()],
    vec![nothing(), picked(&["Left", "Left"], None)],
    vec![nothing(), picked(&["Left", "Up"], None)],
    vec![nothing()],
    vec![nothing(), nothing(), nothing()],
  ] {
    let answered = chat.answer(question, Reply::Picked(wrong.clone()));
    assert!(matches!(answered, Err(ChatError::WrongAnswer)), "{wrong:?}");
  }

  let right = vec![
    picked(&["Right"], Some("But not today.")),
    picked(&["Right", "Left"], None),
  ];
  chat.answer(question, Reply::Picked(right.clone())).unwrap();
  let rest = to_the_end(&mut watch).await;
  let expected = [
    What::Answered {
      question,
      reply: Reply::Picked(right.clone()),
    },
    What::Step(Step::Text(format!("{:?}", Some(right)))),
    What::Ended(Ended::Done),
  ];
  assert_eq!(story(&rest), expected);
}

#[tokio::test]
async fn conversation_question_is_answered_once_by_whoever_comes() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let approve = async |questions: Questions| format!("{:?}", questions.approve(&who(), request()).await);
  let choose = async |questions: Questions| format!("{:?}", questions.choose(&who(), vec![choice(); 2]).await);
  let in_page = async |questions: Questions| format!("{:?}", questions.ask_in_page(&who(), in_page::sign_in()).await);
  let agent = Script::new([
    asks(chat.questions(), approve),
    asks(chat.questions(), choose),
    asks(chat.questions(), choose),
    asks(chat.questions(), approve),
    asks(chat.questions(), in_page),
    asks(chat.questions(), in_page),
    asks(chat.questions(), in_page),
  ]);

  let (mut answers, mut before) = (Vec::new(), 0);
  let allow = |offer| Reply::Decision(shown::Decision::Allow { offer });
  let picked = Picked {
    labels: Vec::new(),
    words: Some("The second.".into()),
  };
  let grant = Some(Grant::Tool("web_search".into()));
  let turns = [
    (
      vec![allow(Some(1)), Reply::Picked(Vec::new())],
      allow(Some(0)),
      format!("{:?}", Some(Decision::Allow { grant })),
    ),
    (
      vec![Reply::Picked(vec![picked.clone()]), allow(None)],
      Reply::Picked(vec![picked.clone(); 2]),
      format!("{:?}", Some(vec![picked.clone(); 2])),
    ),
    (Vec::new(), Reply::Dropped, "None".into()),
    (Vec::new(), Reply::Dropped, "None".into()),
    (
      vec![allow(None), Reply::Picked(Vec::new())],
      Reply::InPage { done: true },
      "Some(true)".into(),
    ),
    (Vec::new(), Reply::InPage { done: false }, "Some(false)".into()),
    (Vec::new(), Reply::Dropped, "None".into()),
  ];
  for (wrong, right, heard) in turns {
    chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
    drop(up_to(&mut chat.watch(before), |what| matches!(what, What::Asked { .. })).await);
    let mut watch = chat.watch(before);
    let entries = up_to(&mut watch, |what| matches!(what, What::Asked { .. })).await;
    let question = asked(&entries).number;
    assert_eq!(story(&entries)[2], What::Step(text("I ask.")));
    for wrong in wrong {
      assert!(matches!(chat.answer(question, wrong), Err(ChatError::WrongAnswer)));
    }
    chat.answer(question, right.clone()).unwrap();
    assert!(matches!(chat.answer(question, right.clone()), Err(ChatError::Answered)));
    let rest = to_the_end(&mut watch).await;
    before = rest.last().unwrap().number;
    let expected = [
      What::Answered { question, reply: right },
      What::Step(Step::Text(heard)),
      What::Ended(Ended::Done),
    ];
    assert_eq!(story(&rest), expected);
    answers.push(question);
  }
  let shown = to_the_end(&mut chat.watch(0)).await;
  let What::Asked {
    who: by,
    question: Question::Approval(approval),
  } = &asked(&shown).what
  else {
    panic!("the first one was an approval")
  };
  assert_eq!((by, approval), (&who(), &request().shown()));
  assert!(answers.is_sorted());
}

#[tokio::test]
async fn conversation_question_that_nobody_waits_for_is_withdrawn() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let (give_up, given_up) = oneshot::channel::<()>();
  let agent = Script::new([
    asks(chat.questions(), async move |questions| {
      let choices = vec![choice()];
      let who = who();
      tokio::select! {
        _ = questions.choose(&who, choices) => "answered".into(),
        _ = given_up => "never mind".into(),
      }
    }),
    asks(chat.questions(), async |questions| {
      let one = who();
      tokio::join!(
        questions.choose(&one, vec![choice()]),
        questions.approve(&one, request())
      );
      unreachable!("nobody answers")
    }),
  ]);
  let mut watch = chat.watch(0);
  let is_question = |what: &What| matches!(what, What::Asked { .. });
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let question = asked(&up_to(&mut watch, is_question).await).number;
  give_up.send(()).unwrap();
  let rest = story(&to_the_end(&mut watch).await);
  assert!(rest.contains(&What::Withdrawn { question }), "{rest:?}");
  assert!(rest.contains(&What::Step(text("never mind"))), "{rest:?}");
  assert!(matches!(
    chat.answer(question, Reply::Dropped),
    Err(ChatError::Answered)
  ));

  chat.say(message("Again."), by("Codex", &agent)).await.unwrap();
  let mut entries = Vec::new();
  while entries.iter().filter(|entry: &&Entry| is_question(&entry.what)).count() < 2 {
    entries.extend(next(&mut watch).await);
  }
  let questions = entries.iter().filter(|entry| is_question(&entry.what));
  let questions: Vec<_> = questions.map(|entry| entry.number).collect();
  in_time(chat.stop()).await;
  let withdrawn = questions.iter().map(|&question| What::Withdrawn { question });
  let expected: Vec<_> = withdrawn.chain([What::Ended(Ended::Stopped)]).collect();
  assert_eq!(story(&to_the_end(&mut watch).await), expected);
  assert_eq!(in_time(chat.questions().choose(&who(), vec![choice()])).await, None);
}

#[tokio::test]
async fn conversation_shows_what_a_helper_does_also_after_the_turn() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let helped = |what| Helped { helper: 1, what };
  let words = |words: &str| helped(HelperNews::Step(text(words)));
  let news = chat.helped();
  let agent = Script::new([part({
    let words = [words("I "), words("test.")];
    async move |steps: Steps| {
      steps.send(text("Help me.")).await;
      for words in words {
        news.send(words).await.unwrap();
      }
      Ok(())
    }
  })]);
  let mut watch = chat.watch(0);
  chat.say(message("Go."), by("Claude Code", &agent)).await.unwrap();
  let expected = [
    What::Step(text("Help me.")),
    What::Helped(words("I test.")),
    What::Ended(Ended::Done),
  ];
  assert_eq!(story(&to_the_end(&mut watch).await)[2..], expected);
  let end = helped(HelperNews::Ended(Ended::Stopped));
  chat.helped().send(end.clone()).await.unwrap();
  assert_eq!(story(&next(&mut watch).await), [What::Helped(end.clone())]);
  runner.is_quiet().await;

  let id = chat.id();
  drop((chat, watch, agent));
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let saved = up_to(&mut chat.watch(0), |what| *what == What::Helped(end.clone())).await;
  assert_eq!(story(&saved)[2..5], expected);
  let refused = chat.try_again(by("Codex", &Script::new([]))).await;
  assert!(matches!(refused, Err(ChatError::NothingToTry)));
}

fn helps(helper: u32, call: &str) -> [Helped; 3] {
  let mut begins = begins("DeepSeek", "Read it.");
  if let HelperNews::Begun { call: wants, .. } = &mut begins {
    *wants = call.into();
  }
  let all = [begins, HelperNews::Step(text("Read.")), HelperNews::Ended(Ended::Done)];
  all.map(|what| Helped { helper, what })
}

#[tokio::test(flavor = "multi_thread")]
async fn conversation_can_wait_until_the_end_of_a_helper_is_saved() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let news = chat.helped();
  for helper in 1..=100 {
    let all = helps(helper, "1");
    let end = What::Helped(all[2].clone());
    for what in all {
      news.send(what).await.unwrap();
    }
    in_time(chat.all_saved()).await;
    assert_eq!(runner.last_saved(&chat).what, end);
    assert!(!chat.works());
  }
}

#[tokio::test]
async fn conversation_waits_only_once_for_a_helper_that_broke() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let news = chat.helped();
  for helper in 1..=2 {
    let [begins, does, _] = helps(helper, "1");
    for what in [begins, does] {
      news.send(what).await.unwrap();
    }
  }
  in_time(chat.all_saved()).await;
  let ended = |what: &What| match what {
    What::Helped(Helped {
      helper,
      what: HelperNews::Ended(how),
    }) => Some((*helper, how.clone())),
    _ => None,
  };
  let is_last = |what: &What| ended(what).is_some_and(|(helper, _)| helper == 2);
  let shown = up_to(&mut chat.watch(0), is_last).await;
  let ends: Vec<_> = shown.iter().filter_map(|entry| ended(&entry.what)).collect();
  assert_eq!(ends, [1, 2].map(|helper| (helper, Ended::Interrupted)));
  assert_eq!(runner.last_saved(&chat).number, shown.last().unwrap().number);
  assert!(!chat.works());
  assert!(chat.all_saved().now_or_never().is_some(), "nobody is waited for again");
}

/// The steps and what helpers do come in two channels, and the chat can find either of them first.
#[tokio::test]
async fn conversation_has_a_helper_between_its_call_and_the_answer() {
  let runner = Runner::new().await;
  for _ in 0..20 {
    let chat = runner.chat().await;
    let news = chat.helped();
    let agent = Script::new([part(async move |steps: Steps| {
      for (helper, id) in [(1, "1"), (2, "2")] {
        steps.send(call(id, "delegate", "a.rs")).await;
        for what in helps(helper, id) {
          news.send(what).await.unwrap();
        }
        steps.send(result(id, ToolAnswer::ok("It is read."))).await;
      }
      Ok(())
    })]);
    let seen = Window::new(chat, 0).ask("Go.", by("Codex", &agent)).await;
    let expected: Vec<_> = [(1, "1"), (2, "2")]
      .into_iter()
      .flat_map(|(helper, id)| {
        let calls = [What::Step(call(id, "delegate", "a.rs"))];
        let answers = [What::Step(result(id, ToolAnswer::ok("It is read.")))];
        calls
          .into_iter()
          .chain(helps(helper, id).map(What::Helped))
          .chain(answers)
      })
      .collect();
    assert_eq!(story(&seen)[2..seen.len() - 1], expected);
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn conversation_has_a_call_before_its_helper_however_fast_they_come() {
  const CALLS: usize = 3000;
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let news = chat.helped();
  let agent = Script::new([part(async move |steps: Steps| {
    for number in 1..=CALLS {
      let id = number.to_string();
      steps.send(call(&id, "delegate", "a.rs")).await;
      for what in helps(1, &id) {
        news.send(what).await.unwrap();
      }
      steps.send(result(&id, ToolAnswer::ok("It is read."))).await;
    }
    Ok(())
  })]);
  let seen = Window::new(chat, 0).ask("Go.", by("Codex", &agent)).await;
  let mut order = seen.iter().filter_map(|entry| match &entry.what {
    What::Step(Step::ToolCall(call)) => Some(("call", call.id.clone())),
    What::Step(Step::ToolResult { id, .. }) => Some(("answer", id.clone())),
    What::Helped(Helped { what, .. }) => match what {
      HelperNews::Begun { call, .. } => Some(("begins", call.clone())),
      HelperNews::Ended(_) => Some(("ends", String::new())),
      _ => None,
    },
    _ => None,
  });
  for number in 1..=CALLS {
    let id = number.to_string();
    let expected = [("call", &*id), ("begins", &*id), ("ends", ""), ("answer", &*id)];
    let there: Vec<_> = order.by_ref().take(4).collect();
    let there: Vec<_> = there.iter().map(|(what, id)| (*what, &**id)).collect();
    assert_eq!(there, expected);
  }
}

#[tokio::test]
async fn conversation_shows_a_helper_whose_call_it_does_not_know() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let news = chat.helped();
  let agent = Script::new([part(async move |steps: Steps| {
    steps.send(call("1", "delegate", "a.rs")).await;
    for what in helps(1, "17") {
      news.send(what).await.unwrap();
    }
    std::future::pending().await
  })]);
  let mut watch = chat.watch(0);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let [.., ends] = helps(1, "17").map(What::Helped);
  let seen = up_to(&mut watch, |what| *what == ends).await;
  let mut expected = vec![What::Step(call("1", "delegate", "a.rs"))];
  expected.extend(helps(1, "17").map(What::Helped));
  assert_eq!(story(&seen)[2..], expected);
  in_time(chat.stop()).await;
}

#[tokio::test]
async fn conversation_tells_an_agent_only_what_it_missed() {
  let runner = Runner::new().await;
  let claude = Script::new([
    does(vec![
      session("c-1"),
      text("I look"),
      Step::Context(1000),
      text(" at it."),
      call("1", "read_file", "src/a.rs"),
      result("1", ToolAnswer::ok("SECRET CONTENTS")),
      call("2", "edit_file", "src/a.rs"),
      result("2", ToolAnswer::failed("The user said no.")),
      text("You said no."),
    ]),
    does(vec![text("Yes.")]),
    does(vec![text("Nothing new.")]),
  ]);
  let codex = Script::new([does(vec![
    session("x-1"),
    call("1", "edit_file", "src/a.rs"),
    result("1", ToolAnswer::ok("done")),
    text("Fixed."),
  ])]);
  let mut window = Window::new(runner.chat().await, 0);
  window.ask("Fix it.", by("Claude Code", &claude)).await;
  let pictures = Message {
    text: "Now you.".into(),
    images: vec![image(b"png")],
    command: None,
    device: None,
  };
  window.say(pictures, by("Codex", &codex)).await;
  let (id, last) = (window.chat.id(), window.last);
  drop(window);
  let runner = runner.restart().await;
  let mut window = Window::new(runner.chats.chat(id).await.unwrap(), last);
  window.ask("Is it right?", by("Claude Code", &claude)).await;
  window.ask("And now?", by("Claude Code", &claude)).await;

  assert_eq!(claude.sessions(), [None, Some("c-1".into()), Some("c-1".into())]);
  assert_eq!(codex.sessions(), [None]);
  assert_eq!(codex.turns()[0].images, [image(b"png")]);
  let codex = &codex.prompts()[0];
  let told = "<chat>\n[User]\nFix it.\n\n[Claude Code]\nI look at it.\n- read_file: src/a.rs\n- edit_file: src/a.rs \
              (refused or failed)\nYou said no.\n</chat>\n\nThis is the user's new message to you:\n\nNow you.";
  assert!(codex.ends_with(told), "{codex}");
  let (claude_turns, claude) = (claude.turns(), claude.prompts());
  assert_eq!(claude[0], "Fix it.");
  assert_eq!(claude_turns[1].images, [image(b"png")]);
  let told = "<chat>\n[User]\nNow you.\n(with picture 1)\n\n[Codex]\n- edit_file: src/a.rs\nFixed.\n</chat>\n\nThis is \
              the user's new message to you:\n\nIs it right?";
  assert!(claude[1].ends_with(told), "{}", claude[1]);
  assert_eq!(claude[2], "And now?");
}

#[tokio::test]
async fn conversation_session_belongs_to_an_account() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let (home, work) = (
    Script::new([
      does(vec![session("h"), text("Hi.")]),
      does(vec![session("h"), text("Hi again.")]),
    ]),
    Script::new([does(vec![session("w"), text("Good day.")])]),
  );
  let at_work = Answerer {
    account: "work".into(),
    ..by("Codex", &work)
  };
  window.ask("One.", by("Codex", &home)).await;
  window.ask("Two.", at_work).await;
  window.ask("Three.", by("Codex", &home)).await;
  assert_eq!(work.sessions(), [None]);
  assert_eq!(home.sessions(), [None, Some("h".into())]);
  assert!(work.prompts()[0].contains("[User]\nOne.\n\n[Codex]\nHi.\n"));
  assert!(home.prompts()[1].contains("<chat>\n[User]\nTwo.\n\n[Codex]\nGood day.\n</chat>"));
}

fn lost() -> AgentError {
  AgentError::SessionLost { agent: "Codex".into() }
}

struct Views(Mutex<usize>);

impl simpleharness_core::tools::Toolbox for Views {
  fn definitions(&self) -> Vec<simpleharness_core::tools::ToolDefinition> {
    Vec::new()
  }

  fn context_changed(&self) {
    *self.0.lock().unwrap() += 1;
  }

  fn call<'a>(&'a self, _: &'a str, _: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    unreachable!()
  }
}

#[tokio::test]
async fn conversation_goes_on_in_a_new_session_when_the_old_one_is_lost() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    does(vec![session("old"), text("One.")]),
    fails(vec![], lost()),
    does(vec![session("new"), text("Two.")]),
    does(vec![text("Three.")]),
    fails(vec![], lost()),
    fails(vec![], lost()),
  ]);
  window.ask("First.", by("Codex", &agent)).await;
  let tools = Arc::new(Views(Mutex::default()));
  let second = Answerer {
    tools: tools.clone(),
    ..by("Codex", &agent)
  };
  let entries = window.ask("Second.", second).await;
  assert_eq!(*tools.0.lock().unwrap(), 1);
  let expected = [
    What::Said("Second.".into()),
    begun("Codex"),
    What::Step(session("new")),
    What::Step(text("Two.")),
    What::Ended(Ended::Done),
  ];
  assert_eq!(story(&entries), expected);
  window.ask("Third.", by("Codex", &agent)).await;
  let last = window.ask("Fourth.", by("Codex", &agent)).await;
  let Some(What::Ended(Ended::Failed(failure))) = last.last().map(|entry| &entry.what) else {
    panic!("{last:?}")
  };
  assert_eq!(failure.kind, FailureKind::SessionLost);

  let (old, new) = (Some("old".to_owned()), Some("new".to_owned()));
  assert_eq!(agent.sessions(), [None, old, None, new.clone(), new, None]);
  let prompts = agent.prompts();
  assert_eq!(prompts[1], "Second.");
  assert!(prompts[2].contains("[User]\nFirst.\n\n[Codex]\nOne.\n"));
  assert!(prompts[2].ends_with("\n\nSecond."));
  assert_eq!(prompts[3], "Third.");
  for all in ["First.", "One.", "Second.", "Two.", "Third.", "Three."] {
    assert!(prompts[5].contains(all), "{}", prompts[5]);
  }
}

fn at_limit() -> AgentError {
  AgentError::AtLimit {
    agent: "Claude Code".into(),
    model: None,
    until: None,
  }
}

#[tokio::test]
async fn conversation_refuses_a_message_while_it_works_and_stop_ends_the_turn() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let agent = Script::new([hangs(vec![text("I work.")])]);
  let mut watch = chat.watch(0);
  let refused = chat.try_again(by("Codex", &agent)).await;
  assert!(matches!(refused, Err(ChatError::NothingSaid)));
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let refused = chat.say(message("Faster!"), by("Codex", &agent)).await;
  assert!(matches!(refused, Err(ChatError::Working)));
  assert!(matches!(
    chat.try_again(by("Codex", &agent)).await,
    Err(ChatError::Working)
  ));
  up_to(&mut watch, |what| matches!(what, What::Step(_))).await;
  in_time(chat.stop()).await;
  assert!(runner.chats.working().is_empty());
  let whole = story(&to_the_end(&mut chat.watch(0)).await);
  let expected = [
    What::Said("Go.".into()),
    begun("Codex"),
    What::Step(text("I work.")),
    What::Ended(Ended::Stopped),
  ];
  assert_eq!(whole, expected);
  in_time(chat.stop()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn conversation_end_that_was_seen_is_saved_after_a_stop() {
  const TIMES: usize = 200;
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  assert!(window.chat.stop().now_or_never().is_some(), "nobody has begun");
  let agent = Script::new((0..TIMES).map(|_| does(vec![text("Yes.")])));
  for time in 0..TIMES {
    window.ask("Is it?", by("Codex", &agent)).await;
    in_time(window.chat.stop()).await;
    assert_eq!(runner.last_saved(&window.chat).number, window.last, "{time}");
    assert!(window.chat.stop().now_or_never().is_some(), "all is saved");
  }
}

#[tokio::test]
async fn conversation_stop_waits_until_an_end_is_saved_or_cannot_be() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let [(go, wait), (go_again, wait_again)] = [(); 2].map(|()| oneshot::channel::<()>());
  let agent = Script::new([wait, wait_again].map(|wait| {
    part(async move |_: Steps| {
      wait.await.unwrap();
      Ok(())
    })
  }));

  window.chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let mut database = runner.look();
  let held = database.transaction_with_behavior(TransactionBehavior::Immediate);
  go.send(()).unwrap();
  window.see().await;
  {
    let mut stopped = pin!(window.chat.stop());
    assert!(stopped.as_mut().now_or_never().is_none(), "the end is not saved");
    held.unwrap().rollback().unwrap();
    in_time(stopped).await;
  }
  assert_eq!(runner.last_saved(&window.chat).number, window.last);

  window.chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  runner.refuse("");
  go_again.send(()).unwrap();
  window.see().await;
  let is_over = |chat: &Chat| [chat.stop().now_or_never(), chat.all_saved().now_or_never()] == [Some(()); 2];
  in_time(window.chat.stop()).await;
  let refused = window.chat.say(message("Go."), by("Codex", &agent)).await;
  assert!(matches!(refused, Err(ChatError::NotSaved(why)) if why.sentence.contains("the disk is full")));
  assert!(is_over(&window.chat), "it is known why");
  in_time(runner.chats.delete(window.chat.id())).await.unwrap();
  assert!(is_over(&window.chat), "the chat is gone");
}

#[tokio::test]
async fn conversation_turn_is_tried_again_without_saying_the_message_twice() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let claude = Script::new([
    fails(vec![session("c-0")], at_limit()),
    fails(
      vec![
        session("c-1"),
        call("1", "edit_file", "a.rs"),
        result("1", ToolAnswer::ok("")),
      ],
      at_limit(),
    ),
    fails(vec![text("More.")], at_limit()),
    does(vec![text("Checked.")]),
  ]);
  let codex = Script::new([fails(vec![session("x-1"), text("Half.")], at_limit())]);
  let said = Message {
    text: "Fix it.".into(),
    images: vec![image(b"png")],
    command: None,
    device: None,
  };
  window.say(said, by("Claude Code", &claude)).await;
  window.again(by("Claude Code", &claude)).await;
  window.again(by("Claude Code", &claude)).await;
  window.again(by("Codex", &codex)).await;
  window.again(by("Claude Code", &claude)).await;
  let refused = window.chat.try_again(by("Codex", &codex)).await;
  assert!(matches!(refused, Err(ChatError::NothingToTry)));

  let whole = up_to(&mut window.chat.watch(0), |what| {
    matches!(what, What::Ended(Ended::Done))
  })
  .await;
  let said = whole.iter().filter(|entry| matches!(entry.what, What::Said(_)));
  assert_eq!(said.count(), 1);

  let turns = claude.turns();
  let session = || Some("c-1".to_owned());
  assert_eq!(claude.sessions(), [None, None, session(), session()]);
  let images: Vec<_> = turns.iter().map(|turn| turn.images.len()).collect();
  assert_eq!(images, [1, 1, 0, 0]);
  assert_eq!(turns[0].prompt, "Fix it.");
  assert_eq!(turns[1].prompt, "Fix it.");
  assert_eq!(
    turns[2].prompt,
    "Your last answer was cut off before it was finished. Go on where you stopped."
  );
  assert!(turns[3].prompt.contains("<begun>\n[Codex]\nHalf.\n(could not go on: "));
  assert!(!turns[3].prompt.contains("Fix it."));

  let codex = &codex.turns()[0];
  let cut_off = "(could not go on: Claude Code is at its limit.)";
  let told = format!(
    "Fix it.\n\n<begun>\n[Claude Code]\n{cut_off}\n- edit_file: a.rs\n{cut_off}\nMore.\n{cut_off}\n</begun>\n\n"
  );
  assert!(codex.prompt.starts_with(&told), "{}", codex.prompt);
  assert_eq!(codex.images.len(), 1);
}

#[tokio::test]
async fn conversation_says_after_a_stop_whether_the_agent_had_begun_with_its_answer() {
  async fn stopped(window: &mut Window, begin: impl AsyncFnOnce(&Chat), wanted: impl Fn(&What) -> bool) {
    begin(&window.chat).await;
    up_to(&mut window.watch, wanted).await;
    in_time(window.chat.stop()).await;
    window.see().await;
  }
  const NOTHING_YET: &str = "Your last turn ended before you had said or done anything about what you were last sent.";
  let is_named = |what: &What| matches!(what, What::Step(Step::Session(_)));
  let has_said = |what: &What| matches!(what, What::Step(Step::Text(_)));
  let runner = Runner::new().await;

  let claude = Script::new([
    hangs(vec![session("c-1")]),
    hangs(vec![session("c-1")]),
    hangs(vec![session("c-1"), text("Half")]),
    hangs(vec![session("c-1")]),
    does(vec![session("c-1"), text(" and half.")]),
  ]);
  let mut window = Window::new(runner.chat().await, 0);
  let by_claude = || by("Claude Code", &claude);
  let say = async |chat: &Chat| chat.say(message("Fix it."), by_claude()).await.unwrap();
  let again = async |chat: &Chat| chat.try_again(by_claude()).await.unwrap();
  stopped(&mut window, say, is_named).await;
  stopped(&mut window, again, is_named).await;
  stopped(&mut window, again, has_said).await;
  stopped(&mut window, again, is_named).await;
  window.again(by_claude()).await;
  let session_of_it = || Some("c-1".to_owned());
  let sessions = [None, session_of_it(), session_of_it(), session_of_it(), session_of_it()];
  assert_eq!(claude.sessions(), sessions);
  let nothing_yet = &*format!("{NOTHING_YET} Answer it. If that was begun in an earlier turn, go on from there.");
  let cut_off = "Your last answer was cut off before it was finished. Go on where you stopped.";
  assert_eq!(
    claude.prompts(),
    ["Fix it.", nothing_yet, nothing_yet, cut_off, nothing_yet]
  );

  let claude = Script::new([
    hangs(vec![session("c-1")]),
    does(vec![session("c-1"), text("Checked.")]),
  ]);
  let codex = Script::new([
    hangs(vec![session("x-1")]),
    hangs(vec![session("x-1"), call("1", "edit_file", "a.rs"), text("Half.")]),
  ]);
  let mut window = Window::new(runner.chat().await, 0);
  let by_claude = || by("Claude Code", &claude);
  let say = async |chat: &Chat| chat.say(message("Fix it."), by_claude()).await.unwrap();
  let again = async |chat: &Chat| chat.try_again(by("Codex", &codex)).await.unwrap();
  stopped(&mut window, say, is_named).await;
  stopped(&mut window, again, is_named).await;
  stopped(&mut window, again, has_said).await;
  window.again(by_claude()).await;
  let told = format!(
    "{NOTHING_YET} Others then went on with it:\n\n<begun>\n[Codex]\n(was stopped by the user)\n- edit_file: a.rs\nHalf.\n\
     (was stopped by the user)\n</begun>\n\n"
  );
  let prompt = &claude.prompts()[1];
  assert!(prompt.starts_with(&told), "{prompt}");
  assert!(prompt.ends_with("See what is still to be done for what the user has sent last, and finish it."));
}

const LAST_OF_IT: &str = "Your last answer was cut off before it was finished. Here is the last that you had said and done in \
                          it, in case it is missing in your own conversation.";
const NEW_MESSAGE: &str = "This is the user's new message to you:";

#[tokio::test]
async fn conversation_tells_an_agent_its_last_words_if_it_does_not_keep_them() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let says_ends = |what: &What| matches!(what, What::Step(Step::Text(text)) if text.ends_with("half"));
  let claude = Script::forgetful([
    hangs(vec![
      session("c-1"),
      Step::Context(10),
      text("It is known."),
      call("1", "read_file", "a.rs"),
      result("1", ToolAnswer::ok("")),
      Step::Context(20),
      text("I look"),
      text(" again."),
      call("2", "edit_file", "a.rs"),
      result("2", ToolAnswer::failed("No.")),
      text("Gone"),
      Step::TakenBack(4),
      text("The first half"),
    ]),
    hangs(vec![session("c-1"), Step::Context(30), text("Another half")]),
    does(vec![session("c-1"), text("All.")]),
    does(vec![session("c-1"), text("Yes.")]),
  ]);
  let by_claude = || by("Claude Code", &claude);
  window.chat.say(message("Fix it."), by_claude()).await.unwrap();
  up_to(&mut window.watch, says_ends).await;
  in_time(window.chat.stop()).await;
  window.see().await;

  let runner = {
    drop(window);
    runner.restart().await
  };
  let chat = runner.chats.chat(1).await.unwrap();
  let shown = story(&to_the_end(&mut chat.watch(0)).await);
  assert!(
    shown.ends_with(&[What::Step(text("The first half")), What::Ended(Ended::Stopped)]),
    "{shown:?}"
  );
  let mut window = Window::new(chat.clone(), 0);
  window.see().await;

  chat.say(message("Go on."), by_claude()).await.unwrap();
  up_to(&mut window.watch, says_ends).await;
  in_time(chat.stop()).await;
  window.see().await;
  window.again(by_claude()).await;
  window.ask("Is it done?", by_claude()).await;
  let first = "[Claude Code]\nI look again.\n- edit_file: a.rs (refused or failed)\nThe first half\n";
  let expected = [
    "Fix it.".to_owned(),
    format!("{LAST_OF_IT}\n\n<cut-off>\n{first}</cut-off>\n\n{NEW_MESSAGE}\n\nGo on."),
    format!("{LAST_OF_IT}\n\n<cut-off>\n[Claude Code]\nAnother half\n</cut-off>\n\nGo on where you stopped."),
    "Is it done?".to_owned(),
  ];
  assert_eq!(claude.prompts(), expected);
}

#[tokio::test]
async fn conversation_tells_an_agent_its_last_words_and_what_others_did_after_them() {
  let runner = Runner::new().await;
  for says_more in [true, false] {
    let mut window = Window::new(runner.chat().await, 0);
    let claude = Script::forgetful([
      fails(
        vec![
          session("c-1"),
          Step::Context(10),
          text("Broken"),
          Step::TakenBack(6),
          text("Mine."),
        ],
        at_limit(),
      ),
      does(vec![session("c-1"), text("All.")]),
    ]);
    let codex = Script::new([
      hangs(vec![session("x-1"), text("One."), Step::TakenBack(4), text("Two.")]),
      does(vec![session("x-1"), text("Theirs.")]),
    ]);
    window.ask("Fix it.", by("Claude Code", &claude)).await;
    window.chat.try_again(by("Codex", &codex)).await.unwrap();
    up_to(
      &mut window.watch,
      |what| matches!(what, What::Step(Step::Text(text)) if text.ends_with("Two.")),
    )
    .await;
    in_time(window.chat.stop()).await;
    window.see().await;
    let told = &codex.prompts()[0];
    assert!(told.contains("[Claude Code]\nMine.\n(could not go on: "), "{told}");

    let its = format!("{LAST_OF_IT}\n\n<cut-off>\n[Claude Code]\nMine.\n</cut-off>\n\n");
    let theirs = "[Codex]\nTwo.\n(was stopped by the user)\n";
    let begins = if says_more {
      window.ask("And now?", by("Claude Code", &claude)).await;
      format!("{its}Since you were last asked, others have worked in this chat.")
    } else {
      window.again(by("Claude Code", &claude)).await;
      format!("{its}Others then went on with it:\n\n<begun>\n{theirs}</begun>")
    };
    let told = &claude.prompts()[1];
    assert!(told.starts_with(&begins) && told.contains(theirs), "{told}");
    assert_eq!(
      told.ends_with(&format!("{NEW_MESSAGE}\n\nAnd now?")),
      says_more,
      "{told}"
    );
    assert!(!told.contains("One."), "{told}");
  }
}

#[tokio::test]
async fn conversation_that_is_too_long_to_tell_loses_its_beginning() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let long = "word ".repeat(30_000);
  let talkative = Script::new([
    does(vec![
      text("The very first."),
      call("1", "read_file", "a.rs"),
      text(&long),
    ]),
    does(vec![text(&long)]),
  ]);
  window.ask("One.", by("Codex", &talkative)).await;
  window.ask("Two.", by("Codex", &talkative)).await;
  let claude = Script::new([does(vec![])]);
  window.ask("Three.", by("Claude Code", &claude)).await;
  let prompt = &claude.prompts()[0];
  assert!(prompt.len() < 210_000, "{}", prompt.len());
  assert!(prompt.contains("What came before this is left out, because it is too long."));
  assert!(!prompt.contains("The very first."));
  assert!(prompt.contains("[User]\nTwo.\n\n[Codex]\nword word"));
  assert!(prompt.ends_with("\n\nThree."));
}

#[tokio::test]
async fn conversation_that_cannot_be_saved_stops_its_agent_and_goes_on_later() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let (go, wait) = oneshot::channel::<()>();
  let agent = Script::new([
    part(async move |steps: Steps| {
      steps.send(text("I work.")).await;
      wait.await.unwrap();
      steps.send(text("Nobody will know.")).await;
      steps.send(call("1", "read_file", "a.rs")).await;
      std::future::pending().await
    }),
    does(vec![text("Done.")]),
  ]);
  let mut watch = chat.watch(0);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  runner.refuse("");
  go.send(()).unwrap();
  let entries = to_the_end(&mut watch).await;
  let Some(What::Ended(Ended::Failed(failure))) = entries.last().map(|entry| &entry.what) else {
    panic!("{entries:?}")
  };
  assert!(
    failure.told.sentence.contains("the disk is full"),
    "{}",
    failure.told.sentence
  );
  let refused = chat.try_again(by("Codex", &agent)).await;
  assert!(matches!(refused, Err(ChatError::NotSaved(_))));
  assert_eq!(runner.chats.working().len(), 1);

  runner.take_all_again();
  in_time(async {
    while let Err(ChatError::NotSaved(_)) = chat.try_again(by("Codex", &agent)).await {
      tokio::time::sleep(Duration::from_millis(20)).await;
    }
  })
  .await;
  to_the_end(&mut watch).await;
  let id = chat.id();
  drop((chat, watch));
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let saved = up_to(&mut chat.watch(0), |what| matches!(what, What::Ended(Ended::Done))).await;
  let saved = story(&saved);
  assert!(
    saved.contains(&What::Step(text("I work.Nobody will know."))),
    "{saved:?}"
  );
}

#[tokio::test]
async fn conversation_has_a_message_once_whose_saving_failed() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([does(vec![text("Done.")])]);
  runner.refuse("");
  let entries = window.ask("Go.", by("Codex", &agent)).await;
  assert_eq!(story(&entries)[..2], [What::Said("Go.".into()), begun("Codex")]);
  assert!(
    matches!(&entries[2].what, What::Ended(Ended::Failed(failure)) if failure.told.sentence.contains("disk is full"))
  );
  let refused = window.chat.say(message("Hello?"), by("Codex", &agent)).await;
  assert!(matches!(refused, Err(ChatError::NotSaved(_))));

  runner.take_all_again();
  runner.is_quiet().await;
  window.again(by("Codex", &agent)).await;
  assert_eq!(agent.prompts(), ["Go."]);
  let id = window.chat.id();
  drop(window);
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let saved = up_to(&mut chat.watch(0), |what| matches!(what, What::Ended(Ended::Done))).await;
  let said: Vec<_> = saved
    .iter()
    .filter(|entry| matches!(entry.what, What::Said(_)))
    .collect();
  assert_eq!(said.len(), 1, "{said:?}");
}

#[tokio::test]
async fn conversation_gives_no_number_twice_however_often_the_runner_crashes() {
  let mut runner = Runner::new().await;
  let agent = Script::new([does(vec![text("Hi.")])]);
  let mut window = Window::new(runner.chat().await, 0);
  window.ask("Hello.", by("Codex", &agent)).await;
  let (id, saved) = (window.chat.id(), window.last);
  drop(window);
  runner = runner.restart().await;
  runner.refuse("");
  let mut last = saved;
  for words in ["One.", "Two.", "Three."] {
    let chat = runner.chats.chat(id).await.unwrap();
    assert_eq!(chat.newest(), saved);
    let mut watch = chat.watch(last);
    if last != saved {
      assert_eq!(back(&mut watch).await, saved);
    }
    chat.say(message(words), by("Codex", &agent)).await.unwrap();
    let entries = to_the_end(&mut watch).await;
    assert_eq!(entries[0].what, What::Said(words.into()));
    assert!(entries[0].number > last);
    last = entries.last().unwrap().number;
    assert_eq!(chat.newest(), last);
    drop((chat, watch));
    runner = runner.crash().await;
  }
  runner.take_all_again();
  let agent = Script::new([does(vec![text("Four.")])]);
  let mut window = Window::new(runner.chats.chat(id).await.unwrap(), saved);
  let new = window.ask("Still there?", by("Codex", &agent)).await;
  drop(window);
  runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  let mut watch = chat.watch(last);
  assert_eq!(back(&mut watch).await, saved);
  assert_eq!(story(&to_the_end(&mut watch).await), story(&new));
}

#[tokio::test]
async fn conversation_ends_a_helper_that_was_cut_off_after_the_turn() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let news = chat.helped();
  let agent = Script::new([part(async move |_| {
    let what = begins("Codex", "Test it.");
    news.send(Helped { helper: 3, what }).await.unwrap();
    Ok(())
  })]);
  let mut window = Window::new(chat, 0);
  let turn = window.ask("Go.", by("Claude Code", &agent)).await;
  runner.has_saved(r#"{"ended":"done"}"#).await;
  assert_eq!(runner.chats.working().len(), 1);

  let id = window.chat.id();
  drop(window);
  let mut runner = runner.crash().await;
  for _ in 0..2 {
    let chat = runner.chats.chat(id).await.unwrap();
    let is_end = |what: &What| {
      matches!(
        what,
        What::Helped(Helped {
          what: HelperNews::Ended(_),
          ..
        })
      )
    };
    let entries = up_to(&mut chat.watch(0), is_end).await;
    let what = HelperNews::Ended(Ended::Interrupted);
    let mut expected = story(&turn);
    expected.push(What::Helped(Helped { helper: 3, what }));
    assert_eq!(story(&entries), expected);
    assert!(runner.chats.working().is_empty());
    drop(chat);
    runner = runner.crash().await;
  }
}

#[tokio::test]
async fn conversation_has_broken_off_if_its_helpers_were_cut_off_after_its_turn() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let news = chat.helped();
  let agent = Script::new([part(async move |_| {
    let what = begins("Codex", "Test it.");
    news.send(Helped { helper: 3, what }).await.unwrap();
    Ok(())
  })]);
  let mut window = Window::new(chat, 0);
  window.ask("Go.", by("Claude Code", &agent)).await;
  runner.has_saved(r#"{"ended":"done"}"#).await;
  let id = window.chat.id();
  drop(window);
  let runner = runner.crash().await;
  assert_eq!(runner.chats.listed(id).await.unwrap().ended, Some(Outcome::Interrupted));
  let agent = Script::new([does(vec![text("Done.")])]);
  let mut window = Window::new(runner.chats.chat(id).await.unwrap(), 0);
  window.ask("Go on.", by("Claude Code", &agent)).await;
  runner.is_quiet().await;
  assert_eq!(runner.chats.listed(id).await.unwrap().ended, Some(Outcome::Done));
}

#[tokio::test]
async fn conversation_does_not_tell_an_agent_what_its_own_helper_did() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let helped = |what| Helped { helper: 1, what };
  let reads = |path: &str| helped(HelperNews::Step(call("1", "read_file", path)));
  let news = chat.helped();
  let begins = helped(begins("DeepSeek", "Read it."));
  let claude = Script::new([
    part(async move |steps: Steps| {
      steps.send(session("c")).await;
      steps.send(text("Read it.")).await;
      news.send(begins).await.unwrap();
      Ok(())
    }),
    does(vec![text("Yes.")]),
  ]);
  let (news, late) = (chat.helped(), reads("while-codex-works.rs"));
  let codex = Script::new([part(async move |steps: Steps| {
    steps.send(text("Hi.")).await;
    news.send(late).await.unwrap();
    Ok(())
  })]);
  let mut window = Window::new(chat, 0);
  window.ask("Go.", by("Claude Code", &claude)).await;
  let late = reads("after-the-turn.rs");
  window.chat.helped().send(late).await.unwrap();
  next(&mut window.watch).await;
  window.ask("And you?", by("Codex", &codex)).await;
  window.ask("All done?", by("Claude Code", &claude)).await;

  let codex = &codex.prompts()[0];
  let told = "[Claude Code]\nRead it.\n\n[DeepSeek, helping Claude Code]\n- read_file: after-the-turn.rs\n</chat>";
  assert!(codex.contains(told), "{codex}");
  let claude = &claude.prompts()[1];
  let told = "<chat>\n[User]\nAnd you?\n\n[Codex]\nHi.\n</chat>";
  assert!(claude.contains(told), "{claude}");
}

fn overloaded() -> AgentError {
  AgentError::Failed(Told::said("DeepSeek is overloaded (503)."))
}

#[tokio::test]
async fn conversation_gives_the_pictures_of_a_message_again_that_the_agent_never_got() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    does(vec![session("d"), text("Hello.")]),
    fails(vec![], overloaded()),
    does(vec![text("A cat, a dog and a bird.")]),
    does(vec![text("Nothing else.")]),
  ]);
  let [cat, dog, bird] = [image(b"cat"), image(b"dog"), image(b"bird")];
  let with = |text: &str, images: &[&Image]| Message {
    text: text.into(),
    images: images.iter().map(|image| (*image).clone()).collect(),
    command: None,
    device: None,
  };
  window.ask("Hello.", by("DeepSeek", &agent)).await;
  window
    .say(with("What are these?", &[&cat, &dog]), by("DeepSeek", &agent))
    .await;
  window.say(with("And this?", &[&bird]), by("DeepSeek", &agent)).await;
  window.ask("What else?", by("DeepSeek", &agent)).await;

  let turns = agent.turns();
  assert_eq!(turns[1].images, [cat.clone(), dog.clone()]);
  assert_eq!(turns[2].images, [cat, dog, bird]);
  let told = "<chat>\n[User]\nWhat are these?\n(with pictures 1 and 2)\n\n[DeepSeek]\n(could not go on: DeepSeek is \
              overloaded (503).)\n</chat>\n\nThis is the user's new message to you:\n\nAnd this?\n(with picture 3)";
  assert!(turns[2].prompt.ends_with(told), "{}", turns[2].prompt);
  assert_eq!((turns[3].prompt.as_str(), turns[3].images.len()), ("What else?", 0));
}

fn refuses(why: &str) -> Part {
  fails(
    vec![],
    AgentError::Failed(Told::said(format!("DeepSeek refused this: {why} (400)."))),
  )
}

#[tokio::test]
async fn conversation_has_words_for_earlier_pictures_if_the_agent_sees_none() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let seeing = Script::new([does(vec![text("A cat.")]), does(vec![text("Both.")])]);
  let agent = Script::new([
    does(vec![session("d"), text("A bird.")]),
    does(vec![text("Nothing.")]),
    does(vec![text("I see.")]),
  ]);
  let with = |text: &str, images: &[&[u8]]| Message {
    text: text.into(),
    images: images.iter().map(|bytes| image(bytes)).collect(),
    command: None,
    device: None,
  };
  window
    .say(with("What are these?", &[b"cat", b"dog"]), by("Codex", &seeing))
    .await;
  window.say(with("And this?", &[b"bird"]), by("DeepSeek", &agent)).await;
  window.ask("What else?", by("DeepSeek", &agent)).await;
  window.say(with("Look.", &[b"cow"]), by("Codex", &seeing)).await;
  window.ask("Go on.", by("DeepSeek", &agent)).await;

  assert!(seeing.turns()[0].in_words.is_none());
  let turns = agent.turns();
  assert_eq!(turns[0].images, [image(b"cat"), image(b"dog"), image(b"bird")]);
  let in_words = turns[0].in_words.as_ref().unwrap();
  assert_eq!(in_words.images, [image(b"bird")]);
  let told = "<chat>\n[User]\nWhat are these?\n(with 2 pictures that are not here)\n\n[Codex]\nA cat.\n</chat>\n\n\
              This is the user's new message to you:\n\nAnd this?";
  assert!(in_words.prompt.ends_with(told), "{}", in_words.prompt);
  assert!(!in_words.prompt.contains("numbered"), "{}", in_words.prompt);
  assert!(turns[1].in_words.is_none());
  let in_words = turns[2].in_words.as_ref().unwrap();
  assert_eq!(in_words.images, []);
  assert!(
    in_words.prompt.contains("Look.\n(with a picture that is not here)\n"),
    "{}",
    in_words.prompt
  );
}

#[tokio::test]
async fn conversation_goes_on_after_a_picture_that_is_refused() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    refuses("no picture"),
    refuses("no picture"),
    does(vec![text("I cannot see it.")]),
  ]);
  let picture = Message {
    text: "What is it?".into(),
    images: vec![image(b"broken")],
    command: None,
    device: None,
  };
  window.say(picture, by("DeepSeek", &agent)).await;
  window.ask("Go on.", by("DeepSeek", &agent)).await;
  window.ask("Hello?", by("DeepSeek", &agent)).await;
  let turns = agent.turns();
  let images: Vec<_> = turns.iter().map(|turn| turn.images.len()).collect();
  assert_eq!(images, [1, 1, 0]);
  assert!(turns[1].prompt.contains("What is it?\n(with picture 1)\n"));
  let told = "What is it?\n(with a picture that is not here)\n";
  assert!(turns[2].prompt.contains(told), "{}", turns[2].prompt);
}

#[tokio::test]
async fn conversation_goes_on_after_a_text_that_is_too_long() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([refuses("too long"), refuses("too long"), does(vec![text("I see.")])]);
  let log = format!("The first line.\n{}The last line.", "It works.\n".repeat(15_000));
  window.ask(&log, by("DeepSeek", &agent)).await;
  window.ask("What is wrong?", by("DeepSeek", &agent)).await;
  window.ask("Hello?", by("DeepSeek", &agent)).await;
  let prompts = agent.prompts();
  assert!(prompts[1].contains(&log));
  let shortened = &prompts[2];
  assert!(shortened.len() < 4_000, "{}", shortened.len());
  for told in [
    "[User]\nThe first line.\n",
    " characters are left out here",
    "The last line.\n",
    "\nWhat is wrong?\n",
  ] {
    assert!(shortened.contains(told), "{shortened}");
  }
  assert!(shortened.ends_with("\n\nHello?"));
}

#[tokio::test]
async fn conversation_goes_on_with_a_model_that_has_little_room() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let steps = (0..100).flat_map(|number| {
    let words = format!("Thought {number}. {}", "word ".repeat(300));
    [text(&words), call("1", "read_file", "a.rs")]
  });
  window
    .ask("Think.", by("Codex", &Script::new([does(steps.collect())])))
    .await;
  let small = Script::new([refuses("too long"), refuses("too long"), does(vec![text("I see.")])]);
  for words in ["One.", "Two.", "Three."] {
    window.ask(words, by("Small", &small)).await;
  }
  let lengths: Vec<_> = small.prompts().iter().map(String::len).collect();
  assert!(lengths[0] > 150_000 && lengths[1] > 150_000, "{lengths:?}");
  assert!(lengths[2] < 25_000, "{lengths:?}");
  let last = &small.prompts()[2];
  for told in ["What came before this is left out", "Thought 99.", "One.", "Two."] {
    assert!(last.contains(told), "{last}");
  }
}

#[tokio::test]
async fn conversation_gives_a_picture_again_after_a_stop_or_a_limit() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let provider = || "DeepSeek".to_owned();
  let agent = Script::new([
    hangs(vec![]),
    fails(vec![], at_limit()),
    fails(vec![], AgentError::KeyRefused { provider: provider() }),
    fails(vec![text("A cat")], overloaded()),
    fails(vec![text("A cat,")], overloaded()),
    does(vec![text("A cat.")]),
  ]);
  let picture = Message {
    text: "What is it?".into(),
    images: vec![image(b"cat")],
    command: None,
    device: None,
  };
  window.chat.say(picture, by("DeepSeek", &agent)).await.unwrap();
  up_to(&mut window.watch, |what| matches!(what, What::Begun(_))).await;
  in_time(window.chat.stop()).await;
  window.see().await;
  for words in ["Go on.", "And now?", "Now?", "Yes?", "Well?"] {
    window.ask(words, by("DeepSeek", &agent)).await;
  }
  let images: Vec<_> = agent.turns().iter().map(|turn| turn.images.len()).collect();
  assert_eq!(images, [1; 6]);
}

#[tokio::test]
async fn conversation_tells_of_many_pictures_and_gives_the_newest() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let codex = Script::new((0..4).map(|_| does(vec![text("Nice.")])));
  let claude = Script::new([does(vec![])]);
  let pictures = |from: u8| -> Vec<_> { (from..from + 9).map(|number| image(&[number])).collect() };
  for number in 0..4 {
    let message = Message {
      text: format!("Album {number}."),
      images: pictures(number * 9),
      command: None,
      device: None,
    };
    window.say(message, by("Codex", &codex)).await;
  }
  window.ask("Which one is the best?", by("Claude Code", &claude)).await;
  let turn = &claude.turns()[0];
  assert_eq!(turn.images, [pictures(18), pictures(27)].concat());
  for told in [
    "Album 0.\n(with 9 pictures that are not here)\n",
    "Album 1.\n(with 9 pictures that are not here)\n",
    "Album 2.\n(with pictures 1 to 9)\n",
    "Album 3.\n(with pictures 10 to 18)\n",
  ] {
    assert!(turn.prompt.contains(told), "{}", turn.prompt);
  }
}

#[tokio::test]
async fn conversation_that_is_told_anew_is_whole_after_earlier_failures() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let long = |name: &str| format!("{name}: {}", "so it goes on ".repeat(1_000));
  let agent = Script::new([
    does(vec![session("old"), text(&long("The plan"))]),
    does(vec![text(&long("The work"))]),
    fails(vec![], overloaded()),
    fails(vec![], overloaded()),
    does(vec![text("Back again.")]),
    fails(vec![], lost()),
    does(vec![session("new"), text("I know.")]),
  ]);
  let picture = Message {
    text: long("The picture"),
    images: vec![image(b"cat")],
    command: None,
    device: None,
  };
  window.say(picture, by("Codex", &agent)).await;
  for words in ["Do it.", "Anybody?", "Hello?", "And now?", "What was the plan?"] {
    window.ask(words, by("Codex", &agent)).await;
  }
  let turns = agent.turns();
  assert_eq!(turns.len(), 7);
  let anew = &turns[6];
  assert_eq!(anew.images, [image(b"cat")]);
  for whole in ["The picture", "The plan", "The work"] {
    assert!(anew.prompt.contains(long(whole).trim_end()), "{whole}");
  }
}

#[tokio::test]
async fn conversation_that_is_refused_when_it_is_told_anew_is_shortened() {
  let mut runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let long = "so it goes on ".repeat(1_000);
  let agent = Script::new([
    does(vec![session("old"), text(&long)]),
    fails(vec![], lost()),
    refuses("too long"),
    refuses("too long"),
    does(vec![session("new"), text("I know.")]),
  ]);
  window.ask("Go.", by("Codex", &agent)).await;
  window.ask("And now?", by("Codex", &agent)).await;
  let (id, last) = (window.chat.id(), window.last);
  drop(window);
  runner = runner.restart().await;
  let mut window = Window::new(runner.chats.chat(id).await.unwrap(), last);
  window.ask("Hello?", by("Codex", &agent)).await;
  window.ask("Hello??", by("Codex", &agent)).await;
  let old = Some("old".to_owned());
  assert_eq!(agent.sessions(), [None, old, None, None, None]);
  let whole: Vec<_> = agent
    .prompts()
    .iter()
    .map(|prompt| prompt.contains(long.trim_end()))
    .collect();
  assert_eq!(whole, [false, false, true, true, false]);
  assert!(agent.prompts()[4].contains("so it goes on so it goes on"));
}

#[tokio::test]
async fn conversation_keeps_its_mode() {
  let mut runner = Runner::new().await;
  let modes = [Mode::Read, Mode::Write, Mode::Autopilot];
  let mut ids = Vec::new();
  for mode in modes {
    ids.push(runner.chats.begin(PROJECT, mode).await.unwrap().id());
  }
  for now in [[0, 1, 2], [1, 2, 0]] {
    for (id, mode) in ids.iter().zip(now) {
      runner.chats.set_mode(*id, modes[mode]).await.unwrap();
    }
    runner = runner.crash().await;
    for (id, mode) in ids.iter().zip(now) {
      assert_eq!(runner.chats.mode(*id).await.unwrap(), modes[mode]);
    }
    let listed = runner.chats.list(PROJECT).await.unwrap();
    let listed: HashMap<_, _> = listed.iter().map(|chat| (chat.id, chat.mode)).collect();
    assert_eq!(listed, ids.iter().copied().zip(now.map(|mode| modes[mode])).collect());
  }
}

struct Sidebar {
  chats: HashMap<ChatId, Listed>,
  watch: ListWatch,
}

impl Sidebar {
  async fn new(chats: &Chats) -> Self {
    let (all, watch) = chats.watch().await.unwrap();
    let chats = all.into_iter().map(|chat| (chat.id, chat)).collect();
    Self { chats, watch }
  }

  async fn hear(&mut self) -> Vec<ListNews> {
    let news = in_time(self.watch.next()).await.unwrap();
    for news in &news {
      match news.clone() {
        ListNews::Chat(chat) => _ = self.chats.insert(chat.id, *chat),
        ListNews::Gone(chat) => _ = self.chats.remove(&chat),
      }
    }
    news
  }

  async fn see(&mut self, chat: ChatId, wanted: impl Fn(&Listed) -> bool) {
    while !self.chats.get(&chat).is_some_and(&wanted) {
      self.hear().await;
    }
  }

  async fn see_all(&mut self, runner: &Runner) {
    runner.is_quiet().await;
    let all = runner.chats.all().await.unwrap();
    let all: HashMap<_, _> = all.into_iter().map(|chat| (chat.id, chat)).collect();
    while self.chats != all {
      self.hear().await;
    }
  }
}

#[tokio::test]
async fn conversation_list_says_what_goes_on_in_each_chat() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let chat = runner.chat().await;
  let (id, news, questions) = (chat.id(), chat.helped(), chat.questions());
  let (go, wait) = oneshot::channel::<()>();
  let agent = Script::new([part(async move |steps: Steps| {
    questions.approve(&who(), request()).await;
    wait.await.unwrap();
    steps.send(text("Done.")).await;
    let what = begins("Codex", "Test it.");
    news.send(Helped { helper: 1, what }).await.unwrap();
    Ok(())
  })]);
  sidebar.see(id, |chat| chat.now == Now::Idle).await;
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  sidebar.see(id, |chat| chat.now == Now::Waiting).await;
  assert_eq!(runner.chats.all().await.unwrap()[0].now, Now::Waiting);
  let mut watch = chat.watch(0);
  let entries = up_to(&mut watch, |what| matches!(what, What::Asked { .. })).await;
  chat.answer(asked(&entries).number, Reply::Dropped).unwrap();
  sidebar.see(id, |chat| chat.now == Now::Working).await;
  go.send(()).unwrap();
  to_the_end(&mut watch).await;
  assert_eq!(runner.chats.list(PROJECT).await.unwrap()[0].now, Now::Working);
  let what = HelperNews::Ended(Ended::Done);
  chat.helped().send(Helped { helper: 1, what }).await.unwrap();
  sidebar.see(id, |chat| chat.now == Now::Idle).await;
}

#[tokio::test]
async fn conversation_list_says_how_the_last_turn_of_each_chat_ended() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let mut expected = HashMap::from([(runner.chat().await.id(), None)]);
  for outcome in [Outcome::Done, Outcome::Failed, Outcome::Stopped] {
    let mut window = Window::new(runner.chat().await, 0);
    let id = window.chat.id();
    sidebar.see(id, |chat| chat.ended.is_none()).await;
    let (go, wait) = oneshot::channel::<()>();
    let agent = Script::new([
      does(vec![]),
      part(async move |_| {
        wait.await.unwrap();
        match outcome {
          Outcome::Done => Ok(()),
          Outcome::Failed => Err(at_limit()),
          _ => std::future::pending().await,
        }
      }),
    ]);
    window.ask("Go.", by("Codex", &agent)).await;
    sidebar
      .see(id, |chat| {
        chat.now == Now::Idle && chat.ended == Some(Outcome::Done) && !chat.title.is_empty()
      })
      .await;

    // The list says that it is over before that is saved.
    runner.is_quiet().await;
    runner.refuse(r#""ended""#);
    window.chat.say(message("Again."), by("Codex", &agent)).await.unwrap();
    sidebar.see(id, |chat| chat.now == Now::Working).await;
    assert_eq!(sidebar.chats[&id].ended, Some(Outcome::Done));
    go.send(()).unwrap();
    if outcome == Outcome::Stopped {
      in_time(window.chat.stop()).await;
    }
    sidebar.see(id, |chat| chat.now == Now::Idle).await;
    assert_eq!(sidebar.chats[&id].ended, Some(outcome));
    assert_eq!(runner.chats.listed(id).await.unwrap().ended, Some(outcome));
    runner.take_all_again();
    expected.insert(id, Some(outcome));
  }
  runner.is_quiet().await;

  let chat = runner.chat().await;
  let cut = chat.id();
  let agent = Script::new([hangs(vec![])]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  expected.insert(cut, Some(Outcome::Interrupted));
  drop((chat, sidebar));
  let runner = runner.crash().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let ended = |sidebar: &Sidebar| -> HashMap<_, _> {
    let chats = sidebar.chats.values();
    chats.map(|chat| (chat.id, chat.ended)).collect()
  };
  assert_eq!(ended(&sidebar), expected);
  runner.chats.rename(cut, "Cut off").await.unwrap();
  sidebar.see(cut, |chat| chat.title == "Cut off").await;
  assert_eq!(ended(&sidebar), expected);
  for (id, outcome) in expected {
    let chat = runner.chats.chat(id).await.unwrap();
    let agent = Script::new([does(vec![])]);
    let again = chat.try_again(by("Codex", &agent)).await;
    match outcome {
      None => assert!(matches!(again, Err(ChatError::NothingSaid))),
      Some(Outcome::Done) => assert!(matches!(again, Err(ChatError::NothingToTry))),
      Some(_) => again.unwrap(),
    }
  }
}

#[tokio::test]
async fn conversation_list_is_followed_from_one_change_to_the_next() {
  let runner = Runner::new().await;
  let chats = &runner.chats;
  let old = chats.begin(r"C:\code\old", Mode::Read).await.unwrap().id();
  let mut sidebar = Sidebar::new(chats).await;
  assert_eq!(sidebar.chats[&old].project, r"C:\code\old");

  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  sidebar
    .see(id, |chat| chat.title.is_empty() && chat.project == PROJECT)
    .await;
  let agent = Script::new([does(vec![text("Hi.")])]);
  clock_moves_on();
  runner.refuse("");
  window.ask("Fix it.", by("Codex", &agent)).await;
  sidebar.hear().await;
  assert_eq!(sidebar.chats[&id].title, "");
  runner.take_all_again();
  sidebar
    .see(id, |chat| chat.title == "Fix it." && chat.changed > chat.begun)
    .await;
  sidebar.see_all(&runner).await;
  chats.rename(id, "Login").await.unwrap();
  sidebar.see(id, |chat| chat.title == "Login").await;
  chats.put_away(id, true).await.unwrap();
  sidebar.see(id, |chat| chat.put_away).await;
  chats.set_mode(id, Mode::Autopilot).await.unwrap();
  sidebar.see(id, |chat| chat.mode == Mode::Autopilot).await;
  chats.delete(id).await.unwrap();
  assert_eq!(sidebar.hear().await, [ListNews::Gone(id)]);
  assert_eq!(sidebar.chats.into_keys().collect::<Vec<_>>(), [old]);
}

#[tokio::test]
async fn conversation_list_knows_when_the_person_has_last_written() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  sidebar.see(id, |chat| chat.written == chat.begun).await;
  clock_moves_on();
  let agent = Script::new([part(async |steps: Steps| {
    clock_moves_on();
    steps.send(text("Done.")).await;
    Ok(())
  })]);
  let entries = window.ask("Fix it.", by("Codex", &agent)).await;
  let said = entries[0].at;
  sidebar.see(id, |chat| chat.changed > said).await;
  assert_eq!(sidebar.chats[&id].written, said);
}

#[tokio::test]
async fn conversation_chats_from_before_know_when_the_person_has_last_written() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let (id, empty) = (window.chat.id(), runner.chat().await.id());
  let agent = Script::new([part(async |steps: Steps| {
    clock_moves_on();
    steps.send(text(r#"{"what":{"said":"Not I."}}"#)).await;
    Ok(())
  })]);
  clock_moves_on();
  let said = window.ask(r#"Look at "what":{"step"."#, by("Codex", &agent)).await[0].at;
  runner.is_quiet().await;
  let entry = |number: u64, at: u64, planned_by: Option<&str>| {
    let agent = planned_by.map(|agent| json!({"agent": agent}));
    json!({"number": number, "at": at, "what": {"said": "Look."}, "planned_by": agent}).to_string()
  };
  let add = "INSERT INTO chat_entries VALUES (?, ?, ?)";
  let last = window.last;
  let planned = entry(last + 1, said + 1_000_000, Some("Codex"));
  runner
    .look()
    .execute(add, (id as i64, last as i64 + 1, planned))
    .unwrap();
  let waits = runner.chat().await.id();
  let begun = json!({"agent": "Codex", "account": "codex", "model": null, "effort": null});
  let letter = |sent_at: u64, command: Option<&str>| {
    json!({"text": "Look.", "by": begun, "sent_at": sent_at, "command": command}).to_string()
  };
  let queued = said + 2_000_000;
  for (number, letter) in [letter(queued, None), letter(queued + 1, Some("compact"))]
    .iter()
    .enumerate()
  {
    let add = "INSERT INTO chat_waiting VALUES (?1, ?2, ?2, ?3, NULL, 0)";
    runner
      .look()
      .execute(add, (waits as i64, number as i64, letter))
      .unwrap();
  }
  let older = "DROP TABLE chat_entered; DROP TABLE chat_went_back; DROP TABLE worktrees_of_chats; ALTER TABLE chats DROP COLUMN written; PRAGMA user_version = 16;";
  drop(window);
  let look = runner.look();
  let folder = {
    let Runner { store, chats, folder } = runner;
    drop(chats);
    in_time(async {
      while Arc::strong_count(&store) > 1 {
        tokio::task::yield_now().await;
      }
    })
    .await;
    drop(store);
    look.execute_batch(older).unwrap();
    drop(look);
    folder
  };
  let runner = Runner::on(folder).await;
  let listed = runner.chats.listed(id).await.unwrap();
  assert_eq!(listed.written, said);
  assert!(listed.changed > said);
  let empty = runner.chats.listed(empty).await.unwrap();
  assert_eq!(empty.written, empty.begun);
  assert_eq!(runner.chats.listed(waits).await.unwrap().written, queued);
}

#[tokio::test]
async fn conversation_list_tells_of_a_turn_and_not_of_each_step() {
  let runner = Runner::new().await;
  let mut sidebar = Sidebar::new(&runner.chats).await;
  let mut window = Window::new(runner.chat().await, 0);
  let id = window.chat.id();
  sidebar.see(id, |_| true).await;
  let steps = (0..100).map(|number| call(&number.to_string(), "read_file", "a.rs"));
  let store = runner.store.clone();
  let agent = Script::new([part(async move |sent: Steps| {
    for step in steps {
      sent.send(step).await;
      store.write(|_| Ok(())).await.unwrap();
    }
    Ok(())
  })]);
  let heard = async {
    let mut count = 0;
    while !sidebar.chats[&id].title.starts_with("Go") || sidebar.chats[&id].now != Now::Idle {
      count += sidebar.hear().await.len();
    }
    count
  };
  let (count, _) = tokio::join!(heard, window.ask("Go.", by("Codex", &agent)));
  assert!(count <= 4, "{count}");
  sidebar.see_all(&runner).await;
}

#[tokio::test]
async fn conversation_list_leaves_nobody_with_an_old_state() {
  let runner = Runner::new().await;
  let chats = &runner.chats;
  let (one, other) = (runner.chat().await.id(), runner.chat().await.id());
  let mut sidebar = Sidebar::new(chats).await;
  assert!(sidebar.watch.next().now_or_never().is_none());
  let gone = runner.chat().await.id();
  for number in 0..50 {
    chats.rename(one, &format!("Name {number}")).await.unwrap();
  }
  chats.put_away(other, true).await.unwrap();
  chats.delete(gone).await.unwrap();
  let news = sidebar.hear().await;
  assert_eq!(news.len(), 3, "{news:?}");
  assert_eq!(news[2], ListNews::Gone(gone));
  assert_eq!(sidebar.chats[&one].title, "Name 49");
  assert!(sidebar.chats[&other].put_away);
  assert!(sidebar.watch.next().now_or_never().is_none());

  assert!(chats.rename(one, "Alone").now_or_never().is_none());
  sidebar.see(one, |chat| chat.title == "Alone").await;
  assert!(chats.delete(other).now_or_never().is_none());
  let is_gone = async {
    while !matches!(chats.chat(other).await, Err(ChatError::Gone)) {
      tokio::task::yield_now().await;
    }
  };
  in_time(is_gone).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn conversation_list_is_right_in_the_end_however_much_happens_at_once() {
  let runner = Runner::new().await;
  let chats = &runner.chats;
  let mut sidebar = Sidebar::new(chats).await;
  let working = (0..8).map(async |number| {
    let mut window = Window::new(runner.chat().await, 0);
    let id = window.chat.id();
    for turn in 0..5 {
      let agent = Script::new([does(vec![text("Hi.")])]);
      let name = format!("{number} {turn}");
      let (_, renamed, _) = tokio::join!(
        window.ask("Go.", by("Codex", &agent)),
        chats.rename(id, &name),
        chats.set_mode(id, Mode::Read),
      );
      renamed.unwrap();
    }
    if number % 2 == 0 {
      chats.delete(id).await.unwrap();
    }
  });
  let mut working = std::pin::pin!(join_all(working));
  loop {
    tokio::select! {
      _ = sidebar.hear() => {}
      _ = &mut working => break,
    }
  }
  assert_eq!(chats.all().await.unwrap().len(), 4);
  sidebar.see_all(&runner).await;
}

#[tokio::test]
async fn conversation_tells_all_that_its_helpers_have_sent() {
  let past = async |chat: &Chat| {
    let past = chat.past_helpers(|past: &mut Vec<Helped>, helped| past.push(helped.clone()));
    past.await.unwrap()
  };
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let helped = |helper, what| Helped { helper, what };
  let begins = |helper, task: &str| helped(helper, begins("Codex", task));
  let step = |helper, step| helped(helper, HelperNews::Step(step));
  let end = |helper| helped(helper, HelperNews::Ended(Ended::Done));
  let all = [
    begins(1, "Test it."),
    step(1, session("one")),
    step(1, text("I test.")),
    step(1, result("1", ToolAnswer::ok("a lot"))),
    end(1),
    begins(2, "Read it."),
    step(2, session("two")),
    end(2),
    begins(1, "Once more."),
    step(1, session("three")),
    step(1, Step::Context(10)),
    step(1, text("Gone")),
    step(1, Step::TakenBack(4)),
    step(1, call("2", "read_file", "a.rs")),
    helped(1, HelperNews::Ended(Ended::Stopped)),
  ];
  let sent = all.clone();
  let news = window.chat.helped();
  let agent = Script::new([part(async move |_| {
    for helped in sent {
      news.send(helped).await.unwrap();
    }
    Ok(())
  })]);
  window.ask("Go.", by("Claude Code", &agent)).await;
  assert_eq!(past(&window.chat).await, all);

  let id = window.chat.id();
  drop(window);
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  assert_eq!(past(&chat).await, all);
  runner.refuse("");
  let mut watch = chat.watch(0);
  up_to(&mut watch, |what| matches!(what, What::Ended(_))).await;
  chat.helped().send(begins(3, "Build it.")).await.unwrap();
  next(&mut watch).await;
  let expected = [&all[..], &[begins(3, "Build it.")]].concat();
  assert_eq!(past(&chat).await, expected);
  runner.take_all_again();
}
