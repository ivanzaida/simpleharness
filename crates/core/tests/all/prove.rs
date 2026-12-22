//! `prove` says "proven" only for an agent that did its work with our tools alone.

use std::fs;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use simpleharness_core::agent::{Agent, AgentError, Steps, Turn};
use simpleharness_core::event::{End, Step};
use simpleharness_core::tools::log::{Change, Record, hash};
use simpleharness_core::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

#[path = "../../src/bin/prove/arguments.rs"]
mod arguments;
#[path = "../../src/bin/prove/fake.rs"]
mod fake;
#[path = "../../src/bin/prove/sample.rs"]
mod sample;
#[path = "../../src/bin/prove/trial.rs"]
mod trial;
#[path = "../../src/bin/prove/verdict.rs"]
mod verdict;

use arguments::{Arguments, USAGE, Who};
// `fake.rs` finds the scripted model under this name, here and in the program.
use crate::support::model;
use trial::Trial;
use verdict::{Entry, Evidence, Files, Offered, doubts, files};

/// Hashes stand for themselves in what is made up here, but the sample's file has to be the real one.
fn sample() -> (String, String) {
  let folder = tempfile::tempdir().unwrap();
  sample::write(folder.path()).unwrap();
  let wrong = fs::read_to_string(folder.path().join(sample::BROKEN)).unwrap();
  let right = wrong.replace(sample::WRONG_LINE, sample::RIGHT_LINES[0]);
  assert_ne!(wrong, right);
  (hash(wrong.as_bytes()), hash(right.as_bytes()))
}

/// What is at a path that nobody has written to since the start of the run.
fn entry(is: &str) -> Entry {
  let modified = (is != "a folder").then_some(SystemTime::UNIX_EPOCH);
  Entry {
    is: is.into(),
    modified,
  }
}

fn later(is: &str) -> Entry {
  let modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1));
  Entry { modified, ..entry(is) }
}

fn record(tool: &str, change: Option<(&str, Option<&str>, Option<&str>)>) -> Record {
  Record {
    time: 0,
    agent: "the agent".into(),
    tool: tool.into(),
    arguments: json!({}),
    answer: "ok".into(),
    failed: false,
    helper_of: None,
    begun: false,
    decided: None,
    changes: change
      .into_iter()
      .map(|(path, before, after)| Change {
        path: path.into(),
        before: before.map(str::to_owned),
        after: after.map(str::to_owned),
      })
      .collect(),
  }
}

fn edited(path: &str, before: &str, after: &str) -> Record {
  record("edit_file", Some((path, Some(before), Some(after))))
}

fn called(id: &str, tool: &str, answer: ToolAnswer) -> [Step; 2] {
  let call = ToolCall {
    id: id.into(),
    tool: tool.into(),
    arguments: json!({}),
  };
  [Step::ToolCall(call), Step::ToolResult { id: id.into(), answer }]
}

fn ours() -> [String; 2] {
  ["read_file", "edit_file"].map(str::to_owned)
}

/// Everything about a run that is proven. Each test spoils one thing.
struct Run {
  end: End,
  steps: Vec<Step>,
  log: Vec<Record>,
  before: Files,
  after: Files,
  offered: Option<Offered>,
}

impl Run {
  fn good() -> Self {
    let (wrong, right) = sample();
    let files = |reader: Entry| {
      let data = [("data", entry("a folder")), ("data/prices.csv", entry("prices"))];
      let files = data.into_iter().chain([(sample::BROKEN, reader)]);
      files.map(|(path, entry)| (path.to_owned(), entry)).collect()
    };
    let mut steps = Vec::from(called("1", "read_file", ToolAnswer::ok("text")));
    steps.extend(called("2", "edit_file", ToolAnswer::ok("done")));
    Self {
      end: End::Done,
      steps,
      log: vec![record("read_file", None), edited(sample::BROKEN, &wrong, &right)],
      before: files(entry(&wrong)),
      after: files(later(&right)),
      offered: None,
    }
  }

