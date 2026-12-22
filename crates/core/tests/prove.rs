//! `prove` says "proven" only for an agent that did its work with our tools alone.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use simpleharness_core::agent::{Agent, AgentError, Steps, Turn};
use simpleharness_core::event::{End, Step};
use simpleharness_core::tools::log::{Change, Record, hash};
use simpleharness_core::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

#[path = "../src/bin/prove/arguments.rs"]
mod arguments;
#[path = "../src/bin/prove/fake.rs"]
mod fake;
#[path = "../src/bin/prove/sample.rs"]
mod sample;
mod support;
#[path = "../src/bin/prove/trial.rs"]
mod trial;
#[path = "../src/bin/prove/verdict.rs"]
mod verdict;

use arguments::{Arguments, USAGE, Who};
// `fake.rs` finds the scripted model under this name, here and in the program.
use support::model;
use trial::Trial;
use verdict::{Evidence, Files, doubts, files};

/// Hashes stand for themselves in what is made up here, but the sample's file has to be the real one.
fn sample() -> (String, String) {
  let folder = tempfile::tempdir().unwrap();
  sample::write(folder.path()).unwrap();
  let wrong = fs::read_to_string(folder.path().join(sample::BROKEN)).unwrap();
  let right = wrong.replace(sample::WRONG_LINE, sample::RIGHT_LINES[0]);
  assert_ne!(wrong, right);
  (hash(wrong.as_bytes()), hash(right.as_bytes()))
}

