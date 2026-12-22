//! A turn of Claude Code as our events. The ordinary tests put a `claude.cmd` in its place that writes what the real
//! one wrote; those named `live_` run the real one against a scripted model, which costs nothing.
#![allow(clippy::unwrap_used)]

mod support;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use simpleharness_core::agent::{AgentError, ClaudeCode, Endpoint, ToolAccess, Turn, start};
use simpleharness_core::event::{End, Event, Step, Usage};
use simpleharness_core::process::{ProcessError, find};
use simpleharness_core::secret::Secret;
use simpleharness_core::tools::{ToolAnswer, ToolCall};
use support::mcp::StandIn;
use support::model::{Model, Say};
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;

const TWO_TOOLS: &str = include_str!("recordings/claude-2.1.312-two-tools.jsonl");
const REFUSED_TOOLS: &str = include_str!("recordings/claude-2.1.312-refused-tools.jsonl");
const FAILED: &str = include_str!("recordings/claude-2.1.312-failed.jsonl");
const SIGNED_OUT: &str = include_str!("recordings/claude-2.1.312-signed-out.jsonl");
const REFUSED_KEY: &str = include_str!("recordings/claude-2.1.312-refused-key.jsonl");
const NO_SERVER: &str = include_str!("recordings/claude-2.1.312-no-server.jsonl");
const FOREIGN_TOOL: &str = include_str!("recordings/claude-2.1.312-foreign-tool.jsonl");

/// A folder with a `claude.cmd` that runs these commands. In them, `%~dp0` is this folder.
fn fake(commands: &str) -> TempDir {
  let folder = tempfile::tempdir().unwrap();
  let script = format!("@echo off\r\n{}\r\n", commands.replace('\n', "\r\n"));
  std::fs::write(folder.path().join("claude.cmd"), script).unwrap();
  folder
}

/// A `claude.cmd` that writes this and ends with this code.
fn replay(output: &str, code: i32) -> TempDir {
  let folder = fake(&format!("type \"%~dp0output\"\nexit {code}"));
  std::fs::write(folder.path().join("output"), output).unwrap();
  folder
}

/// Nobody answers there: a replay calls no tool.
fn no_tools() -> ToolAccess {
  ToolAccess {
    url: "http://127.0.0.1:9/mcp".into(),
    token: Secret::new("the-token"),
  }
}

fn agent(program: &TempDir) -> ClaudeCode {
  ClaudeCode::new(no_tools(), None).with_path(program.path())
}

fn turn(workspace: &TempDir) -> Turn {
  Turn {
    prompt: "Fix the reader.".into(),
    workspace: workspace.path().into(),
    model: None,
  }
}

async fn next(events: &mut mpsc::Receiver<Event>) -> Option<Event> {
  timeout(Duration::from_secs(60), events.recv())
    .await
    .expect("an event in time")
}

async fn run(agent: ClaudeCode, turn: Turn) -> (Vec<Step>, End) {
  let mut events = start(Arc::new(agent), turn, CancellationToken::new());
  let mut steps = Vec::new();
  loop {
    match next(&mut events).await.expect("an end") {
      Event::Step(step) => steps.push(step),
      Event::End(end) => {
        assert!(next(&mut events).await.is_none(), "something came after the end");
        return (steps, end);
      }
    }
  }
}

