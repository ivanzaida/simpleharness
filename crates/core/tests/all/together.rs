use crate::support::files::native;
use crate::support::program::{USUAL_SHELL_SHOWN, here};
use std::collections::BTreeMap;
use std::fs;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use simpleharness_core::agent::{Agent, AgentError, Ran, Steps, Turn};
use simpleharness_core::event::Step;
use simpleharness_core::helpers::{Equipment, Helped, Helpers, Past, Seat, Staff};
use simpleharness_core::instructions::{self, About};
use simpleharness_core::question::{Picked, PlanReply, Question, Questions, Who};
use simpleharness_core::secrets::Secrets;
use simpleharness_core::skills;
use simpleharness_core::tasks::Tasks;
use simpleharness_core::tools::apply_patch::ApplyPatch;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::ask_user::AskUser;
use simpleharness_core::tools::commands::shell::Shells;
use simpleharness_core::tools::commands::{ListTasks, RunCommand, SendToTask, StopTask, TaskOutput};
use simpleharness_core::tools::delegate::Delegate;
use simpleharness_core::tools::find_tools::Finding;
use simpleharness_core::tools::list_files::ListFiles;
use simpleharness_core::tools::log::{Decided, Record, ToolLog};
use simpleharness_core::tools::present_plan::PresentPlan;
use simpleharness_core::tools::search::Search;
use simpleharness_core::tools::skill::Skill;
use simpleharness_core::tools::tool::{Act, Call, Plan, Shelf, Tool};
use simpleharness_core::tools::update_plan::UpdatePlan;
use simpleharness_core::tools::write_file::WriteFile;
use simpleharness_core::tools::{Desk, Door, EditFile, ReadFile, Setup, ToolAnswer, ToolDefinition, Toolbox};
use simpleharness_link::approval::{Approval, Decision, Need, Offer, Part};
use simpleharness_link::helper::Terms;
use simpleharness_link::messages::With;
use simpleharness_link::told::Told;
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::support::files::{junction, link_to_file};
use crate::support::no_chat;
use crate::support::project::{call, edit, refused, succeeds};

const YES: Decision = Decision::Allow { offer: None };
const NO: Decision = Decision::Deny { why: None };
const LONG: Duration = Duration::from_secs(60);

type Asked = (Who, Approval);

struct Chat {
  door: Door,
  desk: Arc<Desk>,
  codex: Arc<Codex>,
  skill: Arc<Skill>,
  questions: mpsc::Receiver<Question>,
  _helpers: Arc<Helpers>,
  _news: mpsc::Receiver<Helped>,
  folder: TempDir,
}

