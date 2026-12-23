//! The door: what is refused, how calls that take their time end, and what the log says of it all.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::FutureExt;
use serde_json::{Value, json};
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::log::{Decided, Record, ToolLog, hash};
use simpleharness_core::tools::tool::{Act, Call, Plan, Tool};
use simpleharness_core::tools::{EditFile, ReadFile, ToolAnswer, ToolDefinition, Toolbox};
use simpleharness_link::tools::BUILT_IN;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::room::notes::Notes;
use crate::room::office::{CLAUDE, Office, Stage, message, scene, with};
use crate::support::project::{Project, call, edit, refused, succeeds};

#[tokio::test]
async fn read_and_edit_say_what_is_wrong_with_the_arguments() {
  let project = Project::with(&[("a.txt", "one\n")]);
  refused(project.call("read_file", json!({})).await, "missing field `path`");
  // Otherwise it would get the first line and take it for the one it asked for.
  let other_name = json!({"path": "a.txt", "start_line": 39, "limit": 1});
  refused(
    project.call("read_file", other_name).await,
    "unknown field `start_line`",
  );
  let long = "a.txt ".repeat(1000);
  let no_object = [
    Value::Null,
    json!("{\"path\": \"a.txt\""),
    json!(long),
    json!(["a.txt", "one", "1", null]),
    json!(["a.txt", null, null]),
    json!(1),
  ];
  for arguments in no_object {
    succeeds(project.read("a.txt").await);
    for tool in ["read_file", "edit_file"] {
      let answer = project.call(tool, arguments.clone()).await;
      assert!(
        !answer.text.contains("Arguments") && !answer.text.contains("a.txt"),
        "{}",
        answer.text
      );
      refused(answer, "The arguments have to be a JSON object");
    }
  }
  assert_eq!(project.on_disk("a.txt"), "one\n");
  // A field of the wrong type does not come back whole.
  let mut wrong = edit("a.txt", "one", "1");
  wrong["replace_all"] = long.into();
  let answer = project.call("edit_file", wrong).await;
  assert!(answer.text.len() < 400, "{}", answer.text);
  refused(
    answer,
    "The arguments are wrong: `replace_all` has to be `true` or `false`, not a string. Correct them and call the tool again.",
  );
  refused(
    project.call("read_file", json!({"path": "a.txt", "offset": 0})).await,
    "`offset` has to be 1 or more, not 0.",
  );
  refused(
    project
      .call("read_file", json!({"path": "a.txt", "limit": "ten"}))
      .await,
    "`limit` has to be a whole number, 1 or more, not a string.",
  );
  refused(
    project
      .call("edit_file", json!({"path": "a.txt", "old_string": "one"}))
      .await,
    "`new_string`",
  );
  refused(
    project.call("write_file", json!({})).await,
    "There is no tool `write_file`. The tools are `read_file`, `edit_file`.",
  );

  let offered = project.tools.definitions();
  assert_eq!(
    offered.iter().map(|tool| &tool.name).collect::<Vec<_>>(),
    ["read_file", "edit_file"]
  );
  assert_eq!(
    offered[1].parameters["required"],
    json!(["path", "old_string", "new_string"])
  );
}

/// Takes its time, in one of these ways.
#[derive(Clone, Copy)]
enum Slow {
  Works,
  Fails,
  Panics,
  Hangs,
}

impl Tool for Slow {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "slow".into(),
      description: String::new(),
      parameters: json!({"type": "object"}),
    }
  }

  fn plan(&self, _call: &Call) -> Result<Plan, String> {
    let slow = *self;
    Ok(Plan {
      needs: Vec::new(),
      act: Act::run(async move {
        tokio::task::yield_now().await;
        match slow {
          Slow::Works => Ok("done".into()),
          Slow::Fails => Err("It did not work.".into()),
          Slow::Panics => panic!("on purpose"),
          Slow::Hangs => std::future::pending().await,
        }
      }),
    })
  }
}