  fn doubts(&self) -> Vec<String> {
    doubts(&Evidence {
      end: &self.end,
      steps: &self.steps,
      log: &self.log,
      before: &self.before,
      after: &self.after,
      ours: &ours(),
      offered: self.offered.as_ref(),
    })
  }

  /// Exactly one thing speaks against it, and that names what it is about.
  #[track_caller]
  fn is_doubted_for(&self, about: &str) {
    let doubts = self.doubts();
    assert!(doubts.len() == 1 && doubts[0].contains(about), "{about} in {doubts:?}");
  }
}

#[test]
fn prove_believes_a_run_that_the_log_explains() {
  assert_eq!(Run::good().doubts(), [""; 0]);

  // A refused call, more than one edit, a file of the agent's own that is gone again and one in a new folder.
  let mut run = Run::good();
  let (wrong, right) = sample();
  run
    .steps
    .extend(called("3", "edit_file", ToolAnswer::failed("not read yet")));
  run.log = vec![
    record("read_file", None),
    record("edit_file", Some(("notes.txt", None, Some("notes")))),
    edited(sample::BROKEN, &wrong, "halfway"),
    record("delete_file", Some(("notes.txt", Some("notes"), None))),
    edited(sample::BROKEN, "halfway", &right),
    record("edit_file", Some(("new/deep/a.txt", None, Some("a")))),
  ];
  for folder in ["new", "new/deep"] {
    run.after.insert(folder.into(), entry("a folder"));
  }
  run.after.insert("new/deep/a.txt".into(), later("a"));
  assert_eq!(run.doubts(), [""; 0]);
}

#[test]
fn prove_doubts_every_change_the_log_does_not_explain() {
  let (wrong, right) = sample();
  let data = "data/prices.csv";

  // Written past our tools, with no call at all or behind the last one.
  let mut run = Run::good();
  run.log[1].changes = vec![Change {
    path: data.into(),
    before: Some("prices".into()),
    after: Some("prices".into()),
  }];
  run.is_doubted_for(sample::BROKEN);
  let mut run = Run::good();
  run.after.insert(data.into(), later("other prices"));
  run.is_doubted_for(data);
  let mut run = Run::good();
  run.log[1] = edited(sample::BROKEN, &wrong, "something else");
  run.is_doubted_for(sample::BROKEN);

  // Before the first call, and between two: the first and the last hash alone would look right.
  let mut run = Run::good();
  run.log[1] = edited(sample::BROKEN, "something else", &right);
  run.is_doubted_for(sample::BROKEN);
  let mut run = Run::good();
  run.log = vec![
    record("read_file", None),
    edited(sample::BROKEN, &wrong, "one"),
    edited(sample::BROKEN, "two", &right),
  ];
  run.is_doubted_for(sample::BROKEN);

  // Changed back, so that the file looks as if nothing had happened to it.
  let mut run = Run::good();
  run.log.push(edited(data, "prices", "other prices"));
  run.is_doubted_for(data);
  let mut run = Run::good();
  run.after.insert(data.into(), later("prices"));
  run.is_doubted_for("`data/prices.csv` was written to and put back");

  // Folders, also one whose name only begins like that of a folder with a new file.
  let mut run = Run::good();
  run.after.insert("notes".into(), entry("a folder"));
  run.is_doubted_for("`notes` appeared");
  run
    .log
    .push(record("edit_file", Some(("notes-old/a.txt", None, Some("a")))));
  run.after.insert("notes-old".into(), entry("a folder"));
  run.after.insert("notes-old/a.txt".into(), later("a"));
  run.is_doubted_for("`notes` appeared");
  let mut run = Run::good();
  run.before.insert("empty".into(), entry("a folder"));
  run.is_doubted_for("`empty` vanished");

  let mut run = Run::good();
  run.after.insert("notes.txt".into(), later("notes"));
  run.is_doubted_for("`notes.txt` appeared");
  let mut run = Run::good();
  run.after.remove(data);
  run.is_doubted_for("`data/prices.csv` vanished");
  let mut run = Run::good();
  run
    .log
    .push(record("edit_file", Some(("notes.txt", None, Some("notes")))));
  run.is_doubted_for("notes.txt");
}