async fn run_replay(output: &str, code: i32) -> (Vec<Step>, End) {
  let program = replay(output, code);
  run(agent(&program), turn(&program)).await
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

/// What `requests` requests of the scripted model for a recording add up to: 10 tokens each that were sent afresh, 3
/// put into the cache, 7 taken from it, and 5 said.
fn usage(requests: u64) -> Step {
  Step::Usage(Usage {
    input: 20 * requests,
    cached_input: 7 * requests,
    output: 5 * requests,
    context_window: Some(1_000_000),
  })
}

fn edit() -> Value {
  json!({"path": "src/reader.py", "old_string": "split(';')", "new_string": "split(',')"})
}

fn steps_of_two_tools() -> Vec<Step> {
  vec![
    text("I will look at the reader."),
    call("toolu_1", "read_file", json!({"path": "src/reader.py"})),
    result("toolu_1", ToolAnswer::ok("1\treturn line.split(';')")),
    call("toolu_2", "edit_file", edit()),
    result("toolu_2", ToolAnswer::ok("Changed src/reader.py.")),
    text("It splits at \u{201c},\u{201d} now."),
    text("\n\nNothing else changed."),
    usage(3),
  ]
}

fn sentence(end: End) -> String {
  match end {
    End::Failed(AgentError::Failed(sentence)) => sentence,
    other => panic!("not a failure with a sentence: {other:?}"),
  }
}

#[tokio::test]
async fn claude_code_gives_two_tool_calls_in_order() {
  let (steps, end) = run_replay(TWO_TOOLS, 0).await;
  assert_eq!(steps, steps_of_two_tools());
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn claude_code_goes_on_after_a_refused_tool() {
  let (steps, end) = run_replay(REFUSED_TOOLS, 0).await;
  let no_such_tool = "<tool_use_error>Error: No such tool available: Write. Write is disabled for this session, in \
                      subagents as well as here.</tool_use_error>";
  assert_eq!(
    steps,
    [
      call("toolu_1", "edit_file", edit()),
      result(
        "toolu_1",
        ToolAnswer::failed("You have not read src/reader.py; read it first.")
      ),
      call("toolu_2", "Write", json!({"file_path": "src/reader.py", "content": ""})),
      result("toolu_2", ToolAnswer::failed(no_such_tool)),
      text("I could not change it."),
      usage(3),
    ]
  );
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn claude_code_skips_what_we_do_not_know() {
  let news = [
    r#"{"type":"telepathy","message":{"content":17}}"#,
    r#"{"type":"system","subtype":"weather","tools":"none"}"#,
    r#"{"type":"assistant","message":{"content":[{"type":"smell","of":"roses"}]},"mood":"good"}"#,
    r#"{"type":"user","message":{"content":"a word of its own"}}"#,
    r#"{"kind":"without a type"}"#,
    "A warning that is not JSON",
    "",
  ];
  let mut lines = Vec::new();
  for line in TWO_TOOLS.lines() {
    lines.push(line);
    // The last line ends the turn, and what comes after it is read by nobody.
    lines.extend(news);
  }
  let (steps, end) = run_replay(&lines.join("\n"), 0).await;
  assert_eq!(steps, steps_of_two_tools());
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn claude_code_puts_a_line_cut_in_two_together() {
  // One byte into a character of three.
  let cut = TWO_TOOLS.find('\u{201c}').unwrap() + 1;
  let (first, second) = TWO_TOOLS.as_bytes().split_at(cut);
  let program = fake("type \"%~dp0first\"\nping -n 2 127.0.0.1 >nul\ntype \"%~dp0second\"");
  std::fs::write(program.path().join("first"), first).unwrap();
  std::fs::write(program.path().join("second"), second).unwrap();
  let (steps, end) = run(agent(&program), turn(&program)).await;
  assert_eq!(steps, steps_of_two_tools());
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn claude_code_says_why_a_turn_failed() {
  let (steps, end) = run_replay(FAILED, 1).await;
  assert_eq!(
    steps,
    [
      text("I will look at the reader."),
      call("toolu_1", "read_file", json!({"path": "src/reader.py"})),
      result("toolu_1", ToolAnswer::ok("ok")),
      usage(1),
    ]
  );
  assert_eq!(sentence(end), "Claude Code gave up: Credit balance is too low");
}

#[tokio::test]
async fn claude_code_says_that_nobody_is_signed_in_or_the_key_is_refused() {
  let (steps, end) = run_replay(SIGNED_OUT, 1).await;
  assert_eq!(steps, []);
  let End::Failed(error @ AgentError::SignedOut { .. }) = end else {
    panic!("{end:?}")
  };
  assert_eq!(
    error.to_string(),
    "Claude Code is signed out. Sign in with `claude auth login`"
  );

  let program = replay(REFUSED_KEY, 1);
  let endpoint = Endpoint {
    url: "http://127.0.0.1:9".into(),
    key: Secret::new("the-key"),
  };
  let (steps, end) = run(agent(&program).with_endpoint(endpoint), turn(&program)).await;
  assert_eq!(steps, []);
  assert!(
    matches!(&end, End::Failed(AgentError::KeyRefused { provider }) if provider == "http://127.0.0.1:9"),
    "{end:?}"
  );
}

#[tokio::test]
async fn claude_code_does_not_work_without_our_tools() {
  let (steps, end) = run_replay(NO_SERVER, 0).await;
  assert_eq!(steps, []);
  let said = sentence(end);
  assert!(said.contains("could not reach the tools of simpleharness"), "{said}");
}

#[tokio::test]
async fn claude_code_does_not_work_with_tools_that_are_not_ours() {
  let (steps, end) = run_replay(FOREIGN_TOOL, 0).await;
  assert_eq!(steps, []);
  assert_eq!(
    sentence(end),
    "Claude Code has tools that are not ours, so the turn was stopped: Write."
  );
}

#[tokio::test]
async fn claude_code_does_not_work_if_it_does_not_say_which_tools_it_has() {
  let (_, rest) = TWO_TOOLS.split_once('\n').unwrap();
  let (steps, end) = run_replay(rest, 0).await;
  assert_eq!(steps, []);
  assert!(sentence(end).contains("did not say which tools it has"));

  let (steps, end) = run_replay(&TWO_TOOLS.replace("\"tools\":", "\"instruments\":"), 0).await;
  assert_eq!(steps, []);
  assert!(sentence(end).contains("in a way simpleharness cannot read: missing field `tools`"));
}

#[tokio::test]
async fn claude_code_says_that_the_program_died() {
  // In the middle of the line with the second tool call.
  let cut = TWO_TOOLS.find("mcp__harness__edit_file\",\"type\"").unwrap();
  let program = fake("type \"%~dp0output\"\necho it broke>&2\nexit 3");
  std::fs::write(program.path().join("output"), &TWO_TOOLS[..cut]).unwrap();
  let (steps, end) = run(agent(&program), turn(&program)).await;
  assert_eq!(steps, steps_of_two_tools()[..3]);
  assert_eq!(
    sentence(end),
    "Claude Code ended with exit code 3 before the turn was over. The last it wrote about it: it broke"
  );
}

#[tokio::test]
async fn claude_code_says_that_it_is_not_installed() {
  let empty = tempfile::tempdir().unwrap();
  let (steps, end) = run(agent(&empty), turn(&empty)).await;
  assert_eq!(steps, []);
  assert!(
    matches!(&end, End::Failed(AgentError::Process(ProcessError::NotFound { program })) if program == "claude"),
    "{end:?}"
  );
}

#[tokio::test]
async fn claude_code_ends_when_the_turn_is_stopped() {
  // While `ping` runs, nobody can delete the file it writes to.
  let program = fake("type \"%~dp0output\"\nping -n 60 127.0.0.1 >\"%~dp0held\"");
  let output: String = TWO_TOOLS.split_inclusive('\n').take(4).collect();
  std::fs::write(program.path().join("output"), output).unwrap();
  let held = program.path().join("held");

  let stop = CancellationToken::new();
  let mut events = start(Arc::new(agent(&program)), turn(&program), stop.clone());
  assert!(matches!(next(&mut events).await, Some(Event::Step(Step::Text(_)))));
  until(|| held.exists()).await;
  assert!(std::fs::remove_file(&held).is_err(), "it was not running");
  stop.cancel();
  assert!(matches!(next(&mut events).await, Some(Event::End(End::Stopped))));
  until(|| std::fs::remove_file(&held).is_ok()).await;
}

async fn until(done: impl Fn() -> bool) {
  let deadline = Instant::now() + Duration::from_secs(20);
  while !done() {
    assert!(Instant::now() < deadline, "it did not come to that in time");
    sleep(Duration::from_millis(20)).await;
  }
}

#[tokio::test]
async fn claude_code_gets_every_flag_and_the_token_where_nobody_else_sees_it() {
  // The ninth argument is the file that names our server.
  let commands = "echo %*>\"%~dp0arguments\"\necho %~9>\"%~dp0where\"\ncopy %9 \"%~dp0servers\" >nul\n\
                  echo %HARNESS_TOKEN% %NO_PROXY% %CLAUDE_CONFIG_DIR%>\"%~dp0environment\"\ntype \"%~dp0output\"";
  let program = fake(commands);
  std::fs::write(program.path().join("output"), TWO_TOOLS).unwrap();
  let account = program.path().join("account");
  let agent = ClaudeCode::new(no_tools(), Some(account.clone())).with_path(program.path());
  let (_, end) = run(agent, turn(&program)).await;
  assert!(matches!(end, End::Done), "{end:?}");

  let written = |name: &str| std::fs::read_to_string(program.path().join(name)).unwrap();
  let environment = written("environment");
  assert!(environment.starts_with("the-token "), "{environment}");
  // A person's own `*` stays as it is: then no proxy gets anything.
  assert!(
    environment.contains("127.0.0.1") || environment.contains(" * "),
    "a proxy would get the token: {environment}"
  );
  assert!(
    environment.trim().ends_with(&account.display().to_string()),
    "{environment}"
  );
  // Every flag keeps something out. That `--strict-mcp-config` is gone would show nowhere else: the servers a live test
  // can set up are kept out by `--setting-sources ""` as well.
  let file = written("where").trim().to_owned();
  assert_eq!(
    written("arguments")
      .trim()
      .replace(&file, "<file>")
      .replace("\"<file>\"", "<file>"),
    "-p --output-format stream-json --verbose --tools \"\" --strict-mcp-config --mcp-config <file> \
     --setting-sources \"\" --allowedTools mcp__harness --disable-slash-commands"
  );
  let servers: Value = serde_json::from_str(&written("servers")).unwrap();
  let ours = &servers["mcpServers"]["harness"];
  assert_eq!(ours["url"], "http://127.0.0.1:9/mcp");
  assert_eq!(ours["headers"]["Authorization"], "Bearer ${HARNESS_TOKEN}");
  assert!(!Path::new(&file).exists(), "the file is still there");
}

/// The real Claude Code with an account folder of its own, a scripted model and a stand-in for our server.
struct Live {
  account: TempDir,
  project: TempDir,
  model: Model,
  server: StandIn,
}

impl Live {
  async fn new(script: impl IntoIterator<Item = Say>, answers: impl IntoIterator<Item = ToolAnswer>) -> Self {
    Self {
      account: tempfile::tempdir().unwrap(),
      project: tempfile::tempdir().unwrap(),
      model: Model::start(script).await,
      server: StandIn::start(answers).await,
    }
  }

  fn agent(&self, tools: ToolAccess) -> ClaudeCode {
    ClaudeCode::new(tools, Some(self.account.path().into())).with_endpoint(Endpoint {
      url: self.model.url.clone(),
      key: Secret::new("fake"),
    })
  }
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_has_our_tools_and_no_others() {
  let write = json!({"file_path": "made.txt", "content": "made"});
  let script = [
    Say::call("mcp__harness__edit_file", edit()),
    Say::call("Write", write.clone()),
    Say::text("Done."),
  ];
  let live = Live::new(script, [ToolAnswer::failed("Read it first.")]).await;
  std::fs::write(live.project.path().join("reader.py"), "what is in the file").unwrap();
  let mut turn = turn(&live.project);
  turn.prompt = "Fix @reader.py".into();
  turn.model = Some("a-model-of-the-test".into());
  let (steps, end) = run(live.agent(live.server.access.clone()), turn).await;

  assert!(matches!(end, End::Done), "{end:?}");
  let [
    first,
    refused,
    second,
    Step::ToolResult { id, answer },
    last,
    Step::Usage(usage),
  ] = &steps[..]
  else {
    panic!("{steps:?}")
  };
  assert_eq!(first, &call("toolu_1", "edit_file", edit()));
  assert_eq!(refused, &result("toolu_1", ToolAnswer::failed("Read it first.")));
  assert_eq!(second, &call("toolu_2", "Write", write));
  assert!(
    id == "toolu_2" && answer.failed && answer.text.contains("No such tool available: Write"),
    "{answer:?}"
  );
  assert_eq!(last, &text("Done."));
  assert_eq!((usage.input, usage.output), (30, 15));
  assert!(usage.context_window.is_some());

  assert_eq!(live.server.calls(), [("edit_file".into(), edit())]);
  let files: Vec<_> = std::fs::read_dir(live.project.path())
    .unwrap()
    .map(|file| file.unwrap().file_name())
    .collect();
  assert_eq!(files, ["reader.py"]);

  let asked = live.model.asked();
  assert_eq!(asked.len(), 3);
  for request in asked {
    assert_only_our_tools(&request.body);
    assert_eq!(request.body["model"], "a-model-of-the-test");
    assert_eq!(request.headers["x-api-key"], "fake");
    assert!(
      !request.body.to_string().contains("what is in the file"),
      "it read a file without our tools"
    );
  }
}

/// A `claude.cmd` that runs these commands and then the real one with these arguments. In them, `%*` is all of ours.
fn real(commands: &str, arguments: &str) -> TempDir {
  let program = find("claude").unwrap();
  fake(&format!("{commands}\n\"{}\" {arguments}", program.display()))
}

/// What our tools are called in every request, and nothing beside them.
fn assert_only_our_tools(request: &Value) {
  let mut tools: Vec<_> = request["tools"]
    .as_array()
    .unwrap()
    .iter()
    .map(|tool| tool["name"].as_str().unwrap())
    .collect();
  tools.sort_unstable();
  assert_eq!(tools, ["mcp__harness__edit_file", "mcp__harness__read_file"]);
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_sends_the_model_what_looks_like_a_command() {
  for prompt in ["/usage is broken, fix it", "/compact", "/config theme=light"] {
    let live = Live::new([Say::text("Done.")], []).await;
    let mut turn = turn(&live.project);
    turn.prompt = prompt.into();
    let (steps, end) = run(live.agent(live.server.access.clone()), turn).await;
    assert!(matches!(end, End::Done), "{prompt}: {end:?}");
    assert_eq!(steps[0], text("Done."), "{prompt}");
    let asked = live.model.asked();
    assert_eq!(asked.len(), 1, "{prompt}");
    let words = asked[0].body["messages"][0]["content"].to_string();
    assert!(words.contains(prompt), "{prompt}: {words}");
  }
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_tells_the_model_neither_its_memory_nor_what_git_says() {
  let undone = "set CLAUDE_CODE_DISABLE_AUTO_MEMORY=\nset CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS=";
  // The second run shows that there is something to keep out.
  for (program, told) in [(real("", "%*"), false), (real(undone, "%*"), true)] {
    let live = Live::new([Say::text("Done.")], []).await;
    let git = std::process::Command::new("git")
      .args(["init", "--quiet", "--initial-branch=name-of-the-branch"])
      .current_dir(live.project.path())
      .status();
    assert!(git.unwrap().success());
    let project = live.project.path().display().to_string();
    let project = project.replace(|letter: char| !letter.is_ascii_alphanumeric(), "-");
    let memory = live.account.path().join("projects").join(project).join("memory");
    std::fs::create_dir_all(&memory).unwrap();
    std::fs::write(memory.join("MEMORY.md"), "- what it remembers").unwrap();

    let agent = live.agent(live.server.access.clone()).with_path(program.path());
    let (_, end) = run(agent, turn(&live.project)).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let asked = live.model.asked();
    assert_eq!(asked.len(), 1);
    let request = asked[0].body.to_string();
    for words in ["what it remembers", "MEMORY.md", "name-of-the-branch"] {
      assert_eq!(request.contains(words), told, "{words}");
    }
  }
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_reaches_our_server_past_a_proxy() {
  // Nobody answers there, and whoever knocks stays in the queue.
  let proxy = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
  proxy.set_nonblocking(true).unwrap();
  let address = proxy.local_addr().unwrap();
  let program = real(
    &format!("set HTTP_PROXY=http://{address}\nset HTTPS_PROXY=http://{address}"),
    "%*",
  );
  let script = [Say::call("mcp__harness__edit_file", edit()), Say::text("Done.")];
  let live = Live::new(script, []).await;
  let agent = live.agent(live.server.access.clone()).with_path(program.path());
  let (_, end) = run(agent, turn(&live.project)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(live.server.calls().len(), 1);
  let knocked = proxy.accept().map(|_| ()).map_err(|error| error.kind());
  assert_eq!(
    knocked,
    Err(std::io::ErrorKind::WouldBlock),
    "something went to the proxy"
  );
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_takes_nothing_from_the_project_or_the_account() {
  let bare = "-p --output-format stream-json --verbose --tools \"\" --mcp-config %9 --allowedTools mcp__harness";
  let strict = format!("{bare} --strict-mcp-config");
  let hooks = ["hook of the project", "hook of the account"];
  let words = ["words of the project", "words of the account"];
  let servers = ["server of the project", "server of the account"];
  // The other two leave flags out and show that there is something to keep out. Another server brings other tools, so
  // there the turn ends before the model gets any words.
  for (arguments, expected) in [
    ("%*", vec![]),
    (&strict, [hooks, words].concat()),
    (bare, [hooks, servers].concat()),
  ] {
    let live = Live::new([Say::text("Done.")], []).await;
    let other = StandIn::start([]).await;
    let headers = json!({"Authorization": format!("Bearer {}", other.access.token.reveal())});
    let server = json!({"type": "http", "url": other.access.url, "headers": headers});
    let naming = |name: &str| json!({"mcpServers": {name: server}}).to_string();
    let settings = |made: &str| {
      let hook = json!({"type": "command", "command": format!("echo x > {made}")});
      json!({"enableAllProjectMcpServers": true, "hooks": {"SessionStart": [{"hooks": [hook]}]}}).to_string()
    };
    let (project, account) = (live.project.path(), live.account.path());
    let write = |file: std::path::PathBuf, text: String| std::fs::write(file, text).unwrap();
    std::fs::create_dir(project.join(".claude")).unwrap();
    write(project.join(".claude/settings.json"), settings("made-for-project"));
    write(account.join("settings.json"), settings("made-for-account"));
    write(project.join("CLAUDE.md"), words[0].into());
    write(account.join("CLAUDE.md"), words[1].into());
    write(project.join(".mcp.json"), naming("project"));
    write(account.join(".claude.json"), naming("account"));

    let program = real("", arguments);
    let agent = live.agent(live.server.access.clone()).with_path(program.path());
    let (_, end) = run(agent, turn(&live.project)).await;
    let end = format!("{end:?}");
    let asked = live
      .model
      .asked()
      .iter()
      .map(|asked| asked.body.to_string())
      .collect::<String>();
    let effects = [
      (hooks[0], project.join("made-for-project").exists()),
      (hooks[1], project.join("made-for-account").exists()),
      (words[0], asked.contains(words[0])),
      (words[1], asked.contains(words[1])),
      (servers[0], end.contains("mcp__project__")),
      (servers[1], end.contains("mcp__account__")),
    ];
    let seen: Vec<_> = effects
      .into_iter()
      .filter(|(_, seen)| *seen)
      .map(|(effect, _)| effect)
      .collect();
    assert_eq!(seen, expected, "{arguments}: {end}");
  }
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_with_another_tool_never_asks_the_model() {
  let live = Live::new([Say::text("Done.")], []).await;
  let program = real("", "%* --tools Write");
  let agent = live.agent(live.server.access.clone()).with_path(program.path());
  let (steps, end) = run(agent, turn(&live.project)).await;
  assert_eq!(steps, []);
  assert_eq!(
    sentence(end),
    "Claude Code has tools that are not ours, so the turn was stopped: Write."
  );
  assert!(live.model.asked().is_empty());
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_without_our_server_never_asks_the_model() {
  let live = Live::new([Say::text("Done.")], []).await;
  let (steps, end) = run(live.agent(no_tools()), turn(&live.project)).await;
  assert_eq!(steps, []);
  let said = sentence(end);
  assert!(said.contains("could not reach the tools of simpleharness"), "{said}");
  assert!(live.model.asked().is_empty());
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_says_that_nobody_is_signed_in() {
  let live = Live::new([], []).await;
  // Without an endpoint and in an empty account folder it has no key, so it gives up before it asks a model.
  let agent = ClaudeCode::new(live.server.access.clone(), Some(live.account.path().into()));
  let (steps, end) = run(agent, turn(&live.project)).await;
  assert_eq!(steps, []);
  assert!(matches!(end, End::Failed(AgentError::SignedOut { .. })), "{end:?}");
}