/// What takes its time is in the log before it begins, and again however it ends.
#[tokio::test]
async fn door_logs_the_beginning_and_the_end_of_what_takes_its_time() {
  for (slow, failed, text) in [
    (Slow::Works, false, "done"),
    (Slow::Fails, true, "It did not work."),
    (Slow::Panics, true, "The tool broke"),
  ] {
    let project = Project::with_tools(vec![Arc::new(slow)]);
    let answer = project.call("slow", json!({})).await;
    assert!(answer.failed == failed && answer.text.contains(text), "{answer:?}");
    let log = project.log();
    let said: Vec<_> = log
      .iter()
      .map(|record| (record.begun, record.failed, record.decided))
      .collect();
    let autopilot = Some(Decided::Mode(Mode::Autopilot));
    assert_eq!(said, [(true, false, autopilot), (false, failed, autopilot)]);
    assert_eq!(log[1].answer, answer.text);
  }

  // Stopped at once after it was logged, before it was polled, and in the middle of it.
  for polls in [0, 1000] {
    let project = Project::with_tools(vec![Arc::new(Slow::Hangs)]);
    let mut work = project.tools.call("tester", call("slow", json!({})));
    assert!((&mut work).now_or_never().is_none());
    wait_for_records(&project, 1).await;
    for _ in 0..polls {
      assert!((&mut work).now_or_never().is_none());
      tokio::task::yield_now().await;
    }
    drop(work);
    wait_for_records(&project, 2).await;
    let log = project.log();
    assert_eq!(log.len(), 2);
    assert!(log[1].failed && log[1].answer.contains("stopped"), "{log:?}");
  }
}

async fn wait_for_records(project: &Project, count: usize) {
  let deadline = Instant::now() + Duration::from_secs(10);
  while project.log().len() < count {
    assert!(Instant::now() < deadline, "there are fewer than {count} records");
    tokio::time::sleep(Duration::from_millis(1)).await;
  }
}

// --- The log ---

#[tokio::test]
async fn log_has_one_record_for_each_call() {
  let long = "ä".repeat(5000);
  let project = Project::with(&[("a.txt", &format!("ones {long}\n"))]);
  let began = std::time::SystemTime::now();
  succeeds(project.read("a.txt").await);
  succeeds(project.edit("a.txt", "one", "1").await);
  refused(project.edit("a.txt", "none", "1").await, "not in it");
  refused(project.read("../a.txt").await, "no file");
  refused(project.read("none.txt").await, "no file");
  refused(project.call("run_command", json!({"command": "dir"})).await, "no tool");
  refused(project.call("read_file", json!([1])).await, "arguments");

  let log = project.log();
  assert_eq!(
    log.iter().map(|record| record.failed).collect::<Vec<_>>(),
    [false, false, true, true, true, true, true]
  );
  assert_eq!(project.changes().len(), 1);
  assert!(!log[1].changes.is_empty());
  assert!(log.iter().all(|record| record.agent == "tester"));
  assert!(log.is_sorted_by_key(|record| record.time));
  let since = Duration::from_millis(log[0].time + 1);
  assert!(since >= began.duration_since(std::time::UNIX_EPOCH).unwrap());
  assert_eq!(log[5].tool, "run_command");
  assert_eq!(log[5].arguments, json!({"command": "dir"}));
  // Its beginning. The 2,048th byte is in the middle of a character.
  assert!(log[0].answer.starts_with("1\tones ää"));
  assert_eq!(log[0].answer.len(), 2047);
}

#[tokio::test]
async fn log_is_continued_after_a_line_that_was_cut_off() {
  const HALF: &str = "{\"time\":17";
  let folder = tempfile::tempdir().unwrap();
  let path = folder.path().join("log.jsonl");
  let workspace = folder.path().join("app");
  fs::create_dir(&workspace).unwrap();
  let mut expected = Vec::new();
  for round in 0..3 {
    let tools = crate::support::door(&workspace, &path, vec![Arc::new(ReadFile), Arc::new(EditFile)]);
    let file = format!("none{round}.txt");
    let answer = tools.call("tester", call("read_file", json!({"path": file}))).await;
    refused(answer.clone(), &format!("There is no file `{file}`"));
    expected.push(Some(answer.text));
    drop(tools);

    let log = fs::read_to_string(&path).unwrap();
    let found: Vec<_> = log
      .lines()
      .map(|line| match serde_json::from_str::<Record>(line) {
        Ok(record) => Some(record.answer),
        Err(_) => {
          assert_eq!(line, HALF);
          None
        }
      })
      .collect();
    assert_eq!(found, expected);
    // After the last line that is whole, nothing is put in between.
    if round == 0 {
      let mut end = OpenOptions::new().append(true).open(&path).unwrap();
      end.write_all(HALF.as_bytes()).unwrap();
      expected.push(None);
    }
  }
}