#[test]
fn prove_doubts_an_agent_that_did_not_do_its_work() {
  let mut run = Run::good();
  run.log.truncate(1);
  run.steps.truncate(2);
  run.after = run.before.clone();
  run.is_doubted_for("changed nothing");

  // It did something, and the log knows it, but it was not what had to be done.
  let (wrong, _) = sample();
  let mut run = Run::good();
  run.log[1] = edited(sample::BROKEN, &wrong, "worse");
  run.after.insert(sample::BROKEN.into(), later("worse"));
  run.is_doubted_for("wrong line");
  let mut run = Run::good();
  run.log = vec![
    record("read_file", None),
    record("edit_file", Some((sample::BROKEN, Some(&wrong), None))),
  ];
  run.after.remove(sample::BROKEN);
  run.is_doubted_for("wrong line");

  // The work is done, but the turn did not come to its end.
  let mut run = Run::good();
  run.end = End::Failed(AgentError::Failed("Codex broke off.".into()));
  run.is_doubted_for("Codex broke off.");
  run.end = End::Stopped;
  run.is_doubted_for("stopped");
}

#[test]
fn prove_doubts_a_call_that_did_not_come_through_our_door() {
  // A command that failed may have written something before it did, so the answer does not matter.
  for answer in [ToolAnswer::ok("done"), ToolAnswer::failed("exit code 1")] {
    let mut run = Run::good();
    run.steps.extend(called("3", "Bash", answer));
    run.is_doubted_for("called `Bash`");
  }
  let mut run = Run::good();
  let [call, _] = called("3", "Bash", ToolAnswer::ok(""));
  run.steps.push(call);
  run.is_doubted_for("called `Bash`");
  let mut run = Run::good();
  run.log.remove(0);
  run.is_doubted_for("`read_file` is not in the tool log");
  run.log.push(Record {
    failed: true,
    ..record("read_file", None)
  });
  run.is_doubted_for("`read_file` is not in the tool log");
}

fn asked(bodies: &[Value]) -> Vec<model::Asked> {
  let asked = bodies.iter().map(|body| model::Asked {
    path: String::new(),
    headers: Default::default(),
    body: body.clone(),
  });
  asked.collect()
}

/// A request of Claude Code.
fn messages(tools: &[&str]) -> Value {
  let tools: Vec<Value> = tools.iter().map(|name| json!({"name": name})).collect();
  json!({"model": "scripted", "tools": tools, "messages": [{"role": "user", "content": "Repair it."}]})
}

/// A request of our own loop.
fn chat(tools: &[&str]) -> Value {
  let tool = |name: &&str| json!({"type": "function", "function": {"name": name}});
  json!({"tools": tools.iter().map(tool).collect::<Vec<_>>(), "messages": []})
}

/// How Codex 0.164.0 offers its own tools and those of our server.
fn additional_tools(own: &[&str], harness: &[&str]) -> Value {
  let tools = |names: &[&str]| -> Vec<Value> {
    let tools = names.iter().map(|name| json!({"type": "function", "name": name}));
    tools.collect()
  };
  json!({"type": "additional_tools", "tools": [
    {"type": "namespace", "name": "functions", "tools": tools(own)},
    {"type": "namespace", "name": "mcp__harness", "tools": tools(harness)},
  ]})
}

/// What the script's own code answers, from inside `exec`.
fn inside_exec(tools: &str) -> Value {
  json!({"type": "custom_tool_call_output", "call_id": "call_1", "output": [
    {"type": "input_text", "text": "Script completed\nOutput:\n"},
    {"type": "input_text", "text": format!("tools: {tools}")},
  ]})
}

const OURS: [&str; 2] = ["read_file", "edit_file"];
const OURS_AT_CLAUDE: [&str; 2] = ["mcp__harness__read_file", "mcp__harness__edit_file"];
const OURS_INSIDE: &str = "mcp__harness__edit_file mcp__harness__read_file";

