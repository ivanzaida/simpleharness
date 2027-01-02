use std::fs;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use simpleharness_core::keys::Keys;
use simpleharness_core::question::{Question, Questions};
use simpleharness_core::secrets::{Covers, Secrets};
use simpleharness_core::settings::{Change, NewSecret, SettingsStore, Typed};
use simpleharness_core::store::Store;
use simpleharness_core::tasks::{Outputs, Tasks};
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::commands::shell::Shells;
use simpleharness_core::tools::commands::{RunCommand, TaskOutput};
use simpleharness_core::tools::log::{Decided, Record, ToolLog};
use simpleharness_core::tools::steered::{Steered, Steering};
use simpleharness_core::tools::tool::Tool;
use simpleharness_core::tools::write_file::WriteFile;
use simpleharness_core::tools::{Desk, Door, EditFile, ReadFile, Setup, ToolAnswer, Toolbox};
use simpleharness_link::approval::{Approval, Decision, Need, Offer};
use tempfile::TempDir;
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

use crate::support::keys::MemoryKeys;
use crate::support::no_chat;
use crate::support::program::until_there;
use crate::support::project::{call, refused, succeeds};

const PATIENCE: Duration = Duration::from_secs(60);
const VALUE: &str = "made-up/Value.4711-of-the-project";
const ONCE: Decision = Decision::Allow { offer: None };
const IN_THIS_CHAT: Decision = Decision::Allow { offer: Some(0) };
const NO: Decision = Decision::Deny { why: None };

struct Chat {
  folder: TempDir,
  settings: Arc<SettingsStore>,
  keys: Arc<MemoryKeys>,
  desk: Arc<Desk>,
  tasks: Tasks,
  tools: Vec<Arc<dyn Tool>>,
  door: Door,
  questions: mpsc::Receiver<Question>,
  project: String,
}

impl Chat {
  async fn new(mode: Mode) -> Self {
    let folder = tempfile::tempdir().unwrap();
    for name in ["app", "data", "beside"] {
      fs::create_dir(folder.path().join(name)).unwrap();
    }
    let store = Arc::new(Store::open(&folder.path().join("data/a.db")).unwrap());
    let keys = Arc::new(MemoryKeys::default());
    let settings = SettingsStore::open(store, keys.clone(), &folder.path().join("data")).await;
    let settings = Arc::new(settings.unwrap());
    let add = Change::AddProject(folder.path().join("app").to_string_lossy().into_owned());
    let project = settings.change(add).await.unwrap().unwrap();

    let (asks, questions) = Questions::new();
    let desk = Desk::open(Setup {
      workspace: folder.path().join("app"),
      trusted: Vec::new(),
      data: None,
      mode,
      log: ToolLog::open(&folder.path().join("log.jsonl")).unwrap(),
      questions: asks,
      changes: no_chat(),
    });
    let desk = desk.unwrap();
    let secrets = Secrets::new(settings.clone(), &project, desk.hidden().clone());
    let covers = Covers::of(secrets.clone());
    let tasks = Tasks::hiding(&Outputs::default(), covers);
    let tools: Vec<Arc<dyn Tool>> = vec![
      Arc::new(RunCommand::new(tasks.clone(), Shells::find(), secrets)),
      Arc::new(TaskOutput(tasks.clone())),
      Arc::new(ReadFile),
      Arc::new(EditFile),
      Arc::new(WriteFile),
    ];
    Self {
      door: Door::new(desk.clone(), vec![Arc::new(tools.clone())]),
      folder,
      settings,
      keys,
      desk,
      tasks,
      tools,
      questions,
      project,
    }
  }

  async fn add(&self, name: &str, value: &str, everywhere: bool) -> String {
    let secret = Change::AddSecret(NewSecret {
      name: name.into(),
      value: Typed::new(value),
      purpose: "publishes releases".into(),
      project: (!everywhere).then(|| self.project.clone()),
    });
    self.settings.change(secret).await.unwrap().unwrap()
  }

  async fn call(&mut self, tool: &str, arguments: Value, answer: Decision) -> (Option<Approval>, ToolAnswer) {
    through(&self.door, &mut self.questions, tool, arguments, answer).await
  }

  async fn run(&mut self, command: &str, secrets: &[&str], answer: Decision) -> (Option<Approval>, ToolAnswer) {
    let arguments = json!({"command": command, "secrets": secrets});
    self.call("run_command", arguments, answer).await
  }

  async fn asks(&mut self, command: &str, secrets: &[&str]) -> bool {
    self.run(command, secrets, NO).await.0.is_some()
  }