impl Chat {
  fn new(mode: Mode, trusted: &[&str]) -> Self {
    let folder = tempfile::tempdir().unwrap();
    for (path, contents) in [
      ("app/src/a.txt", "one\n"),
      ("app/.env", "KEY=1\n"),
      ("app/id_ed25519", "KEY=2\n"),
      ("app/.git/config", "[core]\n"),
      (
        "app/.agents/skills/tidy/SKILL.md",
        "---\ndescription: Tidies up.\n---\nTidy.\n",
      ),
      ("other/b.txt", "two\n"),
      ("other/below/c.txt", "three\n"),
      ("other/below/c.log", "three\n"),
      ("other/.env", "KEY=3\n"),
      ("other/.gitignore", "*.log\n"),
      ("home/a.txt", "four\n"),
    ] {
      let path = folder.path().join(path);
      fs::create_dir_all(path.parent().unwrap()).unwrap();
      fs::write(path, contents).unwrap();
    }
    junction(&folder.path().join("app/link"), &folder.path().join("other"));

    let (asks, questions) = Questions::new();
    let desk = Desk::open(Setup {
      workspace: folder.path().join("app"),
      trusted: trusted.iter().map(|path| folder.path().join(path)).collect(),
      data: None,
      mode,
      log: ToolLog::open(&folder.path().join("log.jsonl")).unwrap(),
      questions: asks.clone(),
      changes: no_chat(),
    });
    let desk = desk.unwrap();
    let tasks = Tasks::new();
    let skill = Arc::new(Skill::new(skills::Found::default()));
    let codex = Arc::new(Codex::default());
    let mut tools: Vec<Arc<dyn Tool>> = vec![
      Arc::new(ReadFile),
      Arc::new(EditFile),
      Arc::new(WriteFile),
      Arc::new(ApplyPatch),
      Arc::new(ListFiles),
      Arc::new(Search),
      Arc::new(RunCommand::new(tasks.clone(), Shells::find(), Secrets::default())),
      Arc::new(TaskOutput(tasks.clone())),
      Arc::new(SendToTask(tasks.clone())),
      Arc::new(ListTasks(tasks.clone())),
      Arc::new(StopTask(tasks)),
      Arc::new(AskUser::new(asks.clone())),
      Arc::new(PresentPlan::new(asks, desk.clone())),
      Arc::new(UpdatePlan),
      skill.clone(),
      Arc::new(Rare),
    ];
    let (sender, news) = mpsc::channel(1000);
    let helpers = Arc::new_cyclic(|helpers| {
      tools.push(Arc::new(Delegate(helpers.clone(), None)));
      let office = Office {
        codex: codex.clone(),
        tools: tools.clone(),
      };
      Helpers::new(desk.clone(), Arc::new(office), sender, Past::default())
    });
    let shelf: Arc<dyn Shelf> = Arc::new(tools);
    let finding = Finding::new(vec![shelf.clone()]);
    let chat = Self {
      door: Door::new(desk.clone(), vec![shelf, Arc::new(finding)]),
      desk,
      codex,
      skill,
      questions,
      _helpers: helpers,
      _news: news,
      folder,
    };
    chat.begin_turn(trusted.iter().map(|path| chat.folder.path().join(path)).collect());
    chat
  }

  fn begin_turn(&self, trusted: Vec<PathBuf>) -> String {
    let project = self.folder.path().join("app");
    let own = skills::kept_in(&self.folder.path().join("home"));
    self.skill.offer(skills::find(&project, &trusted, None, &own));
    instructions::write(&About {
      folder: &project,
      trusted: &trusted,
      system: "Windows 11",
      shells: &[],
      date: jiff::civil::date(2026, 12, 22),
      mode: self.desk.approval().mode(),
      tools: &[],
      called: &str::to_owned,
      servers: &[],
      data: None,
      helper: false,
      only_reads: false,
      worktree: None,
    })
  }

  fn path(&self, path: &str) -> String {
    let real = self.folder.path().canonicalize().unwrap().join(path);
    native(real.to_str().unwrap())
  }

  fn on_disk(&self, path: &str) -> String {
    fs::read_to_string(self.folder.path().join(path)).unwrap()
  }

  fn write(&self, path: &str, text: &str) {
    let path = self.folder.path().join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
  }

  fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut folders = vec![self.folder.path().join("app"), self.folder.path().join("other")];
    while let Some(folder) = folders.pop() {
      for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        match entry.file_type().unwrap() {
          kind if kind.is_dir() => folders.push(entry.path()),
          kind if kind.is_file() => drop(files.insert(entry.path(), fs::read(entry.path()).unwrap())),
          _ => {}
        }
      }
    }
    files
  }

  fn log(&self) -> Vec<Record> {
    let log = self.on_disk("log.jsonl");
    log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
  }

  async fn call(&mut self, tool: &str, arguments: Value, answer: Decision) -> (Vec<Asked>, ToolAnswer) {
    let Self { door, questions, .. } = self;
    let mut work = door.call("Claude Code", call(tool, arguments));
    let mut all = Vec::new();
    let answered = async {
      loop {
        let question = tokio::select! {
          answer = &mut work => return answer,
          question = questions.recv() => question.unwrap(),
        };
        match question {
          Question::Approval(asked) => {
            all.push((asked.who.clone(), asked.what.shown()));
            let decision = asked.what.decided(answer.clone()).unwrap();
            asked.answer(decision);
          }
          Question::Choices(asked) => asked.answer(vec![Picked {
            labels: vec!["This".into()],
            words: None,
          }]),
          Question::Plan(asked) => asked.answer(PlanReply::Start { allow_edits: false }),
          Question::InPage(asked) => asked.answer(true),
          Question::ToRun(_) | Question::OfScript(_) => panic!("there is no command"),
          Question::GoesOn(_) | Question::NewChat(_) => panic!("there is no other chat"),
        }
      }
    };
    let answer = timeout(LONG, answered).await.expect("an answer");
    (all, answer)
  }

  async fn runs(&mut self, tool: &str, arguments: Value) -> String {
    let (asked, answer) = self.call(tool, arguments, NO).await;
    assert_eq!(asked, [], "{tool} has asked");
    succeeds(answer)
  }

  async fn asks(&mut self, tool: &str, arguments: Value) -> Approval {
    let (mut asked, answer) = self.call(tool, arguments, NO).await;
    refused(answer, "The user said no to this call.");
    assert_eq!(asked.len(), 1, "{tool}");
    asked.remove(0).1
  }
}

