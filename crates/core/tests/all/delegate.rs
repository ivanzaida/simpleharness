use std::collections::VecDeque;
use std::fs;
#[cfg(windows)]
use std::fs::File;
#[cfg(windows)]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use simpleharness_core::agent::{Agent, AgentError, ChatApi, Ran, Steps, Turn, start};
use simpleharness_core::event::{End, Ended, Event, FailureKind, Step, SumsUp};
use simpleharness_core::helpers::{Equipment, Grounds, Helped, HelperNews, Helpers, Past, Seat, Staff};
use simpleharness_core::process::ProcessError;
use simpleharness_core::question::{Choice, Picked, Question, Questions};
use simpleharness_core::secret::Secret;
use simpleharness_core::tools::approval::{Mode, Need};
use simpleharness_core::tools::change::FileChange;
use simpleharness_core::tools::delegate::Delegate;
use simpleharness_core::tools::log::{Record, ToolLog};
use simpleharness_core::tools::text::Text;
use simpleharness_core::tools::tool::{Act, Call, Plan, Shelf, Tool};
use simpleharness_core::tools::{Desk, Door, EditFile, ReadFile, Setup, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use simpleharness_link::chat::Begun;
use simpleharness_link::helper::{Left, MOST_AT_WORK, Stage, Terms};
use simpleharness_link::messages::With;
use simpleharness_link::told::Told;
use simpleharness_link::worktree::WorktreeId;
use tempfile::TempDir;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::chat::shortening::{LISTED, MODEL, SUMMARY, Small, WISH, reads, said};
use crate::support::no_chat;
use crate::support::project::{call, edit, refused, succeeds};

type Scene = Box<dyn FnOnce(Turn, Steps) -> BoxFuture<'static, Result<(), AgentError>> + Send>;

fn scene<F>(play: impl FnOnce(Turn, Steps) -> F + Send + 'static) -> Scene
where
  F: Future<Output = Result<(), AgentError>> + Send + 'static,
{
  Box::new(|turn, steps| Box::pin(play(turn, steps)))
}

fn says(session: &'static str, text: &'static str) -> Scene {
  scene(move |_, steps| async move {
    steps.send(Step::Session(session.into())).await;
    steps.send(Step::Text(text.into())).await;
    Ok(())
  })
}

fn fails(error: AgentError) -> Scene {
  scene(|_, steps| async move {
    steps.send(Step::Session("s1".into())).await;
    steps.send(Step::Text("I will look.".into())).await;
    Err(error)
  })
}

async fn uses(turn: &Turn, steps: &Steps, tool: &str, arguments: Value) -> ToolAnswer {
  let call = call(tool, arguments);
  steps.send(Step::ToolCall(call.clone())).await;
  let id = call.id.clone();
  let answer = turn.tools.call("Codex", call).await;
  let result = Step::ToolResult {
    id,
    answer: answer.clone(),
  };
  steps.send(result).await;
  answer
}

#[derive(Default)]
struct Scripted {
  scenes: Mutex<VecDeque<Scene>>,
  turns: Mutex<Vec<Turn>>,
  forgets: AtomicBool,
}

impl Agent for Scripted {
  fn models(&self) -> BoxFuture<'_, Result<Vec<simpleharness_core::agent::Model>, AgentError>> {
    Box::pin(async {
      Ok(vec![simpleharness_core::agent::Model {
        id: "large".into(),
        name: "Large".into(),
        efforts: vec!["low".into()],
        context_window: None,
        limited_as: None,
        sees_pictures: None,
      }])
    })
  }

  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    self.turns.lock().unwrap().push(turn.clone());
    let scene = self.scenes.lock().unwrap().pop_front().expect("a scene for this turn");
    let work = scene(turn, steps);
    Box::pin(async { work.await.map(|()| Ran::default()) })
  }

  fn keeps_what_was_cut_off(&self) -> bool {
    !self.forgets.load(Ordering::Relaxed)
  }
}

struct Office {
  codex: Arc<Scripted>,
  tools: Vec<Arc<dyn Tool>>,
  grounds: Option<Arc<dyn Grounds>>,
}

impl Staff for Office {
  fn agents(&self) -> simpleharness_core::helpers::models::Agents {
    simpleharness_core::helpers::models::Agents::new(vec!["Codex".into(), "DeepSeek".into()])
  }

  fn seat<'a>(&'a self, agent: &'a str, _: Option<&'a str>, _: Option<&'a With>) -> BoxFuture<'a, Result<Seat, Told>> {
    Box::pin(async move {
      if agent != "Codex" {
        return Err(Told::said("its key is missing"));
      }
      Ok(Seat {
        account_name: None,
        listing: None,
        agent: self.codex.clone(),
        account: "codex".into(),
        model: Some("large".into()),
        effort: Some("low".into()),
      })
    })
  }

  fn equip<'a>(
    &'a self,
    _: &'a Seat,
    _: &'a Terms,
    _: Option<Arc<Desk>>,
    _: Option<simpleharness_core::tools::computer::Access>,
  ) -> BoxFuture<'a, Result<Equipment, Told>> {
    Box::pin(async move {
      Ok(Equipment {
        shelves: vec![Arc::new(self.tools.clone())],
        instructions: "You are a helper.".into(),
        own: None,
      })
    })
  }

  fn grounds(&self) -> Option<&dyn Grounds> {
    self.grounds.as_deref()
  }
}

struct FakeGrounds {
  reached: mpsc::Sender<()>,
  go: tokio::sync::Mutex<mpsc::Receiver<()>>,
}

