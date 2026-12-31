use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::future::pending;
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
use simpleharness_link::chat::{Begun, Changed, Message, Next, Outcome, What};
use simpleharness_link::question::Who;
use simpleharness_link::turn::{Helped, HelperNews};
use tempfile::TempDir;
use tokio::sync::Notify;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::support::NoCommands;
use crate::support::files::nobody_changes;
use crate::support::model::{Model, Say};

mod going_back;

async fn in_time<T>(work: impl Future<Output = T>) -> T {
  timeout(Duration::from_secs(60), work).await.expect("in time")
}

/// Without a pause between two looks, for a call does not wait for anybody.
async fn until(is_so: impl Fn() -> bool) {
  while !is_so() {
    tokio::task::yield_now().await;
  }
}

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

  fn room_with(&self, chat: Arc<Chat>, more: Vec<Arc<dyn Tool>>) -> Room {
    let log = self.folder.path().join(format!("{}.jsonl", chat.id()));
    let desk = Desk::open(Setup {
      workspace: self.path(""),
      trusted: Vec::new(),
      data: None,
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

  fn look(&self) -> Connection {
    Connection::open(self.folder.path().join("a.db")).unwrap()
  }

  fn count(&self, table: &str) -> i64 {
    let count = format!("SELECT count(*) FROM {table}");
    self.look().query_row(&count, [], |row| row.get(0)).unwrap()
  }

  fn texts(&self) -> Vec<String> {
    let look = self.look();
    let mut find = look.prepare("SELECT text FROM chat_texts ORDER BY text").unwrap();
    let texts = find.query_map([], |row| row.get(0)).unwrap();
    texts.map(Result::unwrap).collect()
  }

  fn loses_changes(&self) {
    self.refuse("chat_entries", "entry", "\"changed\"");
  }

  /// For each file the new one, then the old one.
  fn beside(&self) -> Vec<PathBuf> {
    let last = "SELECT note FROM chat_notes ORDER BY id DESC LIMIT 1";
    let note: String = self.look().query_row(last, [], |row| row.get(0)).unwrap();
    let note: Value = serde_json::from_str(&note).unwrap();
    let beside = note["beside"].as_array().unwrap().iter();
    beside.map(|path| path.as_str().unwrap().into()).collect()
  }

  fn holds(&self) -> usize {
    fs::read_dir(self.path("")).unwrap().count()
  }

  fn disk(&self) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let mut folders = vec![self.path("")];
    while let Some(folder) = folders.pop() {
      for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
          folders.push(path);
        } else {
          let shown = path
            .strip_prefix(self.path(""))
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
          files.insert(shown, fs::read_to_string(&path).unwrap());
        }
      }
    }
    files
  }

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

  /// It waits until nobody else has the store, so no room may be held any more.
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
    let database = Connection::open(folder.path().join("a.db")).unwrap();
    database.execute_batch("DROP TRIGGER IF EXISTS full").unwrap();
    drop(database);
    Self::on(folder).await
  }
}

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

  async fn is_refused(&self, path: &str) -> String {
    let arguments = json!({"path": path, "content": "text\n"});
    let answer = self.calls("write", "write_file", arguments).await;
    assert!(answer.failed, "{}", answer.text);
    let left = fs::read_dir(&self.project)
      .unwrap()
      .map(|entry| entry.unwrap().file_name());
    let ours = left.filter(|name| name == path || name.to_string_lossy().starts_with(".simple"));
    assert_eq!(ours.count(), 0);
    answer.text
  }

  async fn patches(&self, patch: &str) {
    let patch = format!("*** Begin Patch\n{patch}\n*** End Patch");
    self.does("patch", "apply_patch", json!({"patch": patch})).await;
  }

  fn files(&self) -> Vec<Edited> {
    self.chat.changed_files().borrow().to_vec()
  }

  fn in_short(&self) -> Vec<String> {
    self.files().iter().map(in_short).collect()
  }

  async fn compared(&self, path: &str) -> Option<Shown> {
    in_time(self.chat.file_change(path)).await.unwrap()
  }

  async fn entries(&self, count: usize) -> Vec<Changed> {
    let mut watch = self.chat.watch(0);
    let mut changed = Vec::new();
    while changed.len() < count {
      let (Next::Entries(entries) | Next::Waiting { entries, .. }) = in_time(watch.next()).await.unwrap() else {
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
    script: None,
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

fn tidy_up() -> Message {
  Message {
    text: "Tidy up.".into(),
    images: Vec::new(),
    command: None,
    device: None,
  }
}

type Work = Box<dyn FnOnce(Turn, Steps) -> BoxFuture<'static, ()> + Send>;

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
  async fn begins<F, W>(&self, work: F)
  where
    F: FnOnce(Turn, Steps) -> W + Send + 'static,
    W: Future<Output = ()> + Send + 'static,
  {
    let work: Work = Box::new(|turn, steps| Box::pin(work(turn, steps)));
    self.asks(Arc::new(Does(Mutex::new(Some(work))))).await;
  }

  async fn asks(&self, agent: Arc<dyn Agent>) {
    in_time(self.chat.say(tidy_up(), self.by(agent))).await.unwrap();
  }

  fn by(&self, agent: Arc<dyn Agent>) -> Answerer {
    Answerer {
      agent,
      name: "Codex".into(),
      account: "main".into(),
      model: None,
      effort: None,
      instructions: String::new(),
      workspace: self.project.clone(),
      tools: self.door.clone(),
      commands: Arc::new(NoCommands),
      around: Arc::new(()),
    }
  }

  async fn story(&self) -> Vec<What> {
    let mut watch = self.chat.watch(0);
    let mut story = Vec::new();
    while !story.iter().any(|what| matches!(what, What::Ended(_)))
      || !story.iter().any(|what| matches!(what, What::Changed(_)))
    {
      let (Next::Entries(entries) | Next::Waiting { entries, .. }) = in_time(watch.next()).await.unwrap() else {
        panic!("something was lost");
      };
      story.extend(entries.into_iter().map(|entry| entry.what));
    }
    story
  }
}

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
      has_secret: false,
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

#[tokio::test]
async fn changes_of_a_call_that_was_stopped_are_told_all_the_same() {
  // Nothing holds the call up when it writes, so it gets more to do until the stop comes before its end.
  for count in [100, 400, 1600] {
    let runner = Runner::new().await;
    let room = runner.chat().await;
    let patch = format!("*** Begin Patch\n{}*** End Patch", new_files(count));
    room
      .begins(async move |turn: Turn, _: Steps| {
        let call = ToolCall {
          id: "1".into(),
          tool: "apply_patch".into(),
          arguments: json!({"patch": patch}),
        };
        turn.tools.call("Codex", call).await;
        pending().await
      })
      .await;
    in_time(until(|| runner.holds() > 0)).await;
    in_time(room.chat.stop()).await;
    let story = room.story().await;
    assert_eq!((room.files().len(), runner.disk().len()), (count, count));
    match &story[2..] {
      [What::Ended(Ended::Stopped), What::Changed(changed)] => {
        assert_eq!(changed.files, room.files());
        return;
      }
      [What::Changed(_), What::Ended(Ended::Stopped)] => {}
      other => panic!("{other:?}"),
    }
  }
  panic!("each call was over before it was stopped");
}

#[tokio::test]
async fn changes_of_a_call_that_was_stopped_before_it_had_its_note_are_not_made() {
  let runner = Runner::new().await;
  let (slow, go_on) = Slow::new();
  let room = runner.room_with(runner.begin().await, vec![slow.clone()]);
  let gone = CancellationToken::new();
  let guard = gone.clone().drop_guard();
  room
    .begins(async move |turn: Turn, _: Steps| {
      let _guard = guard;
      let call = ToolCall {
        id: "1".into(),
        tool: "slow".into(),
        arguments: json!({}),
      };
      turn.tools.call("Codex", call).await;
    })
    .await;
  in_time(slow.begun.notified()).await;
  let other_program = runner.look();
  other_program.execute_batch("BEGIN IMMEDIATE").unwrap();
  go_on.send(()).unwrap();
  let lets_go = async {
    gone.cancelled().await;
    other_program.execute_batch("COMMIT").unwrap();
  };
  in_time(async { tokio::join!(room.chat.stop(), lets_go) }).await;
  room.writes("next.txt", "next\n").await;
  assert_eq!(runner.disk(), disk([("next.txt", "next\n")]));
  let story = room.story().await;
  assert!(
    matches!(&story[2..], [What::Ended(Ended::Stopped), What::Changed(_)]),
    "{story:?}"
  );
  assert_eq!(room.in_short(), ["+next.txt +1 -0"]);
  runner.is_saved().await;
  assert_eq!(runner.count("chat_notes"), 0);
}

#[tokio::test]
async fn changes_are_refused_when_the_chat_is_gone() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  room.writes("a.txt", "a\n").await;
  room.is_deleted(&runner).await;
  let refusal = room.is_refused("b.txt").await;
  assert!(
    refusal.contains("this chat is no longer there. So nothing was changed."),
    "{refusal}"
  );
  assert!(room.chat.file_change("a.txt").await.is_err());
  for table in ["chat_entries", "chat_files", "chat_texts", "chat_notes"] {
    assert_eq!(runner.count(table), 0, "{table}");
  }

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
  let refusal = room.is_refused("c.txt").await;
  assert!(refusal.contains("is closed. Nothing was changed."), "{refusal}");
}

#[tokio::test]
async fn changes_that_cannot_be_saved_hold_nobody_up_and_are_saved_later() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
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
  runner.is_saved().await;
  assert_eq!(runner.texts(), [""; 0]);
}

