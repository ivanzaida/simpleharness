//! What a chat knows of the files that its agents have changed.
//!
//! The `live_changes_...` tests run the installed Claude Code and Codex against a scripted model, with an empty folder for
//! their settings: no account, no cost.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc as blocking;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::future::{BoxFuture, join_all};
use rusqlite::Connection;
use serde_json::{Value, json};
use simpleharness_core::agent::{Agent, AgentError, ClaudeCode, Codex, Endpoint, Ran, Steps, Turn};
use simpleharness_core::conversation::{Answerer, Chat, Chats};
use simpleharness_core::event::{Ended, Step};
use simpleharness_core::secret::Secret;
use simpleharness_core::store::Store;
use simpleharness_core::tools::apply_patch::ApplyPatch;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::change::FileChange;
use simpleharness_core::tools::log::ToolLog;
use simpleharness_core::tools::text::Text;
use simpleharness_core::tools::tool::{Act, Call, Plan, Tool};
use simpleharness_core::tools::write_file::WriteFile;
use simpleharness_core::tools::{Desk, Door, ReadFile, Setup, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use simpleharness_link::approval::{FileChange as Shown, Part};
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::chat::{Changed, Message, Next, What};
use simpleharness_link::question::Who;
use tempfile::TempDir;
use tokio::sync::Notify;
use tokio::time::timeout;

use crate::support::model::{Model, Say};

async fn in_time<T>(work: impl Future<Output = T>) -> T {
  timeout(Duration::from_secs(60), work).await.expect("in time")
}

/// A runner with a database and a project.
struct Runner {
  store: Arc<Store>,
  chats: Chats,
  folder: TempDir,
}

impl Runner {
  async fn new() -> Self {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir(folder.path().join("app")).unwrap();
    Self::on(folder).await
  }

  async fn on(folder: TempDir) -> Self {
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let chats = Chats::open(store.clone()).await.unwrap();
    Self { store, chats, folder }
  }

  fn path(&self, path: &str) -> PathBuf {
    self.folder.path().join("app").join(path)
  }

  async fn begin(&self) -> Arc<Chat> {
    let project = self.path("");
    let begun = self.chats.begin(project.to_str().unwrap(), Mode::Autopilot);
    begun.await.unwrap()
  }

  async fn chat(&self) -> Room {
    self.room(self.begin().await)
  }

  fn room(&self, chat: Arc<Chat>) -> Room {
    self.room_with(chat, Vec::new())
  }

  /// The chat with our tools for files, and with these.
  fn room_with(&self, chat: Arc<Chat>, more: Vec<Arc<dyn Tool>>) -> Room {
    let log = self.folder.path().join(format!("{}.jsonl", chat.id()));
    let desk = Desk::open(Setup {
      workspace: self.path(""),
      trusted: Vec::new(),
      mode: Mode::Autopilot,
      log: ToolLog::open(&log).unwrap(),
      questions: chat.questions(),
      changes: chat.changes(),
    });
    let mut tools: Vec<Arc<dyn Tool>> = vec![Arc::new(ReadFile), Arc::new(WriteFile), Arc::new(ApplyPatch)];
    tools.extend(more);
    let desk = desk.unwrap();
    Room {
      project: self.path(""),
      door: Arc::new(Door::new(desk.clone(), vec![Arc::new(tools)])),
      desk,
      chat,
    }
  }

  /// The database, as another program sees it.
  fn look(&self) -> Connection {
    Connection::open(self.folder.path().join("a.db")).unwrap()
  }

  fn count(&self, table: &str) -> i64 {
    let count = format!("SELECT count(*) FROM {table}");
    self.look().query_row(&count, [], |row| row.get(0)).unwrap()
  }

  /// All texts that are kept, in order.
  fn texts(&self) -> Vec<String> {
    let look = self.look();
    let mut find = look.prepare("SELECT text FROM chat_texts ORDER BY text").unwrap();
    let texts = find.query_map([], |row| row.get(0)).unwrap();
    texts.map(Result::unwrap).collect()
  }

  /// From now on the database takes no row of this table in which these words are.
  fn refuse(&self, table: &str, column: &str, words: &str) {
    let trigger = format!(
      "CREATE TRIGGER full BEFORE INSERT ON {table} WHEN instr(NEW.{column}, '{words}') > 0
       BEGIN SELECT RAISE(ABORT, 'the disk is full'); END"
    );
    self.look().execute_batch(&trigger).unwrap();
  }

  fn take_all_again(&self) {
    self.look().execute_batch("DROP TRIGGER full").unwrap();
  }

  async fn is_saved(&self) {
    let saved = async {
      while !self.chats.working().is_empty() {
        tokio::task::yield_now().await;
      }
    };
    in_time(saved).await;
  }

  /// Ends without a word, and is started again. No room may be held any more.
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

/// A chat with its tools.
struct Room {
  project: PathBuf,
  chat: Arc<Chat>,
  desk: Arc<Desk>,
  door: Arc<Door>,
}

impl Room {
  async fn calls(&self, id: &str, tool: &str, arguments: Value) -> ToolAnswer {
    let call = ToolCall {
      id: id.into(),
      tool: tool.into(),
      arguments,
    };
    in_time(self.door.call("Codex", call)).await
  }

  async fn does(&self, id: &str, tool: &str, arguments: Value) {
    let answer = self.calls(id, tool, arguments).await;
    assert!(!answer.failed, "{}", answer.text);
  }

  async fn reads(&self, path: &str) {
    self.does("read", "read_file", json!({"path": path})).await;
  }

  async fn writes(&self, path: &str, content: &str) {
    self
      .does("write", "write_file", json!({"path": path, "content": content}))
      .await;
  }

  /// The lines of a patch between its first and its last.
  async fn patches(&self, patch: &str) {
    let patch = format!("*** Begin Patch\n{patch}\n*** End Patch");
    self.does("patch", "apply_patch", json!({"patch": patch})).await;
  }

  /// The files that are not as they were.
  fn files(&self) -> Vec<Edited> {
    self.chat.changed_files().borrow().to_vec()
  }

  /// The same, in a word each.
  fn in_short(&self) -> Vec<String> {
    self.files().iter().map(in_short).collect()
  }

  async fn compared(&self, path: &str) -> Option<Shown> {
    in_time(self.chat.file_change(path)).await.unwrap()
  }

  /// What as many calls have done, in order. Each is there before its call answers.
  async fn entries(&self, count: usize) -> Vec<Changed> {
    let mut watch = self.chat.watch(0);
    let mut changed = Vec::new();
    while changed.len() < count {
      let Next::Entries(entries) = in_time(watch.next()).await.unwrap() else {
        panic!("something was lost");
      };
      changed.extend(entries.into_iter().filter_map(|entry| match entry.what {
        What::Changed(changed) => Some(changed),
        _ => None,
      }));
    }
    assert_eq!(changed.len(), count);
    changed
  }

  async fn is_deleted(&self, runner: &Runner) {
    in_time(runner.chats.delete(self.chat.id())).await.unwrap();
  }
}

/// `+` is new, `-` is deleted, `~` is changed or moved. Then come the lines, if they are known.
fn in_short(file: &Edited) -> String {
  let how = match file.how {
    How::New => '+',
    How::Changed => '~',
    How::Deleted => '-',
  };
  let from = file
    .from
    .as_ref()
    .map(|from| format!(" from {from}"))
    .unwrap_or_default();
  let lines = file
    .lines
    .map(|Lines { added, removed }| format!(" +{added} -{removed}"));
  format!("{how}{}{from}{}", file.path, lines.unwrap_or_default())
}

fn who(agent: &str) -> Who {
  Who {
    agent: agent.into(),
    helper_of: None,
    helper: None,
  }
}

fn whole(text: &str) -> Option<Part<String>> {
  Some(Part::Whole(text.into()))
}

fn left_out(bytes: usize) -> Option<Part<String>> {
  Some(Part::LeftOut { bytes: bytes as u64 })
}

fn shown(path: &str, before: Option<Part<String>>, after: Option<Part<String>>) -> Option<Shown> {
  Some(Shown {
    path: path.into(),
    before,
    after,
  })
}

type Work = Box<dyn FnOnce(Turn, Steps) -> BoxFuture<'static, ()> + Send>;

/// An agent that does this in its only turn.
struct Does(Mutex<Option<Work>>);

impl Agent for Does {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    let work = self.0.lock().unwrap().take().expect("one turn");
    let work = work(turn, steps);
    Box::pin(async {
      work.await;
      Ok(Ran::default())
    })
  }
}

impl Room {
  /// Begins a turn of an agent that does this.
  async fn begins<F, W>(&self, work: F)
  where
    F: FnOnce(Turn, Steps) -> W + Send + 'static,
    W: Future<Output = ()> + Send + 'static,
  {
    let work: Work = Box::new(|turn, steps| Box::pin(work(turn, steps)));
    self.asks(Arc::new(Does(Mutex::new(Some(work))))).await;
  }

  async fn asks(&self, agent: Arc<dyn Agent>) {
    let by = Answerer {
      agent,
      name: "Codex".into(),
      account: "main".into(),
      model: None,
      effort: None,
      instructions: String::new(),
      workspace: self.project.clone(),
      tools: self.door.clone(),
    };
    let message = Message {
      text: "Tidy up.".into(),
      images: Vec::new(),
    };
    in_time(self.chat.say(message, by)).await.unwrap();
  }

  /// All that has happened up to the end of its first turn, and behind it up to the first change if there is none before.
  async fn story(&self) -> Vec<What> {
    let mut watch = self.chat.watch(0);
    let mut story = Vec::new();
    while !story.iter().any(|what| matches!(what, What::Ended(_)))
      || !story.iter().any(|what| matches!(what, What::Changed(_)))
    {
      let Next::Entries(entries) = in_time(watch.next()).await.unwrap() else {
        panic!("something was lost");
      };
      story.extend(entries.into_iter().map(|entry| entry.what));
    }
    story
  }
}

/// A tool that stops before it says what it would change, until the test lets it go on.
struct Slow {
  begun: Notify,
  goes_on: Mutex<blocking::Receiver<()>>,
}

impl Slow {
  fn new() -> (Arc<Self>, blocking::Sender<()>) {
    let (go_on, goes_on) = blocking::channel();
    let slow = Self {
      begun: Notify::new(),
      goes_on: Mutex::new(goes_on),
    };
    (Arc::new(slow), go_on)
  }
}

impl Tool for Slow {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "slow".into(),
      description: "Makes a file in its own time.".into(),
      parameters: json!({"type": "object", "properties": {}}),
    }
  }

  fn changes_files(&self) -> bool {
    true
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let change = FileChange {
      place: call.workspace.find("slow.txt")?,
      before: None,
      after: Some(Text::new("slow\n".into())),
      moved_from: None,
    };
    self.begun.notify_one();
    self.goes_on.lock().unwrap().recv().unwrap();
    Ok(Plan {
      needs: Vec::new(),
      act: Act::Change {
        changes: vec![change],
        answer: "Made it.".into(),
      },
    })
  }
}