impl Grounds for FakeGrounds {
  fn wanted(&self) -> BoxFuture<'_, Result<simpleharness_core::worktrees::table::Row, String>> {
    Box::pin(async { Ok(simpleharness_core::worktrees::table::Row::default()) })
  }

  fn give(&self, _: u32, _: simpleharness_core::worktrees::table::Row) -> BoxFuture<'_, Result<WorktreeId, String>> {
    Box::pin(async { Ok(7) })
  }

  fn has_to_make(&self, _: WorktreeId) -> BoxFuture<'_, bool> {
    Box::pin(async { true })
  }

  fn is_usable(&self, _: WorktreeId) -> BoxFuture<'_, Result<(), Told>> {
    Box::pin(async { Ok(()) })
  }

  fn make<'a>(
    &'a self,
    _: WorktreeId,
    _: &'a str,
    _: &'a CancellationToken,
    on_making: &'a (dyn Fn(&simpleharness_core::worktrees::table::Row) + Send + Sync),
  ) -> BoxFuture<'a, Option<Result<(), Told>>> {
    Box::pin(async move {
      self.reached.send(()).await.unwrap();
      self.go.lock().await.recv().await;
      let row = simpleharness_core::worktrees::table::Row {
        branch: "winter-2".into(),
        ..Default::default()
      };
      on_making(&row);
      Some(Ok(()))
    })
  }

  fn left<'a>(&'a self, _: WorktreeId, _: BoxFuture<'a, ()>) -> BoxFuture<'a, Option<Left>> {
    Box::pin(async { None })
  }
}

#[derive(Clone)]
enum Odd {
  Ask(Questions),
  Delete,
  Command(Arc<Gate>),
  SlowEdit(Arc<Gate>),
}

struct Gate {
  reached: mpsc::Sender<()>,
  open: Mutex<mpsc::Receiver<()>>,
}

impl Tool for Odd {
  fn definition(&self) -> ToolDefinition {
    let name = match self {
      Self::Ask(_) => "ask",
      Self::Delete => "delete",
      Self::Command(_) => "command",
      Self::SlowEdit(_) => "slow_edit",
    };
    ToolDefinition {
      name: name.into(),
      description: String::new(),
      parameters: json!({"type": "object"}),
    }
  }

  fn changes_files(&self) -> bool {
    !matches!(self, Self::Ask(_))
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let mut needs = Vec::new();
    let act = match self.clone() {
      Self::Ask(questions) => {
        let who = call.who.clone();
        Act::run(async move {
          let choice = Choice {
            question: "Which one?".into(),
            options: Vec::new(),
            several: false,
          };
          let picked = questions.choose(&who, vec![choice]).await.ok_or("No answer.")?;
          Ok(picked[0].labels[0].clone().into())
        })
      }
      Self::Delete => Act::Change {
        changes: vec![FileChange {
          place: call.workspace.find("none.txt")?,
          before: Some(Text::new("something".into())),
          after: None,
          moved_from: None,
          has_secret: false,
        }],
        answer: "deleted".into(),
      },
      Self::Command(gate) => {
        needs.push(Need::Command {
          command: "cargo fmt".into(),
          shell: "PowerShell".into(),
          folder: call.workspace.find(".")?.full,
          background: false,
        });
        let waits = call.arguments["waits"] == true;
        Act::run(async move {
          if waits {
            gate.reached.send(()).await.unwrap();
            std::future::pending::<()>().await;
          }
          Ok("formatted".into())
        })
      }
      Self::SlowEdit(gate) => {
        gate.reached.blocking_send(()).unwrap();
        gate.open.lock().unwrap().blocking_recv().unwrap();
        return EditFile.plan(call);
      }
    };
    Ok(Plan { needs, act })
  }
}

struct Chat {
  door: Arc<Door>,
  helpers: Arc<Helpers>,
  codex: Arc<Scripted>,
  news: mpsc::Receiver<Helped>,
  questions: mpsc::Receiver<Question>,
  reached: mpsc::Receiver<()>,
  go: mpsc::Sender<()>,
  folder: TempDir,
}

impl Chat {
  fn new(scenes: impl IntoIterator<Item = Scene>) -> Self {
    Self::new_with_grounds(scenes, None)
  }

  fn new_with_grounds(scenes: impl IntoIterator<Item = Scene>, grounds: Option<Arc<dyn Grounds>>) -> Self {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir(folder.path().join("app")).unwrap();
    fs::write(folder.path().join("app/a.txt"), "one").unwrap();
    Self::open_with(folder, scenes, &[], grounds)
  }

  fn open(folder: TempDir, scenes: impl IntoIterator<Item = Scene>, before: &[Helped]) -> Self {
    Self::open_with(folder, scenes, before, None)
  }