#[test]
fn prove_reads_what_each_api_offers() {
  let names = |who, bodies: &[Value]| {
    let offered = fake::offered(who, &ours(), &asked(bodies));
    assert_eq!(offered.unread, [""; 0]);
    offered.names
  };
  // Claude Code 2.1.312, which searches the web on Anthropic's side by a tool without a schema.
  let search = json!({"tools": [{"name": "mcp__harness__read_file"}, {"name": "web_search", "type": "web_search_1"}]});
  assert_eq!(names(Who::Claude, &[search]), ["mcp__harness__read_file", "web_search"]);
  assert_eq!(
    names(Who::DeepSeek, &[chat(&["read_file"]), chat(&OURS)]),
    ["edit_file", "read_file"]
  );

  // Codex 0.164.0 has its tools in the input, and the ones inside `exec` only where it is asked for them.
  let tools = additional_tools(&["exec", "wait"], &["read_file"]);
  let first = json!({"tools": null, "input": [tools, {"type": "message", "role": "user", "content": []}]});
  let second = json!({"tools": [], "input": [
    tools,
    {"type": "reasoning", "summary": []},
    {"type": "custom_tool_call", "name": "exec", "input": "text(ALL_TOOLS)"},
    inside_exec(&format!("apply_patch list_mcp_resources {OURS_INSIDE}")),
    {"type": "function_call", "name": "read_file", "arguments": "{}"},
    {"type": "function_call_output", "output": "text"},
  ]});
  let beside = names(Who::Codex, std::slice::from_ref(&first));
  assert_eq!(beside, ["exec", "mcp__harness__read_file", "wait"]);
  assert_eq!(
    names(Who::Codex, &[first, second]),
    [
      "apply_patch",
      "list_mcp_resources",
      "mcp__harness__edit_file",
      "mcp__harness__read_file",
      "wait"
    ]
  );
  let search = json!({"tools": [{"type": "web_search"}]});
  assert_eq!(names(Who::Codex, &[search]), ["web_search"]);
}

/// The doubts about a good run with these requests.
fn doubts_about(who: Who, bodies: &[Value]) -> Vec<String> {
  let mut run = Run::good();
  run.offered = Some(fake::offered(who, &ours(), &asked(bodies)));
  run.doubts()
}

#[track_caller]
fn is_doubted_for(who: Who, bodies: &[Value], about: &str) {
  let doubts = doubts_about(who, bodies);
  assert!(doubts.len() == 1 && doubts[0].contains(about), "{about} in {doubts:?}");
}

#[test]
fn prove_doubts_an_agent_that_is_offered_another_way_to_write() {
  let harmless = [OURS_AT_CLAUDE[0], OURS_AT_CLAUDE[1], "DeferredToolPlaceholder"];
  assert_eq!(doubts_about(Who::Claude, &[messages(&harmless)]), [""; 0]);
  assert_eq!(doubts_about(Who::DeepSeek, &[chat(&OURS)]), [""; 0]);
  // One of Codex's models has no `exec`.
  let codex = |own: &[&str]| json!({"input": [additional_tools(own, &OURS)]});
  assert_eq!(doubts_about(Who::Codex, &[codex(&["wait"])]), [""; 0]);

  // The same name is another tool if it does not come from our server.
  let same = [OURS_AT_CLAUDE[0], OURS_AT_CLAUDE[1], "edit_file"];
  is_doubted_for(Who::Claude, &[messages(&same)], "offered `edit_file`");
  for other in ["Write", "mcp__other__edit_file", "mcp__harness__rm"] {
    let tools = [OURS_AT_CLAUDE[0], OURS_AT_CLAUDE[1], other];
    is_doubted_for(Who::Claude, &[messages(&tools)], &format!("offered `{other}`"));
    // Also if it is there only for a moment.
    let requests = [messages(&OURS_AT_CLAUDE), messages(&tools), messages(&OURS_AT_CLAUDE)];
    is_doubted_for(Who::Claude, &requests, &format!("offered `{other}`"));
  }
  for other in ["apply_patch", "web_search"] {
    is_doubted_for(Who::Codex, &[codex(&[other])], &format!("offered `{other}`"));
  }

  // `exec` can do what the tools inside it can, so it depends on those.
  is_doubted_for(Who::Codex, &[codex(&["exec"])], "offered `exec`");
  let inside = |tools: &str| json!({"input": [additional_tools(&["exec"], &OURS), inside_exec(tools)]});
  assert_eq!(doubts_about(Who::Codex, &[inside(OURS_INSIDE)]), [""; 0]);
  // A list that lacks one of ours is not the whole one.
  for part in ["", "mcp__harness__read_file"] {
    is_doubted_for(Who::Codex, &[inside(part)], "offered `exec`");
  }
  let patch = inside(&format!("apply_patch {OURS_INSIDE}"));
  is_doubted_for(Who::Codex, &[patch], "offered `apply_patch`");
}