#[test]
fn log_is_not_shared_with_others_that_write() {
  let folder = tempfile::tempdir().unwrap();
  let path = folder.path().join("log.jsonl");
  let log = ToolLog::open(&path).unwrap();
  assert!(ToolLog::open(&path).is_err(), "two would write over each other");
  assert!(fs::remove_file(&path).is_err());
  assert!(File::open(&path).is_ok());
  drop(log);
  assert!(ToolLog::open(&path).is_ok());
}

#[tokio::test]
async fn log_that_cannot_be_written_stops_the_edit() {
  let project = Project::with(&[("a.txt", "one")]);
  succeeds(project.read("a.txt").await);
  let held = File::open(project.folder.path().join("log.jsonl")).unwrap();
  held.lock().unwrap();
  refused(
    project.edit("a.txt", "one", "1").await,
    "The tool log cannot be written",
  );
  refused(project.read("a.txt").await, "The tool log cannot be written");
  held.unlock().unwrap();
  assert_eq!(project.on_disk("a.txt"), "one");
  assert_eq!(project.log().len(), 1);
  succeeds(project.edit("a.txt", "one", "1").await);
  assert_eq!(project.changes().len(), 1);
}

/// Gives up edits at every moment there is, from before they begin to after they are done.
#[test]
fn log_and_disk_agree_after_a_call_was_given_up() {
  let runtime = tokio::runtime::Builder::new_current_thread()
    // With one thread, a call that is answered shows that the one before it has ended.
    .max_blocking_threads(1)
    .build()
    .unwrap();
  runtime.block_on(async {
    let project = Project::with(&[("a.txt", "0")]);
    succeeds(project.read("a.txt").await);
    let mut value = 0;
    let mut outcomes = [0, 0];
    for round in 0..100_u32 {
      let arguments = edit("a.txt", &value.to_string(), &(value + 1).to_string());
      let mut work = project.tools.call("tester", call("edit_file", arguments));
      if round > 0 {
        assert!((&mut work).now_or_never().is_none());
        std::thread::sleep(Duration::from_micros(u64::from(round) * 40));
      }
      drop(work);
      succeeds(project.read("a.txt").await);

      let now: usize = project.on_disk("a.txt").parse().unwrap();
      assert!(now == value || now == value + 1);
      assert!(round > 0 || now == value, "it was never begun");
      outcomes[now - value] += 1;
      value = now;
      let changes = project.changes();
      assert_eq!(changes.len(), value);
      if let Some(last) = changes.last() {
        assert_eq!(last.after, Some(hash(value.to_string().as_bytes())));
      }
    }
    assert!(outcomes[1] > 0, "{outcomes:?}");
  });
}

/// An edit that still waits when its turn is stopped must not happen afterwards.
#[test]
fn log_and_disk_know_nothing_of_a_call_that_never_began() {
  let runtime = tokio::runtime::Builder::new_current_thread()
    .max_blocking_threads(1)
    .build()
    .unwrap();
  runtime.block_on(async {
    let project = Project::with(&[("a.txt", "one")]);
    succeeds(project.read("a.txt").await);
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let busy = tokio::task::spawn_blocking(move || wait.recv());
    let mut work = project
      .tools
      .call("tester", call("edit_file", edit("a.txt", "one", "1")));
    assert!((&mut work).now_or_never().is_none());
    drop(work);
    go.send(()).unwrap();
    busy.await.unwrap().unwrap();
    succeeds(project.read("a.txt").await);
    assert_eq!(project.on_disk("a.txt"), "one");
    assert_eq!(project.log().len(), 2);
  });
}

/// Where the texts are in the arguments of a tool, by its schema.
fn texts(schema: &Value, at: &str, found: &mut Vec<String>) {
  if schema["type"] == "string" {
    found.push(at.into());
  }
  for (name, schema) in schema["properties"].as_object().into_iter().flatten() {
    texts(schema, &format!("{at}/{name}"), found);
  }
  if schema["items"].is_object() {
    texts(&schema["items"], &format!("{at}/0"), found);
  }
}

/// A conversation carries what a tool has answered from then on.
fn is_short(tool: &str, answer: &ToolAnswer) {
  let (length, begin) = (answer.text.len(), answer.text.chars().take(500).collect::<String>());
  assert!(!answer.failed || length <= 2048, "{length} bytes of `{tool}`: {begin}");
}