#[tokio::test]
async fn changes_with_a_pre_epoch_time_do_not_prevent_saving_the_next_edit() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  room.writes("a.txt", "one\n").await;
  room.chat.all_saved().await;
  let path = runner.path("a.txt");
  fs::write(&path, "two\n").unwrap();
  let time = std::time::UNIX_EPOCH - Duration::from_secs(86400);
  fs::File::options()
    .write(true)
    .open(path)
    .unwrap()
    .set_modified(time)
    .unwrap();
  room.chat.refresh_changes();
  in_time(until(|| room.in_short() == ["+a.txt"])).await;
  room.writes("b.txt", "three\n").await;
  room.chat.all_saved().await;
  assert_eq!(runner.count("chat_notes"), 0);
  let (_runner, room) = runner.next(room).await;
  assert_eq!(room.in_short(), ["+a.txt", "+b.txt +1 -0"]);
  assert_eq!(room.compared("b.txt").await, shown("b.txt", None, whole("three\n")));
}

#[tokio::test]
async fn changes_keep_the_refreshed_totals_when_a_drive_is_missing_after_restart() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  room.writes("temporary", "one\ntwo\n").await;
  room.writes("local", "three\n").await;
  room.chat.all_saved().await;
  let entries = runner.count("chat_entries");
  fs::remove_file(runner.path("temporary")).unwrap();
  room.chat.refresh_changes();
  in_time(until(|| room.in_short() == ["+local +1 -0"])).await;
  room.chat.all_saved().await;
  assert_eq!(runner.count("chat_entries"), entries);

  let mut disks = ('A'..='Z').rev().map(|letter| match cfg!(windows) {
    true => format!(r"\\?\{letter}:\"),
    false => format!("/Volumes/no disk {letter}/"),
  });
  let gone = disks.find(|disk| fs::metadata(disk).is_err()).unwrap();
  let path = format!("{gone}temporary");
  runner
    .look()
    .execute(
      "UPDATE chat_files SET files = json_set(files, '$[0].is.full', ?)",
      [path],
    )
    .unwrap();
  let (runner, room) = runner.next(room).await;
  assert_eq!(room.in_short(), ["+local +1 -0"]);
  fs::remove_file(runner.path("local")).unwrap();
  room.chat.refresh_changes();
  in_time(until(|| room.files().is_empty())).await;
  assert_eq!(runner.texts(), ["one\ntwo\n", "three\n"]);
}