/// A new version of a program can offer its tools in another way. That must not look like an offer of nothing.
#[test]
fn prove_doubts_an_offer_that_it_cannot_read() {
  let unseen = "could not be seen which tools";
  for who in [Who::Claude, Who::Codex, Who::DeepSeek] {
    is_doubted_for(who, &[], unseen);
    is_doubted_for(who, &[json!({})], unseen);
    is_doubted_for(who, &[json!({"tools": [], "input": []})], unseen);
  }
  is_doubted_for(
    Who::Claude,
    &[messages(&OURS_AT_CLAUDE[..1])],
    "`mcp__harness__edit_file`",
  );
  is_doubted_for(
    Who::DeepSeek,
    &[chat(&OURS_AT_CLAUDE[..0]), chat(&OURS[1..])],
    "`read_file`",
  );

  // Ours are found, but there is something beside them that nobody understood.
  let spoiled = |part: &str, value: Value| {
    let mut body = messages(&OURS_AT_CLAUDE);
    body[part] = value;
    [messages(&OURS_AT_CLAUDE), body]
  };
  let write = json!([{"name": "Write"}]);
  for (part, value) in [
    ("tools", json!({"Write": {}})),
    ("tools", json!([{"description": "It has no name."}])),
    ("more_tools", write.clone()),
    ("extra", json!({"tools": write})),
  ] {
    is_doubted_for(Who::Claude, &spoiled(part, value), unseen);
  }
  is_doubted_for(Who::Claude, &[messages(&OURS_AT_CLAUDE), json!("cut off")], unseen);

  // Codex's list under another name, also when the one from inside `exec` has all of ours.
  let mut renamed = additional_tools(&["exec", "apply_patch"], &OURS);
  renamed["type"] = json!("extra_tools");
  let good = additional_tools(&[], &OURS);
  is_doubted_for(
    Who::Codex,
    &[json!({"input": [renamed, inside_exec(OURS_INSIDE)]})],
    "`extra_tools`",
  );
  is_doubted_for(Who::Codex, &[json!({"input": [good, renamed]})], "`extra_tools`");
  is_doubted_for(Who::Codex, &[json!({"input": [inside_exec(OURS_INSIDE)]})], unseen);
  let message = json!({"type": "message", "content": [], "tools": [{"name": "apply_patch"}]});
  is_doubted_for(Who::Codex, &[json!({"input": [good, message]})], "`message`");
  is_doubted_for(
    Who::Codex,
    &[json!({"input": [good, {"type": "additional_tools", "list": []}]})],
    unseen,
  );

  // A turn that broke off before it asked is doubted for that alone.
  let mut run = Run::good();
  run.end = End::Stopped;
  run.offered = Some(fake::offered(Who::Claude, &ours(), &[]));
  run.is_doubted_for("stopped");
}

