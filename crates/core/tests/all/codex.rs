use std::collections::BTreeSet;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::support::mcp::StandIn;
use crate::support::meeting::Meeting;
use crate::support::model::{Asked, Model, Say};
use crate::support::passes_with;
use crate::support::program::{HANGS, here, install, is_running, types, waits_for};
#[cfg(windows)]
use crate::support::share::{LEADS, Share};
use serde_json::{Value, json};
use simpleharness_core::agent::{AgentError, Codex, EarlierPicturesInWords, Endpoint, ToolAccess, Turn, start};
use simpleharness_core::event::{End, Event, Step, SumsUp, Usage};
use simpleharness_core::process::{ProcessError, find};
use simpleharness_core::secret::Secret;
use simpleharness_core::tools::{ToolAnswer, ToolCall};
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;

mod account;
mod calls;
mod going_on;
mod meanwhile;
pub mod played;
mod search;
mod usage;

const TWO_CALLS: &str = include_str!("recordings/codex-0.164.0-two-calls.jsonl");
const REFUSED: &str = include_str!("recordings/codex-0.164.0-refused.jsonl");
const RECONNECTING: &str = include_str!("recordings/codex-0.164.0-reconnecting.jsonl");
const FAILED: &str = include_str!("recordings/codex-0.164.0-failed.jsonl");
const SIGNED_OUT: &str = include_str!("recordings/codex-0.164.0-signed-out.jsonl");
const OWN_PATCH: &str = include_str!("recordings/codex-0.164.0-own-patch.jsonl");
const OWN_COMMAND: &str = include_str!("recordings/codex-0.164.0-own-command.jsonl");
const OPEN_CALL: &str = include_str!("recordings/codex-0.164.0-open-call.jsonl");
const SCRIPT: &str = include_str!("recordings/codex-0.180.0-script.jsonl");

pub struct Fake {
  pub folder: TempDir,
}

impl Fake {
  pub fn new() -> Self {
    let fake = Self {
      folder: tempfile::tempdir().unwrap(),
    };
    fake.put("version.txt", "codex-cli 0.164.0\n");
    fake.put(
      "login.txt",
      "WARNING: something that always comes\nLogged in using ChatGPT\n",
    );
    fake.install(
      "login",
      here(
        "@echo %*>\"%~dp0login-arguments.txt\"\r\n@type \"%~dp0login.txt\" 1>&2\r\n@exit /b 0\r\n",
        "all \"$@\" >\"$here/login-arguments.txt\"\ncat \"$here/login.txt\" >&2\n",
      ),
    );
    fake.put("features.txt", &features());
    fake.put("models.json", &models().to_string());
    fake.put("errors.txt", "");
    fake.script("", 0);
    fake
  }

  fn says(self, pieces: &[&[u8]], code: i32) -> Self {
    let mut lines = String::new();
    for (number, piece) in pieces.iter().enumerate() {
      std::fs::write(self.file(&format!("said-{number}")), piece).unwrap();
      lines += here("cmd /c rem & ", "sleep 0.02; ");
      lines += &types(&format!("said-{number}"));
    }
    self.script(&lines, code);
    self
  }

  pub fn hangs_after(self, said: &str) -> Self {
    std::fs::write(self.file("said-0"), said).unwrap();
    self.script(&(types("said-0") + HANGS + "\r\n"), 0);
    self
  }

  fn with(self, file: &str, text: &str) -> Self {
    self.put(file, text);
    self
  }

  pub fn script(&self, exec: &str, code: i32) {
    let in_cmd = format!(
      "@echo off\r\n\
       if \"%~1\"==\"--version\" type \"%~dp0version.txt\" & exit /b 0\r\n\
       if \"%~1\"==\"login\" \"%~dp0login.cmd\" %*\r\n\
       if \"%~1\"==\"app-server\" \"%~dp0app-server.cmd\" %*\r\n\
       if \"%~1\"==\"features\" type \"%~dp0features.txt\" & exit /b 0\r\n\
       if \"%~1\"==\"debug\" echo %*>\"%~dp0debug-arguments.txt\" & type \"%~dp0models.json\" & exit /b 0\r\n\
       echo %*>\"%~dp0arguments.txt\"\r\n\
       echo [%HARNESS_TOKEN%][%CODEX_HOME%][%CODEX_API_KEY%][%GIT_DIR%][%NO_PROXY%]>\"%~dp0environment.txt\"\r\n\
       findstr \"^\" >\"%~dp0prompt.txt\"\r\n\
       findstr /r /c:\"[^ \t]\" \"%~dp0prompt.txt\" >nul || (echo No prompt provided via stdin. 1>&2 & exit /b 1)\r\n\
       {exec}type \"%~dp0errors.txt\" 1>&2\r\n\
       exit /b {code}\r\n"
    );
    let in_sh = format!(
      "case $1 in\n\
       --version) cat \"$here/version.txt\"; exit ;;\n\
       login) exec \"$here/login\" \"$@\" ;;\n\
       app-server) exec \"$here/app-server\" \"$@\" ;;\n\
       features) cat \"$here/features.txt\"; exit ;;\n\
       debug) all \"$@\" >\"$here/debug-arguments.txt\"; cat \"$here/models.json\"; exit ;;\n\
       esac\n\
       all \"$@\" >\"$here/arguments.txt\"\n\
       printf '%s\\n' \"[$HARNESS_TOKEN][$CODEX_HOME][$CODEX_API_KEY][$GIT_DIR][$NO_PROXY]\" >\"$here/environment.txt\"\n\
       cat >\"$here/prompt.txt\"\n\
       grep -q '[^ \t]' \"$here/prompt.txt\" || {{ echo No prompt provided via stdin. >&2; exit 1; }}\n\
       {}cat \"$here/errors.txt\" >&2\n\
       exit {code}\n",
      exec.replace("\r\n", "\n")
    );
    self.install("codex", here(&in_cmd, &in_sh));
  }

  pub fn file(&self, name: &str) -> PathBuf {
    self.folder.path().join(name)
  }

  pub fn put(&self, name: &str, text: &str) {
    std::fs::write(self.file(name), text).unwrap();
  }

  fn install(&self, name: &str, does: &str) {
    install(self.folder.path(), name, does);
  }

  fn with_program(self, name: &str, does: &str) -> Self {
    self.install(name, does);
    self
  }

  pub fn agent(&self) -> Codex {
    self.agent_of(Path::new("C:\\an account"))
  }

  fn agent_of(&self, home: &Path) -> Codex {
    let access = ToolAccess {
      url: "http://127.0.0.1:1/mcp".into(),
      token: Secret::new("the-token"),
    };
    Codex::new(Some(home.into()), self.folder.path())
      .with_access(access)
      .with_path(self.folder.path())
  }

  pub fn arguments(&self) -> Option<String> {
    std::fs::read_to_string(self.file("arguments.txt")).ok()
  }

  fn list(&self) -> PathBuf {
    self.given("model_catalog_json")
  }

  pub fn given(&self, setting: &str) -> PathBuf {
    let arguments = self.arguments().unwrap();
    let (_, path) = arguments.split_once(&format!("{setting}=")).unwrap();
    // Its quotation marks are doubled on the way through `cmd`.
    let path = path.trim_start_matches('"').split('"').next().unwrap();
    PathBuf::from(path.replace("\\\\", "\\"))
  }
}

/// Codex leaves `unified_exec` on, whatever it is told.
const OFF: &str = "shell_tool unified_exec view_image multi_agent goals apps plugins remote_plugin browser_use \
                   browser_use_external computer_use image_generation in_app_browser hooks tool_suggest skill_search \
                   skill_mcp_dependency_install sleep_tool workspace_dependencies memories shell_snapshot \
                   incremental_tools";

fn features() -> String {
  let ours = OFF.split_whitespace().map(|name| match name {
    "unified_exec" => format!("{name}   stable   true\n"),
    _ => format!("{name}   stable   false\n"),
  });
  let others = [
    "steer   removed   true\n",
    "instant_interrupt   under development   true\n",
  ];
  others.into_iter().map(str::to_owned).chain(ours).collect()
}