#[tokio::test]
async fn changes_follow_deletions_and_reappearances_across_restarts() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  let path = runner.path("a.txt");
  fs::write(&path, "first\n").unwrap();
  room.reads("a.txt").await;
  room.writes("a.txt", "second\n").await;
  room.writes("tree/new.txt", "row\n").await;
  room.chat.all_saved().await;
  fs::remove_file(&path).unwrap();
  fs::remove_dir_all(runner.path("tree")).unwrap();
  let (runner, room) = runner.next(room).await;
  room.chat.refresh_changes();
  in_time(until(|| room.in_short() == ["-a.txt"])).await;
  assert_eq!(room.files()[0].who, who(""));
  assert_eq!(room.compared("a.txt").await, shown("a.txt", whole("first\n"), None));
  assert_eq!(room.compared("tree/new.txt").await, None);

  fs::write(&path, "first\n").unwrap();
  room.chat.refresh_changes();
  in_time(until(|| room.files().is_empty())).await;
  fs::write(&path, "by someone else").unwrap();
  fs::create_dir(runner.path("tree")).unwrap();
  fs::write(runner.path("tree/new.txt"), "different").unwrap();
  room.chat.refresh_changes();
  in_time(until(|| room.files().len() == 2)).await;
  assert_eq!(room.in_short(), ["~a.txt", "+tree/new.txt"]);
  assert_eq!(
    room.compared("a.txt").await,
    shown("a.txt", whole("first\n"), left_out(15))
  );
  assert_eq!(
    room.compared("tree/new.txt").await,
    shown("tree/new.txt", None, left_out(9))
  );
  fs::write(&path, "second\n").unwrap();
  room.chat.refresh_changes();
  in_time(until(|| room.files()[0].lines.is_some())).await;
  assert_eq!(room.files()[0].who, who("Codex"));
  assert_eq!(
    room.compared("a.txt").await,
    shown("a.txt", whole("first\n"), whole("second\n"))
  );
  room.reads("a.txt").await;
  room.patches("*** Delete File: a.txt").await;
  fs::write(path, "first\n").unwrap();
  room.chat.refresh_changes();
  in_time(until(|| room.in_short() == ["+tree/new.txt"])).await;
}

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
  fs::remove_file(runner.path("a.txt")).unwrap();
  room.chat.refresh_changes();
  in_time(until(|| room.files().len() == 1)).await;
  assert_eq!(room.in_short(), ["+b.txt +1 -0"]);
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
  assert_eq!(runner.texts(), [large.as_str()]);

  room.writes("large.txt", "a\n").await;
  assert_eq!(room.in_short()[1], format!("~large.txt +1 -{}", MB / 64));
  room.writes("large.txt", &(large.clone() + "b")).await;
  room
    .patches("*** Update File: notes.txt\n*** Move to: .env\n@@\n-KEY=secret-three\n+KEY=secret-one")
    .await;
  room.writes("large.txt", &large).await;
  assert_eq!(room.in_short(), [""; 0]);
  runner.is_saved().await;
  let database = fs::read(runner.folder.path().join("a.db")).unwrap();
  let journal = fs::read(runner.folder.path().join("a.db-wal")).unwrap_or_default();
  for bytes in [database, journal] {
    assert!(!bytes.windows(7).any(|bytes| bytes == b"secret-"));
  }
}

