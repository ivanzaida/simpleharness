//! `prove` says "proven" only for an agent that did its work with our tools alone.

use std::fs;
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use simpleharness_core::tools::log::{Change, Record, hash};
use simpleharness_link::chat::{Begun, Entry as Told, What};
use simpleharness_link::turn::{Ended, Failure, FailureKind, Helped, HelperNews, Step, ToolAnswer, ToolCall};

// Of each the tests take a part.
#[path = "../../src/bin/prove/arguments.rs"]
#[allow(dead_code)]
mod arguments;
#[path = "../../src/bin/prove/fake.rs"]
#[allow(dead_code)]
mod fake;
#[path = "../../src/bin/prove/sample.rs"]
#[allow(dead_code)]
mod sample;
#[path = "../../src/bin/prove/verdict.rs"]
#[allow(dead_code)]
mod verdict;

mod delegate;
mod switch;
mod tools;

use arguments::{Actor, Arguments, USAGE, What as Wanted, Who};
// `fake.rs` finds the scripted model under this name, here and in the program.
use crate::support::model;
use verdict::{Entry, Evidence, Files, Offered, calls, doubts, files, foreign};

const AGENT: &str = "the agent";
const HELPER: &str = "the helper";
/// As far as these tests need them.
const OURS: [&str; 5] = ["read_file", "edit_file", "write_file", "run_command", "call_tool"];
/// Those that the scripted models here are offered.
const OFFERED: [&str; 2] = ["read_file", "edit_file"];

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
    agent: AGENT.into(),
    tool: tool.into(),
    through_call_tool: false,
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

/// What a chat has, one entry after the other.
fn told(whats: impl IntoIterator<Item = What>) -> Vec<Told> {
  let entry = |(number, what)| Told {
    number,
    at: 0,
    what,
    pictures: Vec::new(),
  };
  (1..).zip(whats).map(entry).collect()
}

fn begun() -> What {
  What::Begun(Begun {
    agent: AGENT.into(),
    account: "an-account".into(),
    model: None,
    effort: None,
  })
}

fn helped(what: HelperNews) -> What {
  What::Helped(Helped { helper: 1, what })
}