  fn log(&self) -> Vec<Record> {
    let log = fs::read_to_string(self.folder.path().join("log.jsonl")).unwrap();
    log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
  }

  #[track_caller]
  fn is_nowhere(&self, value: &str) {
    for name in ["log.jsonl", "data/a.db", "data/a.db-wal"] {
      let bytes = fs::read(self.folder.path().join(name)).unwrap();
      let has = bytes.windows(value.len()).any(|part| part == value.as_bytes());
      assert!(!has, "{name}");
    }
  }

  async fn whole(&self, task: u32) -> String {
    let (mut all, mut from) = (String::new(), 0);
    loop {
      let piece = timeout(PATIENCE, self.tasks.output(task, from)).await.unwrap().unwrap();
      all.push_str(&piece.text);
      from = piece.next;
      if piece.over {
        return all;
      }
    }
  }
}

async fn through(
  door: &Door,
  questions: &mut mpsc::Receiver<Question>,
  tool: &str,
  arguments: Value,
  answer: Decision,
) -> (Option<Approval>, ToolAnswer) {
  let mut work = door.call("tester", call(tool, arguments));
  let asked = tokio::select! {
    answer = &mut work => return (None, answer),
    asked = questions.recv() => asked,
  };
  let Some(Question::Approval(asked)) = asked else {
    panic!("no approval but {asked:?}")
  };
  let shown = asked.what.shown();
  let decision = asked.what.decided(answer).unwrap();
  asked.answer(decision);
  (Some(shown), timeout(PATIENCE, work).await.unwrap())
}

fn var(name: &str) -> String {
  match cfg!(windows) {
    true => format!("$env:{name}"),
    false => format!("${name}"),
  }
}

fn says(name: &str) -> String {
  format!("echo \"got {}.\"", var(name))
}

fn named(approval: &Approval) -> &[String] {
  match &approval.needs[..] {
    [Need::Command { secrets, .. }] => secrets,
    other => panic!("{other:?}"),
  }
}

#[tokio::test]
async fn secrets_reach_the_command_that_names_them_and_nobody_reads_them() {
  let mut chat = Chat::new(Mode::Autopilot).await;
  chat.add("GITHUB_TOKEN", VALUE, false).await;
  let (asked, answer) = chat.run(&says("GITHUB_TOKEN"), &[], NO).await;
  assert!(asked.is_none());
  assert!(succeeds(answer).contains("got ."));

  let (asked, answer) = chat.run(&says("GITHUB_TOKEN"), &["GITHUB_TOKEN"], ONCE).await;
  let asked = asked.expect("a question, in Autopilot too");
  assert_eq!(named(&asked), ["GITHUB_TOKEN"]);
  assert_eq!(asked.offers, [Offer::Secrets(vec!["GITHUB_TOKEN".into()])]);
  assert!(!format!("{asked:?}").contains(VALUE));
  let text = succeeds(answer);
  assert!(text.contains("got [hidden]."), "{text}");
  let task = chat.tasks.watch().borrow().last().unwrap().clone();
  assert!(!format!("{task:?}").contains(VALUE));
  assert!(chat.whole(task.id).await.contains("got [hidden]."));

  let last = chat.log().pop().unwrap();
  assert_eq!(last.decided, Some(Decided::Person));
  assert_eq!(last.arguments["secrets"], json!(["GITHUB_TOKEN"]));
  assert!(last.answer.contains("got [hidden]."));
  let mut follows = chat.settings.follow();
  let settings = follows.wait_for(|settings| settings.secrets[0].used.is_some());
  timeout(PATIENCE, settings).await.unwrap().unwrap();
  chat.is_nowhere(VALUE);
}