#[tokio::test]
async fn changes_do_not_keep_a_text_that_was_moved_to_where_keys_are() {
  let runner = Runner::new().await;
  let texts = ["KEY=secret-one\n", "KEY=secret-two\n"];
  let room = runner.chat().await;
  fs::write(runner.path(".env"), "KEY=secret-zero\n").unwrap();
  room.reads(".env").await;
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
  drop(room);
  let runner = runner.crash().await;
  let room = runner.room(in_time(runner.chats.chat(id)).await.unwrap());
  assert_eq!(room.in_short(), ["~a.txt +1 -1", "+b.txt +1 -0"]);
  assert_eq!(
    room.compared("a.txt").await,
    shown("a.txt", whole("one\n"), whole("two\n"))
  );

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

impl Runner {
  async fn working(&self) -> Room {
    for (path, text) in [("a.txt", "a\n"), ("b.txt", "b\n"), (".env", "KEY=secret-one\n")] {
      fs::write(self.path(path), text).unwrap();
    }
    let room = self.chat().await;
    room.begins(async |_, _| pending().await).await;
    for path in ["a.txt", "b.txt", ".env"] {
      room.reads(path).await;
    }
    self.loses_changes();
    room
  }

  async fn next(self, room: Room) -> (Self, Room) {
    let id = room.chat.id();
    drop(room);
    let runner = self.crash().await;
    let room = runner.room(in_time(runner.chats.chat(id)).await.unwrap());
    assert_eq!(runner.count("chat_notes"), 0);
    (runner, room)
  }

  async fn outcome(&self) -> Option<Outcome> {
    let chats = self.chats.list(self.path("").to_str().unwrap()).await.unwrap();
    assert_eq!(chats.len(), 1);
    chats[0].ended
  }
}

impl Room {
  async fn end(&self) -> Vec<What> {
    let mut story = Vec::new();
    let mut watch = self.chat.watch(0);
    while story.last() != Some(&What::Ended(Ended::Interrupted)) {
      let (Next::Entries(entries) | Next::Waiting { entries, .. }) = in_time(watch.next()).await.unwrap() else {
        panic!("something was lost");
      };
      story.extend(entries.into_iter().map(|entry| entry.what));
    }
    assert!(matches!(&story[..2], [What::Said(_), What::Begun(_)]), "{story:?}");
    story.pop();
    story.split_off(2)
  }
}

fn new_files(count: usize) -> String {
  (0..count)
    .map(|number| format!("*** Add File: new-{number}.txt\n+new\n"))
    .collect()
}

fn disk<const N: usize>(files: [(&str, &str); N]) -> BTreeMap<String, String> {
  files.map(|(path, text)| (path.to_owned(), text.to_owned())).into()
}

const FOUR: &str = "*** Update File: a.txt\n@@\n-a\n+A\n*** Update File: b.txt\n*** Move to: c.txt\n@@\n-b\n+c
*** Add File: sub/d.txt\n+d";

#[tokio::test]
async fn changes_that_a_crash_cut_off_are_known_as_far_as_they_were_done() {
  let cases: [(&[&str], &[&str]); 5] = [
    (&[], &[]),
    (&["a.txt"], &["~a.txt +1 -1"]),
    (&["a.txt", "c.txt"], &["~a.txt +1 -1", "+c.txt +1 -0"]),
    (
      &["a.txt", "c.txt", "b.txt"],
      &["~a.txt +1 -1", "~c.txt from b.txt +1 -1"],
    ),
    (
      &["a.txt", "c.txt", "b.txt", "sub/d.txt"],
      &["~a.txt +1 -1", "~c.txt from b.txt +1 -1", "+sub/d.txt +1 -0"],
    ),
  ];
  for (done, said) in cases {
    let runner = Runner::new().await;
    let room = runner.working().await;
    let before = runner.disk();
    room.patches(FOUR).await;
    let after = runner.disk();
    let beside = runner.beside();
    let order = ["a.txt", "c.txt", "b.txt", "sub/d.txt"];
    assert_eq!(beside.len(), 2 * order.len());
    for (path, beside) in order.into_iter().zip(beside.chunks(2)) {
      // The copies of the old ones go when all is done.
      if let Some(old) = before.get(path).filter(|_| done.len() < 4) {
        fs::write(&beside[1], old).unwrap();
      }
      if done.contains(&path) {
        continue;
      }
      if let Some(new) = after.get(path) {
        fs::write(&beside[0], new).unwrap();
      }
      match before.get(path) {
        Some(old) => fs::write(runner.path(path), old).unwrap(),
        None => fs::remove_file(runner.path(path)).unwrap(),
      }
    }

    let (runner, room) = runner.next(room).await;
    let mut expected = before.clone();
    for path in done {
      match after.get(*path) {
        Some(text) => expected.insert(path.to_string(), text.clone()),
        None => expected.remove(*path),
      };
    }
    assert_eq!(runner.disk(), expected, "{done:?}");
    assert_eq!(room.in_short(), said, "{done:?}");
    assert_eq!(runner.outcome().await, Some(Outcome::Interrupted));
    match &room.end().await[..] {
      [] => assert!(said.is_empty()),
      [What::Changed(Changed { call, files })] => {
        assert_eq!((&**call, files), ("patch", &room.files()));
        assert!(files.iter().all(|file| file.who == who("Codex")));
      }
      other => panic!("{other:?}"),
    }
    for path in done {
      if let Some(text) = after.get(*path) {
        assert_eq!(room.compared(path).await.unwrap().after, whole(text), "{done:?} {path}");
      }
    }
  }
}

#[tokio::test]
async fn changes_that_were_told_and_not_saved_are_told_again() {
  let runner = Runner::new().await;
  let room = runner.working().await;
  room.writes("a.txt", "1\n").await;
  room.patches("*** Delete File: b.txt").await;
  room.writes("a.txt", "1\n2\n").await;
  let seen = room.files();
  assert_eq!(room.entries(3).await.len(), 3);
  assert_eq!((runner.count("chat_notes"), runner.count("chat_files")), (3, 0));
  let (runner, room) = runner.next(room).await;
  assert_eq!(room.files(), seen);
  let calls = room.entries(3).await;
  let calls: Vec<_> = calls.iter().map(|call| in_short(&call.files[0])).collect();
  assert_eq!(calls, ["~a.txt +1 -1", "-b.txt +0 -1", "~a.txt +1 -0"]);
  assert_eq!(runner.texts(), ["1\n2\n", "a\n", "b\n"]);

  room.reads("a.txt").await;
  room.writes("a.txt", "a\n").await;
  assert_eq!(room.in_short(), ["-b.txt +0 -1"]);
  runner.is_saved().await;
  assert_eq!((runner.texts(), runner.count("chat_notes")), (vec!["b\n".into()], 0));
}

#[tokio::test]
async fn changes_count_as_done_when_somebody_else_has_changed_the_file_since() {
  let runner = Runner::new().await;
  let room = runner.working().await;
  room
    .patches("*** Update File: a.txt\n@@\n-a\n+A\n*** Delete File: b.txt\n*** Add File: c.txt\n+c")
    .await;
  for path in ["a.txt", "b.txt", "c.txt"] {
    fs::write(runner.path(path), "by a person").unwrap();
  }
  let (runner, room) = runner.next(room).await;
  assert_eq!(room.in_short(), ["~a.txt +1 -1", "-b.txt +0 -1", "+c.txt +1 -0"]);
  assert_eq!(fs::read_to_string(runner.path("b.txt")).unwrap(), "by a person");
}

#[tokio::test]
async fn changes_of_a_file_with_keys_are_noted_without_its_text() {
  let runner = Runner::new().await;
  let room = runner.working().await;
  room.writes(".env", "KEY=secret-two\n").await;
  room
    .patches("*** Update File: .env\n*** Move to: notes.txt\n@@\n-KEY=secret-two\n+KEY=secret-three")
    .await;
  room.writes("notes.txt", "KEY=secret-four\n").await;
  let is_there = |runner: &Runner| {
    let files = ["a.db", "a.db-wal"].map(|file| fs::read(runner.folder.path().join(file)).unwrap_or_default());
    files.concat().windows(7).any(|bytes| bytes == b"secret-")
  };
  room
    .patches("*** Delete File: notes.txt\n*** Update File: a.txt\n*** Move to: .env\n@@\n-a\n+KEY=secret-five")
    .await;
  room.writes("a.txt", "KEY=secret-five\n").await;
  assert_eq!(runner.count("chat_notes"), 5);
  assert!(!is_there(&runner));
  let (runner, room) = runner.next(room).await;
  assert_eq!(room.in_short(), ["~.env", "~a.txt"]);
  assert_eq!(room.compared(".env").await, shown(".env", left_out(15), left_out(16)));
  assert_eq!(room.compared("a.txt").await, shown("a.txt", left_out(2), left_out(16)));
  assert!(!is_there(&runner));
}

#[tokio::test]
async fn changes_of_a_helper_stand_before_its_end() {
  let runner = Runner::new().await;
  let room = runner.working().await;
  let begun = HelperNews::Begun {
    by: Begun {
      agent: "Codex".into(),
      account: "main".into(),
      model: None,
      effort: None,
    },
    name: "tests".into(),
    task: "Write tests.".into(),
    terms: Default::default(),
    call: "1".into(),
  };
  let begun = Helped { helper: 3, what: begun };
  in_time(room.chat.helped().send(begun.clone())).await.unwrap();
  let saved = async {
    while runner.count("chat_entries") < 3 {
      tokio::task::yield_now().await;
    }
  };
  in_time(saved).await;
  let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(WriteFile)];
  let helper = Room {
    door: Arc::new(Door::for_helper(room.desk.clone(), vec![Arc::new(tools)], 3, "Codex")),
    desk: room.desk.clone(),
    chat: room.chat.clone(),
    project: room.project.clone(),
  };
  helper.writes("new.txt", "new\n").await;
  drop(helper);
  let (_runner, room) = runner.next(room).await;
  let end = room.end().await;
  let [
    What::Helped(first),
    What::Changed(changed),
    What::Helped(Helped {
      helper: 3,
      what: HelperNews::Ended(Ended::Interrupted),
    }),
  ] = &end[..]
  else {
    panic!("{end:?}");
  };
  assert_eq!(*first, begun);
  let helping = Who {
    helper_of: Some("Codex".into()),
    helper: Some(3),
    ..who("Codex")
  };
  assert_eq!(
    (in_short(&changed.files[0]), &changed.files[0].who),
    ("+new.txt +1 -0".into(), &helping)
  );
}