#[tokio::test]
async fn changes_of_a_call_stand_before_its_result() {
  let runner = Runner::new().await;
  fs::write(runner.path("csv.rs"), "one\ntwo\nthree\n").unwrap();
  let room = runner.chat().await;
  room
    .begins(async |turn: Turn, steps: Steps| {
      for (id, tool, arguments) in [
        ("1", "read_file", json!({"path": "csv.rs"})),
        (
          "2",
          "write_file",
          json!({"path": "csv.rs", "content": "one\n2\nthree\n"}),
        ),
      ] {
        let call = ToolCall {
          id: id.into(),
          tool: tool.into(),
          arguments,
        };
        steps.send(Step::ToolCall(call.clone())).await;
        let answer = turn.tools.call("Codex", call).await;
        assert!(!answer.failed, "{answer:?}");
        steps.send(Step::ToolResult { id: id.into(), answer }).await;
      }
    })
    .await;
  let story = room.story().await;
  let at = story.iter().position(|what| matches!(what, What::Changed(_))).unwrap();
  let expected = Changed {
    call: "2".into(),
    files: vec![Edited {
      path: "csv.rs".into(),
      from: None,
      how: How::Changed,
      lines: Some(Lines { added: 1, removed: 1 }),
      who: who("Codex"),
    }],
  };
  assert_eq!(story[at], What::Changed(expected.clone()));
  assert!(
    matches!(&story[at - 1], What::Step(Step::ToolCall(call)) if call.id == "2"),
    "{story:?}"
  );
  assert!(
    matches!(&story[at + 1], What::Step(Step::ToolResult { id, .. }) if id == "2"),
    "{story:?}"
  );
  assert_eq!(room.files(), expected.files);
  let after = "one\n2\nthree\n";
  assert_eq!(
    room.compared("csv.rs").await,
    shown("csv.rs", whole("one\ntwo\nthree\n"), whole(after))
  );
  assert_eq!(room.compared("other.rs").await, None);
}