  fn open_with(
    folder: TempDir,
    scenes: impl IntoIterator<Item = Scene>,
    before: &[Helped],
    grounds: Option<Arc<dyn Grounds>>,
  ) -> Self {
    let mut past = Past::default();
    before.iter().for_each(|helped| past.hear(helped));
    let (asked, questions) = Questions::new();
    let setup = Setup {
      workspace: folder.path().join("app"),
      trusted: Vec::new(),
      data: None,
      mode: Mode::Autopilot,
      log: ToolLog::open(&folder.path().join("log.jsonl")).unwrap(),
      questions: asked.clone(),
      changes: no_chat(),
    };
    let desk = Desk::open(setup).unwrap();
    let codex = Arc::new(Scripted {
      scenes: Mutex::new(scenes.into_iter().collect()),
      ..Scripted::default()
    });
    let (sender, reached) = mpsc::channel(1);
    let (go, open) = mpsc::channel(1);
    let gate = Arc::new(Gate {
      reached: sender,
      open: Mutex::new(open),
    });
    let tools: Vec<Arc<dyn Tool>> = vec![
      Arc::new(ReadFile),
      Arc::new(EditFile),
      Arc::new(Odd::Ask(asked)),
      Arc::new(Odd::Delete),
      Arc::new(Odd::Command(gate.clone())),
      Arc::new(Odd::SlowEdit(gate)),
    ];
    let (sender, news) = mpsc::channel(1000);
    let mut all = tools;
    let helpers = Arc::new_cyclic(|helpers| {
      all.push(Arc::new(Delegate(helpers.clone(), None)));
      let office = Office {
        codex: codex.clone(),
        tools: all.clone(),
        grounds,
      };
      Helpers::new(desk.clone(), Arc::new(office), sender, past)
    });
    let shelf: Arc<dyn Shelf> = Arc::new(all);
    Self {
      door: Arc::new(Door::new(desk, vec![shelf])),
      helpers,
      codex,
      news,
      questions,
      reached,
      go,
      folder,
    }
  }

  /// Nothing else may still have the log open or be able to tell something.
  async fn close(self) -> TempDir {
    let Self {
      door,
      helpers,
      codex,
      mut news,
      folder,
      ..
    } = self;
    // The script keeps its turns, and these hold the tools.
    codex.turns.lock().unwrap().clear();
    drop((door, helpers));
    while in_time(news.recv()).await.is_some() {}
    assert!(ToolLog::open(&folder.path().join("log.jsonl")).is_ok());
    folder
  }

  async fn give(&self, arguments: Value) -> ToolAnswer {
    in_time(self.door.call("Claude Code", call("delegate", arguments))).await
  }

  fn begin(&self, task: &str) -> tokio::task::JoinHandle<ToolAnswer> {
    let door = self.door.clone();
    let call = call("delegate", to_codex(task));
    tokio::spawn(async move { door.call("Claude Code", call).await })
  }

  async fn next(&mut self) -> (u32, HelperNews) {
    let Helped { helper, what } = in_time(self.news.recv()).await.expect("news");
    (helper, what)
  }

  fn told(&mut self) -> Vec<Helped> {
    std::iter::from_fn(|| self.news.try_recv().ok()).collect()
  }

  async fn end_of(&mut self, number: u32) -> Ended {
    loop {
      if let (helper, HelperNews::Ended(ended)) = self.next().await {
        assert_eq!(helper, number);
        return ended;
      }
    }
  }

  fn turn(&self, index: usize) -> Turn {
    self.codex.turns.lock().unwrap()[index].clone()
  }

  fn log(&self) -> Vec<Record> {
    let log = fs::read_to_string(self.folder.path().join("log.jsonl")).unwrap();
    log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
  }
}

fn to_codex(task: &str) -> Value {
  json!({"agent": "Codex", "task": task})
}

fn go_on(helper: u32, task: &str) -> Value {
  json!({"agent": "Codex", "task": task, "helper": helper})
}

async fn in_time<T>(wait: impl Future<Output = T>) -> T {
  timeout(Duration::from_secs(20), wait).await.expect("in time")
}