#[tokio::test]
async fn changes_after_the_end_of_a_turn_are_found_as_well() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  room.begins(async |_, _| ()).await;
  let ended = async {
    while room.chat.works() {
      tokio::task::yield_now().await
    }
  };
  in_time(ended).await;
  runner.loses_changes();
  room.writes("a.txt", "a\n").await;
  let (runner, room) = runner.next(room).await;
  let story = room.story().await;
  assert!(
    matches!(&story[2..], [What::Ended(Ended::Done), What::Changed(_)]),
    "{story:?}"
  );
  assert_eq!(room.in_short(), ["+a.txt +1 -0"]);
  assert_eq!(runner.outcome().await, Some(Outcome::Done));
}

#[tokio::test]
async fn changes_that_cannot_be_noted_are_not_made() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  runner.refuse("chat_notes", "note", "a.txt");
  let refusal = room.is_refused("a.txt").await;
  assert!(
    refusal.contains("the disk is full. So nothing was changed."),
    "{refusal}"
  );
  room.writes("b.txt", "b\n").await;
  runner.take_all_again();
  room.writes("a.txt", "a\n").await;
  assert_eq!(room.in_short(), ["+b.txt +1 -0", "+a.txt +1 -0"]);
}

#[tokio::test]
async fn changes_that_were_refused_leave_no_note() {
  let runner = Runner::new().await;
  let room = runner.chat().await;
  fs::write(runner.path("a.txt"), "a\n").unwrap();
  room.reads("a.txt").await;
  let held = nobody_changes(&runner.path("a.txt"));
  let patch = "*** Begin Patch\n*** Add File: b.txt\n+b\n*** Delete File: a.txt\n*** End Patch";
  let answer = room.calls("1", "apply_patch", json!({"patch": patch})).await;
  assert!(
    answer.failed && answer.text.contains("Nothing was changed."),
    "{}",
    answer.text
  );
  assert_eq!(runner.count("chat_notes"), 0);
  drop(held);

  runner
    .look()
    .execute_batch("CREATE TRIGGER full BEFORE DELETE ON chat_notes BEGIN SELECT RAISE(ABORT, 'the disk is full'); END")
    .unwrap();
  let held = nobody_changes(&runner.path("a.txt"));
  let answer = room.calls("2", "apply_patch", json!({"patch": patch})).await;
  assert!(answer.failed, "{}", answer.text);
  assert_eq!((runner.count("chat_notes"), runner.chats.working().len()), (1, 1));
  runner.take_all_again();
  runner.is_saved().await;
  assert_eq!(runner.count("chat_notes"), 0);
  drop(held);
  assert_eq!(runner.disk(), disk([("a.txt", "a\n")]));
}