/// The file is changed, so the chat has to say so.
#[tokio::test]
async fn changes_of_a_call_that_was_stopped_are_told_all_the_same() {
  let runner = Runner::new().await;
  let (slow, go_on) = Slow::new();
  let room = runner.room_with(runner.begin().await, vec![slow.clone()]);
  room
    .begins(async |turn: Turn, _: Steps| {
      let call = ToolCall {
        id: "1".into(),
        tool: "slow".into(),
        arguments: json!({}),
      };
      turn.tools.call("Codex", call).await;
    })
    .await;
  in_time(slow.begun.notified()).await;
  in_time(room.chat.stop()).await;
  assert!(!runner.path("slow.txt").exists());
  go_on.send(()).unwrap();
  let story = room.story().await;
  let [.., What::Ended(Ended::Stopped), What::Changed(changed)] = &story[..] else {
    panic!("{story:?}");
  };
  assert_eq!(
    changed.files.iter().map(in_short).collect::<Vec<_>>(),
    ["+slow.txt +1 -0"]
  );
  assert_eq!(room.in_short(), ["+slow.txt +1 -0"]);
  assert_eq!(fs::read_to_string(runner.path("slow.txt")).unwrap(), "slow\n");
}

#[tokio::test]
async fn changes_hold_nobody_up_when_the_chat_is_gone() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  room.writes("a.txt", "a\n").await;
  room.is_deleted(&runner).await;
  room.writes("b.txt", "b\n").await;
  assert_eq!(fs::read_to_string(runner.path("b.txt")).unwrap(), "b\n");
  assert!(room.chat.file_change("a.txt").await.is_err());
  for table in ["chat_entries", "chat_files", "chat_texts"] {
    assert_eq!(runner.count(table), 0, "{table}");
  }

  // With the runner itself.
  let Room {
    chat,
    door,
    desk,
    project,
  } = runner.chat().await;
  drop((chat, room, runner.chats));
  let room = Room {
    chat: Runner::new().await.begin().await,
    door,
    desk,
    project,
  };
  room.writes("c.txt", "c\n").await;
}