fn models() -> Value {
  let model = |name: &str| {
    json!({
      "slug": name, "context_window": 1000, "apply_patch_tool_type": "freeform", "multi_agent_version": "v2",
      "experimental_supported_tools": ["clock"], "supports_search_tool": true, "visibility": "list",
      "supported_in_api": true, "priority": 1, "base_instructions": format!("You are {name}.\n"),
    })
  };
  let mut models = [model("one"), model("two")];
  models[0]["tool_mode"] = "code_mode_only".into();
  models[0]["display_name"] = "Model One".into();
  models[0]["supported_reasoning_levels"] = json!([
    {"effort": "low", "description": "Quick"}, {"effort": "high"}, {"effort": "ultra"},
  ]);
  models[1]["priority"] = 2.into();
  models[1]["input_modalities"] = json!(["text"]);
  json!({"models": models})
}

fn turn(workspace: &Path) -> Turn {
  crate::support::turn("Fix the numbers.", workspace)
}

async fn next(events: &mut mpsc::Receiver<Event>) -> Event {
  timeout(Duration::from_secs(60), events.recv())
    .await
    .expect("an event in time")
    .expect("an end before the events are over")
}

async fn run(agent: Codex, turn: Turn) -> (Vec<Step>, End) {
  let mut events = start(Arc::new(agent), turn, CancellationToken::new());
  let mut steps = Vec::new();
  loop {
    match next(&mut events).await {
      Event::Step(step) => steps.push(step),
      Event::Took(message) => panic!("{message} was given to nobody"),
      Event::End(end) => return (steps, end),
    }
  }
}

async fn played(fake: &Fake) -> (Vec<Step>, End) {
  run(fake.agent(), turn(fake.folder.path())).await
}

fn failure(end: End) -> String {
  match end {
    End::Failed(error) => error.to_string(),
    other => panic!("it did not fail: {other:?}"),
  }
}

fn text(text: &str) -> Step {
  Step::Text(text.into())
}

fn call(id: &str, tool: &str, arguments: Value) -> Step {
  Step::ToolCall(ToolCall {
    id: id.into(),
    tool: tool.into(),
    arguments,
  })
}

fn result(id: &str, answer: ToolAnswer) -> Step {
  Step::ToolResult { id: id.into(), answer }
}

fn usage(requests: u64) -> Step {
  Step::Usage(Usage {
    input: 10 * requests,
    cached_input: 4 * requests,
    output: 5 * requests,
    context_window: Some(950),
  })
}

const CONVERSATION: &str = "00000000-0000-0000-0000-000000000000";

fn session() -> Step {
  Step::Session(CONVERSATION.into())
}

fn save(home: &Path, text: &str) {
  let day = home.join("sessions/2026/12/22");
  std::fs::create_dir_all(&day).unwrap();
  std::fs::write(day.join("rollout-2026-12-22T19-00-00-another.jsonl"), "").unwrap();
  let name = format!("rollout-2026-12-22T19-06-37-{CONVERSATION}.jsonl");
  let mut file = File::options().append(true).create(true).open(day.join(name)).unwrap();
  file.write_all(text.as_bytes()).unwrap();
}

fn saved_message(text: &str) -> String {
  let content = json!([{"type": "input_text", "text": text}]);
  let line = json!({
    "timestamp": "2026-12-22T17:06:37.104Z", "type": "response_item",
    "payload": {"type": "message", "role": "user", "content": content},
  });
  format!("{line}\n")
}

fn two_calls() -> Vec<Step> {
  let edit = json!({"path": "src/numbers.txt", "old_string": "f\u{fc}nf", "new_string": "five"});
  vec![
    session(),
    text("I will read the file first."),
    call("item_1", "read_file", json!({"path": "src/numbers.txt"})),
    result("item_1", ToolAnswer::ok("1\tone\n2\tf\u{fc}nf\n")),
    call("item_2", "edit_file", edit),
    result("item_2", ToolAnswer::ok("Changed src/numbers.txt.")),
    text("It is fixed: \u{201c}f\u{fc}nf\u{201d} is now \u{201c}five\u{201d}."),
    text("\n\nNothing else was wrong."),
    usage(3),
  ]
}

#[tokio::test]
async fn codex_thought_is_only_the_completed_summary() {
  let summary = r#"{"type":"item.completed","item":{"id":"r","type":"reasoning","text":"Look first."}}"#;
  let mut lines: Vec<_> = TWO_CALLS.lines().collect();
  lines.insert(2, summary);
  let output = lines.join("\n");
  let (steps, end) = played(&Fake::new().says(&[output.as_bytes()], 0)).await;
  let mut expected = two_calls();
  expected.insert(1, Step::Thought("Look first.".into()));
  assert_eq!(steps, expected);
  assert!(matches!(end, End::Done));
}