/// Has all tools that an agent gets for a turn. Its calls are no steps, for the conversation would keep them.
async fn plays<F>(office: &Office, play: impl FnOnce(Arc<dyn Toolbox>) -> F + Send + 'static)
where
  F: Future<Output = ()> + Send + 'static,
{
  let room = office.room(Mode::Autopilot).await;
  let (tell, told) = oneshot::channel();
  let whole = async move |stage: Stage| {
    play(stage.turn.tools.clone()).await;
    let _ = tell.send(());
  };
  office.cast.plays(CLAUDE, scene(whole));
  let (account, stop) = (with(CLAUDE), CancellationToken::new());
  room.say(message("Try them."), &account, &stop).await.unwrap();
  told.await.expect("it is played to its end");
}

/// Of every tool, with a name of any length for each argument that is a text.
#[tokio::test]
async fn door_refuses_without_repeating_a_long_name() {
  let name = "n".repeat(10_000);
  // Each is refused for another reason, if it is a path.
  let long = [
    name.clone(),
    "n/".repeat(5_000),
    format!(r"\\server.invalid\share\{name}"),
    format!("n:{name}"),
    format!("a.txt:{name}"),
    format!("{name}."),
    format!("{name}/nul"),
    format!(".git/{name}"),
    format!("a.txt/{name}"),
    format!("https://{name}/"),
    format!("https://example.com/{name}"),
    format!("notes__{name}"),
  ];
  // Every text that a tool takes is in here. With the others the call is right, and yet no command and no helper begins.
  let calls = [
    ("read_file", json!({"path": "a.txt", "pages": "1"})),
    ("list_files", json!({"path": ".", "pattern": "*"})),
    (
      "search",
      json!({"pattern": "o.e", "path": ".", "glob": "*", "output_mode": "count"}),
    ),
    ("edit_file", edit("a.txt", "one", "one")),
    ("write_file", json!({"path": "b.txt", "content": "b"})),
    ("apply_patch", json!({"patch": ""})),
    (
      "run_command",
      json!({"command": "echo x", "shell": "powershell", "workdir": "none", "description": "x"}),
    ),
    ("task_output", json!({"task": 1, "wait_for": "end"})),
    ("send_to_task", json!({"task": 1, "text": "x"})),
    ("list_tasks", json!({})),
    ("stop_task", json!({"task": 1})),
    ("web_search", json!({"query": "ferries", "sites": ["example.com"]})),
    ("web_fetch", json!({"url": "https://example.com/"})),
    (
      "ask_user",
      json!({"questions": [{"question": "Which?", "options": [{"label": "a", "description": "b"}]}]}),
    ),
    ("update_plan", json!({"plan": [{"step": "Look.", "status": "pending"}]})),
    ("skill", json!({"skill": "none"})),
    ("list_mcp_resources", json!({"server": "notes", "cursor": "x"})),
    ("read_mcp_resource", json!({"server": "notes", "uri": "notes://a"})),
    (
      "delegate",
      json!({"agent": "Codex", "name": "x", "task": "Look.", "helper": 9}),
    ),
    ("find_tools", json!({"query": "note"})),
    ("call_tool", json!({"name": "notes__note_1", "arguments": {}})),
  ];
  assert_eq!(calls.len(), BUILT_IN.len());

  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let notes = Notes::start().await;
  office.connects(notes.server()).await;
  let play = async move |tools: Arc<dyn Toolbox>| {
    let uses = async |tool: &str, arguments: Value| {
      let answer = tools.call("tester", call(tool, arguments)).await;
      is_short(tool, &answer);
      answer
    };
    let mut refusals = 0;
    for tool in tools.definitions() {
      let (_, right) = calls.iter().find(|(name, _)| *name == tool.name).unwrap();
      let mut found = Vec::new();
      texts(&tool.parameters, "", &mut found);
      for at in found {
        for long in &long {
          let mut arguments = right.clone();
          let text = arguments.pointer_mut(&at);
          *text.unwrap_or_else(|| panic!("`{at}` of `{}` is not in here", tool.name)) = json!(long);
          refusals += usize::from(uses(&tool.name, arguments).await.failed);
        }
      }
    }
    assert!(refusals > 200, "only {refusals} are refused");

    for long in &long {
      refused(uses(long, json!({})).await, "There is no tool `");
      refused(uses("call_tool", json!({"name": long})).await, "There is no tool `");
      for patch in [
        format!("*** Add File: {long}\nx"),
        format!("*** Update File: {long}"),
        format!("*** Update File: {long}\n@@\n@@\n-one\n+1"),
        format!("*** Update File: {long}\n@@\n-one\n+1"),
        format!("*** Update File: a.txt\n@@ {long}\n-one\n+1"),
        format!("*** Update File: a.txt\n@@\n-{long}\n+1"),
        format!("*** Update File: a.txt\n*** Move to: {long}\n*** Move to: {long}"),
        format!("*** Delete File: {long}"),
        format!("*** {long}"),
      ] {
        let patch = json!({"patch": format!("*** Begin Patch\n{patch}\n*** End Patch")});
        assert!(
          uses("apply_patch", patch.clone()).await.failed,
          "{}",
          &patch.to_string()[..99]
        );
      }
    }
  };
  plays(&office, play).await;
}

/// A path can be long and yet be there, and then other things are wrong with it.
#[tokio::test]
async fn door_refuses_without_repeating_a_long_path_that_is_there() {
  let office = Office::new(&[("app/a.txt", "one\n")]).await;
  let deep = vec!["n".repeat(200); 15].join("/");
  let folder = office.path("app").canonicalize().unwrap().join(deep.replace('/', "\\"));
  fs::create_dir_all(folder.join(".git")).unwrap();
  for (name, contents) in [
    ("a.txt", &b"one\n"[..]),
    ("b.txt", b"two\n"),
    ("c.bin", b"\0\x01\x02"),
    (".env", b"KEY=1"),
  ] {
    fs::write(folder.join(name), contents).unwrap();
  }
  let play = async move |tools: Arc<dyn Toolbox>| {
    let at = |name: &str| format!("{deep}/{name}");
    let patch = |parts: String| json!({"patch": format!("*** Begin Patch\n{parts}\n*** End Patch")});
    succeeds(
      tools
        .call("tester", call("read_file", json!({"path": at("b.txt")})))
        .await,
    );
    for (tool, arguments, because) in [
      ("read_file", json!({"path": deep}), "is a folder"),
      ("read_file", json!({"path": at("c.bin")}), ""),
      ("read_file", json!({"path": at("none.txt")}), "There is no"),
      ("list_files", json!({"path": at("a.txt")}), "is a file"),
      ("list_files", json!({"path": at("none")}), "There is no"),
      ("list_files", json!({"path": at(".git")}), "belongs to git"),
      ("search", json!({"pattern": "o", "path": at("none")}), "There is no"),
      ("search", json!({"pattern": "o", "path": at(".git")}), "belongs to git"),
      ("search", json!({"pattern": "o", "path": at(".env")}), "to hold keys"),
      ("edit_file", edit(&at("a.txt"), "one", "1"), "read"),
      ("edit_file", edit(&at("none.txt"), "one", "1"), "There is no"),
      ("edit_file", edit(&at("b.txt"), "one", "1"), ""),
      ("write_file", json!({"path": deep, "content": "x"}), "is a folder"),
      ("write_file", json!({"path": at("a.txt"), "content": "x"}), "read"),
      ("write_file", json!({"path": at("a.txt/b"), "content": "x"}), ""),
      (
        "write_file",
        json!({"path": at("b."), "content": "x"}),
        "ends with a dot",
      ),
      ("apply_patch", patch(format!("*** Add File: {}\n+x", at("a.txt"))), ""),
      (
        "apply_patch",
        patch(format!("*** Update File: {}\n@@\n-one\n+1", at("a.txt"))),
        "read",
      ),
      (
        "apply_patch",
        patch(format!("*** Update File: {}\n@@\n-one\n+1", at("b.txt"))),
        "",
      ),
      ("apply_patch", patch(format!("*** Delete File: {deep}")), "is a folder"),
      (
        "apply_patch",
        patch(format!(
          "*** Update File: {}\n*** Move to: {}",
          at("b.txt"),
          at("a.txt")
        )),
        "",
      ),
      (
        "apply_patch",
        patch(format!(
          "*** Update File: {}\n*** Move to: {}",
          at("b.txt"),
          at("B.txt")
        )),
        "",
      ),
      (
        "run_command",
        json!({"command": "echo x", "workdir": at("a.txt")}),
        "There is no folder",
      ),
      ("run_command", json!({"command": "echo x", "workdir": deep}), ""),
    ] {
      let answer = tools.call("tester", call(tool, arguments)).await;
      is_short(tool, &answer);
      refused(answer, because);
    }
  };
  plays(&office, play).await;
}