struct Rare;

impl Tool for Rare {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "rare".into(),
      description: "Tells what is rarely asked.".into(),
      parameters: json!({"type": "object"}),
    }
  }

  fn on_demand(&self) -> bool {
    true
  }

  fn plan(&self, _: &Call) -> Result<Plan, String> {
    Ok(Plan {
      needs: Vec::new(),
      act: Act::look(|_| Ok("Rarely.".into())),
    })
  }
}

#[derive(Default)]
struct Codex(Mutex<Vec<(&'static str, Value)>>);

impl Agent for Codex {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    let calls = mem::take(&mut *self.0.lock().unwrap());
    Box::pin(async move {
      let mut said = String::new();
      for (tool, arguments) in calls {
        let answer = turn.tools.call("Codex", call(tool, arguments)).await;
        said += &format!("{tool}: {}\n", answer.text);
      }
      steps.send(Step::Text(format!("{said}That is all."))).await;
      Ok(Ran::default())
    })
  }
}

struct Office {
  codex: Arc<Codex>,
  tools: Vec<Arc<dyn Tool>>,
}

impl Staff for Office {
  fn agents(&self) -> simpleharness_core::helpers::models::Agents {
    simpleharness_core::helpers::models::Agents::new(vec!["Codex".into()])
  }

  fn seat<'a>(&'a self, _: &'a str, _: Option<&'a str>, _: Option<&'a With>) -> BoxFuture<'a, Result<Seat, Told>> {
    Box::pin(async {
      Ok(Seat {
        account_name: None,
        listing: None,
        agent: self.codex.clone(),
        account: "codex".into(),
        model: None,
        effort: None,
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
    Box::pin(async {
      Ok(Equipment {
        shelves: vec![Arc::new(self.tools.clone())],
        instructions: String::new(),
        own: None,
      })
    })
  }
}

fn patch(parts: &str) -> Value {
  json!({"patch": format!("*** Begin Patch\n{parts}*** End Patch\n")})
}

#[tokio::test]
async fn together_the_tools_ask_as_the_table_says() {
  const NEVER: (bool, bool) = (false, false);
  const TO_CHANGE: (bool, bool) = (true, false);
  const ALWAYS: (bool, bool) = (true, true);
  for mode in [Mode::Read, Mode::Write, Mode::Autopilot] {
    let mut chat = Chat::new(mode, &[]);
    let read = |path: &str| ("read_file", json!({"path": path}));
    let write = |path: &str| ("write_file", json!({"path": path, "content": "new\n"}));
    let background = |command: &str| ("run_command", json!({"command": command, "run_in_background": true}));
    let rows = [
      (read("src/a.txt"), NEVER),
      (("list_files", json!({})), NEVER),
      (("list_files", json!({"pattern": "*.txt"})), NEVER),
      (("search", json!({"pattern": "one"})), NEVER),
      (("edit_file", edit("src/a.txt", "one", "1")), TO_CHANGE),
      (write("src/written.txt"), TO_CHANGE),
      (
        ("apply_patch", patch("*** Update File: src/a.txt\n-1\n+2\n")),
        TO_CHANGE,
      ),
      (read(".git/config"), NEVER),
      (("edit_file", edit(".git/config", "core", "user")), ALWAYS),
      (write(".git/hooks/pre-commit"), ALWAYS),
      (
        ("apply_patch", patch("*** Add File: .git/hooks/pre-push\n+new\n")),
        ALWAYS,
      ),
      (write(".vscode/tasks.json"), ALWAYS),
      (write("prod.env"), TO_CHANGE),
      (("run_command", json!({"command": "echo one"})), ALWAYS),
      (background(here("sort.exe", "sort")), ALWAYS),
      // Windows `sort.exe` reads CRLF lines, and `send_to_task` adds another `\n` unless `enter` is false.
      (
        (
          "send_to_task",
          json!({"task": 2, "text": "b\r\na\r\n", "close_input": true, "enter": false}),
        ),
        ALWAYS,
      ),
      (background("sleep 60"), ALWAYS),
      (read(".env"), ALWAYS),
      (read("id_ed25519"), ALWAYS),
      (read("../other/b.txt"), ALWAYS),
      (("list_files", json!({"path": "../other"})), ALWAYS),
      (("list_files", json!({"path": "../other", "pattern": "*.txt"})), ALWAYS),
      (("search", json!({"path": "../other", "pattern": "two"})), ALWAYS),
      (("edit_file", edit("../other/b.txt", "two", "2")), ALWAYS),
      (write("../other/written.txt"), ALWAYS),
      (
        ("apply_patch", patch("*** Update File: ../other/b.txt\n-2\n+3\n")),
        ALWAYS,
      ),
      (("task_output", json!({"task": 2, "wait_for": "end"})), NEVER),
      (("list_tasks", json!({})), NEVER),
      (("stop_task", json!({"task": 3})), NEVER),
      (
        (
          "ask_user",
          json!({"questions": [{"question": "Which?", "options": [{"label": "This"}, {"label": "That"}]}]}),
        ),
        NEVER,
      ),
      (("present_plan", json!({"title": "Look", "plan": "At all."})), NEVER),
      (
        ("update_plan", json!({"plan": [{"step": "Look", "status": "pending"}]})),
        NEVER,
      ),
      (("skill", json!({"skill": "tidy"})), NEVER),
      (("delegate", json!({"agent": "Codex", "task": "Do nothing."})), NEVER),
      (("find_tools", json!({"query": "rarely"})), NEVER),
      (("call_tool", json!({"name": "rare", "arguments": {}})), NEVER),
      (
        (
          "call_tool",
          json!({"name": "write_file", "arguments": {"path": "src/called.txt", "content": "new\n"}}),
        ),
        TO_CHANGE,
      ),
    ];
    let mut said = Vec::new();
    for ((tool, arguments), (in_read, in_write)) in rows {
      let what = format!("{tool} {arguments} in {mode:?}");
      let asks = match mode {
        Mode::Read => in_read,
        Mode::Write => in_write,
        Mode::Autopilot => false,
      };
      if asks {
        let before = chat.files();
        chat.asks(tool, arguments.clone()).await;
        assert!(chat.files() == before, "{what} did something without a yes");
      }
      let (asked, answer) = chat.call(tool, arguments, YES).await;
      assert_eq!(asked.len(), usize::from(asks), "{what}: {asked:?}");
      assert!(!answer.failed, "{what}: {}", answer.text);
      let decided = if asks { Decided::Person } else { Decided::Mode(mode) };
      assert_eq!(chat.log().pop().unwrap().decided, Some(decided), "{what}");
      said.push(answer.text);
    }

    assert_eq!(chat.on_disk("app/src/a.txt"), "2\n");
    assert_eq!(chat.on_disk("app/.git/config"), "[user]\n");
    assert_eq!(chat.on_disk("other/b.txt"), "3\n");
    for made in [
      "app/src/written.txt",
      "app/src/called.txt",
      "app/.git/hooks/pre-commit",
      "app/.git/hooks/pre-push",
      "app/.vscode/tasks.json",
      "app/prod.env",
      "other/written.txt",
    ] {
      assert_eq!(chat.on_disk(made), "new\n", "{made}");
    }
    let sorted = said
      .iter()
      .find(|said| said.starts_with("Task 2 ended with exit code 0"));
    let sorted = sorted.unwrap_or_else(|| panic!("{said:#?}")).replace("\r\n", "\n");
    assert!(sorted.ends_with("\n\na\nb\n"), "{sorted}");
  }
}

#[tokio::test]
async fn together_a_call_outside_the_workspace_shows_the_place_and_offers_its_folder() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let (other, b) = (chat.path("other"), chat.path("other/b.txt"));
  let read = |path: &String| Need::Read {
    path: path.clone(),
    outside: true,
    special: None,
  };
  let change = |path: &String| Need::Change {
    path: path.clone(),
    outside: true,
    special: None,
  };
  let (file, folder) = (|path: &String| Offer::File(path.clone()), Offer::Folder(other.clone()));
  for spelled in [other.as_str(), "../other", "link"] {
    let at = |below: &str| format!("{spelled}/{below}");
    let written = chat.path("other/new/n.txt");
    let below = chat.path("other/below/n.txt");
    let two_new = format!(
      "*** Add File: {}\n+x\n*** Add File: {}\n+x\n",
      at("n.txt"),
      at("below/n.txt")
    );
    let calls = [
      (
        ("read_file", json!({"path": at("b.txt")})),
        vec![read(&b)],
        vec![file(&b), folder.clone()],
      ),
      (
        ("list_files", json!({"path": spelled})),
        vec![read(&other)],
        vec![folder.clone()],
      ),
      (
        ("list_files", json!({"path": spelled, "pattern": "*"})),
        vec![read(&other)],
        vec![folder.clone()],
      ),
      (
        ("search", json!({"path": spelled, "pattern": "two"})),
        vec![read(&other)],
        vec![folder.clone()],
      ),
      (
        ("write_file", json!({"path": at("new/n.txt"), "content": "x"})),
        vec![change(&written)],
        vec![file(&written), Offer::Folder(chat.path("other/new"))],
      ),
      (
        ("apply_patch", patch(&two_new)),
        vec![change(&chat.path("other/n.txt")), change(&below)],
        vec![folder.clone()],
      ),
      (
        ("run_command", json!({"command": "dir", "workdir": spelled})),
        vec![Need::Command {
          command: "dir".into(),
          shell: USUAL_SHELL_SHOWN.into(),
          folder: other.clone(),
          is_own_folder: false,
          background: false,
          secrets: Vec::new(),
        }],
        vec![Offer::Command("dir".into())],
      ),
    ];
    for ((tool, arguments), needs, offers) in calls {
      let what = format!("{tool} {arguments}");
      let asked = chat.asks(tool, arguments).await;
      assert_eq!((asked.needs, asked.offers), (needs, offers), "{what}");
    }
    for path in ["b.txt", "none.txt"] {
      let (asked, answer) = chat.call("edit_file", edit(&at(path), "two", "2"), YES).await;
      assert_eq!(asked, []);
      refused(answer, "You have not read `");
    }
  }
  assert!(chat.desk.workspace().newly_trusted().is_empty());
}

#[tokio::test]
async fn together_a_command_says_whether_it_runs_where_its_agent_works() {
  let mut chat = Chat::new(Mode::Write, &["other"]);
  for (workdir, is_own) in [(None, true), (Some("."), true), (Some("../other"), false)] {
    let mut arguments = json!({"command": "dir"});
    if let Some(workdir) = workdir {
      arguments["workdir"] = workdir.into();
    }
    let asked = chat.asks("run_command", arguments).await;
    let [Need::Command { is_own_folder, .. }] = &asked.needs[..] else {
      panic!("{:?}", asked.needs);
    };
    assert_eq!(*is_own_folder, is_own, "{workdir:?}");
  }
}

#[tokio::test]
async fn together_an_existing_file_that_was_not_read_is_not_called_new() {
  let mut chat = Chat::new(Mode::Write, &[]);
  let path = chat.path("other/b.txt");
  let (asked, answer) = chat.call("read_file", json!({"path": path.clone()}), NO).await;
  assert_eq!(asked.len(), 1);
  refused(answer, "The user said no");

  let (asked, answer) = chat
    .call("write_file", json!({"path": path, "content": "x\n"}), YES)
    .await;
  let [change] = &asked[0].1.changes[..] else {
    panic!("there is no change")
  };
  assert_eq!(change.before, Some(Part::LeftOut { bytes: 4 }));
  refused(answer, "There is already something at");
  assert_eq!(chat.on_disk("other/b.txt"), "two\n");
}

#[tokio::test]
async fn together_a_trusted_folder_is_like_the_project() {
  for spelled in ["whole", "../other", "link"] {
    let mut chat = Chat::new(Mode::Write, &["other"]);
    works_in_other(&mut chat, spelled).await;
  }
  let mut chat = Chat::new(Mode::Write, &[]);
  let list = json!({"path": "link"});
  let offers = chat.asks("list_files", list.clone()).await.offers;
  assert_eq!(offers, [Offer::Folder(chat.path("other"))]);
  let (_, answer) = chat.call("list_files", list, Decision::Allow { offer: Some(0) }).await;
  succeeds(answer);
  assert_eq!(
    chat.desk.workspace().newly_trusted(),
    [PathBuf::from(chat.path("other"))]
  );
  works_in_other(&mut chat, "../other").await;

  let mut chat = Chat::new(Mode::Write, &[]);
  for (tool, path, folder, offer) in [
    ("read_file", "../other/below/c.txt", "other/below", 1),
    ("list_files", "../other", "other", 0),
  ] {
    let trusts = Decision::Allow { offer: Some(offer) };
    let (asked, answer) = chat.call(tool, json!({"path": path}), trusts).await;
    assert_eq!(asked[0].1.offers[offer], Offer::Folder(chat.path(folder)));
    succeeds(answer);
  }
  assert_eq!(
    chat.desk.workspace().newly_trusted(),
    ["other/below", "other"].map(|folder| PathBuf::from(chat.path(folder)))
  );
  works_in_other(&mut chat, "../other").await;
}

async fn works_in_other(chat: &mut Chat, spelled: &str) {
  let other = chat.path("other");
  let spelled = if spelled == "whole" { &other } else { spelled };
  let at = |below: &str| format!("{spelled}/{below}");
  let whole = |below: &str| native(&format!("{other}/{below}"));

  let new = json!({"path": at("new/n.txt"), "content": "new\n"});
  let said = chat.runs("write_file", new).await;
  assert_eq!(said, format!("Made `{}`. It has 1 line.", whole("new/n.txt")));

  for path in ["b.txt", "below/c.txt"] {
    chat.runs("read_file", json!({"path": at(path)})).await;
  }
  let parts = format!(
    "*** Update File: {}\n-new\n+newer\n*** Update File: {}\n*** Move to: {}\n-two\n+two moved\n*** Delete File: {}\n\
     *** Add File: {}\n+two added\n*** Add File: src/added.txt\n+two here\n",
    at("new/n.txt"),
    at("b.txt"),
    at("below/moved.txt"),
    at("below/c.txt"),
    at("added.txt"),
  );
  let said = chat.runs("apply_patch", patch(&parts)).await;
  for path in ["new/n.txt", "b.txt", "below/moved.txt", "below/c.txt", "added.txt"] {
    assert!(said.contains(&format!("`{}`", whole(path))), "{path}: {said}");
  }
  let changed = chat.log().pop().unwrap().changes;
  let mut changed: Vec<_> = changed.into_iter().map(|change| change.path).collect();
  changed.sort();
  let mut expected = ["added.txt", "b.txt", "below/c.txt", "below/moved.txt", "new/n.txt"]
    .map(whole)
    .to_vec();
  expected.push("src/added.txt".into());
  expected.sort();
  assert_eq!(changed, expected);
  assert_eq!(chat.on_disk("other/new/n.txt"), "newer\n");
  assert_eq!(chat.on_disk("other/below/moved.txt"), "two moved\n");
  assert!(!Path::new(&whole("b.txt")).exists() && !Path::new(&whole("below/c.txt")).exists());

  let names = chat.runs("list_files", json!({"path": spelled})).await;
  assert_eq!(names, "below/\nnew/\n.env\n.gitignore\nadded.txt\n");
  let names = chat.runs("list_files", json!({"path": at("below")})).await;
  assert_eq!(names, "moved.txt\n");
  let found = chat
    .runs("list_files", json!({"path": spelled, "pattern": "*.txt"}))
    .await;
  let mut found: Vec<_> = found.lines().map(str::to_owned).collect();
  found.sort();
  assert_eq!(found, ["added.txt", "below/moved.txt", "new/n.txt"].map(whole));
  for path in &found {
    chat.runs("read_file", json!({"path": path})).await;
  }
  let below = chat.runs("search", json!({"path": at("below"), "pattern": "t"})).await;
  assert_eq!(below, format!("{}\n1:two moved\n", whole("below/moved.txt")));
  let keys = chat
    .runs("search", json!({"path": spelled, "pattern": "KEY|two"}))
    .await;
  assert!(keys.contains(&whole(".env")) && !keys.contains("KEY=3"), "{keys}");
  for path in ["added.txt", "below/moved.txt"] {
    assert!(keys.contains(&format!("{}\n1:two ", whole(path))), "{keys}");
  }

  let key = chat.asks("read_file", json!({"path": at(".env")})).await;
  assert_eq!(key.offers, [Offer::File(whole(".env"))]);
  let hook = json!({"path": at(".git/hooks/pre-commit"), "content": "x"});
  assert_eq!(
    chat.asks("write_file", hook).await.offers,
    [Offer::File(whole(".git/hooks/pre-commit"))]
  );
  let run =
    json!({"command": here("(Get-Location).Path; Get-Content added.txt", "pwd; cat added.txt"), "workdir": spelled});
  let (asked, answer) = chat.call("run_command", run, YES).await;
  assert!(
    matches!(&asked[0].1.needs[..], [Need::Command { folder, .. }] if *folder == other),
    "{asked:?}"
  );
  let printed = succeeds(answer).replace("\r\n", "\n");
  assert!(printed.ends_with(&format!("\n\n{other}\ntwo added\n")), "{printed}");
}

#[tokio::test]
async fn together_skills_and_rules_come_from_a_folder_once_it_is_trusted() {
  let mut chat = Chat::new(Mode::Read, &[]);
  chat.write(
    "other/skills/release/SKILL.md",
    "---\ndescription: Releases.\n---\nFollow `steps.md`.\n",
  );
  chat.write("other/skills/release/steps.md", "Tag it.\n");
  chat.write("other/rules.md", "Rules for all projects.\n");
  chat.write("app/CLAUDE.md", "See @../other/rules.md and @link/below/c.txt.\n");
  fs::create_dir(chat.folder.path().join("app/.claude")).unwrap();
  let skills = [chat.path("app/.claude/skills"), chat.path("other/skills")];
  junction(Path::new(&skills[0]), Path::new(&skills[1]));
  let told = chat.begin_turn(Vec::new());
  assert!(told.contains("See @../other/rules.md"), "{told}");
  assert!(
    !told.contains("Rules for all projects.") && !told.contains("three"),
    "{told}"
  );
  let (asked, answer) = chat.call("skill", json!({"skill": "release"}), YES).await;
  assert_eq!(asked, []);
  refused(answer, "There is no skill `release`.");

  let look = json!({"path": "../other"});
  let (_, answer) = chat.call("list_files", look, Decision::Allow { offer: Some(0) }).await;
  succeeds(answer);
  let told = chat.begin_turn(chat.desk.workspace().newly_trusted());
  assert!(
    told.contains(&format!("Also part of the workspace: `{}`.", chat.path("other"))),
    "{told}"
  );
  for (path, text) in [
    ("other/rules.md", "Rules for all projects."),
    ("other/below/c.txt", "three"),
  ] {
    let file = format!("<file path=\"{}\">\n{text}\n</file>", chat.path(path));
    assert!(told.contains(&file), "{told}");
    chat.runs("read_file", json!({"path": chat.path(path)})).await;
  }
  let folder = chat.path("other/skills/release");
  let said = chat.runs("skill", json!({"skill": "release"})).await;
  assert!(
    said.starts_with(&format!("The skill `release` is in `{folder}`.")),
    "{said}"
  );
  let steps = json!({"path": native(&format!("{folder}/steps.md"))});
  assert_eq!(chat.runs("read_file", steps).await, "1\tTag it.\n");

  let agents = chat.folder.path().join("app/AGENTS.md");
  if link_to_file(&agents, chat.path("other/rules.md").as_ref()).is_ok() {
    let rules = "Rules for all projects.\n</file>";
    assert!(chat.begin_turn(vec![chat.path("other").into()]).contains(rules));
    assert!(!chat.begin_turn(Vec::new()).contains(rules));
  } else {
    eprintln!("skipped: Windows does not let this account make symbolic links");
  }
}

#[tokio::test]
async fn together_the_files_of_an_own_skill_ask_until_its_folder_is_trusted() {
  let mut chat = Chat::new(Mode::Write, &[]);
  chat.write(
    "home/.claude/skills/mail/SKILL.md",
    "---\ndescription: Writes mail.\n---\nSee a.md.\n",
  );
  chat.write("home/.claude/skills/mail/a.md", "Dear\n");
  chat.write("home/.claude/skills/mail/b.md", "Yours\n");
  chat.begin_turn(Vec::new());
  let folder = chat.path("home/.claude/skills/mail");
  let said = chat.runs("skill", json!({"skill": "mail"})).await;
  assert!(said.contains(&format!("`{folder}`")), "{said}");
  let beside = |name: &str| json!({"path": format!("{folder}/{name}")});
  let offers = chat.asks("read_file", beside("a.md")).await.offers;
  let place = offers.iter().position(|offer| *offer == Offer::Folder(folder.clone()));
  let (_, answer) = chat
    .call("read_file", beside("a.md"), Decision::Allow { offer: place })
    .await;
  assert_eq!(succeeds(answer), "1\tDear\n");
  assert_eq!(chat.runs("read_file", beside("b.md")).await, "1\tYours\n");
}

#[tokio::test]
async fn together_a_helper_asks_in_the_name_of_the_agent_it_works_for() {
  let mut chat = Chat::new(Mode::Read, &[]);
  let calls = [
    ("read_file", json!({"path": "src/a.txt"})),
    ("search", json!({"pattern": "one"})),
    ("edit_file", edit("src/a.txt", "one", "1")),
    ("write_file", json!({"path": "../other/n.txt", "content": "new\n"})),
    ("run_command", json!({"command": "echo done"})),
  ];
  *chat.codex.0.lock().unwrap() = calls.to_vec();
  let task = json!({"agent": "Codex", "task": "Change it."});
  let (asked, answer) = chat.call("delegate", task.clone(), YES).await;
  let said = succeeds(answer);
  assert!(said.contains("done") && said.ends_with("That is all."), "{said}");
  let who = Who {
    agent: "Codex".into(),
    helper_of: Some("Claude Code".into()),
    helper: Some(1),
    script: None,
  };
  let tools: Vec<_> = asked
    .iter()
    .map(|(asks, what)| (asks, what.call.tool.as_str()))
    .collect();
  assert_eq!(
    tools,
    [(&who, "edit_file"), (&who, "write_file"), (&who, "run_command")]
  );
  let change = &asked[0].1.changes[0];
  let whole = |text: &str| Some(Part::Whole(text.to_owned()));
  assert_eq!((&change.before, &change.after), (&whole("one\n"), &whole("1\n")));
  assert_eq!(chat.on_disk("app/src/a.txt"), "1\n");
  assert_eq!(chat.on_disk("other/n.txt"), "new\n");
  let log = chat.log();
  let of_helper: Vec<_> = log
    .iter()
    .filter(|record| record.helper_of.is_some() && !record.begun)
    .collect();
  assert_eq!(of_helper.len(), calls.len());
  assert!(of_helper.iter().all(|record| record.agent == "Codex"));

  *chat.codex.0.lock().unwrap() = vec![("read_file", json!({"path": ".env"}))];
  let (asked, answer) = chat.call("delegate", task, NO).await;
  assert_eq!(asked.len(), 1);
  assert_eq!(asked[0].0, Who { helper: Some(2), ..who });
  assert!(succeeds(answer).contains("read_file: The user said no to this call."));
}