#[tokio::test]
async fn changes_that_cannot_be_saved_hold_nobody_up_and_are_saved_later() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  // The entry and what belongs to it are saved together or not at all.
  runner.refuse("chat_texts", "text", "one");
  let begun = Instant::now();
  room.writes("a.txt", "one\n").await;
  room.writes("a.txt", "one\ntwo\n").await;
  assert!(begun.elapsed() < Duration::from_secs(20), "{:?}", begun.elapsed());
  assert_eq!(room.in_short(), ["+a.txt +2 -0"]);
  assert_eq!(room.compared("a.txt").await, shown("a.txt", None, whole("one\ntwo\n")));
  for table in ["chat_entries", "chat_files", "chat_texts"] {
    assert_eq!(runner.count(table), 0, "{table}");
  }
  runner.take_all_again();
  runner.is_saved().await;
  assert_eq!(
    (runner.count("chat_entries"), runner.texts()),
    (2, vec!["one\ntwo\n".into()])
  );
}

#[tokio::test]
async fn changes_are_listed_until_a_file_is_as_it_was() {
  let runner = Runner::new().await;
  for (path, text) in [("a.txt", "one\ntwo\n"), ("b.txt", "b\n"), ("c.txt", "c\n")] {
    fs::write(runner.path(path), text).unwrap();
  }
  let room = runner.chat().await;
  assert!(room.files().is_empty());
  for path in ["a.txt", "b.txt", "c.txt"] {
    room.reads(path).await;
  }
  room.writes("a.txt", "one\n2\n").await;
  room
    .patches("*** Delete File: c.txt\n*** Update File: b.txt\n*** Move to: sub/B.txt\n@@\n-b\n+b\n+more")
    .await;
  room.writes("new.txt", "new\n").await;
  assert_eq!(
    room.in_short(),
    [
      "~a.txt +1 -1",
      "-c.txt +0 -1",
      "~sub/B.txt from b.txt +1 -0",
      "+new.txt +1 -0"
    ]
  );
  assert_eq!(
    room.compared("sub/B.txt").await,
    shown("sub/B.txt", whole("b\n"), whole("b\nmore\n"))
  );
  assert_eq!(room.compared("c.txt").await, shown("c.txt", whole("c\n"), None));
  assert_eq!(room.compared("b.txt").await, None);

  // Counted from what it was at first.
  room.writes("a.txt", "one\n2\n3\n").await;
  room.patches("*** Delete File: new.txt").await;
  assert_eq!(room.in_short()[0], "~a.txt +2 -1");
  room.writes(&runner.path("A.TXT").to_string_lossy(), "one\ntwo\n").await;
  room.writes("C.txt", "c\n").await;
  room
    .patches("*** Update File: sub/B.txt\n*** Move to: b.txt\n@@\n b\n-more")
    .await;
  assert!(room.files().is_empty(), "{:?}", room.files());
  assert_eq!(room.compared("a.txt").await, None);
  let entries = room.entries(8).await;
  let entries: Vec<Vec<_>> = entries
    .iter()
    .map(|entry| entry.files.iter().map(in_short).collect())
    .collect();
  assert_eq!(entries[1], ["-c.txt +0 -1", "~sub/B.txt from b.txt +1 -0"]);
  assert_eq!(entries[3], ["~a.txt +1 -0"]);
  assert_eq!(entries[7], ["~b.txt from sub/B.txt +0 -1"]);
  // The texts that nobody needs any more are gone as well.
  runner.is_saved().await;
  assert_eq!(runner.texts(), [""; 0]);
}