#[tokio::test]
async fn secrets_ask_until_they_are_allowed_for_the_chat_and_each_for_itself() {
  let mut chat = Chat::new(Mode::Autopilot).await;
  let first = chat.add("TOKEN", VALUE, false).await;
  chat.add("OTHER", "made-up-other", true).await;
  succeeds(chat.run("echo a", &["TOKEN"], ONCE).await.1);
  assert!(chat.asks("echo a", &["TOKEN"]).await);
  let (asked, answer) = chat.run("echo a", &["TOKEN"], IN_THIS_CHAT).await;
  assert!(asked.is_some());
  succeeds(answer);
  let (asked, answer) = chat.run("echo b", &["TOKEN", "TOKEN"], NO).await;
  assert!(asked.is_none());
  succeeds(answer);

  let (asked, answer) = chat.run("echo c", &["TOKEN", "OTHER"], NO).await;
  let asked = asked.unwrap();
  assert_eq!(named(&asked), ["TOKEN", "OTHER"]);
  assert_eq!(asked.offers, [Offer::Secrets(vec!["OTHER".into()])]);
  refused(answer, "said no");

  // The command itself is another question, which the mode decides.
  chat.desk.approval().set_mode(Mode::Write);
  let (asked, _) = chat.run("echo d", &["TOKEN"], NO).await;
  let asked = asked.unwrap();
  assert_eq!(named(&asked), ["TOKEN"]);
  assert_eq!(asked.offers, [Offer::Command("echo d".into())]);
  let (asked, _) = chat.run("echo d", &["TOKEN"], IN_THIS_CHAT).await;
  assert!(asked.is_some());
  assert!(!chat.asks("echo d", &["TOKEN"]).await);
  let (asked, _) = chat.run("echo d", &["OTHER"], NO).await;
  assert_eq!(asked.unwrap().offers, [Offer::Secrets(vec!["OTHER".into()])]);
  chat.desk.approval().set_mode(Mode::Autopilot);

  let replace = Change::ReplaceSecret {
    secret: first.clone(),
    value: Typed::new("made-up-newer"),
  };
  chat.settings.change(replace).await.unwrap();
  assert!(!chat.asks("echo e", &["TOKEN"]).await);
  chat.settings.change(Change::RemoveSecret(first)).await.unwrap();
  chat.add("TOKEN", VALUE, false).await;
  assert!(chat.asks("echo e", &["TOKEN"]).await, "it is another one");
}

#[tokio::test]
async fn secrets_that_are_not_there_or_not_allowed_run_nothing() {
  let mut chat = Chat::new(Mode::Autopilot).await;
  let made = |name: &str| format!("echo x > {name}.txt");
  refused(
    chat.run(&made("a"), &["TOKEN"], ONCE).await.1,
    "There are none for this project",
  );
  let id = chat.add("TOKEN", VALUE, false).await;
  let (asked, answer) = chat.run(&made("a"), &["PATH"], ONCE).await;
  assert!(asked.is_none());
  refused(answer, "There is no secret `PATH`. There are `TOKEN`.");
  refused(chat.run(&made("a"), &["TOKEN"], NO).await.1, "said no");

  // Somebody removes it while the question stands there.
  let arguments = json!({"command": made("a"), "secrets": ["TOKEN"]});
  let work = chat.door.call("tester", call("run_command", arguments));
  let settings = chat.settings.clone();
  let person = async {
    let Some(Question::Approval(asked)) = chat.questions.recv().await else {
      panic!("no approval")
    };
    settings.change(Change::RemoveSecret(id)).await.unwrap();
    let yes = asked.what.decided(ONCE).unwrap();
    asked.answer(yes);
  };
  let (answer, ()) = timeout(PATIENCE, async { tokio::join!(work, person) }).await.unwrap();
  refused(answer, "There is no secret `TOKEN`");

  chat.add("TOKEN", VALUE, false).await;
  for name in chat.keys.names() {
    chat.keys.remove(&name).unwrap();
  }
  let answer = chat.run(&made("a"), &["TOKEN"], ONCE).await.1;
  refused(answer, "The value of `TOKEN` is no longer there");
  assert!(!chat.folder.path().join("app/a.txt").exists());
}

#[tokio::test]
async fn secrets_of_the_project_go_before_those_of_every_project() {
  let mut chat = Chat::new(Mode::Autopilot).await;
  chat.add("TOKEN", "made-up-12", true).await;
  let length = match cfg!(windows) {
    true => "\"long: $($env:TOKEN.Length).\"",
    false => "echo \"long: ${#TOKEN}.\"",
  };
  let answer = chat.run(length, &["TOKEN"], IN_THIS_CHAT).await.1;
  assert!(succeeds(answer).contains("long: 10."));
  chat.add("TOKEN", "made-up-1234567", false).await;
  let (asked, answer) = chat.run(length, &["TOKEN"], ONCE).await;
  assert!(asked.is_some(), "the yes was for the other one");
  assert!(succeeds(answer).contains("long: 15."));
}