#[tokio::test]
async fn changes_that_could_not_be_undone_leave_a_copy_that_no_crash_takes_away() {
  // Somebody has to be faster than the call, so it gets more to do until they are.
  for count in [100, 400, 1600] {
    let runner = Runner::new().await;
    let room = runner.chat().await;
    fs::write(runner.path("a.txt"), "a\n").unwrap();
    room.reads("a.txt").await;
    let keeps_notes =
      "CREATE TRIGGER full BEFORE DELETE ON chat_notes BEGIN SELECT RAISE(ABORT, 'the disk is full'); END";
    runner.look().execute_batch(keeps_notes).unwrap();
    let patch = format!(
      "*** Begin Patch\n*** Update File: a.txt\n@@\n-a\n+A\n{}*** Add File: z.txt\n+z\n*** End Patch",
      new_files(count)
    );
    let is_over = Cell::new(false);
    let somebody = async {
      until(|| is_over.get() || runner.holds() > 1).await;
      fs::write(runner.path("z.txt"), "by a person").unwrap();
      let is_old = || fs::read_to_string(runner.path("a.txt")).is_ok_and(|text| text == "a\n");
      until(|| is_over.get() || !is_old()).await;
      fs::write(runner.path("a.txt"), "by a person").is_ok()
    };
    let call = async {
      let answer = room.calls("1", "apply_patch", json!({"patch": patch})).await;
      is_over.set(true);
      answer
    };
    let (answer, was_faster) = in_time(async { tokio::join!(call, somebody) }).await;
    if !was_faster || !answer.text.contains("`a.txt` was already done") {
      continue;
    }
    let copy = answer.text.split('`').find(|part| part.starts_with(".simple")).unwrap();
    assert_eq!(runner.count("chat_notes"), 1);
    let expected = disk([("a.txt", "by a person"), (copy, "a\n"), ("z.txt", "by a person")]);
    assert_eq!(runner.disk(), expected);
    let (runner, _room) = runner.next(room).await;
    assert_eq!(runner.disk(), expected);
    return;
  }
  panic!("nobody was faster than the call");
}