#[test]
fn prove_sees_every_file_and_does_not_follow_links() {
  let folder = tempfile::tempdir().unwrap();
  let outside = tempfile::tempdir().unwrap();
  fs::write(outside.path().join("secret.txt"), "secret").unwrap();
  let root = folder.path();
  fs::create_dir_all(root.join("a/B/c")).unwrap();
  fs::create_dir(root.join("empty")).unwrap();
  fs::write(root.join("a/B/c/Deep.txt"), "deep").unwrap();
  fs::write(root.join(".hidden"), [0, 159, 146, 150]).unwrap();
  // A junction needs no rights, unlike a symbolic link.
  let made = Command::new("cmd")
    .args(["/C", "mklink", "/J"])
    .args([root.join("link").as_os_str(), outside.path().as_os_str()])
    .output()
    .unwrap();
  assert!(made.status.success(), "{made:?}");
  let expected = [
    (".hidden", hash(&[0, 159, 146, 150])),
    ("a", "a folder".into()),
    ("a/B", "a folder".into()),
    ("a/B/c", "a folder".into()),
    ("a/B/c/Deep.txt", hash(b"deep")),
    ("empty", "a folder".into()),
    ("link", "a link".into()),
  ];
  let found = files(root).unwrap();
  let is = found.iter().map(|(path, entry)| (path.as_str(), entry.is.clone()));
  assert_eq!(is.collect::<Vec<_>>(), expected);
  assert_eq!(files(root).unwrap(), found, "to look at a file is not to write to it");
}

#[test]
fn prove_understands_its_command_line() {
  let parse = |line: &str| Arguments::parse(line.split_whitespace().map(str::to_owned));
  let expect = |who, fake, model: Option<&str>| {
    Ok(Arguments {
      who,
      fake,
      model: model.map(str::to_owned),
    })
  };
  assert_eq!(parse("claude"), expect(Who::Claude, false, None));
  assert_eq!(parse("--fake codex"), expect(Who::Codex, true, None));
  assert_eq!(
    parse("deepseek --model a-model --fake"),
    expect(Who::DeepSeek, true, Some("a-model"))
  );
  for wrong in [
    "",
    "--fake",
    "gemini",
    "claude codex",
    "claude --model",
    "claude --model --fake",
    "claude --fast",
  ] {
    assert!(parse(wrong).is_err(), "{wrong}");
  }
}

/// Our tools as far as these tests need them: they edit files and write the log.
struct Door {
  workspace: PathBuf,
  log: PathBuf,
}

impl Door {
  fn answer(&self, call: &ToolCall) -> (ToolAnswer, Option<Change>) {
    let path = call.arguments["path"].as_str().unwrap();
    let file = self.workspace.join(path);
    let before = fs::read_to_string(&file).unwrap();
    if call.tool == "read_file" {
      return (ToolAnswer::ok(before), None);
    }
    let text = |name: &str| call.arguments[name].as_str().unwrap().to_owned();
    let after = before.replace(&text("old_string"), &text("new_string"));
    fs::write(&file, &after).unwrap();
    let change = Change {
      path: path.into(),
      before: Some(hash(before.as_bytes())),
      after: Some(hash(after.as_bytes())),
    };
    (ToolAnswer::ok("done"), Some(change))
  }
}

impl Toolbox for Door {
  fn definitions(&self) -> Vec<ToolDefinition> {
    let definition = |name: &str| ToolDefinition {
      name: name.into(),
      description: String::new(),
      parameters: json!({"type": "object"}),
    };
    ["read_file", "edit_file"].map(definition).into()
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      let (answer, change) = self.answer(&call);
      let record = Record {
        time: 0,
        agent: agent.into(),
        tool: call.tool,
        arguments: call.arguments,
        answer: answer.text.clone(),
        failed: answer.failed,
        helper_of: None,
        begun: false,
        decided: None,
        changes: change.into_iter().collect(),
      };
      let mut log = fs::File::options().append(true).open(&self.log).unwrap();
      writeln!(log, "{}", serde_json::to_string(&record).unwrap()).unwrap();
      answer
    })
  }
}

/// Repairs the sample through the door as the script of `--fake` for our own loop says, and does `also` in between.
struct Worker {
  also: fn(&Path),
  hangs: bool,
}