/// Each has the files of the others in its list.
#[tokio::test]
async fn changes_name_who_made_them() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  room.writes("a.txt", "a\n").await;
  room.writes("b.txt", "b\n").await;
  let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(ReadFile), Arc::new(WriteFile)];
  let helper = Room {
    door: Arc::new(Door::for_helper(room.desk.clone(), vec![Arc::new(tools)], 3, "Codex")),
    desk: room.desk.clone(),
    chat: room.chat.clone(),
    project: room.project.clone(),
  };
  helper.reads("a.txt").await;
  helper.writes("a.txt", "A\n").await;
  let by: Vec<_> = room.files().into_iter().map(|file| (file.path, file.who)).collect();
  let helping = Who {
    helper_of: Some("Codex".into()),
    helper: Some(3),
    ..who("Codex")
  };
  assert_eq!(by, [("a.txt".into(), helping), ("b.txt".into(), who("Codex"))]);
}

#[tokio::test]
async fn changes_do_not_keep_keys_or_what_is_too_large() {
  const MB: usize = 1024 * 1024;
  let runner = Runner::new().await;
  let line = |letter: &str| letter.repeat(63) + "\n";
  let large = line("a").repeat(MB / 64);
  fs::write(runner.path(".env"), "KEY=secret-one\n").unwrap();
  fs::write(runner.path("large.txt"), &large).unwrap();
  let room = runner.chat().await;
  room.reads(".env").await;
  room
    .does("read", "read_file", json!({"path": "large.txt", "limit": 1}))
    .await;
  room.writes(".env", "KEY=secret-two\nMORE=1\n").await;
  room.writes("large.txt", &(large.clone() + "b")).await;
  room
    .patches("*** Update File: .env\n*** Move to: notes.txt\n@@\n KEY=secret-two")
    .await;
  room.writes("notes.txt", "KEY=secret-three\n").await;
  // As it is, without a word on the lines.
  assert_eq!(room.in_short(), ["~notes.txt from .env", "~large.txt"]);
  assert_eq!(
    room.compared("notes.txt").await,
    shown("notes.txt", left_out(15), left_out(17))
  );
  assert_eq!(
    room.compared("large.txt").await,
    shown("large.txt", left_out(MB), left_out(MB + 1))
  );
  let entries = room.entries(4).await;
  let entries: Vec<_> = entries.iter().map(|entry| in_short(&entry.files[0])).collect();
  assert_eq!(
    entries,
    [
      "~.env +2 -1",
      "~large.txt +1 -0",
      "~notes.txt from .env +0 -0",
      "~notes.txt +1 -2"
    ]
  );
  runner.is_saved().await;
  // Only what the large one was, for it may be smaller again.
  assert_eq!(runner.texts(), [large.as_str()]);

  room.writes("large.txt", "a\n").await;
  assert_eq!(room.in_short()[1], format!("~large.txt +1 -{}", MB / 64));
  room.writes("large.txt", &(large.clone() + "b")).await;
  room
    .patches("*** Update File: notes.txt\n*** Move to: .env\n@@\n-KEY=secret-three\n+KEY=secret-one")
    .await;
  room.writes("large.txt", &large).await;
  // Their hashes tell that they are as they were.
  assert_eq!(room.in_short(), [""; 0]);
  runner.is_saved().await;
  let database = fs::read(runner.folder.path().join("a.db")).unwrap();
  let journal = fs::read(runner.folder.path().join("a.db-wal")).unwrap_or_default();
  for bytes in [database, journal] {
    assert!(!bytes.windows(7).any(|bytes| bytes == b"secret-"));
  }
}