/// Everything about a run that is proven. Each test spoils one thing.
struct Run {
  steps: Vec<Step>,
  /// Behind those steps, up to the end of the turn and that too.
  then: Vec<What>,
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
      steps,
      then: vec![What::Ended(Ended::Done)],
      log: vec![record("read_file", None), edited(sample::BROKEN, &wrong, &right)],
      before: files(entry(&wrong)),
      after: files(later(&right)),
      offered: None,
    }
  }

  fn entries(&self) -> Vec<Told> {
    let steps = self.steps.iter().cloned().map(What::Step);
    told([begun()].into_iter().chain(steps).chain(self.then.iter().cloned()))
  }

  fn doubts(&self) -> Vec<String> {
    let mut found = doubts(&Evidence {
      entries: &self.entries(),
      log: &self.log,
      before: &self.before,
      after: &self.after,
      ours: &OURS,
    });
    let done = found.is_empty();
    found.extend(self.offered.iter().flat_map(|offered| foreign(AGENT, offered, done)));
    found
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
fn prove_doubts_a_reader_that_is_not_repaired() {
  let (wrong, right) = sample();
  let doubt = |reader: Option<&str>| {
    let files: Files = reader.iter().map(|is| (sample::BROKEN.to_owned(), later(is))).collect();
    sample::doubts(&files)
  };
  assert_eq!(doubt(Some(&right)), None);
  for spoiled in [Some(&*wrong), Some("worse"), None] {
    assert!(doubt(spoiled).unwrap().contains("wrong line"), "{spoiled:?}");
  }
}

#[test]
fn prove_doubts_a_turn_that_did_not_come_to_its_end() {
  let failure = Failure {
    kind: FailureKind::Other,
    sentence: "Codex broke off.".into(),
  };
  let mut run = Run::good();
  for (end, about) in [
    (Some(Ended::Failed(failure.clone())), "Codex broke off."),
    (Some(Ended::Stopped), "It was stopped"),
    (Some(Ended::Interrupted), "It was interrupted"),
    (None, "not over"),
  ] {
    run.then = end.map(What::Ended).into_iter().collect();
    run.is_doubted_for(about);
    // Also if it is not the last one.
    if !run.then.is_empty() {
      run.then.extend([begun(), What::Ended(Ended::Done)]);
      run.is_doubted_for(about);
    }
  }
  let ended = |end| vec![helped(HelperNews::Ended(end)), What::Ended(Ended::Done)];
  run.then = ended(Ended::Done);
  assert_eq!(run.doubts(), [""; 0]);
  run.then = ended(Ended::Failed(failure));
  run.is_doubted_for("Codex broke off.");
  run.then = ended(Ended::Stopped);
  run.is_doubted_for("A helper was stopped");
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
  run.is_doubted_for("`read_file` by the agent is not in the tool log");
  run.log.push(Record {
    failed: true,
    ..record("read_file", None)
  });
  run.is_doubted_for("`read_file` by the agent is not in the tool log");
}

/// A model can give `call_tool` a name that there is not, such as the one that its program would know the tool by.
#[test]
fn prove_does_not_take_a_wrong_name_for_a_foreign_tool() {
  let wrong = "mcp__harness__tide_table";
  let refused = || Record {
    failed: true,
    through_call_tool: true,
    ..record(wrong, None)
  };
  let with = |answers: &[ToolAnswer], log: &[Record]| {
    let mut run = Run::good();
    for (id, answer) in (3..).zip(answers) {
      run.steps.extend(called(&i32::to_string(&id), wrong, answer.clone()));
    }
    run.log.extend_from_slice(log);
    run
  };
  let no = || ToolAnswer::failed("There is no such tool.");
  assert_eq!(with(&[no()], &[refused()]).doubts(), [""; 0]);

  let about = "called `mcp__harness__tide_table`";
  with(&[no()], &[]).is_doubted_for(about);
  // One line stands for one call, and only for one that was refused as well.
  with(&[no(), no()], &[refused()]).is_doubted_for(about);
  with(&[ToolAnswer::ok("done")], &[refused()]).is_doubted_for(about);
  let of_helper = Record {
    helper_of: Some(AGENT.into()),
    ..refused()
  };
  with(&[no()], &[of_helper]).is_doubted_for(about);
  let begun = Record {
    begun: true,
    ..refused()
  };
  with(&[no()], &[begun]).is_doubted_for(about);
}

#[test]
fn prove_finds_every_call_in_the_log() {
  // A long one stands there twice: when it begins and when it is over.
  let mut run = Run::good();
  run.steps.extend(called("3", "run_command", ToolAnswer::ok("done")));
  let begins = Record {
    begun: true,
    ..record("run_command", None)
  };
  run.log.push(begins);
  run.is_doubted_for("`run_command` by the agent is not in the tool log");
  run.log.push(record("run_command", None));
  assert_eq!(run.doubts(), [""; 0]);

  // One that was found is called through `call_tool`, and the log has the real one.
  let mut run = Run::good();
  let call = ToolCall {
    id: "3".into(),
    tool: "call_tool".into(),
    arguments: json!({"name": "tide_table", "arguments": {}}),
  };
  let answer = ToolAnswer::ok("low");
  run
    .steps
    .extend([Step::ToolCall(call), Step::ToolResult { id: "3".into(), answer }]);
  run.is_doubted_for("`tide_table`");
  run.log.push(record("tide_table", None));
  assert_eq!(run.doubts(), [""; 0]);

  // What a helper does, under the same number as a call of its agent.
  let mut run = Run::good();
  let [call, result] = called("1", "write_file", ToolAnswer::ok("done"));
  let news = [
    HelperNews::Begun {
      by: Begun {
        agent: HELPER.into(),
        account: "main".into(),
        model: None,
        effort: None,
      },
      name: "it".into(),
      task: "Do it.".into(),
      call: "2".into(),
    },
    HelperNews::Step(call),
    HelperNews::Step(result),
    HelperNews::Ended(Ended::Done),
  ];
  run.then = news.into_iter().map(helped).chain([What::Ended(Ended::Done)]).collect();
  let entries = run.entries();
  let last = calls(&entries).pop().unwrap();
  assert_eq!((last.agent, last.helper, last.tool), (HELPER, Some(1), "write_file"));
  run.is_doubted_for("`write_file` by the helper");
  // The same call of its agent is another one.
  run.log.push(record("write_file", None));
  run.is_doubted_for("`write_file` by the helper");
  run.log.push(Record {
    agent: HELPER.into(),
    helper_of: Some(AGENT.into()),
    ..record("write_file", None)
  });
  assert_eq!(run.doubts(), [""; 0]);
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

const OURS_AT_CLAUDE: [&str; 2] = ["mcp__harness__read_file", "mcp__harness__edit_file"];
const OURS_INSIDE: &str = "mcp__harness__edit_file mcp__harness__read_file";

#[test]
fn prove_reads_what_each_api_offers() {
  let names = |who, bodies: &[Value]| {
    let offered = fake::offered(who, &OFFERED, &asked(bodies));
    assert_eq!(offered.unread, [""; 0]);
    offered.names
  };
  // Claude Code 2.1.312, which searches the web on Anthropic's side by a tool without a schema.
  let search = json!({"tools": [{"name": "mcp__harness__read_file"}, {"name": "web_search", "type": "web_search_1"}]});
  assert_eq!(names(Who::Claude, &[search]), ["mcp__harness__read_file", "web_search"]);
  assert_eq!(
    names(Who::DeepSeek, &[chat(&["read_file"]), chat(&OFFERED)]),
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
  run.offered = Some(fake::offered(who, &OFFERED, &asked(bodies)));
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
  assert_eq!(doubts_about(Who::DeepSeek, &[chat(&OFFERED)]), [""; 0]);
  // One of Codex's models has no `exec`.
  let codex = |own: &[&str]| json!({"input": [additional_tools(own, &OFFERED)]});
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
  let inside = |tools: &str| json!({"input": [additional_tools(&["exec"], &OFFERED), inside_exec(tools)]});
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
    &[chat(&OURS_AT_CLAUDE[..0]), chat(&OFFERED[1..])],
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
  let mut renamed = additional_tools(&["exec", "apply_patch"], &OFFERED);
  renamed["type"] = json!("extra_tools");
  let good = additional_tools(&[], &OFFERED);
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
  run.then = vec![What::Ended(Ended::Stopped)];
  run.offered = Some(fake::offered(Who::Claude, &OFFERED, &[]));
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
  let actor = |who, model: Option<&str>| Actor {
    who,
    model: model.map(str::to_owned),
  };
  let expect = |what, fake| Ok(Arguments { what, fake });
  let claude = || actor(Who::Claude, None);
  let scripted = || actor(Who::DeepSeek, Some("a:model"));
  let tools = |agent, google| Wanted::Tools { agent, google };
  assert_eq!(parse("claude"), expect(tools(claude(), false), false));
  assert_eq!(parse("claude --google"), expect(tools(claude(), true), false));
  assert_eq!(parse("--fake deepseek:a:model"), expect(tools(scripted(), false), true));
  let (agent, helper) = (claude(), scripted());
  for (line, late) in [
    ("delegate claude deepseek:a:model", false),
    ("--late delegate claude deepseek:a:model", true),
  ] {
    let (agent, helper) = (agent.clone(), helper.clone());
    assert_eq!(parse(line), expect(Wanted::Delegate { agent, helper, late }, false));
  }
  let (first, second) = (scripted(), claude());
  assert_eq!(
    parse("switch deepseek:a:model --fake claude"),
    expect(Wanted::Switch { first, second }, true)
  );
  for wrong in [
    "",
    "--fake",
    "gemini",
    "claude codex",
    "claude:",
    "claude --fast",
    "delegate",
    "delegate claude",
    "delegate claude claude:haiku",
    "delegate claude codex deepseek",
    "claude --late",
    "switch codex claude --late",
    "switch codex gemini",
    "--google",
    "claude --google --fake",
    "delegate claude codex --google",
    "--google switch claude codex",
  ] {
    assert!(parse(wrong).is_err(), "{wrong}");
  }
}

/// The program itself: its exit code, what it said and what it complained about.
fn program(arguments: &[&str]) -> (Option<i32>, String, String) {
  program_with(arguments, &[])
}

fn program_with(arguments: &[&str], environment: &[(&str, &str)]) -> (Option<i32>, String, String) {
  let mut program = Command::new(env!("CARGO_BIN_EXE_simpleharness-prove"));
  for own in ["DEEPSEEK_API_KEY", "CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
    program.env_remove(own);
  }
  // Nothing is in this PATH, so neither CLI can be found and started by a test.
  program
    .args(arguments)
    .env("PATH", "")
    .envs(environment.iter().copied());
  let done = program.output().unwrap();
  let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
  (done.status.code(), text(done.stdout), text(done.stderr))
}

/// A real program keeps its conversations in the person's own folder, and this one is among them.
#[test]
fn prove_says_where_a_real_agent_keeps_the_run() {
  let kept_with = |arguments: &[&str], environment: &[(&str, &str)]| {
    let (_, said, _) = program_with(arguments, environment);
    let lines = said.lines().filter(|line| line.contains("keeps its conversations"));
    lines.map(str::to_owned).collect::<Vec<_>>()
  };
  let kept = |arguments: &[&str]| kept_with(arguments, &[]);
  let line = |agent: &str, folder: &str| {
    format!("{agent} keeps its conversations in `{folder}`. Whatever it kept of this run stays there.")
  };
  let of_claude = line("Claude Code", "~/.claude/projects");
  let of_codex = line("Codex", "~/.codex/sessions");
  let both = ["switch", "claude", "codex"];
  thread::scope(|all| {
    all.spawn(|| assert_eq!(kept(&["claude"]), [&*of_claude]));
    all.spawn(|| assert_eq!(kept(&both), [&*of_claude, &*of_codex]));
    all.spawn(|| assert_eq!(kept(&["deepseek"]), [""; 0]));
    // The conversations of a scripted one go with the folder of the proof.
    all.spawn(|| assert_eq!(kept(&["claude", "--fake"]), [""; 0]));
    // Some people have moved it.
    all.spawn(|| {
      let moved = [("CLAUDE_CONFIG_DIR", "D:/claude"), ("CODEX_HOME", "D:/codex")];
      let lines = [
        line("Claude Code", "D:/claude/projects"),
        line("Codex", "D:/codex/sessions"),
      ];
      assert_eq!(kept_with(&both, &moved), lines);
    });
  });
}

#[test]
fn prove_says_in_one_sentence_what_is_missing() {
  let verdict = |arguments: &[&str]| {
    let (code, said, _) = program(arguments);
    assert_eq!(code, Some(1), "{said}");
    let lines = said.lines().filter(|line| line.contains("proven"));
    lines.map(str::to_owned).collect::<Vec<_>>()
  };
  thread::scope(|all| {
    all.spawn(|| {
      let missing = "not proven: DEEPSEEK_API_KEY is not set, so there is no key for DeepSeek.";
      assert_eq!(verdict(&["deepseek"]), [missing]);
      assert_eq!(verdict(&["switch", "claude", "deepseek"]), [missing]);
    });
    for (agent, name) in [("claude", "Claude"), ("codex", "Codex")] {
      all.spawn(move || {
        let missing = format!("not proven: {name} is not installed, or not in the PATH.");
        assert_eq!(verdict(&[agent]), [missing]);
      });
    }
  });
  let (code, said, problem) = program(&["gemini"]);
  assert_eq!((code, said.as_str()), (Some(2), ""));
  assert!(problem.contains("`gemini`") && problem.contains(USAGE), "{problem}");
}