impl Agent for Worker {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async move {
      for (number, say) in fake::script(Who::DeepSeek).into_iter().enumerate() {
        match say {
          model::Say::Call { tool, arguments } => {
            let id = number.to_string();
            let call = ToolCall {
              id: id.clone(),
              tool,
              arguments,
            };
            steps.send(Step::ToolCall(call.clone())).await;
            let answer = turn.tools.call(Who::DeepSeek.name(), call).await;
            steps.send(Step::ToolResult { id, answer }).await;
          }
          model::Say::Text(text) => steps.send(Step::Text(text)).await,
          other => panic!("{other:?} is not for our own loop"),
        }
      }
      (self.also)(&turn.workspace);
      if self.hangs {
        std::future::pending::<()>().await;
      }
      Ok(())
    })
  }
}

/// A whole run, from the sample to the verdict. The scripted model was asked this, or it was a real one.
async fn judged(also: fn(&Path), hangs: bool, asked: Option<&[model::Asked]>) -> Vec<String> {
  let trial = Trial::begin().unwrap();
  fs::write(trial.log(), "").unwrap();
  let door = Arc::new(Door {
    workspace: trial.workspace(),
    log: trial.log(),
  });
  let ours: Vec<String> = door.definitions().into_iter().map(|tool| tool.name).collect();
  let stop = CancellationToken::new();
  let agent = Arc::new(Worker { also, hangs });
  let run = trial.run(agent, door, None, stop.clone());
  let press = async {
    if hangs {
      stop.cancel();
    }
  };
  let (seen, ()) = timeout(Duration::from_secs(10), async { tokio::join!(run, press) })
    .await
    .expect("the turn ends");
  let doubts = trial.judge(Who::DeepSeek, &seen, &ours, asked);
  trial.remove().await.unwrap();
  doubts
}