/// By now it is what stands in the file with the keys, also if it was saved when it did not yet.
#[tokio::test]
async fn changes_do_not_keep_a_text_that_was_moved_to_where_keys_are() {
  let runner = Runner::new().await;
  let texts = ["KEY=secret-one\n", "KEY=secret-two\n"];
  let room = runner.chat().await;
  fs::write(runner.path(".env"), "KEY=secret-zero\n").unwrap();
  room.reads(".env").await;
  // To where nothing is, over the one that is there, and to where one was. Then where the text is seen, and how.
  let moves = [
    ("settings.txt", "more/.env", "more/.env", "~more/.env from settings.txt"),
    ("local.txt", ".env", "local.txt", "-local.txt"),
    ("others.txt", ".env", "others.txt", "-others.txt"),
  ];
  for (from, to, path, seen) in moves {
    fs::write(runner.path(from), texts[0]).unwrap();
    room.reads(from).await;
    room.writes(from, texts[1]).await;
    runner.is_saved().await;
    assert_eq!(runner.texts(), texts, "{from}");
    let patch = format!("*** Update File: {from}\n*** Move to: {to}\n@@\n KEY=secret-two");
    room.patches(&patch).await;
    let files = room.in_short();
    assert!(files.contains(&seen.into()), "{from}: {files:?}");
    assert_eq!(room.compared(path).await.unwrap().before, left_out(15), "{from}");
    runner.is_saved().await;
    assert_eq!(runner.texts(), [""; 0], "{from}");
    if from == "local.txt" {
      room.patches("*** Delete File: .env").await;
    }
  }
}

#[tokio::test]
async fn changes_are_known_again_after_a_crash() {
  let runner = Runner::new().await;
  fs::write(runner.path("a.txt"), "one\n").unwrap();
  let room = runner.chat().await;
  let id = room.chat.id();
  room.reads("a.txt").await;
  room.writes("a.txt", "two\n").await;
  room.writes("b.txt", "b\n").await;
  runner.is_saved().await;
  // This one the crash takes, and all of it.
  runner.refuse("chat_entries", "entry", "c.txt");
  room.writes("c.txt", "c\n").await;
  assert_eq!(room.in_short().len(), 3);
  drop(room);
  let runner = runner.crash().await;
  runner.take_all_again();
  let room = runner.room(in_time(runner.chats.chat(id)).await.unwrap());
  assert_eq!(room.in_short(), ["~a.txt +1 -1", "+b.txt +1 -0"]);
  assert_eq!(
    room.compared("a.txt").await,
    shown("a.txt", whole("one\n"), whole("two\n"))
  );

  // It goes on from what the file was in the beginning.
  room.reads("a.txt").await;
  room.writes("a.txt", "one\ntwo\n").await;
  assert_eq!(room.in_short(), ["~a.txt +1 -0", "+b.txt +1 -0"]);
  assert_eq!(
    room.compared("a.txt").await,
    shown("a.txt", whole("one\n"), whole("one\ntwo\n"))
  );
  runner.is_saved().await;
  assert_eq!(runner.texts(), ["b\n", "one\n", "one\ntwo\n"]);
}