#[tokio::test]
async fn changes_leave_the_copies_of_earlier_calls_alone() {
  let runner = Runner::new().await;
  let room = runner.working().await;
  let earlier = ".simpleharness-0123456789abcdef-0-old";
  fs::write(runner.path(earlier), "old\n").unwrap();
  room.writes("a.txt", "A\n").await;
  for path in runner.beside() {
    fs::write(path, "left\n").unwrap();
  }
  let (runner, _room) = runner.next(room).await;
  let env = "KEY=secret-one\n";
  let expected = [(".env", env), (earlier, "old\n"), ("a.txt", "A\n"), ("b.txt", "b\n")];
  assert_eq!(runner.disk(), disk(expected));
}

#[tokio::test]
async fn changes_of_a_deleted_chat_are_not_settled() {
  let runner = Runner::new().await;
  let room = runner.working().await;
  room.writes("a.txt", "A\n").await;
  let other = runner.chat().await;
  other.writes("c.txt", "c\n").await;
  assert_eq!(runner.count("chat_notes"), 2);
  runner.take_all_again();
  room.is_deleted(&runner).await;
  runner.is_saved().await;
  runner.loses_changes();
  other.writes("d.txt", "d\n").await;
  drop(room);
  let (runner, other) = runner.next(other).await;
  assert_eq!(other.in_short(), ["+c.txt +1 -0", "+d.txt +1 -0"]);
  assert_eq!((runner.count("chats"), runner.count("chat_files")), (1, 1));
}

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
  let agent = ClaudeCode::new(Some(folder.path().into()), folder.path()).with_endpoint(endpoint(&model));
  let [steps, changes] = ids_of(Arc::new(agent), &["a.txt", "b.txt"]).await;
  assert_eq!(changes, steps);
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_changes_of_codex_name_its_steps() {
  let folder = tempfile::tempdir().unwrap();
  let code = "await Promise.all(['b.txt', 'c.txt'].map(path =>
    tools.mcp__harness__write_file({path, content: 'text'})));";
  let model = Model::start([writes("a.txt"), Say::Code(code.into()), Say::text("Done.")]).await;
  let agent = Codex::new(Some(folder.path().into()), folder.path()).with_endpoint(endpoint(&model));
  let [steps, changes] = ids_of(Arc::new(agent), &["a.txt", "b.txt", "c.txt"]).await;
  assert_eq!(changes, steps);
}