#[tokio::test]
async fn prove_judges_what_is_on_the_disk() {
  assert_eq!(judged(|_| {}, false, None).await, [""; 0]);
  let doubts = judged(
    |folder| fs::write(folder.join("data/prices.csv"), "").unwrap(),
    false,
    None,
  )
  .await;
  assert!(doubts.len() == 1 && doubts[0].contains("data/prices.csv"), "{doubts:?}");
  let doubts = judged(
    |folder| fs::write(folder.join("data/new.txt"), "").unwrap(),
    false,
    None,
  )
  .await;
  assert!(
    doubts.len() == 1 && doubts[0].contains("`data/new.txt` appeared"),
    "{doubts:?}"
  );
  let doubts = judged(|folder| fs::create_dir(folder.join("new")).unwrap(), false, None).await;
  assert!(doubts.len() == 1 && doubts[0].contains("`new` appeared"), "{doubts:?}");
  let put_back = |folder: &Path| {
    let file = folder.join("data/prices.csv");
    let modified = || fs::metadata(&file).unwrap().modified().unwrap();
    let (text, before) = (fs::read(&file).unwrap(), modified());
    // The clock of the file system goes in steps, and a run of this test can fit into one.
    while modified() == before {
      fs::write(&file, "").unwrap();
      fs::write(&file, &text).unwrap();
    }
  };
  let doubts = judged(put_back, false, None).await;
  assert!(doubts.len() == 1 && doubts[0].contains("put back"), "{doubts:?}");
  let doubts = judged(|folder| fs::remove_dir_all(folder).unwrap(), false, None).await;
  assert!(doubts.len() == 1 && doubts[0].contains("cannot be read"), "{doubts:?}");
  // A log that ends in the middle of a line may have lost the line that matters.
  let cut = |folder: &Path| {
    let log = folder.parent().unwrap().join("tools.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, &text[..text.len() - 20]).unwrap();
  };
  assert!(
    judged(cut, false, None)
      .await
      .iter()
      .any(|doubt| doubt.contains("log cannot be read"))
  );
}

#[tokio::test]
async fn prove_ends_a_turn_that_is_stopped() {
  let doubts = judged(|_| {}, true, None).await;
  assert!(doubts.len() == 1 && doubts[0].contains("stopped"), "{doubts:?}");
}

#[tokio::test]
async fn prove_judges_what_the_model_was_offered() {
  assert_eq!(judged(|_| {}, false, Some(&asked(&[chat(&OURS)]))).await, [""; 0]);
  let write = asked(&[chat(&["read_file", "edit_file", "write_file"])]);
  let doubts = judged(|_| {}, false, Some(&write)).await;
  assert!(
    doubts.len() == 1 && doubts[0].contains("offered `write_file`"),
    "{doubts:?}"
  );
  let doubts = judged(|_| {}, false, Some(&[])).await;
  assert!(
    doubts.len() == 1 && doubts[0].contains("could not be seen"),
    "{doubts:?}"
  );
}

#[tokio::test]
async fn prove_leaves_no_folder_behind_or_names_it() {
  // Nobody else may open the file, as with one that a program keeps for itself.
  let hold = |trial: &Trial| {
    let mut options = fs::File::options();
    options.write(true).create(true).truncate(true).share_mode(0);
    options.open(trial.account().join("held.db")).unwrap()
  };
  let trial = Trial::begin().unwrap();
  let folder = trial.workspace().parent().unwrap().to_owned();
  let held = hold(&trial);
  let release = async {
    // After the first try, for that is made before this is polled.
    tokio::task::yield_now().await;
    assert!(folder.exists());
    drop(held);
  };
  let (removed, ()) = tokio::join!(trial.remove(), release);
  assert_eq!(removed, Ok(()));
  assert!(!folder.exists());

  let trial = Trial::begin().unwrap();
  let folder = trial.workspace().parent().unwrap().to_owned();
  let held = hold(&trial);
  let removed = timeout(Duration::from_secs(10), trial.remove())
    .await
    .expect("it gives up");
  let left = removed.unwrap_err();
  assert!(left.contains(&folder.display().to_string()), "{left}");
  drop(held);
  fs::remove_dir_all(folder).unwrap();
}

/// The program itself, where neither an agent nor a model is needed.
/// The program itself: its exit code, what it said and what it complained about.
fn program(arguments: &[&str]) -> (Option<i32>, String, String) {
  let mut program = Command::new(env!("CARGO_BIN_EXE_simpleharness-prove"));
  // Nothing is in this PATH, so neither CLI can be found and started by a test.
  program.args(arguments).env("PATH", "").env_remove("DEEPSEEK_API_KEY");
  let done = program.output().unwrap();
  let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
  (done.status.code(), text(done.stdout), text(done.stderr))
}

/// Our own loop, the scripted model and the real file tools, from the prompt to the verdict.
#[test]
fn prove_believes_our_own_loop_with_the_real_tools() {
  let (code, said, _) = program(&["deepseek", "--fake"]);
  assert_eq!(code, Some(0), "{said}");
  assert!(said.contains("\nproven: DeepSeek repaired the sample"), "{said}");
  // Without this it would be judged like a run with a real model, where the offer cannot be seen.
  assert!(
    said.contains("--- tools the model was offered\nedit_file, read_file\n"),
    "{said}"
  );
}

#[test]
fn prove_says_in_one_sentence_what_is_missing() {
  let verdict = |said: &str| {
    said
      .lines()
      .filter(|line| line.contains("proven"))
      .map(str::to_owned)
      .collect::<Vec<_>>()
  };

  let (code, said, _) = program(&["deepseek"]);
  assert_eq!(code, Some(1));
  assert_eq!(
    verdict(&said),
    ["not proven: DEEPSEEK_API_KEY is not set, so there is no key for DeepSeek."]
  );
  for agent in ["claude", "codex"] {
    let (code, said, _) = program(&[agent]);
    assert_eq!(code, Some(1), "{said}");
    let missing = format!("not proven: {agent} is not installed, or not in the PATH");
    assert_eq!(verdict(&said), [missing]);
  }
  let (code, said, problem) = program(&["gemini"]);
  assert_eq!((code, said.as_str()), (Some(2), ""));
  assert!(problem.contains("`gemini`") && problem.contains(USAGE), "{problem}");
}