/// While the next change is saved and takes the texts of the one before it away.
#[tokio::test(flavor = "multi_thread")]
async fn changes_can_be_looked_at_while_a_file_is_changed() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  room.writes("a.txt", "0\n").await;
  let writing = async {
    for number in 1..100 {
      room.writes("a.txt", &format!("{number}\n")).await;
      tokio::task::yield_now().await;
    }
  };
  let looking = async {
    let mut seen = 0;
    while seen < 99 {
      let Some(Shown {
        before: None,
        after: Some(Part::Whole(text)),
        ..
      }) = room.compared("a.txt").await
      else {
        panic!("its text is not there");
      };
      let number = text.trim_end().parse().unwrap();
      assert!(number >= seen);
      seen = number;
    }
  };
  in_time(async { tokio::join!(writing, looking) }).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_of_ten_chats_at_once_are_all_told() {
  let runner = Runner::new().await;
  let text = |chat: usize, number: usize| {
    let lines = (0..4000).map(|line| format!("line {line} of {}\n", if line % 40 == number { chat } else { 0 }));
    lines.collect::<String>()
  };
  let works = async |chat: usize| {
    let room = runner.chat().await;
    let path = format!("{chat}.txt");
    for number in 0..10 {
      room.writes(&path, &text(chat + 1, number)).await;
    }
    let entries = room.entries(10).await;
    assert_eq!(in_short(&entries[0].files[0]), format!("+{path} +4000 -0"));
    for entry in &entries[1..] {
      assert_eq!(in_short(&entry.files[0]), format!("~{path} +200 -200"));
    }
    assert_eq!(room.in_short(), [format!("+{path} +4000 -0")]);
  };
  let begun = Instant::now();
  in_time(join_all((0..10).map(works))).await;
  println!("{:?}", begun.elapsed());
  runner.is_saved().await;
  assert_eq!((runner.count("chat_files"), runner.texts().len()), (10, 10));
}

/// The agent writes these files, each with a call of its own. Gives the ids of the calls, by the steps and by the changes.
async fn ids_of(agent: Arc<dyn Agent>, files: &[&str]) -> [BTreeMap<String, String>; 2] {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  room.asks(agent).await;
  let story = room.story().await;
  assert_eq!(story.last(), Some(&What::Ended(Ended::Done)), "{story:?}");
  let (mut steps, mut changes) = (BTreeMap::new(), BTreeMap::new());
  for what in &story {
    match what {
      What::Step(Step::ToolCall(call)) => {
        steps.insert(call.arguments["path"].as_str().unwrap().to_owned(), call.id.clone());
      }
      What::Changed(entry) => {
        changes.insert(entry.files[0].path.clone(), entry.call.clone());
      }
      // The change was there before the answer.
      What::Step(Step::ToolResult { id, .. }) => {
        let (path, _) = steps.iter().find(|(_, step)| *step == id).unwrap();
        assert!(changes.contains_key(path), "{story:?}");
      }
      _ => {}
    }
  }
  for named in [&steps, &changes] {
    assert!(named.keys().eq(files), "{story:?}");
  }
  [steps, changes]
}

fn endpoint(model: &Model) -> Endpoint {
  Endpoint {
    url: model.url.clone(),
    key: Secret::new("made-up"),
  }
}

fn writes(path: &str) -> Say {
  Say::call("mcp__harness__write_file", json!({"path": path, "content": "text\n"}))
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_changes_of_claude_code_name_its_steps() {
  let folder = tempfile::tempdir().unwrap();
  let model = Model::start([writes("a.txt"), writes("b.txt"), Say::text("Done.")]).await;
  let agent = ClaudeCode::new(Some(folder.path().into())).with_endpoint(endpoint(&model));
  let [steps, changes] = ids_of(Arc::new(agent), &["a.txt", "b.txt"]).await;
  assert_eq!(changes, steps);
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_changes_of_codex_name_no_wrong_step() {
  let folder = tempfile::tempdir().unwrap();
  // Directly, and two at once from a script.
  let code = "await Promise.all(['b.txt', 'c.txt'].map(path =>
    tools.mcp__harness__write_file({path, content: 'text'})));";
  let model = Model::start([writes("a.txt"), Say::Code(code.into()), Say::text("Done.")]).await;
  let agent = Codex::new(Some(folder.path().into())).with_endpoint(endpoint(&model));
  let [steps, changes] = ids_of(Arc::new(agent), &["a.txt", "b.txt", "c.txt"]).await;
  // Codex does not tell us which step a call is.
  let steps: BTreeSet<_> = steps.values().collect();
  let changes: BTreeSet<_> = changes.values().collect();
  assert_eq!(changes.len(), 3, "{changes:?}");
  assert!(changes.is_disjoint(&steps), "{changes:?} {steps:?}");
}