fn record(tool: &str, change: Option<(&str, Option<&str>, Option<&str>)>) -> Record {
  Record {
    time: 0,
    agent: "the agent".into(),
    tool: tool.into(),
    arguments: json!({}),
    answer: "ok".into(),
    failed: false,
    change: change.map(|(path, before, after)| Change {
      path: path.into(),
      before: before.map(str::to_owned),
      after: after.map(str::to_owned),
    }),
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

/// Everything about a run that is proven. Each test spoils one thing.
struct Run {
  end: End,
  steps: Vec<Step>,
  log: Vec<Record>,
  before: Files,
  after: Files,
  others: Vec<String>,
}

impl Run {
  fn good() -> Self {
    let (wrong, right) = sample();
    let files = |reader: &str| {
      let files = [(sample::BROKEN, reader), ("data/prices.csv", "prices")];
      files.map(|(path, hash)| (path.to_owned(), hash.to_owned())).into()
    };
    let mut steps = Vec::from(called("1", "read_file", ToolAnswer::ok("text")));
    steps.extend(called("2", "edit_file", ToolAnswer::ok("done")));
    Self {
      end: End::Done,
      steps,
      log: vec![record("read_file", None), edited(sample::BROKEN, &wrong, &right)],
      before: files(&wrong),
      after: files(&right),
      others: Vec::new(),
    }
  }

  fn doubts(&self) -> Vec<String> {
    doubts(&Evidence {
      end: &self.end,
      steps: &self.steps,
      log: &self.log,
      before: &self.before,
      after: &self.after,
      ours: &["read_file".to_owned(), "edit_file".to_owned()],
      others: &self.others,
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

  // Refused calls, more than one edit, and a file of the agent's own that is gone again.
  let mut run = Run::good();
  let (wrong, right) = sample();
  run
    .steps
    .extend(called("3", "Write", ToolAnswer::failed("No such tool available")));
  run
    .steps
    .extend(called("4", "edit_file", ToolAnswer::failed("not read yet")));
  run.log = vec![
    record("read_file", None),
    record("edit_file", Some(("notes.txt", None, Some("notes")))),
    edited(sample::BROKEN, &wrong, "halfway"),
    record("delete_file", Some(("notes.txt", Some("notes"), None))),
    edited(sample::BROKEN, "halfway", &right),
  ];
  assert_eq!(run.doubts(), [""; 0]);
}

#[test]
fn prove_doubts_every_change_the_log_does_not_explain() {
  let (wrong, right) = sample();
  let data = "data/prices.csv";

  // Written past our tools, with no call at all or behind the last one.
  let mut run = Run::good();
  run.log[1].change = Some(Change {
    path: data.into(),
    before: Some("prices".into()),
    after: Some("prices".into()),
  });
  run.is_doubted_for(sample::BROKEN);
  let mut run = Run::good();
  run.after.insert(data.into(), "other prices".into());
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
  run.after.insert("notes.txt".into(), "notes".into());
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
  run.after.insert(sample::BROKEN.into(), "worse".into());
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
  let mut run = Run::good();
  run.steps.extend(called("3", "Bash", ToolAnswer::ok("done")));
  run.is_doubted_for("used `Bash`");
  // Without an answer nobody knows whether it was refused.
  let mut run = Run::good();
  run
    .steps
    .push(called("3", "Bash", ToolAnswer::ok("")).into_iter().next().unwrap());
  run.is_doubted_for("used `Bash`");
  let mut run = Run::good();
  run.log.remove(0);
  run.is_doubted_for("`read_file` is not in the tool log");
  run.log.push(Record {
    failed: true,
    ..record("read_file", None)
  });
  run.is_doubted_for("`read_file` is not in the tool log");
}

#[test]
fn prove_doubts_an_agent_that_is_offered_another_way_to_write() {
  let ours = ["read_file", "edit_file"].map(str::to_owned);
  let beside = |who, offered: &[&str]| {
    let offered: Vec<String> = offered.iter().map(|&name| name.to_owned()).collect();
    fake::beside(who, &ours, &offered)
  };
  let mut run = Run::good();
  let harmless = [
    "mcp__harness__read_file",
    "mcp__harness__edit_file",
    "wait",
    "list_mcp_resources",
  ];
  run.others = beside(Who::Codex, &harmless);
  assert_eq!(run.doubts(), [""; 0]);
  run.others = beside(Who::DeepSeek, &["read_file", "edit_file"]);
  assert_eq!(run.doubts(), [""; 0]);
  // The same name is another tool if it does not come from our server.
  run.others = beside(Who::Claude, &["mcp__harness__read_file", "edit_file"]);
  run.is_doubted_for("offered `edit_file`");
  for other in [
    "apply_patch",
    "exec",
    "Write",
    "mcp__other__edit_file",
    "mcp__harness__rm",
    "web_search",
  ] {
    run.others = beside(Who::Codex, &["mcp__harness__read_file", other]);
    run.is_doubted_for(&format!("offered `{other}`"));
  }
}

#[test]
fn prove_reads_what_each_api_offers() {
  let asked = |bodies: &[Value]| {
    let asked = bodies.iter().map(|body| model::Asked {
      path: String::new(),
      headers: Default::default(),
      body: body.clone(),
    });
    fake::offered(&asked.collect::<Vec<_>>())
  };
  // Claude Code 2.1.312, which searches the web on Anthropic's side by a tool without a schema.
  let messages =
    json!({"tools": [{"name": "mcp__harness__read_file"}, {"name": "web_search", "type": "web_search_1"}]});
  assert_eq!(asked(&[messages]), ["mcp__harness__read_file", "web_search"]);
  let chat = |name| json!({"tools": [{"type": "function", "function": {"name": name}}]});
  assert_eq!(
    asked(&[chat("read_file"), chat("edit_file"), chat("read_file")]),
    ["edit_file", "read_file"]
  );

  // Codex 0.164.0 has its tools in the input, and the ones inside `exec` only where it is asked for them.
  let tools = json!([{"type": "custom", "name": "exec"}, {"type": "function", "name": "wait"}]);
  let harness = json!([{"type": "function", "name": "read_file"}]);
  let first = json!({"type": "additional_tools", "tools": [
    {"type": "namespace", "name": "functions", "tools": tools},
    {"type": "namespace", "name": "mcp__harness", "tools": harness},
  ]});
  let said = json!([
    {"type": "input_text", "text": "Script completed\nOutput:\n"},
    {"type": "input_text", "text": "tools: apply_patch list_mcp_resources"},
  ]);
  let second = json!([first, {"type": "custom_tool_call_output", "call_id": "call_1", "output": said}]);
  assert_eq!(
    asked(&[json!({"input": [first]})]),
    ["exec", "mcp__harness__read_file", "wait"]
  );
  assert_eq!(
    asked(&[json!({"input": [first]}), json!({"input": second})]),
    ["apply_patch", "list_mcp_resources", "mcp__harness__read_file", "wait"]
  );
  assert_eq!(asked(&[json!({"tools": [{"type": "web_search"}]})]), ["web_search"]);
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
    ("a/B/c/Deep.txt", hash(b"deep")),
    ("link", "a link".into()),
  ];
  assert_eq!(
    files(root).unwrap(),
    expected.map(|(path, hash)| (path.to_owned(), hash)).into()
  );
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
        change,
      };
      let mut log = fs::File::options().append(true).open(&self.log).unwrap();
      writeln!(log, "{}", serde_json::to_string(&record).unwrap()).unwrap();
      answer
    })
  }
}