#[tokio::test]
async fn secrets_are_blacked_out_in_the_background_and_in_what_a_command_leaves_behind() {
  let mut chat = Chat::new(Mode::Autopilot).await;
  chat.add("TOKEN", VALUE, false).await;
  let command = format!("echo {0} > a.txt; {1}; {1}", var("TOKEN"), says("TOKEN"));
  let run = json!({"command": command, "secrets": ["TOKEN"], "run_in_background": true});
  succeeds(chat.call("run_command", run, IN_THIS_CHAT).await.1);
  let named = json!({"command": says("TOKEN"), "secrets": ["TOKEN"], "description": format!("Publishes with {VALUE}")});
  succeeds(chat.call("run_command", named, IN_THIS_CHAT).await.1);
  let described = chat.tasks.watch().borrow().last().unwrap().description.clone();
  assert_eq!(described.as_deref(), Some("Publishes with [hidden]"));
  let task = chat.tasks.watch().borrow().first().unwrap().id;
  let whole = chat.whole(task).await;
  assert_eq!(whole.matches("got [hidden].").count(), 2, "{whole}");
  let read = json!({"task": task, "wait_for": "end", "from_start": true});
  let read = succeeds(chat.call("task_output", read, NO).await.1);
  assert!(read.contains("got [hidden].") && !read.contains("made-up"), "{read}");

  // Another command, which has none, and the tools for files.
  let shows = if cfg!(windows) {
    "Get-Content a.txt"
  } else {
    "cat a.txt"
  };
  let shown = succeeds(chat.run(shows, &[], NO).await.1);
  assert!(shown.contains("[hidden]") && !shown.contains("made-up"), "{shown}");
  let file = chat.folder.path().join("app/a.txt");
  fs::write(&file, format!("name: a\nkey: {VALUE}\n")).unwrap();
  let read = succeeds(chat.call("read_file", json!({"path": "a.txt"}), NO).await.1);
  assert!(read.contains("key: [hidden]"), "{read}");
  let whole = json!({"path": "a.txt", "content": "name: b\nkey: [hidden]\n"});
  refused(chat.call("write_file", whole, NO).await.1, "Nothing was done");
  let edit = json!({"path": "a.txt", "old_string": "name: a", "new_string": "name: b"});
  succeeds(chat.call("edit_file", edit, NO).await.1);
  assert_eq!(fs::read_to_string(&file).unwrap(), format!("name: b\nkey: {VALUE}\n"));
  chat.is_nowhere(VALUE);
}

#[tokio::test]
async fn secrets_are_blacked_out_in_a_command_that_is_let_go_for_a_message() {
  let mut chat = Chat::new(Mode::Autopilot).await;
  chat.add("TOKEN", VALUE, false).await;
  let steers = watch::Sender::new(Some(Steering::of(1)));
  chat.desk.hears_steering(Steered::hearing(steers.subscribe()));
  let go = chat.folder.path().join("go");
  let command = format!("{0}; {1}; {0}", says("TOKEN"), until_there(&go));
  let (asked, answer) = chat.run(&command, &["TOKEN"], IN_THIS_CHAT).await;
  assert_eq!(named(&asked.unwrap()), ["TOKEN"]);
  let answer = succeeds(answer);
  assert!(
    answer.starts_with("It is still running after ") && !answer.contains("made-up"),
    "{answer}"
  );
  fs::write(&go, "").unwrap();
  let whole = chat.whole(1).await;
  assert_eq!(whole.matches("got [hidden].").count(), 2, "{whole}");
}

#[tokio::test]
async fn secrets_are_blacked_out_in_a_command_that_ran_before_they_were_given() {
  let mut chat = Chat::new(Mode::Autopilot).await;
  chat.add("TOKEN", VALUE, false).await;
  let waits = match cfg!(windows) {
    true => {
      "while (!(Test-Path go.txt)) { Start-Sleep -Milliseconds 50 }; Start-Sleep -Milliseconds 200; Get-Content go.txt"
    }
    false => "while [ ! -f go.txt ]; do sleep 0.05; done; sleep 0.2; cat go.txt",
  };
  let run = json!({"command": waits, "run_in_background": true});
  succeeds(chat.call("run_command", run, NO).await.1);
  let task = chat.tasks.watch().borrow().last().unwrap().id;
  let writes = format!("echo {} > go.txt", var("TOKEN"));
  succeeds(chat.run(&writes, &["TOKEN"], ONCE).await.1);
  assert_eq!(chat.whole(task).await.trim(), "[hidden]");
}