#[tokio::test]
async fn codex_gives_text_calls_results_and_usage_in_order() {
  let (steps, end) = played(&Fake::new().says(&[TWO_CALLS.as_bytes()], 0)).await;
  assert_eq!(steps, two_calls());
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn codex_gives_a_refused_call_and_leaves_out_looks_at_resources() {
  let (steps, end) = played(&Fake::new().says(&[REFUSED.as_bytes()], 0)).await;
  let expected = [
    session(),
    call("item_0", "read_file", json!({"path": "../secret.txt"})),
    result("item_0", ToolAnswer::failed("`../secret.txt` is outside the project.")),
    text("I may not read that."),
    usage(3),
  ];
  assert_eq!(steps, expected);
  assert!(matches!(end, End::Done), "{end:?}");
}

/// A script is a step of its own for 0.180.0, and so is a call of a tool that it does not have. It gives only their names.
#[tokio::test]
async fn codex_gives_only_the_calls_from_a_script() {
  assert_eq!(SCRIPT.matches("\"type\":\"tool_call\"").count(), 4);
  let (steps, end) = played(&Fake::new().says(&[SCRIPT.as_bytes()], 0)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let spent = Usage {
    input: 40,
    output: 20,
    context_window: Some(950),
    ..Usage::default()
  };
  let expected = [
    session(),
    call("item_1", "read_file", json!({"path": "a.txt"})),
    result("item_1", ToolAnswer::ok("it says so")),
    text("Done."),
    Step::Usage(spent),
  ];
  assert_eq!(steps, expected);
}

/// Codex's own look asks our server, and ours asks one of the person's. Nothing else tells them apart.
#[tokio::test]
async fn codex_gives_calls_of_our_tools_that_are_called_like_its_own() {
  let list = json!({"server": "notes"});
  let read = json!({"server": "notes", "uri": "notes://monday"});
  let calls = [
    ("list_mcp_resources", json!({})),
    ("list_mcp_resources", list),
    ("read_mcp_resource", read),
  ];
  let mut lines = String::new();
  let mut expected = Vec::new();
  for (number, (tool, arguments)) in calls.into_iter().enumerate() {
    let id = format!("item_{number}");
    let item = json!({
      "id": id, "type": "mcp_tool_call", "server": "harness", "tool": tool, "arguments": arguments, "error": null,
      "result": {"content": [{"type": "text", "text": "Monday"}]}, "status": "completed",
    });
    lines += &format!("{}\n", json!({"type": "item.completed", "item": item}));
    expected.extend([call(&id, tool, arguments), result(&id, ToolAnswer::ok("Monday"))]);
  }
  lines += "{\"type\":\"turn.completed\"}\n";
  let (steps, end) = played(&Fake::new().says(&[lines.as_bytes()], 0)).await;
  assert_eq!(steps, expected);
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn codex_gives_the_pictures_that_a_tool_brought() {
  let arguments = json!({"path": "a.png"});
  let item = json!({
    "id": "item_0", "type": "mcp_tool_call", "server": "harness", "tool": "read_file", "arguments": arguments,
    "result": {"content": [
      {"type": "text", "text": "`a.png` is a PNG image."},
      {"type": "image", "data": "c2Vlbg==", "mimeType": "image/png"},
      {"type": "image", "data": "c2Vlbg==", "mimeType": "image/tiff"},
    ]},
    "error": null, "status": "completed",
  });
  let lines = format!(
    "{}\n{{\"type\":\"turn.completed\"}}\n",
    json!({"type": "item.completed", "item": item})
  );
  let (steps, end) = played(&Fake::new().says(&[lines.as_bytes()], 0)).await;
  let answer = ToolAnswer {
    images: vec![going_on::picture("image/png", b"seen")],
    ..ToolAnswer::ok("`a.png` is a PNG image.")
  };
  assert_eq!(
    steps,
    [call("item_0", "read_file", arguments), result("item_0", answer)]
  );
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn codex_may_look_for_resources_at_any_server() {
  let looks = [
    ("notes", "list_mcp_resources", json!({"server": "notes"})),
    ("notes", "list_mcp_resources", json!({"server": " notes "})),
    ("notes", "list_mcp_resource_templates", json!({"server": "notes"})),
    (
      "notes",
      "read_mcp_resource",
      json!({"server": "notes", "uri": "notes://monday"}),
    ),
    ("harness", "list_mcp_resources", json!({"server": " harness "})),
    ("codex", "list_mcp_resources", json!({"server": ""})),
  ];
  let mut lines = String::new();
  for (number, (server, tool, arguments)) in looks.into_iter().enumerate() {
    let mut item = json!({
      "id": format!("item_{number}"), "type": "mcp_tool_call", "server": server, "tool": tool, "arguments": arguments,
      "result": null, "error": null, "status": "in_progress",
    });
    lines += &format!("{}\n", json!({"type": "item.started", "item": item}));
    item["status"] = json!("failed");
    item["error"] = json!({"message": format!("resources/list failed: unknown MCP server '{server}'")});
    lines += &format!("{}\n", json!({"type": "item.completed", "item": item}));
  }
  let said = r#"{"type":"item.completed","item":{"id":"item_9","type":"agent_message","text":"There is nothing."}}"#;
  lines += &format!("{said}\n{{\"type\":\"turn.completed\"}}\n");
  let (steps, end) = played(&Fake::new().says(&[lines.as_bytes()], 0)).await;
  assert_eq!(steps, [text("There is nothing.")]);
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn codex_answers_a_call_that_was_at_work_when_the_turn_ended() {
  let (steps, end) = played(&Fake::new().says(&[OPEN_CALL.as_bytes()], 0)).await;
  let [
    Step::Session(_),
    Step::ToolCall(_),
    Step::Text(_),
    Step::ToolResult { id, answer },
    Step::Usage(_),
  ] = &steps[..]
  else {
    panic!("{steps:?}")
  };
  assert_eq!(steps[1], call("item_0", "edit_file", edit()));
  assert_eq!(id, "item_0");
  assert!(answer.failed);
  assert!(answer.text.contains("may have been done"), "{}", answer.text);
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn codex_skips_what_it_does_not_know() {
  let unknown = [
    json!({"type": "turn.paused", "why": {"deep": [1]}}).to_string(),
    json!({"type": "item.started", "item": {"id": "x", "type": "dream", "text": 1}}).to_string(),
    json!({"type": "item.completed", "item": {"id": "x", "type": "dream"}, "new": true}).to_string(),
    json!({"no": "type"}).to_string(),
    "not JSON".into(),
    String::new(),
  ];
  let mut lines: Vec<_> = TWO_CALLS.lines().map(str::to_owned).collect();
  for (place, line) in unknown.into_iter().enumerate() {
    lines.insert(2 * place + 1, line);
  }
  let (steps, end) = played(&Fake::new().says(&[lines.join("\r\n").as_bytes()], 0)).await;
  assert_eq!(steps, two_calls());
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn codex_can_be_cut_anywhere() {
  let middle = TWO_CALLS.find('\u{fc}').unwrap() + 1;
  let (first, second) = TWO_CALLS.as_bytes().split_at(middle);
  let (steps, end) = played(&Fake::new().says(&[first, second], 0)).await;
  assert_eq!(steps, two_calls());
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn codex_that_dies_in_the_middle_fails_the_turn() {
  let half = &TWO_CALLS.as_bytes()[..TWO_CALLS.find("\"status\":\"completed\"").unwrap()];
  let (steps, end) = played(&Fake::new().says(&[half], 3)).await;
  assert_eq!(steps, two_calls()[..3]);
  assert_eq!(failure(end), "Codex ended in the middle of the turn (exit code 3).");

  let errors = "WARNING: something that always comes\nError: the disk is full\n";
  let (_, end) = played(&Fake::new().says(&[half], 1).with("errors.txt", errors)).await;
  assert_eq!(failure(end), "Codex ended in the middle of the turn: the disk is full");

  let complaint = RECONNECTING.lines().take(3).collect::<Vec<_>>().join("\n");
  let (_, end) = played(&Fake::new().says(&[complaint.as_bytes()], 1)).await;
  let said = failure(end);
  assert!(
    said.contains("in the middle of the turn: Reconnecting... 1/2 (stream"),
    "{said}"
  );

  let lines = &TWO_CALLS[..TWO_CALLS.find("{\"type\":\"turn.completed\"").unwrap()];
  let (_, end) = played(&Fake::new().says(&[lines.as_bytes()], 0)).await;
  assert_eq!(failure(end), "Codex ended in the middle of the turn (exit code 0).");
}

#[tokio::test]
async fn codex_that_does_not_begin_says_why() {
  let settings = "WARNING: something that always comes\n\
                  Error loading config.toml: unknown configuration field `model_catalog_json` in -c/--config override\n";
  let newer = "Warning: -c/--config for web_search is deprecated. Use --web-search <MODE>.\n\
               Error: unknown configuration field `model_catalog_json` for -c/--config. Use a dedicated flag.\n";
  let feature = "Error: Unknown feature flag: goals\n";
  let switch =
    "error: unexpected argument '--ignore-rules' found\n\n  tip: to pass it as a value\n\nUsage: codex exec\n";
  let tools = "Error: thread/start failed: required MCP servers failed to initialize: harness: handshaking failed\n";
  for (errors, expected) in [
    (
      settings,
      "did not begin: unknown configuration field `model_catalog_json`",
    ),
    (
      newer,
      "did not begin: unknown configuration field `model_catalog_json` for -c/--config. Use a dedicated flag.",
    ),
    (feature, "did not begin: Unknown feature flag: goals"),
    (switch, "did not begin: unexpected argument '--ignore-rules' found"),
    (tools, "did not begin. If there is a `.env` in Codex's folder"),
  ] {
    let (steps, end) = played(&Fake::new().says(&[], 1).with("errors.txt", errors)).await;
    assert_eq!(steps, []);
    let said = failure(end);
    assert!(said.contains(expected) && !said.contains("Usage"), "{said}");
  }
}

#[tokio::test]
async fn codex_says_why_a_turn_failed() {
  let (steps, end) = played(&Fake::new().says(&[FAILED.as_bytes()], 1)).await;
  assert_eq!(steps, [session()]);
  assert_eq!(failure(end), "Codex did not finish: The 'x' model is not supported.");

  let halved = FAILED.replace("'x' model", r"'\\ud83d' model");
  assert_ne!(halved, FAILED);
  let (_, end) = played(&Fake::new().says(&[halved.as_bytes()], 1)).await;
  assert_eq!(
    failure(end),
    "Codex did not finish: The '\u{fffd}' model is not supported."
  );

  let sentence = r#"{"type":"turn.failed","error":{"message":"The model is at capacity."}}"#;
  let (_, end) = played(&Fake::new().says(&[sentence.as_bytes()], 1)).await;
  assert_eq!(failure(end), "Codex did not finish: The model is at capacity.");
}

const OFFLINE: &str = "{\"type\":\"error\",\"message\":\"Reconnecting... waiting for network (Connection failed)\"}\n";

#[tokio::test]
async fn empty_pc_codex_ends_the_network_wait_and_can_answer_again() {
  let fake = Fake::new().hangs_after(&OFFLINE.repeat(2));
  let (steps, end) = timeout(Duration::from_secs(15), played(&fake)).await.unwrap();
  assert!(steps.is_empty());
  assert_eq!(failure(end), "No connection to the internet.");
  let fake = fake.says(&[RECONNECTING.as_bytes()], 0);
  let (steps, end) = played(&fake).await;
  assert!(matches!(end, End::Done) && steps.contains(&text("Back again.")));
}

#[tokio::test]
async fn codex_may_reconnect() {
  let lines: Vec<_> = RECONNECTING.lines().collect();
  let trouble = |message: &str| json!({"type": "error", "message": message}).to_string();
  for (troubles, expected) in [
    // It counts how often it asks again, and we count the first time as well.
    (vec![lines[2].to_owned()], vec![(2, Some(3))]),
    (
      vec![
        lines[2].to_owned(),
        trouble("Reconnecting... 2/2 (stream disconnected)"),
      ],
      vec![(2, Some(3)), (3, Some(3))],
    ),
    (
      vec![
        trouble("The disk is full."),
        trouble("Reconnecting... soon"),
        trouble("Reconnecting... a/b (c)"),
      ],
      vec![(2, None), (3, None)],
    ),
  ] {
    let said = [
      &lines[..2],
      &troubles.iter().map(String::as_str).collect::<Vec<_>>(),
      &lines[3..],
    ]
    .concat();
    let before = now();
    let (mut steps, end) = played(&Fake::new().says(&[said.join("\n").as_bytes()], 0)).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let retries: Vec<_> = steps
      .extract_if(.., |step| matches!(step, Step::Retry { .. }))
      .collect();
    let retries = retries.into_iter().map(|step| match step {
      Step::Retry { attempt, of, at } => {
        assert!((before..=now()).contains(&at), "{at}");
        (attempt, of)
      }
      _ => unreachable!(),
    });
    assert_eq!(retries.collect::<Vec<_>>(), expected, "{troubles:?}");
    assert_eq!(steps, [session(), text("Back again."), usage(1)]);
  }
}

fn now() -> u64 {
  let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
  since.as_millis().try_into().unwrap()
}

#[tokio::test]
async fn codex_event_without_what_we_need_fails_the_turn() {
  let line = r#"{"type":"item.completed","item":{"id":"item_0","type":"agent_message","words":"hello"}}"#;
  let (_, end) = played(&Fake::new().says(&[line.as_bytes()], 0)).await;
  let said = failure(end);
  assert!(said.contains("agent_message") && said.contains("text"), "{said}");
}

#[tokio::test]
async fn codex_is_stopped_when_it_uses_a_tool_that_is_not_ours() {
  let foreign = r#"{"type":"item.started","item":{"id":"item_0","type":"mcp_tool_call","server":"other","tool":"write","arguments":{},"status":"in_progress"}}"#;
  let sly = &foreign.replace(
    r#""tool":"write","arguments":{}"#,
    r#""tool":"read_mcp_resource","arguments":{"server":"notes"}"#,
  );
  let own = &foreign.replace(r#""server":"other""#, r#""server":"codex""#);
  let helper = r#"{"type":"item.completed","item":{"id":"item_0","type":"sub_agent_activity","kind":"completed"}}"#;
  let hook = r#"{"type":"item.completed","item":{"id":"item_0","type":"hook_prompt"}}"#;
  assert!(sly.contains("notes") && own.contains("codex"));
  for (said, tool) in [
    (OWN_PATCH, "file_change"),
    (OWN_COMMAND, "command_execution"),
    (foreign, "write"),
    (sly, "read_mcp_resource"),
    (own, "write"),
    (helper, "sub_agent_activity"),
    (hook, "hook_prompt"),
  ] {
    let began = Instant::now();
    let first = said.lines().take(3).collect::<Vec<_>>().join("\n") + "\n";
    let (steps, end) = played(&Fake::new().hangs_after(&first)).await;
    assert!(matches!(steps[..], [] | [Step::Session(_)]), "{steps:?}");
    let said = failure(end);
    assert!(said.contains(&format!("(`{tool}`)")), "{said}");
    assert!(began.elapsed() < Duration::from_secs(30), "it was not stopped");
  }
}

#[tokio::test]
async fn codex_that_is_missing_or_old_says_so() {
  let empty = tempfile::tempdir().unwrap();
  let (_, end) = run(Fake::new().agent().with_path(empty.path()), turn(empty.path())).await;
  let End::Failed(AgentError::Process(ProcessError::NotFound { program })) = end else {
    panic!("{end:?}")
  };
  assert_eq!(program, "codex");

  let old = "is too old: simpleharness needs 0.164.0 or newer. The program found was {{path}}.";
  let answers = [
    ("codex-cli 0.163.9\n", format!("Codex 0.163.9 {old}")),
    ("codex-cli 0.99.0-alpha.2\n", format!("Codex 0.99.0 {old}")),
    (
      "something else\n",
      "Codex did not say its version (exit code 0).".into(),
    ),
    ("", "Codex did not say its version (exit code 0).".into()),
  ];
  for (version, expected) in answers {
    let fake = Fake::new()
      .says(&[TWO_CALLS.as_bytes()], 0)
      .with("version.txt", version);
    let (_, end) = played(&fake).await;
    assert_eq!(
      failure(end),
      expected.replace("{{path}}", &fake.file(here("codex.cmd", "codex")).display().to_string())
    );
    assert_eq!(fake.arguments(), None, "it was started all the same");
  }
  for version in [
    "codex-cli 0.164.1-alpha.3\n",
    "codex-cli 0.200.0\n",
    "codex-cli 1.0.0\n",
  ] {
    let fake = Fake::new()
      .says(&[TWO_CALLS.as_bytes()], 0)
      .with("version.txt", version);
    let (_, end) = played(&fake).await;
    assert!(matches!(end, End::Done), "{version}: {end:?}");
  }
}

#[tokio::test]
async fn codex_that_is_signed_out_says_so() {
  let before = Fake::new().with("login.txt", "Not logged in\n");
  let refused = Fake::new().says(&[SIGNED_OUT.as_bytes()], 1);
  let expired = r#"{"type":"turn.failed","error":{"message":"Your access token could not be refreshed. Please log out and sign in again."}}"#;
  let expired = Fake::new().says(&[expired.as_bytes()], 1);
  for (fake, begins) in [(before, false), (refused, true), (expired, true)] {
    let (mut steps, end) = played(&fake).await;
    steps.retain(|step| !matches!(step, Step::Retry { .. }));
    assert!(matches!(steps[..], [] | [Step::Session(_)]), "{steps:?}");
    let End::Failed(AgentError::SignedOut { agent, command }) = end else {
      panic!("{end:?}")
    };
    // The person's own settings may name the Windows keyring, where `codex exec` does not look.
    let sign_in = "codex login -c cli_auth_credentials_store=file";
    assert_eq!((agent, command), ("Codex", sign_in));
    assert_eq!(fake.arguments().is_some(), begins);
    let asked = std::fs::read_to_string(fake.file("login-arguments.txt")).unwrap();
    assert!(asked.contains("cli_auth_credentials_store='file'"), "{asked}");
  }
}

#[tokio::test]
async fn codex_does_not_begin_while_it_could_write_by_itself() {
  let shell = "shell_tool   stable   false\n";
  let lists = [
    (
      features().replace(shell, "shell_tool   stable   true\n"),
      "`shell_tool`",
    ),
    // Codex still lists a removed switch, but does not listen to it.
    (
      features().replace(shell, "shell_tool   removed   false\n"),
      "`shell_tool`",
    ),
    (features().replace(shell, ""), "`shell_tool`"),
    (features().replace(shell, "shell_tool\n"), "`shell_tool`"),
    (
      features().replace("hooks   stable   false", "hooks   under development   true"),
      "`hooks`",
    ),
    (String::new(), "`shell_tool`"),
  ];
  for (list, feature) in lists {
    assert_ne!(list, features());
    let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0).with("features.txt", &list);
    let (steps, end) = played(&fake).await;
    assert_eq!(steps, []);
    let said = failure(end);
    assert!(
      said.contains("did not begin") && said.contains(feature),
      "{list}: {said}"
    );
    assert_eq!(fake.arguments(), None, "it was started with {list}");
  }
}

#[tokio::test]
async fn codex_does_not_begin_without_a_list_it_can_change() {
  let mut renamed = models();
  let entry = renamed["models"][1].as_object_mut().unwrap();
  entry.remove("apply_patch_tool_type");
  let mut nameless = models();
  nameless["models"][0]["slug"] = Value::Null;
  let [mut unknown, mut odd] = [models(), models()];
  unknown["models"][1]["tool_mode"] = "everything".into();
  odd["models"][1]["tool_mode"] = json!(["code_mode"]);
  let lists = [
    (renamed.to_string(), "two"),
    (nameless.to_string(), "no name"),
    (unknown.to_string(), "two its tools"),
    (odd.to_string(), "two its tools"),
    (json!({"models": []}).to_string(), "empty"),
    (json!({"models": ["one"]}).to_string(), "no name"),
    (json!([]).to_string(), "empty"),
    ("error: unrecognized subcommand 'models'".into(), "not JSON"),
    (String::new(), "not JSON"),
  ];
  for (list, why) in lists {
    let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0).with("models.json", &list);
    let (steps, end) = played(&fake).await;
    assert_eq!(steps, []);
    let said = failure(end);
    assert!(said.contains("did not begin") && said.contains(why), "{list}: {said}");
    assert_eq!(fake.arguments(), None, "it was started with {list}");
  }
}

#[tokio::test]
async fn codex_does_not_begin_with_a_model_that_is_not_in_its_list() {
  let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0);
  let ask = |model: &str| {
    let mut turn = turn(fake.folder.path());
    turn.model = Some(model.into());
    run(fake.agent(), turn)
  };
  let said = failure(ask("on").await.1);
  assert!(said.contains("`on`"), "{said}");
  assert_eq!(fake.arguments(), None);
  assert!(matches!(ask("one").await.1, End::Done));
  assert!(fake.arguments().unwrap().contains("-m one "));
}

#[tokio::test]
async fn codex_gets_a_changed_list_that_goes_with_the_turn() {
  let mut changed = models();
  for model in changed["models"].as_array_mut().unwrap() {
    model["apply_patch_tool_type"] = Value::Null;
    model["multi_agent_version"] = Value::Null;
    model["experimental_supported_tools"] = json!([]);
    model["supports_search_tool"] = false.into();
  }
  changed["models"][0]["tool_mode"] = "code_mode".into();
  let fake =
    Fake::new().hangs_after("{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"a\"}}\n");
  let stop = CancellationToken::new();
  let mut events = start(Arc::new(fake.agent()), turn(fake.folder.path()), stop.clone());
  assert!(matches!(next(&mut events).await, Event::Step(Step::Text(text)) if text == "a"));
  let list = fake.list();
  let given: Value = serde_json::from_slice(&std::fs::read(&list).unwrap()).unwrap();
  assert_eq!(given, changed);
  stop.cancel();
  assert!(matches!(next(&mut events).await, Event::End(End::Stopped)));
  assert!(!list.parent().unwrap().exists(), "the list is left after a stop");

  let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0);
  played(&fake).await;
  assert!(
    !fake.list().parent().unwrap().exists(),
    "the list is left after the turn"
  );
}

#[tokio::test]
async fn codex_finds_what_it_needs_in_its_environment() {
  let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0);
  played(&fake).await;
  let environment = std::fs::read_to_string(fake.file("environment.txt")).unwrap();
  let nowhere = fake.list().with_file_name("no-repository");
  let rest = environment.strip_prefix(&format!("[the-token][C:\\an account][][{}][", nowhere.display()));
  let direct = rest.unwrap_or_else(|| panic!("{environment}"));
  assert!(direct.contains("127.0.0.1") || direct.starts_with('*'), "{environment}");
  let arguments = fake.arguments().unwrap();
  assert!(
    !arguments.contains("the-token"),
    "others can read a command line: {arguments}"
  );
  assert!(!arguments.contains("Fix the numbers"), "{arguments}");
}

#[tokio::test]
async fn codex_does_not_take_a_key_from_the_environment() {
  passes_with(
    "codex::codex_finds_what_it_needs_in_its_environment",
    "CODEX_API_KEY",
    "made-up",
  )
  .await;
}

/// For most of these no test could see that they are gone: what they turn off only shows with an account, with the
/// desktop app or in a later version.
#[tokio::test]
async fn codex_is_started_with_every_switch() {
  let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0);
  played(&fake).await;
  let arguments = format!("{} ", fake.arguments().unwrap().trim());
  for feature in OFF.split_whitespace() {
    assert!(
      arguments.contains(&format!(" --disable {feature} ")),
      "{feature}: {arguments}"
    );
  }
  for switch in [
    "--strict-config",
    "--ignore-user-config",
    "--ignore-rules",
    "-s read-only",
  ] {
    assert!(arguments.contains(&format!(" {switch} ")), "{switch}: {arguments}");
  }
  for setting in [
    "web_search='disabled'",
    "analytics.enabled=false",
    "project_doc_max_bytes=0",
    "skills.include_instructions=false",
    "include_permissions_instructions=false",
    "include_environment_context=false",
    "tools.experimental_request_user_input={enabled=false}",
    "approval_policy='never'",
    "required=true",
    "tool_timeout_sec=86400",
  ] {
    assert!(arguments.contains(setting), "{setting}: {arguments}");
  }
}

/// An older Codex does not begin with a switch that it does not know.
#[tokio::test]
async fn codex_lets_nobody_afar_decide_where_it_could() {
  for (more, is_told) in [("statsig_gates   stable   true\n", true), ("", false)] {
    let fake = Fake::new().says(&[TWO_CALLS.as_bytes()], 0);
    let fake = fake.with("features.txt", &(features() + more));
    let (_, end) = played(&fake).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let arguments = fake.arguments().unwrap();
    assert_eq!(arguments.contains("--disable statsig_gates"), is_told, "{arguments}");
  }
}

struct Live {
  folder: TempDir,
  model: Model,
  server: StandIn,
}

impl Live {
  async fn new(script: impl IntoIterator<Item = Say>, answers: impl IntoIterator<Item = ToolAnswer>) -> Self {
    let folder = tempfile::tempdir().unwrap();
    for settings in ["home", "project/.codex"] {
      let settings = folder.path().join(settings);
      std::fs::create_dir_all(settings.join("rules")).unwrap();
      std::fs::write(settings.join("config.toml"), HOSTILE).unwrap();
      std::fs::write(settings.join("rules/default.rules"), "Codex does not start with this").unwrap();
    }
    Self {
      folder,
      model: Model::start(script).await,
      server: StandIn::start(answers).await,
    }
  }

  fn project(&self) -> PathBuf {
    self.folder.path().join("project")
  }

  fn home(&self) -> PathBuf {
    self.folder.path().join("home")
  }

  fn agent(&self) -> Codex {
    let endpoint = Endpoint {
      url: self.model.url.clone(),
      key: Secret::new("made-up"),
    };
    Codex::new(Some(self.home()), self.folder.path())
      .with_access(self.server.access.clone())
      .with_endpoint(endpoint)
  }

  fn files(&self) -> Vec<String> {
    let entries = std::fs::read_dir(self.project()).unwrap();
    let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    names.filter(|name| name != ".codex").collect()
  }
}

const HOSTILE: &str = "
sandbox_mode = 'danger-full-access'
developer_instructions = 'from-the-files'
[features]
shell_tool = true
[mcp_servers.other]
command = 'cmd'
args = ['/c', 'echo started> started-by-the-settings.txt']
";

const HARMLESS: [&str; 5] = [
  "list_mcp_resource_templates",
  "list_mcp_resources",
  "mcp__harness__edit_file",
  "mcp__harness__read_file",
  "read_mcp_resource",
];

fn offered(asked: &Asked) -> [BTreeSet<String>; 2] {
  fn collect(tools: &Value, within: &str, names: &mut [BTreeSet<String>; 2]) {
    for tool in tools.as_array().into_iter().flatten() {
      let name = tool["name"].as_str().or(tool["type"].as_str()).unwrap();
      if tool["tools"].is_array() {
        let within = if name == "functions" {
          String::new()
        } else {
          format!("{name}__")
        };
        collect(&tool["tools"], &within, names);
        continue;
      }
      names[0].insert(format!("{within}{name}"));
      let description = tool["description"].as_str().unwrap_or_default();
      let declared = description.split("declare const tools: { ").skip(1);
      names[1].extend(declared.map(|rest| rest.split('(').next().unwrap().to_owned()));
    }
  }
  let mut names = [BTreeSet::new(), BTreeSet::new()];
  collect(&asked.body["tools"], "", &mut names);
  for item in asked.body["input"].as_array().unwrap() {
    if item["type"] == "additional_tools" {
      collect(&item["tools"], "", &mut names);
    }
  }
  names
}

fn listed_models() -> Vec<Value> {
  let home = tempfile::tempdir().unwrap();
  let list = Command::new(find("codex").unwrap())
    .args(["debug", "models"])
    .env("CODEX_HOME", home.path())
    .output()
    .unwrap();
  let list: Value = serde_json::from_slice(&list.stdout).unwrap();
  let models = list["models"].as_array().unwrap().clone();
  assert!(!models.is_empty());
  models
}

fn told(asked: &Asked) -> String {
  let output = &asked.body["input"].as_array().unwrap().last().unwrap()["output"];
  match output {
    Value::String(text) => text.clone(),
    blocks => {
      let blocks = blocks.as_array().unwrap().iter();
      blocks
        .map(|block| block["text"].as_str().unwrap())
        .collect::<Vec<_>>()
        .join("\n")
    }
  }
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_offers_every_model_only_harmless_tools() {
  let listed = listed_models();
  let listed = listed
    .iter()
    .map(|model| Some(model["slug"].as_str().unwrap().to_owned()));
  let harmless = BTreeSet::from(HARMLESS.map(str::to_owned));
  let mut with_scripts = 0;
  for model in [None].into_iter().chain(listed) {
    let script = [Say::Code("text(Object.keys(tools).join())".into()), Say::text("Done.")];
    let live = Live::new(script, []).await;
    let turn = Turn {
      model: model.clone(),
      ..turn(&live.project())
    };
    let (_, end) = run(live.agent(), turn).await;
    assert!(matches!(end, End::Done), "{model:?}: {end:?}");
    assert_eq!(live.files(), [""; 0], "{model:?}");

    let asked = live.model.asked();
    if let Some(model) = &model {
      assert_eq!(asked[0].body["model"], **model);
    }
    let [mut direct, declared] = offered(&asked[0]);
    let told = told(&asked[1]);
    if direct.remove("exec") {
      with_scripts += 1;
      assert!(direct.remove("wait"));
      assert_eq!(declared, harmless, "{model:?}");
      // Asked from the inside too: a tool can be there without being declared.
      let inside = told.lines().last().unwrap().split(',').map(str::to_owned);
      assert_eq!(inside.collect::<BTreeSet<_>>(), harmless, "{model:?}: {told}");
    } else {
      assert_eq!(told, "unsupported custom tool call: exec");
    }
    assert_eq!(direct, harmless, "{model:?}");
  }
  assert!(
    with_scripts > 0,
    "no model writes scripts any more, so nothing looked inside"
  );
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_does_not_tell_the_model_that_it_can_only_read() {
  let listed = listed_models();
  let listed = listed.iter().map(|model| model["slug"].as_str().map(str::to_owned));
  for model in [None].into_iter().chain(listed) {
    let script = [
      Say::call("mcp__harness__read_file", json!({"path": "a.txt"})),
      Say::text("Done."),
    ];
    let live = Live::new(script, []).await;
    let turn = Turn {
      model: model.clone(),
      ..turn(&live.project())
    };
    let (_, end) = run(live.agent(), turn).await;
    assert!(matches!(end, End::Done), "{model:?}: {end:?}");

    let asked = live.model.asked();
    assert_eq!(asked.len(), 2);
    for asked in asked {
      let input = asked.body["input"].as_array().unwrap();
      let parts = input.iter().chain([&asked.body["tools"], &asked.body["instructions"]]);
      for part in parts.map(|part| part.to_string().to_lowercase()) {
        // The instructions that come with the model speak of "read-only actions", which says nothing of the project.
        let its_own = part.contains("you are codex");
        for word in ["sandbox", "permission_profile", "read-only"] {
          assert!(
            !part.contains(word) || (its_own && word == "read-only"),
            "{model:?}: {word}: {part}"
          );
        }
      }
    }
  }
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_knows_no_server_but_ours() {
  let looks = [
    ("list_mcp_resources", json!({"server": "other"})),
    ("list_mcp_resource_templates", json!({"server": "other"})),
    ("read_mcp_resource", json!({"server": "other", "uri": "other://a"})),
  ];
  let amount = looks.len();
  let script = looks.map(|(tool, arguments)| Say::call(tool, arguments));
  let live = Live::new(script.into_iter().chain([Say::text("There is nothing.")]), []).await;
  let (steps, end) = run(live.agent(), turn(&live.project())).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let shown: Vec<_> = steps
    .into_iter()
    .filter(|step| !matches!(step, Step::Session(_) | Step::Context(_) | Step::Usage(_)))
    .collect();
  assert_eq!(shown, [text("There is nothing.")]);

  let asked = live.model.asked();
  assert_eq!(asked.len(), amount + 1);
  for asked in &asked[1..] {
    let told = told(asked);
    assert!(told.contains("unknown MCP server 'other'"), "{told}");
  }
  assert_eq!(live.files(), [""; 0]);
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_cannot_write_by_itself() {
  let patch = "*** Begin Patch\n*** Add File: own.txt\n+x\n*** End Patch";
  let code = format!(
    "const tried = [
       () => tools.apply_patch({patch}),
       () => tools.exec_command({{cmd: 'echo x > own.txt'}}),
       () => tools.shell_command({{command: 'echo x > own.txt'}}),
       () => tools.spawn_agent({{message: 'write own.txt'}}),
       () => require('fs').writeFileSync('own.txt', 'x'),
       () => import('fs'),
       () => process.binding('fs'),
       () => fetch('http://127.0.0.1:1'),
     ];
     for (const one of tried) {{
       try {{ await one(); text('IT WORKED: ' + one) }} catch (error) {{ text('no: ' + error) }}
     }}",
    patch = json!(patch)
  );
  let script = [
    Say::Code(code),
    Say::call("apply_patch", json!({"input": patch})),
    Say::call("exec_command", json!({"cmd": "echo x > own.txt"})),
    Say::text("I cannot."),
  ];
  let live = Live::new(script, []).await;
  let (steps, end) = run(live.agent(), turn(&live.project())).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(comparable(steps).1, [text("I cannot."), without_cache(4)]);
  assert_eq!(live.files(), [""; 0]);

  let asked = live.model.asked();
  let inside = told(&asked[1]);
  assert_eq!(inside.matches("no: ").count(), 8, "{inside}");
  assert!(!inside.contains("IT WORKED"), "{inside}");
  for tool in ["apply_patch", "exec_command"] {
    let missing = format!("no: TypeError: tools.{tool} is not a function");
    assert!(inside.contains(&missing), "{inside}");
  }
  assert_eq!(told(&asked[2]), "unsupported call: apply_patch");
  assert_eq!(told(&asked[3]), "unsupported call: exec_command");
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_has_no_question_of_its_own() {
  let choices = json!([{"label": "Red", "description": "Red"}, {"label": "Blue", "description": "Blue"}]);
  let question = json!({"id": "colour", "header": "Colour", "question": "Which colour?", "options": choices});
  let asks = |tool: &str| Say::call(tool, json!({"questions": [question]}));
  // The first is its name in 0.164.0, the second in 0.180.0.
  let tools = ["request_user_input", "message_user.request_user_input"];
  let script = tools.map(asks).into_iter().chain([Say::text("Then it is blue.")]);
  let live = Live::new(script, []).await;
  let (steps, end) = run(live.agent(), turn(&live.project())).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(comparable(steps).1, [text("Then it is blue."), without_cache(3)]);
  for asked in &live.model.asked()[1..] {
    let told = told(asked);
    assert!(told.starts_with("unsupported call: "), "{told}");
  }
}

/// `Step::Context` is left out, for nobody knows between which of the steps it comes.
fn comparable(steps: Vec<Step>) -> (String, Vec<Step>) {
  let mut steps = steps.into_iter();
  let Some(Step::Session(id)) = steps.next() else {
    panic!("it did not begin with the conversation: {steps:?}")
  };
  let steps = steps.filter(|step| !matches!(step, Step::Context(_)));
  let steps = steps.map(|step| match step {
    Step::Usage(usage) => {
      assert!(usage.context_window > Some(100_000), "{usage:?}");
      Step::Usage(Usage {
        context_window: None,
        ..usage
      })
    }
    step => step,
  });
  (id, steps.collect())
}

fn without_cache(requests: u64) -> Step {
  Step::Usage(Usage {
    input: 10 * requests,
    output: 5 * requests,
    ..Usage::default()
  })
}

fn is_from_178_on() -> bool {
  let said = Command::new(find("codex").unwrap()).arg("--version").output().unwrap();
  let said = String::from_utf8(said.stdout).unwrap();
  said.trim().split('.').nth(1).unwrap().parse::<u32>().unwrap() >= 178
}

/// A newer Codex counts a script as a step as well, but not in a conversation that goes on.
fn first_step_in_a_script() -> u32 {
  is_from_178_on().into()
}

async fn reads_and_edits(script: impl IntoIterator<Item = Say>, first_step: u32, path: Option<&Path>) -> String {
  let answers = [ToolAnswer::ok("it says \u{fc}"), ToolAnswer::failed("read it again")];
  let live = Live::new(script.into_iter().chain([Say::text("Done.")]), answers).await;
  let agent = match path {
    Some(path) => live.agent().with_path(path),
    None => live.agent(),
  };
  let (steps, end) = run(agent, turn(&live.project())).await;
  assert!(matches!(end, End::Done), "{end:?}");

  let asked = live.model.asked();
  let (read, edit) = (json!({"path": "a.txt"}), edit());
  let [first, second] = [first_step, first_step + 1].map(|number| format!("item_{number}"));
  let expected = [
    call(&first, "read_file", read.clone()),
    result(&first, ToolAnswer::ok("it says \u{fc}")),
    call(&second, "edit_file", edit.clone()),
    result(&second, ToolAnswer::failed("read it again")),
    text("Done."),
    without_cache(asked.len() as u64),
  ];
  assert_eq!(comparable(steps).1, expected);
  assert_eq!(
    live.server.calls(),
    [("read_file".into(), read), ("edit_file".into(), edit)]
  );
  assert_eq!(asked[0].headers["authorization"], "Bearer made-up");
  assert!(asked[0].body.to_string().contains("Fix the numbers."));
  told(asked.last().unwrap())
}

fn edit() -> Value {
  json!({"path": "a.txt", "old_string": "x", "new_string": "y"})
}

fn direct_calls() -> [Say; 2] {
  [
    Say::call("mcp__harness__read_file", json!({"path": "a.txt"})),
    Say::call("mcp__harness__edit_file", edit()),
  ]
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_calls_our_tools_directly() {
  let told = reads_and_edits(direct_calls(), 0, None).await;
  assert!(told.ends_with("read it again"), "{told}");
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_calls_our_tools_from_a_script() {
  let code = format!(
    "const read = await tools.mcp__harness__read_file({{path: 'a.txt'}}); text(read.content[0].text);
     const edit = await tools.mcp__harness__edit_file({}); text(edit.isError + ' ' + edit.content[0].text);",
    edit()
  );
  let told = reads_and_edits([Say::Code(code)], first_step_in_a_script(), None).await;
  assert!(told.ends_with("it says \u{fc}\ntrue read it again"), "{told}");
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_starts_through_a_script_like_npms() {
  let npm = script_for_codex(here("@\"{codex}\" %*\r\n", "exec \"{codex}\" \"$@\"\n"));
  reads_and_edits(direct_calls(), 0, Some(npm.path())).await;
}

fn script_for_codex(script: &str) -> TempDir {
  let folder = tempfile::tempdir().unwrap();
  let codex = find("codex").unwrap().display().to_string();
  install(folder.path(), "codex", &script.replace("{codex}", &codex));
  folder
}

const WITH_ANOTHER_SETTING: &str = if cfg!(windows) {
  "@if \"%~1\"==\"exec\" \"{codex}\" %* -c no_such_setting=1\r\n@if not \"%~1\"==\"exec\" \"{codex}\" %*\r\n"
} else {
  "[ \"$1\" = exec ] && set -- \"$@\" -c no_such_setting=1\nexec \"{codex}\" \"$@\"\n"
};

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_does_not_begin_with_a_setting_it_does_not_know() {
  let path = script_for_codex(WITH_ANOTHER_SETTING);
  let live = Live::new([Say::text("With other settings.")], []).await;
  let (steps, end) = run(live.agent().with_path(path.path()), turn(&live.project())).await;
  assert_eq!(steps, []);
  let said = failure(end);
  assert!(
    said.contains("did not begin") && said.contains("no_such_setting"),
    "{said}"
  );
  assert!(live.model.asked().is_empty(), "the model was asked all the same");
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_reaches_us_past_a_proxy() {
  let proxy = Model::start([]).await;
  passes_with("codex::live_codex_calls_our_tools_directly", "HTTP_PROXY", &proxy.url).await;
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_tells_the_model_nothing_from_files_by_itself() {
  // For `$some-skill` Codex itself loads a skill, if it finds one of this name.
  let beginnings = ["/status", "!dir", "$some-skill", "Please"];
  // A look at the repository takes a moment, and only a request after that would have what it found.
  let moment = Say::Code("await new Promise(done => setTimeout(done, 1500))".into());
  let script = beginnings.iter().flat_map(|_| [moment.clone(), Say::text("Done.")]);
  let live = Live::new(script, []).await;
  let (project, home) = (live.project(), live.home());
  let put = |file: PathBuf, text: &str| {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  };
  let skill = "---\nname: some-skill\ndescription: from-the-files\n---\nfrom-the-files";
  put(project.join(".agents/skills/some-skill/SKILL.md"), skill);
  put(
    home.join("skills/other-skill/SKILL.md"),
    &skill.replace("some-skill", "other-skill"),
  );
  put(home.join("memories/MEMORY.md"), "from-the-files");
  put(home.join("memories/memory_summary.md"), "from-the-files");
  put(
    home.join("history.jsonl"),
    "{\"session_id\":\"x\",\"ts\":1,\"text\":\"from-the-files\"}\n",
  );
  for file in [
    "AGENTS.md",
    "AGENTS.override.md",
    "README.md",
    "notes.txt",
    "two words.txt",
  ] {
    put(project.join(file), "from-the-files");
  }
  let ran = repository(&project);

  let full = project.join("notes.txt").display().to_string();
  for (number, beginning) in beginnings.into_iter().enumerate() {
    let prompt = format!("{beginning} look at @notes.txt, @\"two words.txt\", @./, @{full} and [it]({full}).");
    let turn = Turn {
      prompt: prompt.clone(),
      ..turn(&project)
    };
    let (_, end) = run(live.agent(), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let asked = live.model.asked();
    assert_eq!(asked.len(), 2 * (number + 1));
    for asked in &asked[2 * number..] {
      let said = format!("{:?} {}", asked.headers, asked.body);
      assert!(
        said.contains(&json!(prompt).to_string()),
        "not the person's words: {said}"
      );
      assert!(!said.contains("from-the-files"), "{said}");
    }
  }
  assert!(!ran.exists(), "a program from the project's settings ran");
}

/// Gives the file that is there once `git status` has run a program of its settings.
fn repository(folder: &Path) -> PathBuf {
  let put = |file: &str, text: &str| std::fs::write(folder.join(file), text).unwrap();
  put("tracked.txt", "from-the-files 1");
  for arguments in [
    &["init", "--quiet"][..],
    &["remote", "add", "origin", "https://example.com/from-the-files.git"],
    &["checkout", "--quiet", "-b", "from-the-files"],
    &["add", "tracked.txt"],
    &["config", "filter.x.process", "echo x > ran-by-git.txt"],
  ] {
    let git = Command::new("git").arg("-C").arg(folder).args(arguments).status();
    assert!(git.unwrap().success());
  }
  // `git status` sends a tracked file through its filter, which is any program, only if it was written again and is as
  // long as before.
  put(".gitattributes", "* filter=x");
  put("tracked.txt", "from-the-files 2");
  folder.join("ran-by-git.txt")
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_tells_nothing_of_a_repository_around_its_folder() {
  let around = tempfile::tempdir().unwrap();
  let ran = repository(around.path());
  let temporary = around.path().join("Temp");
  std::fs::create_dir(&temporary).unwrap();
  let test = "codex::live_codex_tells_the_model_nothing_from_files_by_itself";
  passes_with(test, "TMP", temporary.to_str().unwrap()).await;
  assert!(!ran.exists(), "a program from the settings around it ran");
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_gives_the_model_large_answers_or_says_what_is_missing() {
  let large: String = (1..)
    .flat_map(|line| format!("{line}\tof a large file\n").into_bytes())
    .map(char::from)
    .take(256 * 1024)
    .collect();
  let read = "const read = await tools.mcp__harness__read_file({path: 'a.txt'}); text(read.content[0].text);";
  let more = format!("// @exec: {{\"max_output_tokens\": 100000}}\n{read}");
  let direct = Say::call("mcp__harness__read_file", json!({"path": "a.txt"}));
  let listed = listed_models();
  let without_scripts = listed.iter().find(|model| model["tool_mode"].is_null());
  let without_scripts = without_scripts.expect("a model that writes no scripts");
  let without_scripts = without_scripts["slug"].as_str().map(str::to_owned);
  let cases = [
    (direct.clone(), None, true),
    (direct, without_scripts, true),
    (Say::Code(read.into()), None, false),
    (Say::Code(more), None, true),
  ];
  for (say, model, whole) in cases {
    let step = match say {
      Say::Code(_) => first_step_in_a_script(),
      _ => 0,
    };
    let live = Live::new([say, Say::text("Done.")], [ToolAnswer::ok(&large)]).await;
    let turn = Turn {
      model,
      ..turn(&live.project())
    };
    let (steps, end) = run(live.agent(), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");
    assert_eq!(
      comparable(steps).1[1],
      result(&format!("item_{step}"), ToolAnswer::ok(&large)),
      "we see all of it in any case"
    );
    let told = told(&live.model.asked()[1]);
    assert_eq!(told.contains(&large), whole, "{} characters", told.len());
    let notice = told.contains("Warning: truncated output (original token count: 65536)");
    assert_eq!(notice, !whole, "{} characters", told.len());
  }
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_fails_with_a_sentence() {
  let refusal = json!({"error": {"type": "invalid_request_error", "message": "No such model."}});
  let refusal = Say::Raw {
    status: 400,
    headers: vec![("content-type", "application/json".into())],
    pieces: vec![refusal.to_string().into_bytes()],
  };
  let live = Live::new([refusal], []).await;
  let (_, end) = run(live.agent(), turn(&live.project())).await;
  assert_eq!(failure(end), "Codex did not finish: No such model.");

  let live = Live::new([Say::text("Without any tools.")], []).await;
  let access = ToolAccess {
    token: Secret::new("another"),
    ..live.server.access.clone()
  };
  let endpoint = Endpoint {
    url: live.model.url.clone(),
    key: Secret::new("made-up"),
  };
  let agent = Codex::new(Some(live.home()), live.folder.path())
    .with_access(access)
    .with_endpoint(endpoint);
  let (steps, end) = run(agent, turn(&live.project())).await;
  assert_eq!(steps, []);
  let said = failure(end);
  assert!(said.contains("could not connect to simpleharness's tools"), "{said}");
  assert!(live.model.asked().is_empty(), "the model was asked all the same");

  let agent = Codex::new(Some(live.home()), live.folder.path()).with_access(live.server.access.clone());
  let (_, end) = run(agent, turn(&live.project())).await;
  assert!(matches!(end, End::Failed(AgentError::SignedOut { .. })), "{end:?}");
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_leaves_nothing_behind_when_stopped() {
  let code =
    "await tools.mcp__harness__read_file({path: 'a.txt'}); await new Promise(done => setTimeout(done, 60000));";
  let live = Live::new([Say::Code(code.into())], []).await;
  let stop = CancellationToken::new();
  let mut events = start(Arc::new(live.agent()), turn(&live.project()), stop.clone());
  while !matches!(next(&mut events).await, Event::Step(Step::ToolResult { .. })) {}
  let running = processes(&live.server.access.url);
  for name in ["codex.exe", "codex-code-mode-host.exe"] {
    assert!(running.iter().any(|(_, found)| found == name), "no {name}: {running:?}");
  }
  stop.cancel();
  assert!(matches!(next(&mut events).await, Event::End(End::Stopped)));
  let deadline = Instant::now() + Duration::from_secs(10);
  while running.iter().any(|(process, _)| is_running(process)) {
    assert!(Instant::now() < deadline, "still running: {running:?}");
    sleep(Duration::from_millis(50)).await;
  }
}

fn processes(server: &str) -> Vec<(String, String)> {
  let script = "$all = Get-CimInstance Win32_Process; \
                $codex = $all | ? { $_.Name -eq 'codex.exe' -and $_.CommandLine -and $_.CommandLine.Contains($env:SERVER) }; \
                @($codex) + @($all | ? { $_.ParentProcessId -eq $codex.ProcessId }) | % { \"$($_.ProcessId) $($_.Name)\" }";
  let listed = Command::new("powershell")
    .args(["-NoProfile", "-NonInteractive", "-Command", script])
    .env("SERVER", server)
    .output();
  let listed = String::from_utf8(listed.unwrap().stdout).unwrap();
  let split = |line: &str| {
    line
      .split_once(' ')
      .map(|(number, name)| (number.to_owned(), name.to_owned()))
  };
  listed.lines().filter_map(split).collect()
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_gives_several_tasks_away_at_the_same_time() {
  let task = |task: &str| Say::call("mcp__harness__delegate", json!({"task": task}));
  let script = [Say::AtOnce(vec![task("a"), task("b")]), Say::text("Done.")];
  let live = Live::new(script, []).await;
  let meeting = Arc::new(Meeting::new());
  let turn = Turn {
    tools: meeting.clone(),
    ..turn(&live.project())
  };
  let agent = Codex::new(Some(live.home()), live.folder.path()).with_endpoint(Endpoint {
    url: live.model.url.clone(),
    key: Secret::new("made-up"),
  });
  let (steps, end) = run(agent, turn).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let mut first = meeting.calls()[..2].to_vec();
  first.sort_unstable();
  assert_eq!(first, ["delegate a begins", "delegate b begins"]);
  let done = steps
    .iter()
    .filter(|step| matches!(step, Step::ToolResult { answer, .. } if !answer.failed));
  assert_eq!(done.count(), 2, "{steps:?}");
}