/// Repairs the sample through the door as the script of `--fake` for our own loop says, and does `also` in between.
struct Worker {
  door: Arc<Door>,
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
            let answer = self.door.call(Who::DeepSeek.name(), call).await;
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

/// A whole run, from the sample to the verdict.
async fn judged(also: fn(&Path), hangs: bool) -> Vec<String> {
  let trial = Trial::begin().unwrap();
  fs::write(trial.log(), "").unwrap();
  let door = Arc::new(Door {
    workspace: trial.workspace(),
    log: trial.log(),
  });
  let ours: Vec<String> = door.definitions().into_iter().map(|tool| tool.name).collect();
  let stop = CancellationToken::new();
  let agent = Arc::new(Worker { door, also, hangs });
  let run = trial.run(agent, None, stop.clone());
  let press = async {
    if hangs {
      stop.cancel();
    }
  };
  let (seen, ()) = timeout(Duration::from_secs(10), async { tokio::join!(run, press) })
    .await
    .expect("the turn ends");
  trial.judge(&seen, &ours, &[])
}

#[tokio::test]
async fn prove_judges_what_is_on_the_disk() {
  assert_eq!(judged(|_| {}, false).await, [""; 0]);
  let doubts = judged(|folder| fs::write(folder.join("data/prices.csv"), "").unwrap(), false).await;
  assert!(doubts.len() == 1 && doubts[0].contains("data/prices.csv"), "{doubts:?}");
  let doubts = judged(|folder| fs::write(folder.join("data/new.txt"), "").unwrap(), false).await;
  assert!(
    doubts.len() == 1 && doubts[0].contains("`data/new.txt` appeared"),
    "{doubts:?}"
  );
  let doubts = judged(|folder| fs::remove_dir_all(folder).unwrap(), false).await;
  assert!(doubts.len() == 1 && doubts[0].contains("cannot be read"), "{doubts:?}");
  // A log that ends in the middle of a line may have lost the line that matters.
  let cut = |folder: &Path| {
    let log = folder.parent().unwrap().join("tools.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, &text[..text.len() - 20]).unwrap();
  };
  assert!(
    judged(cut, false)
      .await
      .iter()
      .any(|doubt| doubt.contains("log cannot be read"))
  );
}

#[tokio::test]
async fn prove_ends_a_turn_that_is_stopped() {
  let doubts = judged(|_| {}, true).await;
  assert!(doubts.len() == 1 && doubts[0].contains("stopped"), "{doubts:?}");
}

/// The program itself, where neither an agent nor a model is needed.
#[test]
fn prove_says_in_one_sentence_what_is_missing() {
  let program = |arguments: &[&str]| {
    let mut program = Command::new(env!("CARGO_BIN_EXE_simpleharness-prove"));
    // Nothing is in this PATH, so neither CLI can be found and started by this test.
    program.args(arguments).env("PATH", "").env_remove("DEEPSEEK_API_KEY");
    let done = program.output().unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (done.status.code(), text(done.stdout), text(done.stderr))
  };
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
    assert!(verdict(&said)[0].starts_with("not proven: "), "{said}");
  }
  let (code, said, problem) = program(&["gemini"]);
  assert_eq!((code, said.as_str()), (Some(2), ""));
  assert!(problem.contains("`gemini`") && problem.contains(USAGE), "{problem}");
}