#[tokio::test]
async fn secrets_that_are_added_while_somebody_follows_a_quiet_command_are_blacked_out() {
  let mut chat = Chat::new(Mode::Autopilot).await;
  let go = chat.folder.path().join("go.txt");
  let shows = if cfg!(windows) { "Get-Content" } else { "cat" };
  let command = format!("{}; {shows} '{}'", until_there(&go), go.display());
  let run = json!({"command": command, "run_in_background": true});
  succeeds(chat.call("run_command", run, NO).await.1);
  let task = chat.tasks.watch().borrow().last().unwrap().id;
  let tasks = chat.tasks.clone();
  let mut follows = tokio::spawn(async move { tasks.output(task, 0).await.unwrap().text });
  assert!(timeout(Duration::from_millis(200), &mut follows).await.is_err());
  chat.add("TOKEN", VALUE, false).await;
  let beside = chat.folder.path().join("beside.txt");
  fs::write(&beside, VALUE).unwrap();
  fs::rename(beside, &go).unwrap();
  let first = timeout(PATIENCE, follows).await.unwrap().unwrap();
  assert!(!first.contains("made-up"), "{first}");
  assert_eq!(chat.whole(task).await.trim(), "[hidden]");
}

#[tokio::test]
async fn secrets_in_a_worktree_of_a_helper_are_those_of_the_chat() {
  let mut chat = Chat::new(Mode::Autopilot).await;
  chat.add("TOKEN", VALUE, false).await;
  succeeds(chat.run("echo a", &["TOKEN"], IN_THIS_CHAT).await.1);
  let beside = chat.desk.beside(&chat.folder.path().join("beside")).unwrap();
  let door = Door::for_helper(beside, vec![Arc::new(chat.tools.clone())], 1, "tester");
  let run = json!({"command": says("TOKEN"), "secrets": ["TOKEN"]});
  let (asked, answer) = through(&door, &mut chat.questions, "run_command", run, NO).await;
  assert!(asked.is_none(), "it was allowed for the chat");
  assert!(succeeds(answer).contains("got [hidden]."));
}

#[tokio::test]
async fn secrets_are_told_by_name_and_purpose_alone() {
  let chat = Chat::new(Mode::Write).await;
  let told = || {
    let tools = chat.door.definitions();
    let run = tools.iter().find(|tool| tool.name == "run_command").unwrap();
    run.parameters["properties"]["secrets"].clone()
  };
  assert_eq!(told(), Value::Null);
  chat.add("TOKEN", VALUE, false).await;
  chat.add("OTHER", "made-up-other", true).await;
  let secrets = told();
  assert_eq!(secrets["items"]["enum"], json!(["TOKEN", "OTHER"]));
  let says = secrets["description"].as_str().unwrap();
  assert!(says.contains("- `TOKEN`: publishes releases\n- `OTHER`: publishes releases"));
  assert!(!secrets.to_string().contains("made-up"));
}

#[cfg(windows)]
#[tokio::test]
async fn secrets_are_blacked_out_as_powershell_prints_them() {
  let mut chat = Chat::new(Mode::Autopilot).await;
  let long = format!("{VALUE}-{}", "0123456789".repeat(12));
  chat.add("TOKEN", &long, false).await;
  for command in [
    "Get-ChildItem env:TOKEN | Format-Table | Out-Host",
    "Get-ChildItem env: | Out-Host",
    "Get-ChildItem env:TOKEN | Format-List",
    "throw \"refused: $env:TOKEN\"",
    "Write-Error \"refused: $env:TOKEN\"",
    "@{ key = $env:TOKEN } | ConvertTo-Json",
    "cmd /c echo %TOKEN%",
    "cmd /u /c echo %TOKEN%",
  ] {
    let text = chat.run(command, &["TOKEN"], IN_THIS_CHAT).await.1.text;
    assert!(text.contains("[hidden]"), "{command}: {text}");
    assert!(!text.contains("made-up"), "{command}: {text}");
  }
}

#[cfg(windows)]
#[tokio::test]
async fn secrets_are_blacked_out_as_powershell_writes_them_in_an_address_or_in_json() {
  let mut chat = Chat::new(Mode::Autopilot).await;
  chat.add("ONE", "Qx8~made up/4711", false).await;
  chat.add("OTHER", "probe-Value&'<31337>", false).await;
  let command = "Add-Type -AssemblyName System.Web
    foreach ($value in $env:ONE, $env:OTHER) {
      [uri]::EscapeDataString($value)
      [uri]::EscapeUriString($value)
      [System.Web.HttpUtility]::UrlEncode($value)
      [System.Net.WebUtility]::UrlEncode($value)
      ConvertTo-Json $value
    }";
  let said = succeeds(chat.run(command, &["ONE", "OTHER"], ONCE).await.1);
  let printed: Vec<_> = said.lines().filter(|line| line.contains("[hidden]")).collect();
  let expected = [["[hidden]"; 4].as_slice(), &["\"[hidden]\""]].concat().repeat(2);
  assert_eq!(printed, expected, "{said}");
  for part in ["Qx8", "4711", "probe", "31337"] {
    assert!(!said.contains(part), "{said}");
  }
}