#[tokio::test]
async fn delegate_answers_with_what_the_helper_said_last() {
  let mut chat = Chat::new([scene(|turn, steps| async move {
    steps.send(Step::Session("s1".into())).await;
    steps.send(Step::Text("I will look.".into())).await;
    succeeds(uses(&turn, &steps, "read_file", json!({"path": "a.txt"})).await);
    steps.send(Step::Text("It says ".into())).await;
    steps.send(Step::Context(1000)).await;
    steps.send(Step::Text("one.".into())).await;
    Ok(())
  })]);
  let answer = succeeds(chat.give(to_codex("What does a.txt say?")).await);
  assert_eq!(
    answer,
    "Helper 1 (`Codex`, model `large`, effort `low`) is done. To go on with it, call `delegate` with `helper` 1. It says:\n\nIt says one."
  );

  let turn = chat.turn(0);
  assert_eq!(turn.prompt, "What does a.txt say?");
  assert_eq!(turn.instructions, "You are a helper.");
  assert_eq!(turn.model.as_deref(), Some("large"));
  assert_eq!(turn.effort.as_deref(), Some("low"));
  assert_eq!(turn.session, None);
  assert!(turn.workspace.join("a.txt").is_file());
  assert!(
    !turn.workspace.to_string_lossy().starts_with(r"\\?\"),
    "a program could not start there"
  );

  let told = chat.told();
  assert!(told.iter().all(|news| news.helper == 1));
  let kinds: Vec<_> = told
    .iter()
    .map(|news| match &news.what {
      HelperNews::Begun { by, task, .. } => format!("{}: {task}", by.agent),
      HelperNews::Step(Step::Text(text)) => text.clone(),
      HelperNews::Step(Step::ToolCall(ToolCall { tool, .. })) => tool.clone(),
      HelperNews::Step(Step::ToolResult { answer, .. }) => answer.text.trim_end().into(),
      HelperNews::Step(Step::Session(session)) => session.clone(),
      other => format!("{other:?}"),
    })
    .collect();
  assert_eq!(
    kinds,
    [
      "Codex: What does a.txt say?",
      "s1",
      "I will look.",
      "read_file",
      "1\tone",
      "It says ",
      "Step(Context(1000))",
      "one.",
      "Ended(Done)"
    ]
  );
}

#[tokio::test]
async fn delegate_cuts_a_long_answer_and_says_so() {
  let chat = Chat::new([scene(|_, steps| async move {
    let long = format!("the result {} what is left", "ä".repeat(100_000));
    steps.send(Step::Text(long)).await;
    Ok(())
  })]);
  let answer = succeeds(chat.give(to_codex("Say much.")).await);
  assert!(answer.len() < 34 * 1024, "{}", answer.len());
  assert!(answer.contains("the result ää") && answer.ends_with("ä what is left"));
  assert!(answer.contains("KB in the middle are left out here"), "{answer}");
}

#[tokio::test]
async fn delegate_says_what_a_helper_without_words_has_done() {
  let mut chat = Chat::new([
    scene(|turn, steps| async move {
      steps.send(Step::Session("s1".into())).await;
      steps.send(Step::Text("I changed one to two.".into())).await;
      succeeds(uses(&turn, &steps, "read_file", json!({"path": "a.txt"})).await);
      succeeds(uses(&turn, &steps, "edit_file", edit("a.txt", "one", "two")).await);
      assert!(uses(&turn, &steps, "delete", json!({})).await.failed);
      Ok(())
    }),
    scene(|turn, steps| async move {
      succeeds(uses(&turn, &steps, "command", json!({})).await);
      Ok(())
    }),
  ]);
  let answer = succeeds(chat.give(to_codex("Make it two.")).await);
  assert!(answer.contains("ended without a word. It changed `a.txt`."), "{answer}");
  assert!(answer.ends_with("it had said:\n\nI changed one to two."), "{answer}");
  assert_eq!(chat.end_of(1).await, Ended::Done);

  let answer = succeeds(chat.give(go_on(1, "Format it.")).await);
  assert!(
    answer.contains("It changed no files. It also used commands"),
    "{answer}"
  );
}

/// macOS lets nobody keep a file from whoever has it open.
#[cfg(windows)]
#[tokio::test]
async fn delegate_says_nothing_of_a_command_that_never_began() {
  let (sender, path) = oneshot::channel::<PathBuf>();
  let chat = Chat::new([scene(|turn, steps| async move {
    let log = File::open(path.await.unwrap()).unwrap();
    log.lock().unwrap();
    let answer = uses(&turn, &steps, "command", json!({})).await;
    log.unlock().unwrap();
    refused(answer, "The tool log cannot be written");
    Ok(())
  })]);
  sender.send(chat.folder.path().join("log.jsonl")).unwrap();
  let answer = succeeds(chat.give(to_codex("Format it.")).await);
  assert!(
    answer.ends_with("ended without a word. It changed no files."),
    "{answer}"
  );
}

#[tokio::test]
async fn delegate_lets_a_helper_go_on_in_its_own_conversation() {
  let mut chat = Chat::new([
    scene(|turn, steps| async move {
      steps.send(Step::Session("s1".into())).await;
      succeeds(uses(&turn, &steps, "read_file", json!({"path": "a.txt"})).await);
      steps.send(Step::Text("Read.".into())).await;
      Ok(())
    }),
    says("other", "I am the second."),
    scene(|turn, steps| async move {
      // Some agents give the conversation a new name each time.
      steps.send(Step::Session("s2".into())).await;
      succeeds(uses(&turn, &steps, "edit_file", edit("a.txt", "one", "two")).await);
      steps.send(Step::Text("Edited.".into())).await;
      Ok(())
    }),
    says("s2", "Still here."),
  ]);
  assert!(succeeds(chat.give(to_codex("Read it.")).await).starts_with("Helper 1 "));
  assert!(succeeds(chat.give(to_codex("Another one.")).await).starts_with("Helper 2 "));
  let answer = succeeds(chat.give(go_on(1, "Now edit it.")).await);
  assert!(
    answer.starts_with("Helper 1 ") && answer.ends_with("Edited."),
    "{answer}"
  );
  succeeds(chat.give(go_on(1, "And now?")).await);
  let sessions: Vec<_> = (0..4).map(|index| chat.turn(index).session).collect();
  assert_eq!(sessions, [None, None, Some("s1".into()), Some("s2".into())]);

  let past = chat.told();
  let folder = chat.close().await;
  let chat = Chat::open(folder, [says("s2", "Yes."), says("new", "Hello.")], &past);
  succeeds(chat.give(go_on(1, "Do you still know?")).await);
  assert_eq!(chat.turn(0).session.as_deref(), Some("s2"));
  assert!(succeeds(chat.give(to_codex("One more.")).await).starts_with("Helper 3 "));
}

#[tokio::test]
async fn delegate_gives_a_task_to_a_helper_that_sums_up() {
  let paths = ["a", "b", "c", "d"].map(|name| format!("{name}.txt"));
  let answers = paths.iter().map(|path| reads(path));
  let small = Small::start(LISTED, answers.chain([said(SUMMARY), said("All four are read.")])).await;
  let api = ChatApi::new("DeepSeek", &small.url, Secret::new("a-key"));
  let mut chat = Chat::new([scene(|turn, steps| async move {
    let turn = Turn {
      model: Some(MODEL.into()),
      ..turn
    };
    api.run(turn, steps).await.map(|_| ())
  })]);
  for path in &paths {
    let text = format!("This is {path}.\n").repeat(5_600 / 20);
    fs::write(chat.folder.path().join("app").join(path), text).unwrap();
  }
  let answer = succeeds(chat.give(to_codex(WISH)).await);
  assert!(
    answer.starts_with("Helper 1 ") && answer.ends_with("It says:\n\nAll four are read."),
    "{answer}"
  );
  let told = chat.told().into_iter().filter_map(|news| match news.what {
    HelperNews::Step(Step::SumsUp(how)) => Some(how),
    _ => None,
  });
  assert_eq!(told.collect::<Vec<_>>(), [SumsUp::Begun, SumsUp::Done]);
  let last = small.asked().pop().unwrap().text();
  assert!(last.contains(SUMMARY) && last.contains(WISH), "{last}");
}

#[tokio::test]
async fn delegate_tells_a_helper_its_last_words_if_it_does_not_keep_them() {
  let half = || {
    scene(|_, steps| async move {
      let said = [
        Step::Session("s1".into()),
        Step::Context(10),
        Step::Text("It is known.".into()),
        Step::Context(20),
        Step::Text("Gone".into()),
        Step::TakenBack(4),
        Step::Text("The first half".into()),
      ];
      for step in said {
        steps.send(step).await;
      }
      std::future::pending().await
    })
  };
  let never_begins = || scene(|_, _| async { Err(AgentError::Failed(Told::said("It broke."))) });
  let mut chat = Chat::new([half(), never_begins()]);
  chat.codex.forgets.store(true, Ordering::Relaxed);
  let work = chat.begin("Read it.");
  let mut past = Vec::new();
  let is_half = |what: &HelperNews| matches!(what, HelperNews::Step(Step::Text(text)) if text.ends_with("half"));
  while !past.last().is_some_and(|helped: &Helped| is_half(&helped.what)) {
    let (helper, what) = chat.next().await;
    past.push(Helped { helper, what });
  }
  in_time(chat.helpers.stop(1)).await;
  let answer = in_time(work).await.unwrap();
  assert!(answer.failed && !answer.text.contains("half"), "{}", answer.text);
  assert!(chat.give(go_on(1, "Go on.")).await.failed);
  let told = "Your last answer was cut off before it was finished. Here is the last that you had said and done in it, in \
              case it is missing in your own conversation.\n\n<cut-off>\n[Codex]\nThe first half\n</cut-off>\n\n\
              This is your new task:\n\nGo on.";
  assert_eq!(chat.turn(1).prompt, told);

  past.extend(chat.told());
  let folder = chat.close().await;
  let chat = Chat::open(folder, [says("s1", "All of it."), says("s1", "Yes.")], &past);
  chat.codex.forgets.store(true, Ordering::Relaxed);
  succeeds(chat.give(go_on(1, "Go on.")).await);
  assert_eq!(chat.turn(0).prompt, told);
  succeeds(chat.give(go_on(1, "Is that all?")).await);
  assert_eq!(chat.turn(1).prompt, "Is that all?");
}

#[tokio::test]
async fn delegate_answers_without_the_words_that_were_taken_back() {
  let chat = Chat::new([scene(|_, steps| async move {
    for step in [
      Step::Text("One.".into()),
      Step::Text("\n\nTw".into()),
      Step::TakenBack(4),
      Step::Text("\n\nThree.".into()),
    ] {
      steps.send(step).await;
    }
    Ok(())
  })]);
  let answer = succeeds(chat.give(to_codex("Count.")).await);
  assert!(answer.ends_with("It says:\n\nOne.\n\nThree."), "{answer}");
}

#[tokio::test]
async fn delegate_gives_a_helper_a_short_name_for_the_person() {
  let mut chat = Chat::new((0..10).map(|_| says("s1", "Done.")));
  let named = |name: &str, task: &str| json!({"agent": "Codex", "name": name, "task": task});
  let begun = |name: &str, task: &Value| HelperNews::Begun {
    by: Begun {
      agent: "Codex".into(),
      account: "codex".into(),
      model: Some("large".into()),
      effort: Some("low".into()),
    },
    name: name.into(),
    task: task.as_str().unwrap().into(),
    call: "the call".into(),
    terms: Terms {
      works_for: Some(Begun {
        agent: "Claude Code".into(),
        account: String::new(),
        model: None,
        effort: None,
      }),
      ..Terms::default()
    }
    .into(),
  };
  let long = "Read every file in the folder `suppliers` and say which ones have no price list.";
  let word = "ä".repeat(41);
  let mut past = Vec::new();
  for (arguments, name) in [
    (named(" tests\n", "Add tests."), "tests"),
    (to_codex("\n  Read a.txt.\nThen say what it says."), "Read a.txt."),
    (named(" ", long), "Read every file in the folder…"),
    (
      named(&long.replace("suppliers", "supplier"), "Read."),
      "Read every file in the folder `supplier`…",
    ),
    (named(&word, "Read."), &format!("{}…", "ä".repeat(40))),
    (named("\u{2800}", "\u{200b}\nAdd tests."), "Add tests."),
    (named("\u{2800}", "\u{200b}"), "Codex"),
    (named("a\u{202e}cod.exe", "Read."), "acod.exe"),
    (
      named(&format!("{}\u{1f468}\u{200d}\u{1f469}", "ä".repeat(38)), "Read."),
      &format!("{}\u{1f468}…", "ä".repeat(38)),
    ),
    (
      json!({"agent": "Codex", "name": "other", "task": "Go on.", "helper": 1}),
      "tests",
    ),
  ] {
    let begun = begun(name, &arguments["task"]);
    let call = ToolCall {
      id: "the call".into(),
      ..call("delegate", arguments)
    };
    succeeds(in_time(chat.door.call("Claude Code", call)).await);
    let told = chat.told();
    assert_eq!(told[0].what, begun);
    past.extend(told);
  }

  let mut chat = Chat::open(chat.close().await, [says("s1", "Done.")], &past);
  succeeds(chat.give(go_on(1, "Go on.")).await);
  let (_, begun) = chat.next().await;
  assert!(
    matches!(&begun, HelperNews::Begun { name, .. } if name == "tests"),
    "{begun:?}"
  );
}

#[tokio::test]
async fn delegate_refuses_what_cannot_be_given() {
  let chat = Chat::new([scene(|_, _| async { Err(AgentError::Failed(Told::said("It broke."))) })]);
  let give = |arguments| chat.give(arguments);
  refused(
    give(json!({"agent": "Gemini", "task": "x"})).await,
    "`agent` has to be one of `Codex`, `DeepSeek`.",
  );
  refused(give(json!({"agent": "Codex", "task": " \n"})).await, "`task` is empty");
  refused(give(json!({"agent": "Codex"})).await, "missing field `task`");
  refused(
    give(json!({"agent": "Codex", "task": "x", "model": "m"})).await,
    "Codex has no model `m`",
  );
  refused(give(go_on(7, "x")).await, "There is no helper 7");
  refused(
    give(json!({"agent": "DeepSeek", "task": "x"})).await,
    "`DeepSeek` cannot begin: Its key is missing. Do the task yourself, or give it to another agent: `Codex`.",
  );
  let answer = give(to_codex("Break.")).await;
  assert!(!answer.text.contains("To go on"), "{}", answer.text);
  refused(
    answer,
    "Helper 1 (`Codex`, model `large`, effort `low`) failed: It broke.",
  );
  refused(give(go_on(1, "x")).await, "did not come far enough");
  refused(
    give(json!({"agent": "DeepSeek", "task": "x", "helper": 1})).await,
    "Helper 1 is `Codex`",
  );

  let offered = chat.door.definitions();
  let delegate = offered.iter().find(|tool| tool.name == "delegate").unwrap();
  assert_eq!(
    delegate.parameters["properties"]["agent"]["enum"],
    json!(["Codex", "DeepSeek"])
  );
  assert!(delegate.description.contains("knows nothing of this conversation"));
}

#[tokio::test]
async fn delegate_gives_a_helper_its_own_door_at_the_same_desk() {
  let mut chat = Chat::new([scene(|turn, steps| async move {
    let offered: Vec<_> = turn.tools.definitions().into_iter().map(|tool| tool.name).collect();
    assert_eq!(
      offered,
      ["read_file", "edit_file", "ask", "delete", "command", "slow_edit"]
    );
    refused(
      uses(&turn, &steps, "delegate", to_codex("You do it.")).await,
      "There is no tool `delegate`",
    );
    refused(
      uses(&turn, &steps, "edit_file", edit("a.txt", "one", "two")).await,
      "You have not read `a.txt`",
    );
    let picked = succeeds(uses(&turn, &steps, "ask", json!({})).await);
    steps.send(Step::Text(picked)).await;
    Ok(())
  })]);
  succeeds(
    chat
      .door
      .call("Claude Code", call("read_file", json!({"path": "a.txt"})))
      .await,
  );
  let work = chat.begin("Ask.");
  let Some(Question::Choices(asked)) = in_time(chat.questions.recv()).await else {
    panic!("no question")
  };
  assert_eq!(asked.who.agent, "Codex");
  assert_eq!(asked.who.helper_of.as_deref(), Some("Claude Code"));
  asked.answer(vec![Picked {
    labels: vec!["the left one".into()],
    words: None,
  }]);
  assert!(succeeds(in_time(work).await.unwrap()).ends_with("the left one"));

  let log = chat.log();
  let (of_helper, of_chat): (Vec<_>, Vec<_>) = log.iter().partition(|record| record.helper_of.is_some());
  assert!(of_helper.iter().all(|record| record.agent == "Codex"
    && record.helper_of.as_deref() == Some("Claude Code")
    && record.model.as_deref() == Some("large")
    && record.effort.as_deref() == Some("low")));
  let tools: Vec<_> = of_helper.iter().map(|record| record.tool.as_str()).collect();
  assert_eq!(tools, ["delegate", "edit_file", "ask", "ask"]);
  let tools: Vec<_> = of_chat.iter().map(|record| record.tool.as_str()).collect();
  assert_eq!(tools, ["read_file", "delegate", "delegate"]);
}

fn once_let_go(text: String) -> (oneshot::Sender<()>, Scene) {
  let (go, wait) = oneshot::channel::<()>();
  let play = scene(|_, steps| async move {
    let _ = wait.await;
    steps.send(Step::Text(text)).await;
    Ok(())
  });
  (go, play)
}

#[tokio::test]
async fn delegate_lets_six_helpers_work_at_a_time() {
  let (go, scenes): (Vec<_>, Vec<_>) = (1..=8).map(|number| once_let_go(format!("said by {number}"))).unzip();
  let mut go: VecDeque<_> = go.into();
  let mut chat = Chat::new(scenes);
  let mut works = VecDeque::new();
  for number in 1..=8 {
    works.push_back(chat.begin("Look."));
    assert!(matches!(chat.next().await, (helper, HelperNews::Begun { .. }) if helper == number));
    if number > MOST_AT_WORK as u32 {
      assert_eq!(chat.next().await, (number, HelperNews::Stage(Stage::WaitsForPlace)));
    }
  }
  assert_eq!(chat.codex.turns.lock().unwrap().len(), MOST_AT_WORK);
  // The one that waits longest is the next, whoever is done.
  for number in 7..=8 {
    go.pop_front().unwrap().send(()).unwrap();
    let answer = succeeds(in_time(works.pop_front().unwrap()).await.unwrap());
    assert!(answer.ends_with(&format!("said by {}", number - 6)), "{answer}");
    assert_eq!(chat.end_of(number - 6).await, Ended::Done);
    assert_eq!(chat.next().await, (number, HelperNews::Stage(Stage::Works)));
  }
  go.into_iter().for_each(|go| go.send(()).unwrap());
  let mut had_to_wait = 0;
  for work in works {
    let answer = succeeds(in_time(work).await.unwrap());
    had_to_wait += answer
      .matches(" It had to wait for a place, for 6 others worked.")
      .count();
  }
  assert_eq!(had_to_wait, 2);
}

#[tokio::test]
async fn delegate_tells_of_making_a_worktree_only_after_grounds_has_made_it() {
  let (reached, mut made) = mpsc::channel(1);
  let (go, waiting) = mpsc::channel(1);
  let grounds = Arc::new(FakeGrounds {
    reached,
    go: tokio::sync::Mutex::new(waiting),
  });
  let mut chat = Chat::new_with_grounds([says("s1", "It is done.")], Some(grounds));
  let door = chat.door.clone();
  let order = json!({"agent": "Codex", "task": "Look.", "worktree": true});
  let work = tokio::spawn(async move { door.call("Claude Code", call("delegate", order)).await });
  let (helper, what) = chat.next().await;
  assert_eq!(helper, 1);
  assert!(
    matches!(what, HelperNews::Begun { ref terms, .. } if terms.worktree == Some(7)),
    "{what:?}"
  );
  in_time(made.recv()).await.unwrap();
  let before = chat.told();
  assert!(
    !before
      .iter()
      .any(|helped| matches!(helped.what, HelperNews::Stage(Stage::MakesWorktree))),
    "{before:?}"
  );
  go.send(()).await.unwrap();
  let (helper, what) = chat.next().await;
  assert_eq!((helper, what), (1, HelperNews::Stage(Stage::MakesWorktree)));
  succeeds(in_time(work).await.unwrap());
  assert_eq!(chat.end_of(1).await, Ended::Done);
}

fn asks() -> Scene {
  scene(|turn, steps| async move {
    steps.send(Step::Session("s1".into())).await;
    uses(&turn, &steps, "ask", json!({})).await;
    Ok(())
  })
}

#[tokio::test]
async fn delegate_ends_the_helper_with_the_turn_that_wanted_it() {
  let mut chat = Chat::new([asks(), says("s1", "I am back.")]);
  let parent = Arc::new(Scripted::default());
  let gives = scene(|turn, steps| async move {
    let answer = turn.tools.call("Claude Code", call("delegate", to_codex("Ask."))).await;
    steps.send(Step::Text(answer.text)).await;
    Ok(())
  });
  parent.scenes.lock().unwrap().push_back(gives);
  let turn = Turn {
    tools: chat.door.clone(),
    ..crate::support::turn("Give it away.", chat.folder.path())
  };
  let stop = CancellationToken::new();
  let mut events = start(parent, turn, stop.clone());
  let Some(Question::Choices(mut asked)) = in_time(chat.questions.recv()).await else {
    panic!("no question")
  };
  stop.cancel();
  assert!(matches!(in_time(events.recv()).await, Some(Event::End(End::Stopped))));
  in_time(asked.withdrawn()).await;
  assert_eq!(chat.end_of(1).await, Ended::Stopped);
  assert!(chat.told().is_empty());

  let answer = succeeds(chat.give(go_on(1, "Where were you?")).await);
  assert!(answer.ends_with("I am back."), "{answer}");
  assert_eq!(chat.turn(1).session.as_deref(), Some("s1"));
}

#[tokio::test]
async fn delegate_never_begins_a_helper_nobody_waits_for() {
  let mut chat = Chat::new((0..MOST_AT_WORK).map(|_| asks()));
  let mut works = Vec::new();
  let mut questions = Vec::new();
  for _ in 0..MOST_AT_WORK {
    works.push(chat.begin("Ask."));
    questions.push(in_time(chat.questions.recv()).await);
  }
  let last = MOST_AT_WORK as u32 + 1;
  let given_up = chat.begin("Too late.");
  while chat.next().await != (last, HelperNews::Stage(Stage::WaitsForPlace)) {}
  given_up.abort();
  assert!(in_time(given_up).await.unwrap_err().is_cancelled());
  assert_eq!(chat.end_of(last).await, Ended::Stopped);
  drop(questions);
  for work in works {
    succeeds(in_time(work).await.unwrap());
  }
  assert_eq!(chat.codex.turns.lock().unwrap().len(), MOST_AT_WORK);
}

#[tokio::test]
async fn delegate_says_when_the_person_stopped_the_helper() {
  let mut chat = Chat::new([asks()]);
  in_time(chat.helpers.stop(1)).await;
  let work = chat.begin("Ask.");
  let _question = in_time(chat.questions.recv()).await;
  in_time(chat.helpers.stop(1)).await;
  let answer = in_time(work).await.unwrap();
  refused(
    answer.clone(),
    "The user stopped helper 1 (`Codex`, model `large`, effort `low`) before it was done.",
  );
  refused(answer, "To go on with it, call `delegate` with `helper` 1.");
  assert_eq!(chat.end_of(1).await, Ended::Stopped);
}

#[tokio::test]
async fn delegate_says_when_a_change_was_under_way_as_the_helper_was_stopped() {
  let mut chat = Chat::new([scene(|turn, steps| async move {
    succeeds(uses(&turn, &steps, "read_file", json!({"path": "a.txt"})).await);
    uses(&turn, &steps, "slow_edit", edit("a.txt", "one", "two")).await;
    Ok(())
  })]);
  let work = chat.begin("Make it two.");
  in_time(chat.reached.recv()).await.unwrap();
  in_time(chat.helpers.stop(1)).await;
  refused(
    in_time(work).await.unwrap(),
    "It changed no files. It ended while it was about to change files; look whether that was done.",
  );
  chat.go.send(()).await.unwrap();
  assert!(
    in_time(chat.door.call("Claude Code", call("delete", json!({}))))
      .await
      .failed
  );
  assert_eq!(fs::read_to_string(chat.folder.path().join("app/a.txt")).unwrap(), "one");
}

#[tokio::test]
async fn delegate_says_only_that_a_command_ran_as_the_helper_was_stopped() {
  let mut chat = Chat::new([scene(|turn, steps| async move {
    uses(&turn, &steps, "command", json!({"waits": true})).await;
    Ok(())
  })]);
  let work = chat.begin("Format it.");
  in_time(chat.reached.recv()).await.unwrap();
  in_time(chat.helpers.stop(1)).await;
  refused(
    in_time(work).await.unwrap(),
    "It changed no files. It also used commands or the user's servers, and those may have changed more. Do not give",
  );
}

#[tokio::test]
async fn delegate_says_when_a_helper_may_not_remember_the_task() {
  const AGAIN: &str = "It had not begun yet, so it may not remember this task. To give it the task again, call `delegate` \
                       with `helper` 1 and all of the task.";
  let mut chat = Chat::new([
    says("s1", "Done."),
    scene(|_, _| async { Err(AgentError::Failed(Told::said("The connection broke."))) }),
    scene(|_, steps| async move {
      // Some agents name it again each time, before they ask the model.
      steps.send(Step::Session("s1".into())).await;
      std::future::pending().await
    }),
    fails(AgentError::Failed(Told::said("It broke."))),
    scene(|_, _| async { Ok(()) }),
  ]);
  succeeds(chat.give(to_codex("One.")).await);
  let answer = chat.give(go_on(1, "Two.")).await;
  assert!(!answer.text.contains("To go on with it"), "{}", answer.text);
  refused(answer, AGAIN);
  chat.told();

  let door = chat.door.clone();
  let work = tokio::spawn(async move { door.call("Claude Code", call("delegate", go_on(1, "Two."))).await });
  while !matches!(chat.next().await, (1, HelperNews::Step(Step::Session(_)))) {}
  in_time(chat.helpers.stop(1)).await;
  refused(in_time(work).await.unwrap(), AGAIN);

  let answer = chat.give(go_on(1, "Two.")).await;
  assert!(answer.failed && !answer.text.contains(AGAIN), "{}", answer.text);
  let answer = succeeds(chat.give(go_on(1, "Two.")).await);
  assert!(answer.contains("without a word") && !answer.contains(AGAIN), "{answer}");
}

#[tokio::test]
async fn delegate_says_what_can_be_done_when_a_helper_fails() {
  let until = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
  let clock = jiff::Timestamp::try_from(until).unwrap();
  let clock = clock.to_zoned_datetime(jiff::tz::TimeZone::system());
  let at = format!("It can be used again at {}.", clock.strftime("%H:%M on %Y-%m-%d"));
  let missing = ProcessError::NotFound {
    program: "codex".into(),
  };
  let cases = [
    (
      AgentError::Failed(Told::said("The connection broke.")),
      "failed: The connection broke. It changed no files.",
    ),
    (AgentError::Process(missing), "Only the user can put that right."),
    (
      AgentError::SignedOut {
        agent: "Codex",
        command: "codex login",
      },
      "Codex is signed out. Sign in with `codex login`. It changed no files. Only the user can put that right.",
    ),
    (
      AgentError::AtLimit {
        agent: "Codex".into(),
        model: None,
        until: Some(until),
      },
      &at,
    ),
    (
      AgentError::AtLimit {
        agent: "Codex".into(),
        model: None,
        until: None,
      },
      "The account is at its limit. It changed no files. Do the task yourself, or give it to another agent: `DeepSeek`.",
    ),
    (
      AgentError::SessionLost { agent: "Codex".into() },
      "Leave out `helper`, and give the whole task to a new one",
    ),
  ];
  for (error, said) in cases {
    let lost = matches!(error, AgentError::SessionLost { .. });
    let is_at_limit = matches!(error, AgentError::AtLimit { .. });
    let mut chat = Chat::new([fails(error)]);
    let answer = chat.give(to_codex("Try.")).await;
    refused(answer.clone(), said);
    assert_eq!(answer.text.contains("To go on with it"), !lost, "{}", answer.text);
    let none_is_free = answer.text.contains("None of its other accounts is free.");
    assert_eq!(none_is_free, is_at_limit, "{}", answer.text);
    assert!(matches!(chat.end_of(1).await, Ended::Failed(_)));
  }

  let mut chat = Chat::new([scene(|turn, steps| async move {
    succeeds(uses(&turn, &steps, "read_file", json!({"path": "a.txt"})).await);
    succeeds(uses(&turn, &steps, "edit_file", edit("a.txt", "one", "two")).await);
    panic!("on purpose")
  })]);
  refused(chat.give(to_codex("Try.")).await, "It changed `a.txt`.");
  let Ended::Failed(failure) = chat.end_of(1).await else {
    panic!("it did not fail")
  };
  assert_eq!(failure.kind, FailureKind::Other);
}
