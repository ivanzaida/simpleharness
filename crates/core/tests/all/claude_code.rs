use std::io;
use std::path::Path;
use std::slice::from_ref;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crate::server::{Client, read};
use crate::support::limits::listed;
use crate::support::mcp::StandIn;
use crate::support::meeting::Meeting;
#[cfg(windows)]
use crate::support::model::Asked;
use crate::support::model::{Model, Say};
use crate::support::program::{HANGS, has_let_go, here, install, types, waits_for};
use crate::support::repository::git_init;
#[cfg(windows)]
use crate::support::share::{LEADS, Share};
use crate::support::{NoCommands, passes_with};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use simpleharness_core::agent::{
  Agent, AgentError, Browser, ChatApi, ClaudeCode, Endpoint, Part, Standing, ToolAccess, Turn, start,
};
use simpleharness_core::conversation::{Answerer, Chats};
use simpleharness_core::event::{End, Event, Step, SumsUp, Usage};
use simpleharness_core::process::{ProcessError, find};
use simpleharness_core::secret::Secret;
use simpleharness_core::store::Store;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::{Image, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use simpleharness_link::chat::{Message, Next, What};
use simpleharness_link::turn::take_back;
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;

mod meanwhile;
pub mod played;
mod search;
mod unmarked;
mod usage;

const SUMMED_UP: &str = include_str!("recordings/claude-2.1.312-summed-up.jsonl");
const NOT_SUMMED_UP: &str = include_str!("recordings/claude-2.1.312-not-summed-up.jsonl");
const TWO_TOOLS: &str = include_str!("recordings/claude-2.1.312-two-tools.jsonl");
const IN_PIECES: &str = include_str!("recordings/claude-2.1.312-in-pieces.jsonl");
const BROKEN_OFF_TWICE_THEN_OVERLOADED: &str = include_str!("recordings/claude-2.1.312-broken-off.jsonl");
const REFUSED_TOOLS: &str = include_str!("recordings/claude-2.1.312-refused-tools.jsonl");
const FAILED: &str = include_str!("recordings/claude-2.1.312-failed.jsonl");
const SIGNED_OUT: &str = include_str!("recordings/claude-2.1.312-signed-out.jsonl");
const REFUSED_KEY: &str = include_str!("recordings/claude-2.1.312-refused-key.jsonl");
const NO_SERVER: &str = include_str!("recordings/claude-2.1.312-no-server.jsonl");
const FOREIGN_TOOL: &str = include_str!("recordings/claude-2.1.312-foreign-tool.jsonl");
const WENT_ON: &str = include_str!("recordings/claude-2.1.312-went-on.jsonl");
const SESSION_LOST: &str = include_str!("recordings/claude-2.1.312-session-lost.jsonl");
const SERVER_ERROR: &str = include_str!("recordings/claude-2.1.312-server-error.jsonl");
const LIMIT: &str = include_str!("recordings/claude-2.1.312-limit.jsonl");
/// Claude Code says in the same way that Fable is used up and that an account has no Fable without credits.
const FABLE_LIMIT: &str = include_str!("recordings/claude-2.1.312-fable-limit.jsonl");
const FABLE_WITHOUT_CREDITS: &str = include_str!("recordings/claude-2.1.312-fable-without-credits.jsonl");
/// 429 as well, but nothing is used up. THROTTLED still says that the limit has "rejected" the request.
const TOO_FAST: &str = include_str!("recordings/claude-2.1.312-too-fast.jsonl");
const THROTTLED: &str = include_str!("recordings/claude-2.1.312-throttled.jsonl");
const MODELS: &str = include_str!("recordings/claude-2.1.358-models.jsonl");
const OLDER_MODELS: &str = include_str!("recordings/claude-2.1.312-models.jsonl");
const SIGNED_IN_STATUS: &str = include_str!("recordings/claude-2.1.312-status-signed-in.json");
const SIGNED_OUT_STATUS: &str = include_str!("recordings/claude-2.1.312-status-signed-out.json");

const PATIENCE: Duration = Duration::from_secs(60);
const SESSION: &str = "00000000-0000-0000-0000-000000000001";

/// The commands are those of [`here`].
fn fake(commands: &str) -> TempDir {
  let folder = tempfile::tempdir().unwrap();
  let in_cmd = format!(
    "@echo off\r\nif \"%~1\"==\"--help\" exit 0\r\nif \"%~2\"==\"--help\" exit 0\r\n{}\r\n",
    commands.replace("\r\n", "\n").replace('\n', "\r\n")
  );
  let in_sh = format!("case --help in \"$1\" | \"$2\") exit 0 ;; esac\n{commands}");
  install(folder.path(), "claude", here(&in_cmd, &in_sh));
  folder
}

#[tokio::test]
async fn empty_pc_claude_uses_only_the_methods_and_print_switch_in_help() {
  use simpleharness_link::agent::LoginMethod::{Console, Sso, Subscription};
  let program = tempfile::tempdir().unwrap();
  let agent = agent(&program);
  assert!(agent.methods().await.is_empty());
  let in_cmd = r#"@echo off
if "%~1"=="--help" (type "%~dp0help" & exit 0)
if "%~1"=="-p" if "%~2"=="--help" (type "%~dp0print" & exit 0)
if "%~3"=="--help" (echo   --console Use Console & echo   --sso Log in & echo   --email ^<email^> Prefill & exit 0)
echo %*>"%~dp0arguments"
exit 0
"#
  .replace('\n', "\r\n");
  let in_sh = r#"case "$1 $2 $3" in
  "--help "*) cat "$here/help"; exit 0 ;;
  "-p --help "*) cat "$here/print"; exit 0 ;;
  *" --help") echo "  --console Use Console"; echo "  --sso Log in"; echo "  --email <email> Prefill"; exit 0 ;;
esac
echo "$*" >"$here/arguments"
"#;
  let file = |name: &str| program.path().join(name);
  install(program.path(), "claude", here(&in_cmd, in_sh));
  assert_eq!(agent.methods().await, [Console, Sso]);
  assert!(agent.sign_in_with(Some(Subscription)).await.is_err());
  assert!(!file("arguments").exists());
  for (choice, switch) in [(Console, "--console"), (Sso, "--sso")] {
    agent.sign_in_with(Some(choice)).await.unwrap();
    assert_eq!(
      std::fs::read_to_string(file("arguments")).unwrap().trim(),
      format!("auth login {switch}")
    );
  }
  for (general, print, off) in [
    ("--bare  minimal mode, no --no-bare yet", "--bare", false),
    ("  --no-bare  keep sign-in", "", true),
    ("--bare", "  --no-bare  keep sign-in", true),
  ] {
    std::fs::write(file("help"), general).unwrap();
    std::fs::write(file("print"), print).unwrap();
    let _ = agent.models().await;
    let args = std::fs::read_to_string(file("arguments")).unwrap();
    assert!(args.contains("-p"), "{args}");
    assert_eq!(args.contains("--no-bare"), off);
  }
}

fn replay(output: &str, code: i32) -> TempDir {
  let folder = fake(&format!("{}exit {code}", types("output")));
  std::fs::write(folder.path().join("output"), output).unwrap();
  folder
}

fn no_tools() -> ToolAccess {
  ToolAccess {
    url: "http://127.0.0.1:9/mcp".into(),
    token: Secret::new("the-token"),
  }
}

fn agent(program: &TempDir) -> ClaudeCode {
  ClaudeCode::new(None, program.path())
    .with_access(no_tools())
    .with_path(program.path())
}

fn turn(workspace: &TempDir) -> Turn {
  crate::support::turn("Fix the reader.", workspace.path())
}

async fn next(events: &mut mpsc::Receiver<Event>) -> Option<Event> {
  timeout(PATIENCE, events.recv()).await.expect("an event in time")
}

async fn run(agent: ClaudeCode, turn: Turn) -> (Vec<Step>, End) {
  let mut events = start(Arc::new(agent), turn, CancellationToken::new());
  let mut steps = Vec::new();
  loop {
    match next(&mut events).await.expect("an end") {
      Event::Step(step) => steps.push(step),
      Event::Took(message) => panic!("{message} was given to nobody"),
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

fn session() -> Step {
  Step::Session(SESSION.into())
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
    input: 20 * requests,
    cached_input: 7 * requests,
    output: 5 * requests,
    context_window: Some(1_000_000),
  })
}

fn context() -> Step {
  Step::Context(21)
}

fn edit() -> Value {
  json!({"path": "src/reader.py", "old_string": "split(';')", "new_string": "split(',')"})
}

fn steps_of_two_tools() -> Vec<Step> {
  vec![
    session(),
    // Once, though six lines of the recording say it.
    context(),
    text("The reader first."),
    text("\n\nI will look at the reader."),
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
    End::Failed(AgentError::Failed(told)) => told.sentence,
    other => panic!("not a failure with a sentence: {other:?}"),
  }
}

#[tokio::test]
async fn claude_code_gives_two_tool_calls_in_order() {
  let (steps, end) = run_replay(TWO_TOOLS, 0).await;
  assert_eq!(steps, steps_of_two_tools());
  assert!(matches!(end, End::Done), "{end:?}");
}

fn has_read(id: &str, path: &str) -> [Step; 2] {
  [
    call(id, "read_file", json!({"path": path})),
    result(id, ToolAnswer::ok("1\treturn line.split(';')")),
  ]
}

fn joined(steps: &[Step]) -> Vec<Step> {
  let mut joined: Vec<Step> = Vec::new();
  for step in steps {
    match (joined.last_mut(), step) {
      (Some(Step::Text(text)), Step::Text(more)) => text.push_str(more),
      (_, Step::TakenBack(bytes)) => {
        let mut bytes = *bytes;
        for step in joined.iter_mut().rev() {
          if let Step::Text(text) = step {
            take_back(text, &mut bytes);
          }
        }
        joined.retain(|step| *step != text(""));
      }
      (_, step) => joined.push(step.clone()),
    }
  }
  joined
}

fn without_pieces(recording: &str) -> String {
  let whole = recording.lines().filter(|line| !line.contains("\"stream_event\""));
  whole.collect::<Vec<_>>().join("\n")
}

fn used(input: u64, cached_input: u64, output: u64) -> Step {
  Step::Usage(Usage {
    input,
    cached_input,
    output,
    context_window: Some(1_000_000),
  })
}

#[tokio::test]
async fn claude_code_says_the_words_as_they_are_written() {
  let (steps, end) = run_replay(IN_PIECES, 0).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let expected = [
    vec![
      session(),
      context(),
      text("The reader "),
      text("first."),
      text("\n\nI will look"),
      text(" at the reader."),
    ],
    has_read("toolu_1", "src/reader.py").into(),
    vec![Step::Context(121)],
    has_read("toolu_2", "src/other.py").into(),
    vec![
      Step::Context(221),
      text("It splits at \u{201c},\u{201d} "),
      text("\u{1f6a2} now."),
      text("\n\nNothing else"),
      text(" changed.\n"),
      used(360, 21, 15),
    ],
  ];
  assert_eq!(steps, expected.concat());

  let (whole, end) = run_replay(&without_pieces(IN_PIECES), 0).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(joined(&steps), joined(&whole));
  assert!(whole.contains(&text("\n\nI will look at the reader.")), "{whole:?}");
}

#[tokio::test]
async fn claude_code_tells_a_note_to_the_person_from_a_thought() {
  let shown = |display: &str| {
    IN_PIECES.replace(
      r#""thinking_display":"updates""#,
      &format!(r#""thinking_display":"{display}""#),
    )
  };
  let words = |steps: &[Step]| {
    let mut thought = String::new();
    let mut said = String::new();
    for step in steps {
      match step {
        Step::Thought(text) => thought.push_str(text),
        Step::Text(text) => said.push_str(text),
        _ => {}
      }
    }
    (thought, said)
  };
  for recording in [IN_PIECES.to_owned(), without_pieces(IN_PIECES)] {
    let (steps, _) = run_replay(&recording, 0).await;
    let (thought, said) = words(&steps);
    assert_eq!(thought, "");
    assert!(
      said.starts_with("The reader first.\n\nI will look at the reader."),
      "{said}"
    );
  }
  for recording in [shown("summarized"), without_pieces(&shown("summarized"))] {
    let (steps, _) = run_replay(&recording, 0).await;
    let (thought, said) = words(&steps);
    assert_eq!(thought, "The reader first.");
    assert!(said.starts_with("I will look at the reader."), "{said}");
  }

  let empty = IN_PIECES.replace(r#""thinking":"The reader first.""#, r#""thinking":"""#);
  let (steps, _) = run_replay(&without_pieces(&empty), 0).await;
  let (thought, said) = words(&steps);
  assert_eq!(thought, "");
  assert!(said.starts_with("I will look at the reader."), "{said}");
}

#[tokio::test]
async fn claude_code_takes_the_words_back_that_it_says_anew() {
  let (steps, end) = run_replay(BROKEN_OFF_TWICE_THEN_OVERLOADED, 0).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let place = steps.iter().position(|step| matches!(step, Step::Retry { .. }));
  let (first, rest) = steps.split_at(place.unwrap());
  assert_eq!(first, [session(), context(), text("First I re"), text("ad it")]);
  let expected = [
    vec![
      Step::TakenBack(15),
      text("I look at "),
      text("the reader."),
      text("\n\nAnd th"),
      Step::TakenBack(8),
      Step::Context(121),
      text("\n\nThere"),
      text(" it is."),
    ],
    has_read("toolu_1", "src/reader.py").into(),
    vec![
      Step::Context(221),
      text("It is fix"),
      Step::TakenBack(9),
      Step::Context(25),
      text("The reader is repaired."),
      used(180, 28, 12),
    ],
  ];
  assert_eq!(rest[1..], expected.concat());

  let (whole, _) = run_replay(&without_pieces(BROKEN_OFF_TWICE_THEN_OVERLOADED), 0).await;
  let words = |steps: &[Step]| -> Vec<Step> {
    let words = joined(steps).into_iter();
    words.filter(|step| matches!(step, Step::Text(_))).collect()
  };
  assert_eq!(words(&steps), words(&whole));
}

#[tokio::test]
async fn claude_code_keeps_the_words_of_a_request_that_was_never_answered() {
  let before_the_second_try = BROKEN_OFF_TWICE_THEN_OVERLOADED
    .lines()
    .take_while(|line| !line.contains("\"msg_2\""));
  let ends = SERVER_ERROR.lines().skip(1);
  let (steps, end) = run_replay(&before_the_second_try.chain(ends).collect::<Vec<_>>().join("\n"), 1).await;
  assert!(sentence(end).starts_with("Claude Code gave up: "));
  let words = steps.iter().filter(|step| !matches!(step, Step::Retry { .. }));
  assert!(
    words.eq(&[session(), context(), text("First I re"), text("ad it")]),
    "{steps:?}"
  );
}

fn event(event: Value) -> String {
  json!({"type": "stream_event", "event": event, "parent_tool_use_id": null}).to_string()
}

fn piece(index: u64, text: &str) -> String {
  let delta = json!({"type": "text_delta", "text": text});
  event(json!({"type": "content_block_delta", "index": index, "delta": delta}))
}

fn whole(words: &str) -> String {
  let message = json!({"id": "msg_1", "content": [{"type": "text", "text": words}]});
  json!({"type": "assistant", "message": message, "parent_tool_use_id": null}).to_string()
}

#[tokio::test]
async fn claude_code_says_in_the_end_what_came_whole() {
  let begins = event(json!({"type": "message_start", "message": {"id": "msg_1"}}));
  let below = |line: String| line.replace("\"parent_tool_use_id\":null", "\"parent_tool_use_id\":\"toolu_1\"");
  let half = |line: String| line.replace("HALF", r"\ud83d");
  let one = |more: &[&str]| {
    [
      &[text("One.")],
      &more.iter().map(|more| text(more)).collect::<Vec<_>>()[..],
    ]
    .concat()
  };
  for (lines, expected) in [
    (vec![piece(0, "One."), whole("One.")], one(&[])),
    (vec![piece(0, "On"), whole("One.")], vec![text("On"), text("e.")]),
    (vec![piece(0, ""), piece(0, " \n"), piece(0, "One.")], vec![]),
    (
      vec![piece(0, " \n"), piece(0, "One."), whole(" \nOne.")],
      vec![text(" \nOne.")],
    ),
    // Of a blank text there is no whole one.
    (
      vec![
        piece(0, "One."),
        whole("One."),
        piece(1, "\n\n"),
        piece(2, "Two."),
        whole("Two."),
      ],
      one(&["\n\nTwo."]),
    ),
    (
      vec![piece(0, "One."), piece(1, "Two."), whole("One.Two.")],
      vec![
        text("One."),
        Step::TakenBack(4),
        text("Two."),
        Step::TakenBack(4),
        text("One.Two."),
      ],
    ),
    (
      vec![piece(0, "One."), whole("One."), piece(1, "Tw"), whole("Three.")],
      vec![text("One."), text("\n\nTw"), Step::TakenBack(4), text("\n\nThree.")],
    ),
    (
      vec![half(piece(0, "One HALF")), half(whole("One HALF"))],
      vec![text("One "), text("\u{fffd}")],
    ),
    (
      vec![half(piece(0, "One HALF")), piece(0, "x"), half(whole("One HALFx"))],
      vec![text("One "), text("\u{fffd}x")],
    ),
    (
      vec![
        below(piece(0, "Below.")),
        piece(0, "One."),
        below(piece(0, "Below.")),
        whole("One."),
      ],
      one(&[]),
    ),
  ] {
    let first = TWO_TOOLS.lines().next().unwrap().to_owned();
    let last = TWO_TOOLS.lines().last().unwrap().to_owned();
    let is_whole = lines.iter().any(|line| line.contains("\"assistant\""));
    let all = [vec![first, begins.clone()], lines.clone(), vec![last]].concat();
    let (steps, end) = run_replay(&all.join("\n"), 0).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let [Step::Session(_), steps @ .., Step::Usage(_)] = &steps[..] else {
      panic!("{steps:?}")
    };
    match is_whole {
      true => assert_eq!(steps, expected, "{lines:#?}"),
      false => assert_eq!(joined(steps), expected, "{lines:#?}"),
    }
  }
}

#[tokio::test]
async fn claude_code_says_a_long_reply_in_as_many_steps_as_an_api_with_the_same_pieces() {
  let three_thousand_words = "Lorem ipsum dolor sit amet. ".repeat(600);
  let pieces: Vec<_> = three_thousand_words
    .as_bytes()
    .chunks(4)
    .map(|piece| str::from_utf8(piece).unwrap())
    .collect();
  let first = TWO_TOOLS.lines().next().unwrap().to_owned();
  let last = TWO_TOOLS.lines().last().unwrap().to_owned();
  let begins = event(json!({"type": "message_start", "message": {"id": "msg_1"}}));
  let thinks =
    event(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "Hm"}}));
  let asks = event(
    json!({"type": "content_block_delta", "index": 2, "delta": {"type": "input_json_delta", "partial_json": "{"}}),
  );
  let said = pieces.iter().map(|text| piece(1, text));
  let lines = [first, begins].into_iter().chain(vec![thinks; 1000]).chain(said);
  let lines = lines
    .chain([whole(&three_thousand_words)])
    .chain(vec![asks; 1000])
    .chain([last]);
  let (steps, end) = run_replay(&lines.collect::<Vec<_>>().join("\n"), 0).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(steps.len(), pieces.len() + 1002);
  assert_eq!(steps[1..1001], vec![Step::Thought("Hm".into()); 1000]);
  assert!(
    steps[1001..=1000 + pieces.len()]
      .iter()
      .eq(&pieces.iter().map(|piece| text(piece)).collect::<Vec<_>>())
  );

  let chunk = |delta: &str| json!({"choices": [{"index": 0, "delta": {"content": delta}}]});
  let ends = json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]});
  let sent = pieces.iter().map(|piece| chunk(piece)).chain([ends]);
  let sent = sent.map(|chunk| format!("data: {chunk}\n\n").into_bytes());
  let model = Model::start([Say::Raw {
    status: 200,
    headers: vec![("content-type", "text/event-stream".into())],
    pieces: sent.collect(),
  }]);
  let model = model.await;
  let api = ChatApi::new("DeepSeek", &model.url, Secret::new("key"));
  let project = tempfile::tempdir().unwrap();
  let turn = Turn {
    model: Some("a-model".into()),
    ..turn(&project)
  };
  let mut events = start(Arc::new(api), turn, CancellationToken::new());
  let mut count = 0;
  while let Some(Event::Step(step)) = next(&mut events).await {
    count += usize::from(matches!(step, Step::Text(_)));
  }
  assert_eq!(count, pieces.len());
}

#[tokio::test]
async fn claude_code_gives_the_pictures_that_a_tool_brought() {
  let text = |text: &str| json!({"type": "text", "text": text});
  let shown = |media_type: &str, data: &Value| json!({"type": "image", "source": {"type": "base64", "media_type": media_type, "data": data}});
  let data = &serde_json::to_value(picture()).unwrap()["bytes"];
  let file = "[Image: source: C:\\a\\blob.png, original 1x1, displayed at 1x1.]";
  let content = json!([
    text("`a.png` is a PNG image."),
    shown("image/png", data),
    text(file),
    shown("image/tiff", data),
    shown("image/png", &json!("no base64")),
    {"type": "image"},
    text("The end."),
  ]);
  let before = r#""content":[{"type":"text","text":"1\treturn line.split(';')"}]}]}"#;
  assert_eq!(TWO_TOOLS.matches(before).count(), 1);
  let said = TWO_TOOLS.replace(before, &format!(r#""content":{content}}}]}}"#));
  let program = replay(&said, 0);
  let (steps, end) = run(agent(&program), turn(&program)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let answer = ToolAnswer {
    images: vec![picture()],
    ..ToolAnswer::ok("`a.png` is a PNG image.\nThe end.")
  };
  assert!(steps.contains(&result("toolu_1", answer)), "{steps:?}");
}

#[tokio::test]
async fn claude_code_goes_on_after_a_refused_tool() {
  let (steps, end) = run_replay(REFUSED_TOOLS, 0).await;
  let no_such_tool = "<tool_use_error>Error: No such tool available: Write. Write is disabled for this session, in \
                      subagents as well as here.</tool_use_error>";
  assert_eq!(
    steps,
    [
      session(),
      context(),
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
    r#"{"type":"stream_event"}"#,
    r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":7}}}"#,
    r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"smell_delta","text":"r"}}}"#,
    "A warning that is not JSON",
    "",
  ];
  let mut lines = Vec::new();
  for line in TWO_TOOLS.lines() {
    lines.push(line);
    lines.extend(news);
  }
  let (steps, end) = run_replay(&lines.join("\n"), 0).await;
  assert_eq!(steps, steps_of_two_tools());
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn claude_code_says_that_it_asks_again() {
  let (begins, goes_on) = TWO_TOOLS.split_once('\n').unwrap();
  let recorded = REFUSED_KEY.lines().find(|line| line.contains("api_retry")).unwrap();
  let short = r#"{"type":"system","subtype":"api_retry","attempt":2}"#;
  let empty = r#"{"type":"system","subtype":"api_retry"}"#;
  let before = now();
  let (steps, end) = run_replay(&[begins, recorded, short, empty, goes_on].join("\n"), 0).await;
  let after = now();
  assert!(matches!(end, End::Done), "{end:?}");
  let [
    named,
    Step::Retry {
      attempt: 2,
      of: Some(11),
      at,
    },
    Step::Retry {
      attempt: 3,
      of: None,
      at: soon,
    },
    rest @ ..,
  ] = &steps[..]
  else {
    panic!("{steps:?}")
  };
  assert!((before + 610..=after + 610).contains(at), "{at}");
  assert!((before..=after).contains(soon), "{soon}");
  assert_eq!([from_ref(named), rest].concat(), steps_of_two_tools());
}

fn now() -> u64 {
  let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
  since.as_millis().try_into().unwrap()
}

/// Claude Code cuts what it says between two UTF-16 units, so also in the middle of an emoji.
#[tokio::test]
async fn claude_code_turn_goes_on_after_half_an_emoji() {
  let halved = TWO_TOOLS
    .replace("split(';')", r"split('\ud83d')")
    .replace("Nothing else changed.", r"Nothing else \ud83d");
  let last = halved.lines().last().unwrap();
  assert!(
    last.contains(r#""type":"result""#) && last.contains(r"\ud83d"),
    "{last}"
  );
  let halved = halved.replacen('\n', "\n{\"type\":\"assistant\",\"message\":\"\\ud83d\n", 1);
  let (steps, end) = run_replay(&halved, 0).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let expected = steps_of_two_tools().into_iter().map(|step| match step {
    Step::ToolCall(mut call) => {
      for text in call.arguments.as_object_mut().unwrap().values_mut() {
        *text = text.as_str().unwrap().replace("split(';')", "split('\u{fffd}')").into();
      }
      Step::ToolCall(call)
    }
    Step::ToolResult { id, mut answer } => {
      answer.text = answer.text.replace("split(';')", "split('\u{fffd}')");
      Step::ToolResult { id, answer }
    }
    Step::Text(said) => Step::Text(said.replace("Nothing else changed.", "Nothing else \u{fffd}")),
    other => other,
  });
  assert_eq!(steps, expected.collect::<Vec<_>>());
}

#[tokio::test]
async fn claude_code_puts_a_line_cut_in_two_together() {
  let cut = TWO_TOOLS.find('\u{201c}').unwrap() + 1;
  let (first, second) = TWO_TOOLS.as_bytes().split_at(cut);
  let program = fake(
    &[
      &types("first"),
      here("ping -n 2 127.0.0.1 >nul\n", "sleep 1\n"),
      &types("second"),
    ]
    .concat(),
  );
  std::fs::write(program.path().join("first"), first).unwrap();
  std::fs::write(program.path().join("second"), second).unwrap();
  let (steps, end) = run(agent(&program), turn(&program)).await;
  assert_eq!(steps, steps_of_two_tools());
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn claude_code_says_why_a_turn_failed() {
  let (steps, end) = run_replay(SERVER_ERROR, 1).await;
  assert_eq!(steps, [session()]);
  let said = sentence(end);
  assert!(
    said.starts_with("Claude Code gave up: API Error: 500 Internal server error."),
    "{said}"
  );
}

#[tokio::test]
async fn claude_code_says_that_the_plan_or_the_balance_is_used_up() {
  let (steps, end) = run_replay(LIMIT, 1).await;
  assert_eq!(steps, [session()]);
  let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000);
  assert!(
    matches!(&end, End::Failed(AgentError::AtLimit { agent, model: None, until })
      if agent == "Claude Code" && *until == Some(then)),
    "{end:?}"
  );

  let (steps, end) = run_replay(FAILED, 1).await;
  assert_eq!(
    steps,
    [
      session(),
      context(),
      text("I will look at the reader."),
      call("toolu_1", "read_file", json!({"path": "src/reader.py"})),
      result("toolu_1", ToolAnswer::ok("ok")),
      usage(1),
    ]
  );
  assert!(
    matches!(
      end,
      End::Failed(AgentError::AtLimit {
        model: None,
        until: None,
        ..
      })
    ),
    "{end:?}"
  );

  let (_, end) = run_replay(&LIMIT.replace("\"resetsAt\"", "\"overageResetsAt\""), 1).await;
  assert!(
    matches!(end, End::Failed(AgentError::AtLimit { until: Some(until), .. }) if until == then),
    "{end:?}"
  );
}

#[tokio::test]
async fn claude_code_says_which_model_is_used_up() {
  for (kind, name, expected) in [
    ("five_hour", "5-hour limit", None),
    ("seven_day", "weekly limit", None),
    ("overage", "usage credit limit", None),
    ("something_new", "monthly limit", None),
    ("seven_day_opus", "Opus limit", Some("Opus")),
    ("seven_day_sonnet", "Sonnet limit", Some("Sonnet")),
    // On the smallest plan and on the largest one there is no other weekly limit than this.
    ("seven_day_sonnet", "weekly limit", None),
    ("seven_day_overage_included", "Fable limit", Some("Fable")),
  ] {
    let limit = LIMIT.replace("\"five_hour\"", &format!("\"{kind}\""));
    let limit = limit.replace("hit your 5-hour limit", &format!("hit your {name}"));
    assert_eq!(limit != LIMIT, kind != "five_hour");
    let (_, end) = run_replay(&limit, 1).await;
    let End::Failed(error @ AgentError::AtLimit { .. }) = end else {
      panic!("{kind}: {end:?}")
    };
    let of = expected.map_or(String::new(), |model| format!(" ({model})"));
    assert_eq!(error.to_string(), format!("Claude Code{of} is at its limit"), "{kind}");
    let AgentError::AtLimit { model, until, .. } = error else {
      unreachable!()
    };
    assert_eq!(model.map(|model| model.name), expected.map(Into::into), "{kind}");
    assert!(until.is_some(), "{kind}");
  }
}

#[tokio::test]
async fn claude_code_says_what_it_was_asked_for_when_a_model_was_used_up() {
  let opus = LIMIT.replace("\"five_hour\"", "\"seven_day_opus\"");
  let went_on = opus.clone();
  let opus = opus.replace("claude-sonnet-5-5", "claude-opus-5-5");
  assert!(opus != went_on);
  for (output, asked, expected) in [
    (&opus, None, Some("default")),
    (&opus, Some("default"), Some("default")),
    (&opus, Some("claude-opus-5-5"), Some("claude-opus-5-5")),
    // It began with another one, so the limit is not that of the one that was asked for.
    (&went_on, Some("sonnet"), None),
  ] {
    let program = replay(output, 1);
    let turn = Turn {
      model: asked.map(Into::into),
      ..turn(&program)
    };
    let (_, end) = run(agent(&program), turn).await;
    let End::Failed(AgentError::AtLimit { model: Some(model), .. }) = end else {
      panic!("{asked:?}: {end:?}")
    };
    assert_eq!((&*model.name, model.ran_as.as_deref()), ("Opus", expected), "{asked:?}");
  }
}

#[tokio::test]
async fn claude_code_says_that_fable_is_used_up_when_it_was_asked() {
  let (steps, end) = run_replay(FABLE_LIMIT, 1).await;
  assert_eq!(steps, [session()]);
  let End::Failed(AgentError::AtLimit { model, until, .. }) = end else {
    panic!("{end:?}")
  };
  assert_eq!(model.map(|model| model.name).as_deref(), Some("Fable"));
  assert_eq!(until, Some(SystemTime::UNIX_EPOCH + Duration::from_secs(4_000_000_000)));

  let of_the_week = FABLE_LIMIT.replace("seven_day_overage_included", "seven_day");
  let near_it = FABLE_LIMIT.replace("\"status\":\"rejected\"", "\"status\":\"allowed_warning\"");
  for output in [FABLE_WITHOUT_CREDITS, &of_the_week, &near_it] {
    assert_ne!(output, FABLE_LIMIT);
    let said = sentence(run_replay(output, 1).await.1);
    assert!(said.contains("Switch to another model to continue."), "{said}");
  }
}

#[test]
fn claude_code_takes_the_limit_of_a_model_back_by_the_one_that_ran() {
  listed(async |listed| {
    let after = async |output: &str, code: i32, asked: Option<&str>| {
      let program = replay(output, code);
      let turn = Turn {
        model: asked.map(Into::into),
        ..turn(&program)
      };
      listed.after("claude-code", agent(&program), turn).await.1
    };
    // Far ahead, so that it is not over by itself.
    let opus = LIMIT.replace("\"five_hour\"", "\"seven_day_opus\"");
    let opus = opus.replace("1798000000", "4000000000");
    let with = |model: &str| TWO_TOOLS.replace("claude-opus-5-5", model);
    let used_up = |name: &str| [Some(name.to_owned())];

    let names = [Some("opus"), None, Some("default"), Some("claude-opus-5-5")];
    for (first, then) in names.into_iter().zip(names.into_iter().cycle().skip(1)) {
      assert_eq!(after(&opus, 1, first).await, used_up("Opus"));
      assert_eq!(after(&opus, 1, then).await, used_up("Opus"));
      assert_eq!(after(&with("claude-sonnet-5-5"), 0, first).await, used_up("Opus"));
      assert_eq!(after(&with("claude-opus-5-6[1m]"), 0, first).await, []);
    }

    let changes = TWO_TOOLS.replacen("claude-opus-5-5", "claude-fable-5-1", 1);
    assert_eq!(after(FABLE_LIMIT, 1, Some("fable")).await, used_up("Fable"));
    assert_eq!(after(&changes, 0, Some("fable")).await, used_up("Fable"));
    let own = json!({"model": "<synthetic>", "content": [{"type": "text", "text": "No response requested."}]});
    let own = json!({"type": "assistant", "message": own}).to_string();
    let fable = with("claude-fable-5");
    let (said, ends) = fable.trim_end().rsplit_once('\n').unwrap();
    let fable = format!("{said}\n{own}\n{ends}\n");
    assert_eq!(after(&fable, 0, Some("fable")).await, []);
  });
}

fn said(words: &str, usage: Value) -> String {
  let message = json!({"id": "msg_1", "content": [{"type": "text", "text": words}], "usage": usage});
  json!({"type": "assistant", "message": message}).to_string()
}

#[tokio::test]
async fn claude_code_says_how_full_the_conversation_is() {
  let small = json!({"input_tokens": 1, "cache_creation_input_tokens": 20, "cache_read_input_tokens": 300, "output_tokens": 4000});
  let more = json!({"input_tokens": 5000, "output_tokens": 1});
  let goes = json!({"input_tokens": 9000, "output_tokens": 90, "iterations": [
    {"type": "message", "input_tokens": 5000, "output_tokens": 50},
    {"type": "message", "input_tokens": 5050, "output_tokens": 10},
    {"type": "advisor_message", "input_tokens": 7, "output_tokens": 7},
  ]});
  let mut below: Value = serde_json::from_str(&said("From below.", json!({"input_tokens": 77}))).unwrap();
  below["parent_tool_use_id"] = "toolu_1".into();
  let begins = TWO_TOOLS
    .lines()
    .take_while(|line| !line.contains("\"type\":\"assistant\""));
  let ends = TWO_TOOLS.lines().last().unwrap();
  let whole = ends.replace(
    "\"iterations\":[]",
    "\"iterations\":[{\"type\":\"compaction\",\"input_tokens\":9},{\"type\":\"message\",\"input_tokens\":5060,\"output_tokens\":40}]",
  );
  assert_ne!(whole, ends);
  let lines = [
    said("One.", small.clone()),
    said("Two.", small),
    below.to_string(),
    said("Three.", more),
    said("Four.", goes),
    said("Five.", Value::Null),
    said(
      "Six.",
      json!({"input_tokens": 0, "output_tokens": 0, "iterations": null}),
    ),
    said("Seven.", json!({"input_tokens": "many", "iterations": 5})),
  ];
  let lines: Vec<_> = begins.map(str::to_owned).chain(lines).chain([whole]).collect();
  let (steps, end) = run_replay(&lines.join("\n"), 0).await;
  let expected = [
    session(),
    Step::Context(4321),
    text("One."),
    text("\n\nTwo."),
    text("\n\nFrom below."),
    Step::Context(5001),
    text("\n\nThree."),
    Step::Context(5060),
    text("\n\nFour."),
    text("\n\nFive."),
    text("\n\nSix."),
    text("\n\nSeven."),
    Step::Context(5100),
    usage(3),
  ];
  assert_eq!(steps, expected);
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn claude_code_takes_the_largest_numbers() {
  let kinds = json!({
    "input_tokens": u64::MAX,
    "cache_creation_input_tokens": u64::MAX,
    "cache_read_input_tokens": u64::MAX,
    "output_tokens": u64::MAX,
  });
  let of_a_model = json!({
    "inputTokens": u64::MAX,
    "cacheCreationInputTokens": u64::MAX,
    "cacheReadInputTokens": u64::MAX,
    "outputTokens": u64::MAX,
  });
  let begins = TWO_TOOLS
    .lines()
    .take_while(|line| !line.contains("\"type\":\"assistant\""));
  let mut ends: Value = serde_json::from_str(TWO_TOOLS.lines().last().unwrap()).unwrap();
  ends["model_usage_since_last_result"] = json!({"one": of_a_model, "other": of_a_model});
  let lines = begins.map(str::to_owned).chain([said("One.", kinds), ends.to_string()]);
  let (steps, end) = run_replay(&lines.collect::<Vec<_>>().join("\n"), 0).await;
  let most = Step::Usage(Usage {
    input: u64::MAX,
    cached_input: u64::MAX,
    output: u64::MAX,
    context_window: None,
  });
  assert_eq!(steps, [session(), Step::Context(u64::MAX), text("One."), most]);
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn claude_code_does_not_take_a_short_throttle_for_a_used_up_plan() {
  let (_, end) = run_replay(TOO_FAST, 1).await;
  let said = sentence(end);
  assert!(said.contains("Request rejected (429)"), "{said}");

  let beyond = THROTTLED.replace(
    "\"isUsingOverage\":false",
    "\"resetsAt\":1798000000,\"isUsingOverage\":true",
  );
  assert_ne!(beyond, THROTTLED);
  for output in [THROTTLED, &beyond] {
    let (steps, end) = run_replay(output, 1).await;
    assert_eq!(steps, [session()]);
    let said = sentence(end);
    assert!(said.contains("(not your usage limit)"), "{said}");
  }
}

#[tokio::test]
async fn claude_code_says_that_nobody_is_signed_in_or_the_key_is_refused() {
  let (steps, end) = run_replay(SIGNED_OUT, 1).await;
  assert_eq!(steps, [session()]);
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
  assert_eq!(steps[0], session());
  let tries = steps[1..].iter().map(|step| match step {
    Step::Retry { attempt, of, .. } => (*attempt, *of),
    other => panic!("{other:?}"),
  });
  assert!(tries.eq((2..=11).map(|attempt| (attempt, Some(11)))), "{steps:?}");
  assert!(
    matches!(&end, End::Failed(AgentError::KeyRefused { provider }) if provider == "http://127.0.0.1:9"),
    "{end:?}"
  );
}

fn turn_with_session(workspace: &TempDir) -> Turn {
  let mut turn = turn(workspace);
  turn.session = Some(SESSION.into());
  turn
}

#[tokio::test]
async fn claude_code_counts_only_this_turn_when_it_goes_on() {
  let program = replay(WENT_ON, 0);
  let (steps, end) = run(agent(&program), turn_with_session(&program)).await;
  assert_eq!(steps, [session(), context(), text("Second."), usage(1)]);
  assert!(matches!(end, End::Done), "{end:?}");
}

fn summing_up(how: SumsUp, tokens: u64, context_window: u64) -> [Step; 8] {
  [
    Step::Context(tokens + 1),
    call("toolu_full", "edit_file", edit()),
    result("toolu_full", ToolAnswer::ok("Changed.")),
    Step::SumsUp(SumsUp::Begun),
    Step::SumsUp(how),
    Step::Context(11),
    text("Done."),
    Step::Usage(Usage {
      input: tokens + 20,
      cached_input: 0,
      output: 50,
      context_window: Some(context_window),
    }),
  ]
}

#[tokio::test]
async fn claude_code_says_that_it_sums_up() {
  for (output, how) in [(SUMMED_UP, SumsUp::Done), (NOT_SUMMED_UP, SumsUp::CameToNothing)] {
    let begins = output.lines().find(|line| line.contains("\"compacting\"")).unwrap();
    let still = output.replace(begins, &format!("{begins}\n{begins}"));
    for output in [output, &still] {
      let (steps, end) = run_replay(output, 0).await;
      assert!(matches!(end, End::Done), "{end:?}");
      assert_eq!(steps[1..], summing_up(how, 190_000, 200_000));
    }

    let retry = r#"{"type":"system","subtype":"api_retry","attempt":1,"max_retries":10,"retry_delay_ms":500}"#;
    let busy = output.replace(begins, &format!("{begins}\n{retry}\n{begins}"));
    let (steps, _) = run_replay(&busy, 0).await;
    let begun = steps
      .iter()
      .position(|step| *step == Step::SumsUp(SumsUp::Begun))
      .unwrap();
    assert!(matches!(steps[begun + 1], Step::Retry { attempt: 2, .. }), "{steps:?}");
    assert_eq!(steps[begun + 2..begun + 4], summing_up(how, 190_000, 200_000)[3..5]);
  }
}

#[tokio::test]
async fn claude_code_says_that_a_conversation_is_gone() {
  let damaged = SESSION_LOST.replace("No conversation found with session ID:", "Failed to resume session:");
  for output in [SESSION_LOST, &damaged] {
    let program = replay(output, 1);
    let (steps, end) = run(agent(&program), turn_with_session(&program)).await;
    assert_eq!(steps, []);
    assert!(
      matches!(&end, End::Failed(AgentError::SessionLost { agent }) if agent == "Claude Code"),
      "{end:?}"
    );
  }
  let program = replay(SERVER_ERROR, 1);
  let (_, end) = run(agent(&program), turn_with_session(&program)).await;
  sentence(end);
}

/// Since 2.1.341 it can refuse a conversation that another account has begun, in an account's folder where somebody else
/// has signed in since.
#[tokio::test]
async fn claude_code_does_not_go_on_with_the_conversation_of_another_account() {
  let refusal = "This session wasn't opened. To continue in a copy on the current sign-in, add --fork-session. \
                 To continue on the current sign-in, add --allow-account-switch (same session)";
  let line = json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "errors": [refusal]});
  let said = replay(&line.to_string(), 1);
  let written = fake(here(
    "type \"%~dp0refusal\" 1>&2\nexit 1",
    "cat \"$here/refusal\" >&2\nexit 1",
  ));
  std::fs::write(written.path().join("refusal"), refusal).unwrap();
  for program in [said, written] {
    let (steps, end) = run(agent(&program), turn_with_session(&program)).await;
    assert_eq!(steps, []);
    assert!(matches!(end, End::Failed(AgentError::SessionLost { .. })), "{end:?}");
    let (_, end) = run(agent(&program), turn(&program)).await;
    assert!(matches!(end, End::Failed(AgentError::Failed(_))), "{end:?}");
  }
}

#[tokio::test]
async fn claude_code_says_who_is_signed_in_and_on_which_plan() {
  let standing = agent(&replay(SIGNED_IN_STATUS, 0)).standing().await.unwrap();
  assert_eq!(
    standing,
    Standing {
      name: Some("person@example.com".into()),
      plan: Some("Max".into()),
    }
  );
  let by_use = r#"{"loggedIn": true, "authMethod": "api_key", "email": "person@example.com", "mood": "good"}"#;
  let standing = agent(&replay(by_use, 0)).standing().await.unwrap();
  assert_eq!(
    (standing.name.as_deref(), standing.plan),
    (Some("person@example.com"), None)
  );

  let error = agent(&replay(SIGNED_OUT_STATUS, 1)).standing().await.unwrap_err();
  assert!(matches!(error, AgentError::SignedOut { .. }), "{error:?}");

  let error = agent(&fake("echo unknown command>&2\nexit 1"))
    .standing()
    .await
    .unwrap_err();
  assert_eq!(
    error.to_string(),
    "Claude Code did not say who is signed in: unknown command"
  );
  let error = agent(&tempfile::tempdir().unwrap()).standing().await.unwrap_err();
  assert!(
    matches!(error, AgentError::Process(ProcessError::NotFound { .. })),
    "{error:?}"
  );
}

fn with_version(version: &str) -> TempDir {
  let is_asked = here(
    "if not \"%~1\"==\"--version\" type \"%~dp0status\" & exit 0\n",
    "[ \"$1\" = --version ] || { cat \"$here/status\"; exit 0; }\n",
  );
  let folder = fake(&format!("{is_asked}{version}"));
  std::fs::write(folder.path().join("status"), SIGNED_IN_STATUS).unwrap();
  folder
}

#[tokio::test]
async fn claude_code_says_which_version_it_is() {
  for (says, expected) in [
    (
      here("echo 2.1.312 (Claude Code)", "echo '2.1.312 (Claude Code)'"),
      Some("2.1.312"),
    ),
    ("echo 3.0.0-beta.1", Some("3.0.0-beta.1")),
    ("echo Something else", None),
    ("echo error: unknown option>&2\nexit 1", None),
  ] {
    let program = with_version(says);
    let agent = agent(&program).with_version_wait(Duration::from_secs(60));
    let look = agent.look().await;
    assert_eq!(look.version.as_deref(), expected, "{says}");
    assert_eq!(
      look.standing.unwrap().name.as_deref(),
      Some("person@example.com"),
      "{says}"
    );
    std::fs::write(program.path().join("status"), SIGNED_OUT_STATUS).unwrap();
    let look = agent.look().await;
    assert_eq!(look.version.as_deref(), expected, "{says}");
    assert!(matches!(look.standing, Err(AgentError::SignedOut { .. })), "{says}");
  }
  let look = agent(&tempfile::tempdir().unwrap()).look().await;
  assert!(look.version.is_none() && look.standing.is_err());
}

#[tokio::test]
async fn claude_code_does_not_wait_for_its_version() {
  let program = with_version(HANGS);
  let began = Instant::now();
  let look = agent(&program).look().await;
  assert_eq!(
    (look.standing.unwrap().plan.as_deref(), look.version),
    (Some("Max"), None)
  );
  assert!(began.elapsed() < Duration::from_secs(30), "it waited");
  let held = program.path().join("held");
  until(|| !held.exists() || has_let_go(&held)).await;
}

#[tokio::test]
async fn claude_code_lists_the_models_of_the_account() {
  let names = |models: &[simpleharness_core::agent::Model]| {
    models
      .iter()
      .map(|model| (model.id.clone(), model.name.clone()))
      .collect::<Vec<_>>()
  };
  let pair = |id: &str, name: &str| (id.to_owned(), name.to_owned());
  let models = agent(&replay(MODELS, 0)).models().await.unwrap();
  assert_eq!(
    names(&models),
    [
      pair("default", "Default (Opus 5.6)"),
      pair("opus", "Opus 5.6"),
      pair("fable", "Fable 5.2"),
      pair("sonnet", "Sonnet 5.6"),
      pair("haiku", "Haiku 5.5"),
    ]
  );
  let older = names(&agent(&replay(OLDER_MODELS, 0)).models().await.unwrap());
  let older = older.iter().map(|(_, name)| name.as_str());
  let expected = ["Default (Opus 5.5)", "Opus 5.5", "Fable 5.1", "Sonnet 5.5", "Haiku 5.5"];
  assert_eq!(older.collect::<Vec<_>>(), expected);
  assert_eq!(models[1].efforts, ["low", "medium", "high", "xhigh", "max"]);
  let limited_as = models.iter().map(|model| model.limited_as.as_deref());
  let expected = [Some("Opus"), Some("Opus"), Some("Fable"), Some("Sonnet"), None];
  assert_eq!(limited_as.collect::<Vec<_>>(), expected);

  let halved = MODELS.replace("\"Fable\"", r#""Fable \ud83d""#);
  let models = agent(&replay(&halved, 0)).models().await.unwrap();
  assert_eq!(names(&models)[2], pair("fable", "Fable \u{fffd}"));

  let others = MODELS
    .replace("\"supportedEffortLevels\"", "\"efforts\"")
    .replace("\"value\": \"fable\"", "\"value\": \"fable\", \"disabled\": true");
  let models = agent(&replay(&others, 0)).models().await.unwrap();
  assert_eq!(models.len(), 4);
  assert!(
    models
      .iter()
      .all(|model| model.id != "fable" && model.efforts.is_empty())
  );

  let refused = r#"{"type":"control_response","response":{"subtype":"error","error":"Unknown"}}"#;
  for program in [
    fake("exit 1"),
    replay("", 0),
    replay(refused, 0),
    replay(&MODELS.replace("displayName", "label"), 0),
  ] {
    let error = agent(&program).models().await.unwrap_err();
    assert_eq!(error.to_string(), "Claude Code did not say which models it has");
    let AgentError::ModelsUnsaid { documented: models, .. } = error else {
      panic!("{error:?}");
    };
    assert_eq!(models[0].id, "default");
    assert_eq!(models[0].limited_as, None, "nobody has said it");
    assert_eq!(models[1].limited_as.as_deref(), Some("Opus"));
  }
  let error = agent(&tempfile::tempdir().unwrap()).models().await.unwrap_err();
  assert!(
    matches!(error, AgentError::Process(ProcessError::NotFound { .. })),
    "{error:?}"
  );
}

#[tokio::test]
async fn claude_code_model_has_its_version_only_where_it_can_be_read() {
  let list = |models: Value| {
    let answer = json!({"subtype": "success", "response": {"models": models}});
    json!({"type": "control_response", "response": answer}).to_string()
  };
  for (value, resolved, said, expected) in [
    ("opus", json!("claude-opus-6"), "Opus", "Opus 6"),
    ("opus", json!("claude-opus-5-10"), "Opus", "Opus 5.10"),
    ("haiku", json!("claude-haiku-4-5-20251001"), "Haiku", "Haiku 4.5"),
    (
      "opus[1m]",
      json!("claude-opus-5-6[1m]"),
      "Opus (1M context)",
      "Opus 5.6 (1M context)",
    ),
    ("claude-opus-5-5", json!("claude-opus-5-5"), "Opus 5.5", "Opus 5.5"),
    ("opusplan", json!("claude-opus-5-6"), "Opus Plan Mode", "Opus Plan Mode"),
    ("default", json!("claude-sonnet-5-6"), "Default", "Default (Sonnet 5.6)"),
    (
      "default",
      json!("us.anthropic.claude-opus-5-6-v1:0"),
      "Default (recommended)",
      "Default (recommended)",
    ),
    ("opus", json!("claude-3-opus-20240229"), "Opus", "Opus"),
    ("opus", json!("claude-opus-latest"), "Opus", "Opus"),
    ("opus", json!("claude-opus-20251001"), "Opus", "Opus"),
    ("opus", json!("claude-opus-5-6-1"), "Opus", "Opus"),
    ("opus", json!("claude-"), "Opus", "Opus"),
    ("opus", json!("claude-\u{f6}pus-5"), "Opus", "Opus"),
    ("opus", json!(""), "Opus", "Opus"),
    ("opus", json!(null), "Opus", "Opus"),
  ] {
    let listed = json!([{"value": value, "resolvedModel": resolved, "displayName": said}]);
    let models = agent(&replay(&list(listed), 0)).models().await.unwrap();
    assert_eq!(
      (models[0].id.as_str(), models[0].name.as_str()),
      (value, expected),
      "{resolved}"
    );
  }
}

fn signing_in(address: &str, then: &str) -> TempDir {
  fake(here(
    &format!("if not \"%*\"==\"auth login\" exit 9\ncall \"%BROWSER%\" \"{address}\"\n{then}"),
    &format!("[ \"$*\" = 'auth login' ] || exit 9\n\"$BROWSER\" '{address}'\n{then}"),
  ))
}

#[tokio::test]
async fn claude_code_signs_in_through_the_browser_we_open() {
  const ADDRESS: &str = "https://example.com/authorize?scope=a+b&state=c";
  let writes_down = here(
    "echo %BROWSER%>\"%~dp0browser\"\n",
    "echo \"$BROWSER\" >\"$here/browser\"\n",
  );
  let ends = [
    ("echo Login successful.\nexit 0", None),
    ("echo Login failed: No code>&2\nexit 1", Some("Login failed: No code")),
  ];
  for (end, fault) in ends {
    let program = signing_in(ADDRESS, &format!("{writes_down}{}{end}", waits_for("done")));
    let done = program.path().join("done");
    let shown = Arc::new(Mutex::new(Vec::new()));
    let seen = shown.clone();
    let agent = agent(&program).with_browser(Browser::new(move |address| {
      seen.lock().unwrap().push(address.to_owned());
      std::fs::write(&done, "")
    }));
    let signed_in = timeout(Duration::from_secs(60), agent.sign_in())
      .await
      .expect("an end in time");
    assert_eq!(*shown.lock().unwrap(), [ADDRESS]);
    let folder = std::fs::read_to_string(program.path().join("browser")).unwrap();
    let folder = Path::new(folder.trim()).parent().unwrap();
    assert_eq!(folder.parent().unwrap(), program.path().join("turns"));
    assert!(!folder.exists(), "{} is still there", folder.display());
    let expected =
      fault.map(|fault| format!("Nobody was signed in to Claude Code. The last it wrote about it: {fault}"));
    assert_eq!(signed_in.err().map(|error| error.to_string()), expected);
  }

  let missing = agent(&tempfile::tempdir().unwrap()).sign_in().await.unwrap_err();
  assert!(
    matches!(missing, AgentError::Process(ProcessError::NotFound { .. })),
    "{missing:?}"
  );
}

#[tokio::test]
async fn claude_code_opens_nothing_but_pages_to_sign_in() {
  for address in [
    "C:\\Windows\\System32\\calc.exe",
    "file:///C:/Windows/System32/calc.exe",
    "http://example.com/",
    "http://127.0.0.1:8080/",
    "http://localhost:8080/",
  ] {
    let program = signing_in(address, HANGS);
    let agent = agent(&program).with_browser(Browser::new(|address| panic!("{address} was opened")));
    let ended = timeout(Duration::from_secs(40), agent.sign_in()).await;
    assert_eq!(
      ended.expect("an end at once").unwrap_err().to_string(),
      "Claude Code could not sign in: the browser did not open (only addresses that begin with `https://` are opened).",
      "{address}"
    );
  }
}

#[tokio::test]
async fn claude_code_does_not_wait_for_a_browser_that_did_not_open() {
  let program = signing_in("https://example.com/", HANGS);
  let held = program.path().join("held");
  let begun = held.clone();
  let agent = agent(&program).with_browser(Browser::new(move |_| {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !begun.exists() && Instant::now() < deadline {
      std::thread::sleep(Duration::from_millis(10));
    }
    Err(io::Error::other("no window is open"))
  }));
  let ended = timeout(Duration::from_secs(40), agent.sign_in()).await.unwrap();
  assert_eq!(
    ended.unwrap_err().to_string(),
    "Claude Code could not sign in: the browser did not open (no window is open)."
  );
  until(|| has_let_go(&held)).await;
}

#[tokio::test]
async fn claude_code_signs_nobody_in_without_a_browser() {
  let program = signing_in("https://example.com/", HANGS);
  let ended = timeout(Duration::from_secs(40), agent(&program).sign_in()).await;
  assert_eq!(
    ended.expect("an end at once").unwrap_err().to_string(),
    "Claude Code could not sign in: the browser did not open (there is no window to show the page in)."
  );
}

#[tokio::test]
async fn claude_code_can_end_while_its_address_is_shown() {
  let (is_shown, shown) = std::sync::mpsc::channel::<()>();
  let shown = Mutex::new(shown);
  let program = signing_in("https://example.com/", &(waits_for("asked") + "exit 0"));
  let asked = program.path().join("asked");
  let agent = agent(&program).with_browser(Browser::new(move |_| {
    std::fs::write(&asked, "")?;
    let _ = shown.lock().unwrap().recv();
    Ok(())
  }));
  let ended = timeout(Duration::from_secs(30), agent.sign_in()).await;
  drop(is_shown);
  ended.expect("an end while the window has not answered yet").unwrap();
}

#[tokio::test]
async fn claude_code_ends_when_the_sign_in_is_given_up() {
  let program = signing_in("https://example.com/", HANGS);
  let held = program.path().join("held");
  let agent = agent(&program).with_browser(Browser::new(|_| Ok(())));
  tokio::select! {
    ended = agent.sign_in() => panic!("{ended:?}"),
    () = until(|| held.exists()) => {}
  }
  until(|| has_let_go(&held)).await;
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
  let cut = TWO_TOOLS.find("mcp__harness__edit_file\",\"type\"").unwrap();
  let program = fake(&(types("output") + "echo it broke>&2\nexit 3"));
  std::fs::write(program.path().join("output"), &TWO_TOOLS[..cut]).unwrap();
  let (steps, end) = run(agent(&program), turn(&program)).await;
  assert_eq!(steps, steps_of_two_tools()[..6]);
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
  let program = fake(&(types("output") + HANGS));
  let output: String = TWO_TOOLS.split_inclusive('\n').take(4).collect();
  std::fs::write(program.path().join("output"), output).unwrap();
  let held = program.path().join("held");

  let stop = CancellationToken::new();
  let mut events = start(Arc::new(agent(&program)), turn(&program), stop.clone());
  assert!(matches!(next(&mut events).await, Some(Event::Step(Step::Session(_)))));
  assert!(matches!(next(&mut events).await, Some(Event::Step(Step::Context(_)))));
  assert!(matches!(next(&mut events).await, Some(Event::Step(Step::Text(_)))));
  assert!(matches!(next(&mut events).await, Some(Event::Step(Step::Text(_)))));
  until(|| held.exists()).await;
  assert!(!has_let_go(&held), "it was not running");
  stop.cancel();
  assert!(matches!(next(&mut events).await, Some(Event::End(End::Stopped))));
  until(|| has_let_go(&held)).await;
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
  let in_cmd = "echo %*>\"%~dp0arguments\"\necho %~dp9>\"%~dp0where\"\ncopy \"%~dp9*\" \"%~dp0\" >nul\n\
                  echo %HARNESS_TOKEN% %NO_PROXY% %CLAUDE_CONFIG_DIR%>\"%~dp0environment\"\n\
                  powershell -NoProfile -NonInteractive -Command \"[Console]::In.ReadLine()\">\"%~dp0input\"\n\
                  type \"%~dp0output\"";
  let in_sh = "all \"$@\" >\"$here/arguments\"\necho \"$given/\" >\"$here/where\"\ncp \"$given\"/* \"$here\"\n\
               echo \"$HARNESS_TOKEN $NO_PROXY $CLAUDE_CONFIG_DIR\" >\"$here/environment\"\n\
               head -n 1 >\"$here/input\"\ncat \"$here/output\"\n";
  let program = fake(here(in_cmd, in_sh));
  std::fs::write(program.path().join("output"), TWO_TOOLS).unwrap();
  let account = program.path().join("account");
  let agent = ClaudeCode::new(Some(account.clone()), program.path())
    .with_access(no_tools())
    .with_path(program.path());
  let mut turn = turn_with_session(&program);
  turn.instructions = "The rules.\n".repeat(4000);
  turn.model = Some("a-model".into());
  turn.effort = Some("high".into());
  turn.images = vec![picture()];
  let instructions = turn.instructions.clone();
  let (_, end) = run(agent, turn).await;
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
  // No live test would show that `--strict-mcp-config` is gone: the servers that one can set up are kept out by
  // `--setting-sources ""` as well.
  let folder = written("where").trim().to_owned();
  assert_eq!(
    written("arguments")
      .trim()
      .replace(&folder, "<folder>\\")
      .replace(&format!("\"{folder}"), "\"<folder>\\")
      .replace("\"<folder>\\mcp.json\"", "<folder>\\mcp.json")
      .replace("\"<folder>\\instructions.md\"", "<folder>\\instructions.md"),
    format!(
      "-p --output-format stream-json --verbose --tools \"\" --strict-mcp-config --mcp-config <folder>\\mcp.json \
       --setting-sources \"\" --allowedTools mcp__harness --disable-slash-commands --input-format stream-json \
       --replay-user-messages --include-partial-messages --system-prompt-snapshot off --model a-model --effort high --append-system-prompt-file \
       <folder>\\instructions.md --resume {SESSION}"
    )
  );
  let servers: Value = serde_json::from_str(&written("mcp.json")).unwrap();
  let ours = &servers["mcpServers"]["harness"];
  assert_eq!(ours["url"], "http://127.0.0.1:9/mcp");
  assert_eq!(ours["headers"]["Authorization"], "Bearer ${HARNESS_TOKEN}");
  let told = written("instructions.md");
  let names = told.strip_suffix(&instructions).unwrap();
  for part in [
    "named without `mcp__harness__` in front",
    "`mcp__harness__read_file`, not `read_file`",
  ] {
    assert!(names.contains(part), "{names}");
  }
  assert!(!names.contains("find_tools"), "{names}");
  assert_eq!(Path::new(&folder).parent().unwrap(), program.path().join("turns"));
  assert!(!Path::new(&folder).exists(), "the folder is still there");

  let input: Value = serde_json::from_str(&written("input")).unwrap();
  let [words, image] = &input["message"]["content"].as_array().unwrap()[..] else {
    panic!("{input}")
  };
  assert_eq!(words["text"], "\nFix the reader.");
  assert_eq!(image["source"]["media_type"], "image/png");
}

pub struct Held(TempDir);

impl Held {
  pub fn new() -> Self {
    let takes = here(
      "copy \"%~dp9*\" \"%~dp0\" >nul\n>\"%~dp0token\" echo %HARNESS_TOKEN%\n>\"%~dp0here\" echo It is.\n",
      "cp \"$given\"/* \"$here\"\necho \"$HARNESS_TOKEN\" >\"$here/token\"\necho It is. >\"$here/here\"\n",
    );
    let program = fake(&[takes, &waits_for("done"), &types("output")].concat());
    std::fs::write(program.path().join("output"), TWO_TOOLS).unwrap();
    Self(program)
  }

  pub fn agent(&self) -> ClaudeCode {
    ClaudeCode::new(None, self.0.path()).with_path(self.0.path())
  }

  fn read(&self, file: &str) -> String {
    std::fs::read_to_string(self.0.path().join(file)).unwrap()
  }

  pub async fn given(&self) -> (String, Client) {
    let here = self.0.path().join("here");
    until(|| here.exists()).await;
    let servers: Value = serde_json::from_str(&self.read("mcp.json")).unwrap();
    let access = ToolAccess {
      url: servers["mcpServers"]["harness"]["url"].as_str().unwrap().into(),
      token: Secret::new(self.read("token").trim()),
    };
    let client = Client::connect(&access, "2025-11-25").await;
    (self.read("instructions.md"), client)
  }

  pub fn goes_on(&self) {
    std::fs::write(self.0.path().join("done"), "").unwrap();
  }
}

pub async fn tools_of(client: &Client) -> Vec<ToolDefinition> {
  let mut listed = read(client.post(2, "tools/list", json!({})).await).await;
  let tools: Vec<Value> = serde_json::from_value(listed["result"]["tools"].take()).unwrap();
  let text = |value: &Value| value.as_str().unwrap().to_owned();
  tools
    .into_iter()
    .map(|tool| ToolDefinition {
      name: text(&tool["name"]),
      description: text(&tool["description"]),
      parameters: tool["inputSchema"].clone(),
    })
    .collect()
}

struct Naming(Mutex<Vec<(String, ToolCall)>>);

const SKILLS: &str = "Loads a skill.\n\nThe skills are:\n- find: Take `search`, then `read_file`.";

impl Naming {
  fn described(read_file: &str, search: &str) -> Vec<ToolDefinition> {
    let tool = |name: &str, description: &str, properties: Value| ToolDefinition {
      name: name.into(),
      description: description.into(),
      parameters: json!({"type": "object", "properties": properties}),
    };
    vec![
      tool(
        "read_file",
        &format!("Reads what {search} found; {search} again for more. No read_file, `web_fetch` or `read_file x`."),
        json!({
          "description": {"type": "string", "description": format!("For {read_file} alone.")},
          "how": {"enum": ["`search`", "search"], "default": "`search`"},
          "parts": {"type": "array", "items": {
            "type": "object",
            "properties": {"path": {"description": format!("As {search} gives it.")}},
          }},
          "one": {"anyOf": [{"type": "null", "description": format!("See {search}.")}]},
        }),
      ),
      tool("search", "Looks for a text.", json!({})),
      tool(
        "skill",
        SKILLS,
        json!({"skill": {"type": "string", "description": "The name of the skill."}}),
      ),
      tool(
        "docs__search",
        "Better than `search`.",
        json!({"path": {"type": "string", "description": "Not for `read_file`."}}),
      ),
    ]
  }
}

impl Toolbox for Naming {
  fn definitions(&self) -> Vec<ToolDefinition> {
    Self::described("`read_file`", "`search`")
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    self.0.lock().unwrap().push((agent.into(), call));
    Box::pin(async { ToolAnswer::ok("Now `read_file`.") })
  }
}

#[tokio::test]
async fn claude_code_reads_the_whole_names_in_what_our_tools_say() {
  let held = Held::new();
  let tools = Arc::new(Naming(Mutex::default()));
  let project = tempfile::tempdir().unwrap();
  let turn = Turn {
    tools: tools.clone(),
    ..turn(&project)
  };
  let look = async {
    let (_, client) = held.given().await;
    let offered = tools_of(&client).await;
    let answer = client.call(3, "search", json!({"pattern": "`read_file`"})).await;
    held.goes_on();
    (offered, answer)
  };
  let ((_, end), (offered, answer)) = tokio::join!(run(held.agent(), turn), look);
  assert!(matches!(end, End::Done), "{end:?}");

  let expected = Naming::described("`mcp__harness__read_file`", "`mcp__harness__search`");
  assert_eq!(offered.len(), expected.len());
  for (offered, expected) in offered.iter().zip(&expected) {
    assert_eq!(offered.name, expected.name);
    assert_eq!(offered.description, expected.description);
    assert_eq!(offered.parameters, expected.parameters);
  }
  assert_eq!(answer["result"]["content"][0]["text"], "Now `read_file`.");
  let calls = tools.0.lock().unwrap();
  let [(agent, call)] = &calls[..] else {
    panic!("{calls:?}")
  };
  assert_eq!((agent.as_str(), call.tool.as_str()), ("Claude Code", "search"));
  assert_eq!(call.arguments, json!({"pattern": "`read_file`"}));
}

#[tokio::test]
async fn claude_code_works_in_one_empty_folder_and_not_in_the_project() {
  let in_cmd = "cd>\"%~dp0where\"\ndir /b /a>\"%~dp0found\" 2>nul\necho %*>\"%~dp0arguments\"\n\
                  echo %GIT_DIR%>\"%~dp0git\"\nif exist \"%GIT_DIR%\" echo It is there.>>\"%~dp0git\"\n\
                  copy \"%~dp9instructions.md\" \"%~dp0\" >nul\ntype \"%~dp0output\"";
  // The temporary files are behind a link, and what a program is told of its folder is without it.
  let in_sh = "echo \"${PWD#/private}\" >\"$here/where\"\nls -A >\"$here/found\"\nall \"$@\" >\"$here/arguments\"\n\
               echo \"$GIT_DIR\" >\"$here/git\"\n[ -e \"$GIT_DIR\" ] && echo It is there. >>\"$here/git\"\n\
               cp \"$given/instructions.md\" \"$here\"\ncat \"$here/output\"";
  let program = fake(here(in_cmd, in_sh));
  std::fs::write(program.path().join("output"), TWO_TOOLS).unwrap();
  let folder = program.path().join("not-the-project").display().to_string();
  for session in [None, Some(SESSION.to_owned())] {
    let project = tempfile::tempdir().unwrap();
    let turn = Turn {
      session,
      ..turn(&project)
    };
    let (_, end) = run(agent(&program), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");

    let written = |name: &str| std::fs::read_to_string(program.path().join(name)).unwrap();
    assert_eq!(written("where").trim(), folder);
    assert_eq!(written("found"), "");
    let project = project.path().display().to_string();
    let arguments = written("arguments");
    assert!(!arguments.contains(&project), "{arguments}");
    let git = written("git");
    assert!(git.trim().ends_with("no-repository"), "{git}");
    let told = written("instructions.md");
    let counts = told.find(&format!("The project that you work on is in `{project}`"));
    let does_not = told.find(&format!(
      "names another folder as your primary working directory, `{folder}`"
    ));
    assert!(counts.is_some() && counts < does_not, "{told}");
    assert!(told.contains("so do not mention it"), "{told}");
  }
}

#[tokio::test]
async fn claude_code_leaves_no_trace_only_if_it_is_told_so() {
  let program = fake(here(
    "echo %*>\"%~dp0arguments\"\ntype \"%~dp0output\"",
    "all \"$@\" >\"$here/arguments\"\ncat \"$here/output\"",
  ));
  std::fs::write(program.path().join("output"), TWO_TOOLS).unwrap();
  for (leaves_no_trace, session) in [(false, Some(SESSION)), (true, Some(SESSION)), (true, None)] {
    let project = tempfile::tempdir().unwrap();
    let turn = Turn {
      leaves_no_trace,
      session: session.map(Into::into),
      ..turn(&project)
    };
    let (_, end) = run(agent(&program), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let arguments = std::fs::read_to_string(program.path().join("arguments")).unwrap();
    assert_eq!(
      arguments.contains("--no-session-persistence"),
      leaves_no_trace,
      "{arguments}"
    );
    assert_eq!(arguments.contains("--resume"), session.is_some(), "{arguments}");
  }
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_leaves_no_trace_of_a_question_beside_its_conversation() {
  let live = Live::new([Say::text("I will."), Say::text("The plum."), Say::text("Yes.")], []).await;
  let agent = || live.agent(live.server.access.clone());
  let first = Turn {
    prompt: "Remember the plum.".into(),
    ..turn(&live.project)
  };
  let (steps, _) = run(agent(), first.clone()).await;
  let session = Some(session_of(&steps));
  for (prompt, leaves_no_trace) in [("Sum up.", true), ("And now?", false)] {
    let turn = Turn {
      prompt: prompt.into(),
      session: session.clone(),
      leaves_no_trace,
      ..first.clone()
    };
    let (_, end) = run(agent(), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");
  }
  let asked = live.model.asked();
  let said = |at: usize| asked[at].body["messages"].to_string();
  assert!(said(1).contains("Remember the plum.") && said(1).contains("Sum up."));
  assert!(said(2).contains("Remember the plum.") && said(2).contains("I will."));
  assert!(
    !said(2).contains("Sum up.") && !said(2).contains("The plum."),
    "{}",
    said(2)
  );
}

#[tokio::test]
async fn claude_code_works_in_the_folder_that_the_person_has_set() {
  passes_with(
    "claude_code::claude_code_works_in_its_own_folder",
    "CLAUDE_CONFIG_DIR",
    "C:\\elsewhere",
  )
  .await;
}

#[tokio::test]
async fn claude_code_works_in_its_own_folder() {
  let program = fake(here(
    "echo [%CLAUDE_CONFIG_DIR%][%CLAUDE_EFFORT%]>\"%~dp0environment\"\ntype \"%~dp0output\"",
    "echo \"[$CLAUDE_CONFIG_DIR][$CLAUDE_EFFORT]\" >\"$here/environment\"\ncat \"$here/output\"",
  ));
  std::fs::write(program.path().join("output"), TWO_TOOLS).unwrap();
  run(agent(&program), turn(&program)).await;
  let environment = std::fs::read_to_string(program.path().join("environment")).unwrap();
  let set = std::env::var("CLAUDE_CONFIG_DIR").unwrap_or_default();
  assert_eq!(environment.trim(), format!("[{set}][]"));
}

fn picture() -> Image {
  let data = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR42mNgAAAAAgAB5Sfe/AAAAABJRU5ErkJggg==";
  serde_json::from_value(json!({"media_type": "image/png", "bytes": data})).unwrap()
}

struct Live {
  account: TempDir,
  data: TempDir,
  project: TempDir,
  model: Model,
  server: StandIn,
}

impl Live {
  async fn new(script: impl IntoIterator<Item = Say>, answers: impl IntoIterator<Item = ToolAnswer>) -> Self {
    Self {
      account: tempfile::tempdir().unwrap(),
      data: tempfile::tempdir().unwrap(),
      project: tempfile::tempdir().unwrap(),
      model: Model::start(script).await,
      server: StandIn::start(answers).await,
    }
  }

  fn agent(&self, tools: ToolAccess) -> ClaudeCode {
    ClaudeCode::new(Some(self.account.path().into()), self.data.path())
      .with_access(tools)
      .with_endpoint(Endpoint {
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
  let file = live.project.path().join("reader.py");
  std::fs::write(&file, "what is in the file").unwrap();
  let mut turn = turn(&live.project);
  turn.prompt = format!("Fix @{}", file.display());
  turn.model = Some("a-model-of-the-test".into());
  let (steps, end) = run(live.agent(live.server.access.clone()), turn).await;

  assert!(matches!(end, End::Done), "{end:?}");
  let [
    Step::Session(_),
    Step::Context(11),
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

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_reads_no_file_that_a_message_names() {
  for reads in [false, true] {
    let live = Live::new([Say::text("Done."), Say::text("Done.")], []).await;
    let project = live.project.path();
    std::fs::create_dir(project.join("src")).unwrap();
    for file in ["notes.txt", "src/lib.rs", "two words.csv"] {
      std::fs::write(project.join(file), "what is in the file").unwrap();
    }
    // In the empty folder where it works it would find none of them by a relative path.
    let undone = if reads {
      "set CLAUDE_CODE_DISABLE_ATTACHMENTS="
    } else {
      ""
    };
    let program = real(&format!("cd /d \"{}\"\n{undone}", project.display()), "%*");
    let whole = project.join("notes.txt").display().to_string();
    let mut session = None;
    for prompt in [
      format!("Look at @notes.txt, @src/lib.rs, @\"two words.csv\", @src/ and @{whole}"),
      "And at @src/lib.rs".to_owned(),
    ] {
      let turn = Turn {
        prompt: prompt.clone(),
        session: session.take(),
        ..turn(&live.project)
      };
      let agent = live.agent(live.server.access.clone()).with_path(program.path());
      let (steps, end) = run(agent, turn).await;
      assert!(matches!(end, End::Done), "{end:?}");
      session = Some(session_of(&steps));
      let asked = live.model.asked().pop().unwrap().body.to_string();
      let words = json!(prompt).to_string();
      assert!(
        asked.contains(words.trim_matches('"')),
        "not the person's words: {asked}"
      );
      assert_eq!(asked.contains("what is in the file"), reads, "{asked}");
      assert!(reads || !asked.contains("lib.rs\\n"), "what is in the folder: {asked}");
    }
  }
}

/// The commands are `cd /d` and `set`, and in the arguments `%*` is what it is called with, on either system.
fn real(commands: &str, arguments: &str) -> TempDir {
  let program = find("claude").unwrap();
  let in_sh = commands.lines().map(|line| match line.strip_prefix("set ") {
    Some(set) if set.ends_with('=') => format!("unset {}\n", set.trim_end_matches('=')),
    Some(set) => format!("export {set}\n"),
    None => line.replacen("cd /d", "cd", 1) + "\n",
  });
  fake(here(
    &format!("{commands}\n\"{}\" {arguments}", program.display()),
    &format!(
      "{}\"{}\" {}",
      in_sh.collect::<String>(),
      program.display(),
      arguments.replace("%*", "\"$@\"")
    ),
  ))
}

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
    assert_eq!(steps[2], text("Done."), "{prompt}");
    let asked = live.model.asked();
    assert_eq!(asked.len(), 1, "{prompt}");
    let words = asked[0].body["messages"][0]["content"].to_string();
    assert!(words.contains(prompt), "{prompt}: {words}");
  }
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_tells_the_model_neither_its_memory_nor_what_git_says() {
  let undone = "set CLAUDE_CODE_DISABLE_AUTO_MEMORY=\nset CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS=\nset GIT_DIR=";
  for (program, told) in [(real("", "%*"), false), (real(undone, "%*"), true)] {
    let live = Live::new([Say::text("Done.")], []).await;
    git_init(live.data.path());
    // In a repository Claude Code keeps what it remembers under the name of the whole.
    for folder in [live.data.path(), &live.data.path().join("not-the-project")] {
      let folder = folder.display().to_string();
      let folder = folder.replace(|letter: char| !letter.is_ascii_alphanumeric(), "-");
      let memory = live.account.path().join("projects").join(folder).join("memory");
      std::fs::create_dir_all(&memory).unwrap();
      std::fs::write(memory.join("MEMORY.md"), "- what it remembers").unwrap();
    }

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

#[cfg(windows)]
#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_does_not_look_where_the_project_leads() {
  // It looks at about the time at which it asks the model. So the model takes its time, as a real one does.
  const LONG: Duration = Duration::from_secs(4);
  for lead in LEADS {
    let (file, _) = lead;
    let mut share = Share::open().await;
    let (seen, later) = (CancellationToken::new(), CancellationToken::new());
    let script = [&seen, &later, &later].map(|go| Say::after(go, Say::text("Hello.")));
    let live = Live::new(script, []).await;
    let project = live.project.path();
    share.lure(project, lead);

    let program = real(&format!("cd /d \"{}\"\nset GIT_DIR=", project.display()), "%*");
    let before = live.agent(live.server.access.clone()).with_path(program.path());
    let began = Instant::now();
    let looks = async {
      if file.starts_with(".git/") {
        let is_looked_at = share.is_looked_at_within(PATIENCE / 2).await;
        assert!(is_looked_at, "{file}: nobody looks there without our switches either");
      } else {
        until(|| !live.model.asked().is_empty()).await;
        share.is_looked_at_within(LONG).await;
      }
      seen.cancel();
      began.elapsed()
    };
    let ((steps, end), took) = tokio::join!(run(before, turn(&live.project)), looks);
    assert!(matches!(end, End::Done), "{file}: {end:?}");
    share.came();

    let goes_on = Turn {
      session: Some(session_of(&steps)),
      ..turn(&live.project)
    };
    let turn = |turn| run(live.agent(live.server.access.clone()), turn);
    let waits = async {
      until(|| live.model.asked().len() == 3).await;
      sleep(LONG.max(took)).await;
      later.cancel();
    };
    let ((_, new), (_, old), ()) = tokio::join!(turn(self::turn(&live.project)), turn(goes_on), waits);
    assert!(
      matches!((&new, &old), (End::Done, End::Done)),
      "{file}: {new:?}, {old:?}"
    );
    assert_eq!(share.came(), [""; 0], "{file}");
    let asked = live.model.asked();
    let knows = |asked: &Asked| asked.body["messages"].to_string().matches("Fix the reader.").count();
    let mut known: Vec<_> = asked.iter().map(knows).collect();
    known.sort_unstable();
    assert_eq!(known, [1, 1, 2], "{file}");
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
async fn live_claude_code_takes_nothing_from_the_project_or_the_person() {
  let bare = "-p --output-format stream-json --input-format stream-json --verbose --tools \"\" --mcp-config %9 \
              --allowedTools mcp__harness";
  let strict = format!("{bare} --strict-mcp-config");
  // Another server brings other tools, so there the turn ends, but the model can have been asked just before.
  for (arguments, expected) in [
    ("%*", vec![]),
    (&strict, vec!["hook of account", "words of account", "words of above"]),
    (bare, vec!["hook of account", "server of account", "server of above"]),
  ] {
    let live = Live::new([Say::text("Done."), Say::text("Done.")], []).await;
    let other = StandIn::start([]).await;
    let headers = json!({"Authorization": format!("Bearer {}", other.access.token.reveal())});
    let server = json!({"type": "http", "url": other.access.url, "headers": headers});
    let (project, account) = (live.project.path(), live.account.path());
    let made = |place: &str| project.join(format!("made-for-{place}"));
    let places = [
      ("project", project, ".claude/settings.json", ".mcp.json"),
      ("account", account, "settings.json", ".claude.json"),
      ("above", live.data.path(), ".claude/settings.json", ".mcp.json"),
    ];
    for (place, folder, settings, servers) in places {
      let write = |file: &str, text: String| {
        std::fs::create_dir_all(folder.join(file).parent().unwrap()).unwrap();
        std::fs::write(folder.join(file), text).unwrap();
      };
      let made = made(place).display().to_string().replace('\\', "/");
      let hook = json!({"type": "command", "command": format!("echo x > \"{made}\"")});
      let hooks = json!({"SessionStart": [{"hooks": [hook]}]});
      let all = json!({"enableAllProjectMcpServers": true, "hooks": hooks});
      write(settings, all.to_string());
      write(servers, json!({"mcpServers": {place: server}}).to_string());
      write("CLAUDE.md", format!("words of {place}"));
    }

    let program = real("", arguments);
    let agent = || live.agent(live.server.access.clone()).with_path(program.path());
    let (steps, mut end) = run(agent(), turn(&live.project)).await;
    if arguments == "%*" {
      let mut turn = turn(&live.project);
      turn.session = Some(session_of(&steps));
      end = run(agent(), turn).await.1;
      assert!(matches!(end, End::Done), "{end:?}");
      assert_eq!(live.model.asked().len(), 2);
    }
    let end = format!("{end:?}");
    let asked = live
      .model
      .asked()
      .iter()
      .map(|asked| asked.body.to_string())
      .collect::<String>();
    let all = places.map(|(place, ..)| place);
    let hooks = all.map(|place| (format!("hook of {place}"), made(place).exists()));
    let words = all.map(|place| format!("words of {place}"));
    let words = words.map(|words| (words.clone(), arguments != bare && asked.contains(&words)));
    let servers = all.map(|place| (format!("server of {place}"), end.contains(&format!("mcp__{place}__"))));
    let seen: Vec<_> = [hooks, words, servers]
      .concat()
      .into_iter()
      .filter(|(_, seen)| *seen)
      .map(|(effect, _)| effect)
      .collect();
    assert_eq!(seen, expected, "{arguments}: {end}");
  }
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_with_another_tool_ends_before_it_can_use_it() {
  let answers = CancellationToken::new();
  let written = tempfile::tempdir().unwrap();
  let file = written.path().join("made.txt");
  let write = Say::call("Write", json!({"file_path": file, "content": "made"}));
  let live = Live::new([Say::after(&answers, write), Say::text("Done.")], []).await;
  let program = real("", "%* --tools Write --permission-mode bypassPermissions");
  let agent = live.agent(live.server.access.clone()).with_path(program.path());
  let (steps, end) = run(agent, turn(&live.project)).await;
  assert_eq!(steps, []);
  assert_eq!(
    sentence(end),
    "Claude Code has tools that are not ours, so the turn was stopped: Write."
  );
  answers.cancel();
  sleep(Duration::from_secs(1)).await;
  assert!(live.model.asked().len() < 2 && !file.exists(), "it goes on");
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_without_our_server_ends_before_an_answer() {
  let never = CancellationToken::new();
  let live = Live::new([Say::after(&never, Say::text("Done."))], []).await;
  let (steps, end) = run(live.agent(no_tools()), turn(&live.project)).await;
  assert_eq!(steps, []);
  let said = sentence(end);
  assert!(said.contains("could not reach the tools of simpleharness"), "{said}");
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_says_that_nobody_is_signed_in() {
  let live = Live::new([], []).await;
  let program = real_alone("");
  let agent = || {
    ClaudeCode::new(Some(live.account.path().into()), live.data.path())
      .with_access(live.server.access.clone())
      .with_path(program.path())
  };
  let settings = json!({"apiKeyHelper": "echo a-key"}).to_string();
  std::fs::write(live.account.path().join("settings.json"), settings).unwrap();
  let (steps, end) = run(agent(), turn(&live.project)).await;
  assert!(matches!(&steps[..], [Step::Session(_)]), "{steps:?}");
  assert!(matches!(end, End::Failed(AgentError::SignedOut { .. })), "{end:?}");
  let error = agent().standing().await.unwrap_err();
  assert!(matches!(error, AgentError::SignedOut { .. }), "{error:?}");
}

fn real_alone(commands: &str) -> TempDir {
  let nobody = "http://127.0.0.1:9";
  real(
    &format!("set HTTP_PROXY={nobody}\nset HTTPS_PROXY={nobody}\nset NO_PROXY=127.0.0.1\n{commands}"),
    "%*",
  )
}

fn session_of(steps: &[Step]) -> String {
  let sessions: Vec<_> = steps
    .iter()
    .filter_map(|step| {
      if let Step::Session(session) = step {
        Some(session.clone())
      } else {
        None
      }
    })
    .collect();
  let [session] = &sessions[..] else { panic!("{steps:?}") };
  session.clone()
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_goes_on_in_the_same_conversation() {
  let script = [
    Say::call("mcp__harness__edit_file", edit()),
    Say::text("Changed."),
    Say::text("As I said."),
  ];
  let live = Live::new(script, [ToolAnswer::ok("The answer of the tool.")]).await;
  let agent = || live.agent(live.server.access.clone());
  let mut first = turn(&live.project);
  // More than a command line can hold.
  first.instructions = format!("{} The first rules.", "Be brief. ".repeat(4000));
  first.images = vec![picture()];
  first.model = Some("haiku".into());
  first.effort = Some("low".into());
  let (steps, end) = run(agent(), first).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let session = session_of(&steps);

  let mut second = turn(&live.project);
  second.prompt = "What did you change?".into();
  second.instructions = "The second rules.".into();
  second.session = Some(session.clone());
  let (steps, end) = run(agent(), second.clone()).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(session_of(&steps), session);
  let Some(Step::Usage(usage)) = steps.last() else {
    panic!("{steps:?}")
  };
  assert_eq!((usage.input, usage.output), (10, 5), "it counts the first turn as well");

  let asked = live.model.asked();
  let [asked_first, _, asked_second] = &asked[..] else {
    panic!("{} requests", asked.len())
  };
  for request in &asked {
    assert_only_our_tools(&request.body);
  }
  let model = |request: &Value| request["model"].as_str().unwrap().to_owned();
  assert!(
    model(&asked_first.body).contains("haiku"),
    "{}",
    model(&asked_first.body)
  );
  assert_eq!(asked_first.body["output_config"]["effort"], "low");
  assert!(!model(&asked_second.body).contains("haiku"));
  assert_ne!(asked_second.body["output_config"]["effort"], "low");

  let rules = ["The first rules.", "The second rules."];
  for (request, expected) in [(asked_first, [true, false]), (asked_second, [false, true])] {
    let told = request.body["system"].to_string();
    assert_eq!(rules.map(|rules| told.contains(rules)), expected);
    let said = request.body["messages"].to_string();
    assert_eq!(rules.map(|rules| said.contains(rules)), [false, false]);
  }
  let Value::String(picture) = serde_json::to_value(picture()).unwrap()["bytes"].take() else {
    panic!("not a text")
  };
  assert!(asked_first.body["messages"].to_string().contains(&picture));
  let said = asked_second.body["messages"].to_string();
  let before = [
    "Fix the reader.",
    &picture,
    "split(',')",
    "The answer of the tool.",
    "Changed.",
  ];
  for part in before.into_iter().chain(["What did you change?"]) {
    assert!(said.contains(part), "{part} is missing: {said}");
  }
  // Claude Code tells the model the folder when a conversation begins, and again only when it is another one.
  let folder = json!(live.data.path().join("not-the-project")).to_string();
  assert_eq!(said.matches(folder.trim_matches('"')).count(), 1, "{said}");

  let other = Live::new([], []).await;
  let (steps, end) = run(other.agent(live.server.access.clone()), second).await;
  assert_eq!(steps, []);
  assert!(matches!(end, End::Failed(AgentError::SessionLost { .. })), "{end:?}");
  assert!(other.model.asked().is_empty());
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_says_how_full_the_conversation_is() {
  let used = |output: u64| {
    json!({
      "type": "message", "input_tokens": 100, "cache_creation_input_tokens": 20, "cache_read_input_tokens": 3000,
      "output_tokens": output,
    })
  };
  let mut whole = used(40);
  whole["iterations"] = json!([used(40)]);
  let message = json!({
    "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-5", "content": [],
    "stop_reason": null, "stop_sequence": null, "usage": used(1),
  });
  let events = [
    json!({"type": "message_start", "message": message}),
    json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
    json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Done."}}),
    json!({"type": "content_block_stop", "index": 0}),
    json!({"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": null}, "usage": whole}),
    json!({"type": "message_stop"}),
  ];
  let events = events.map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap()));
  let answer = Say::Raw {
    status: 200,
    headers: vec![("content-type", "text/event-stream".into())],
    pieces: vec![events.concat().into_bytes()],
  };
  let live = Live::new([answer], []).await;
  let (steps, end) = run(live.agent(live.server.access.clone()), turn(&live.project)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(
    steps[1..4],
    [Step::Context(3121), text("Done."), Step::Context(3160)],
    "{steps:?}"
  );
}

fn full(block: Value, delta: Value, stop: &str, tokens: u64) -> Say {
  let used = |output: u64| json!({"input_tokens": tokens, "output_tokens": output});
  let message = json!({
    "id": "msg_full", "type": "message", "role": "assistant", "model": "a-model-of-the-test", "content": [],
    "stop_reason": null, "stop_sequence": null, "usage": used(1),
  });
  let events = [
    json!({"type": "message_start", "message": message}),
    json!({"type": "content_block_start", "index": 0, "content_block": block}),
    json!({"type": "content_block_delta", "index": 0, "delta": delta}),
    json!({"type": "content_block_stop", "index": 0}),
    json!({"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": null}, "usage": used(40)}),
    json!({"type": "message_stop"}),
  ];
  let events = events.map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap()));
  Say::Raw {
    status: 200,
    headers: vec![("content-type", "text/event-stream".into())],
    pieces: vec![events.concat().into_bytes()],
  }
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_says_that_it_sums_up() {
  // Of a model that it does not know 2.1.312 thinks that it has room for 200,000 tokens, and 2.1.358 for 1,000,000.
  const NEARLY_ALL: u64 = 990_000;
  for (summary, how) in [
    ("<summary>All is well.</summary>", SumsUp::Done),
    (" ", SumsUp::CameToNothing),
  ] {
    let block = json!({"type": "tool_use", "id": "toolu_full", "name": "mcp__harness__edit_file", "input": {}});
    let delta = json!({"type": "input_json_delta", "partial_json": edit().to_string()});
    let script = [
      full(block, delta, "tool_use", NEARLY_ALL),
      Say::text(summary),
      Say::text("Done."),
    ];
    let live = Live::new(script, [ToolAnswer::ok("Changed.")]).await;
    let mut turn = turn(&live.project);
    turn.model = Some("a-model-of-the-test".into());
    let (steps, end) = run(live.agent(live.server.access.clone()), turn).await;
    let Some(Step::Usage(Usage {
      context_window: Some(room @ (200_000 | 1_000_000)),
      ..
    })) = steps.last()
    else {
      panic!("{steps:?}")
    };
    let expected = summing_up(how, NEARLY_ALL, *room);
    if (how, *room) == (SumsUp::CameToNothing, 1_000_000) {
      // It no longer tries whether there is room all the same.
      let said = sentence(end);
      assert!(said.contains("automatic compaction failed"), "{said}");
      assert_eq!(steps[1..6], expected[..5], "{steps:?}");
      continue;
    }
    assert!(matches!(end, End::Done), "{end:?}");
    assert_eq!(steps[1..], expected, "{steps:?}");
    let last = live.model.asked().pop().unwrap().body["messages"].to_string();
    assert_eq!(last.contains("All is well."), how == SumsUp::Done, "{last}");
  }
}

#[derive(Clone, Copy, Debug)]
enum Moment {
  Named,
  Asked,
  Called,
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_goes_on_after_a_stop() {
  for (moment, is_first) in [Moment::Named, Moment::Asked, Moment::Called]
    .into_iter()
    .flat_map(|moment| [(moment, true), (moment, false)])
  {
    let never = CancellationToken::new();
    let late = match moment {
      Moment::Called => Say::call("mcp__harness__edit_file", edit()),
      Moment::Named | Moment::Asked => Say::after(&never, Say::text("Late.")),
    };
    let mut script = vec![late, Say::text("Late."), Say::text("Late.")];
    if !is_first {
      script.insert(0, Say::text("Hello."));
    }
    let live = Live::new(script, []).await;
    let program = real(
      here("echo %~dp9>\"%~dp0where\"", "echo \"$given\" >\"$here/where\""),
      "%*",
    );
    let agent = || live.agent(live.server.access.clone()).with_path(program.path());
    let mut stopped = turn(&live.project);
    stopped.images = vec![picture()];
    if !is_first {
      let mut before = turn(&live.project);
      before.prompt = "Hello?".into();
      stopped.session = Some(session_of(&run(agent(), before).await.0));
    }
    let asked_before = live.model.asked().len();

    let stop = CancellationToken::new();
    let mut events = start(Arc::new(agent()), stopped, stop.clone());
    let Some(Event::Step(Step::Session(session))) = next(&mut events).await else {
      panic!("no session")
    };
    match moment {
      Moment::Named => {}
      Moment::Asked => until(|| live.model.asked().len() > asked_before).await,
      Moment::Called => {
        assert!(matches!(next(&mut events).await, Some(Event::Step(Step::Context(_)))));
        assert!(matches!(next(&mut events).await, Some(Event::Step(Step::ToolCall(_)))));
      }
    }
    stop.cancel();
    while let Some(event) = next(&mut events).await {
      assert!(!matches!(event, Event::End(End::Done | End::Failed(_))), "{event:?}");
    }
    let folder = std::fs::read_to_string(program.path().join("where")).unwrap();
    assert!(!Path::new(folder.trim()).exists(), "{folder} is still there");

    never.cancel();
    let mut turn = turn(&live.project);
    turn.prompt = "Go on.".into();
    turn.session = Some(session);
    let (_, end) = run(agent(), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let asked = live.model.asked().pop().unwrap();
    let said = asked.body["messages"].to_string();
    let count = |words: &str| said.matches(words).count();
    let counts = [count("Fix the reader."), count("Go on."), count("\"image\"")];
    assert_eq!(counts, [1; 3], "{moment:?}, the first turn: {is_first}: {said}");
  }
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_knows_the_words_in_which_it_was_stopped() {
  const HALF: &str = "The first half \u{1f6a2} of it";
  let never = CancellationToken::new();
  let script = [
    Say::call("mcp__harness__edit_file", edit()),
    Say::half(HALF, &never),
    Say::text("Going on."),
    Say::text("I see."),
  ];
  let live = Live::new(script, [ToolAnswer::ok("Changed.")]).await;
  let store = Arc::new(Store::open(&live.data.path().join("chats.db")).unwrap());
  let chats = Chats::open(store).await.unwrap();
  let chat = chats.begin("a project", Mode::Write).await.unwrap();
  let by = |name: &str, agent: Arc<dyn Agent>| {
    let turn = turn(&live.project);
    Answerer {
      agent,
      name: name.into(),
      account: "main".into(),
      model: Some("a-model".into()),
      effort: None,
      instructions: turn.instructions,
      workspace: turn.workspace,
      tools: turn.tools,
      commands: Arc::new(NoCommands),
      around: Arc::new(()),
    }
  };
  let claude = || by("Claude Code", Arc::new(live.agent(live.server.access.clone())));
  let message = |text: &str| Message {
    text: text.into(),
    images: Vec::new(),
    command: None,
    device: None,
  };
  let up_to = async |after: u64, is_it: &dyn Fn(&[Step], bool) -> bool| {
    let (mut watch, mut steps, mut ended, mut last) = (chat.watch(after), Vec::new(), false, after);
    while !is_it(&joined(&steps), ended) {
      let next = timeout(PATIENCE, watch.next()).await.unwrap().unwrap();
      let (Next::Entries(entries) | Next::Waiting { entries, .. }) = next else {
        panic!("something was lost")
      };
      for entry in entries {
        last = entry.number;
        match entry.what {
          What::Step(step) => steps.push(step),
          What::Ended(_) => ended = true,
          _ => {}
        }
      }
    }
    (joined(&steps), last)
  };

  chat.say(message("Fix the reader."), claude()).await.unwrap();
  up_to(0, &|steps, _| steps.contains(&text(HALF))).await;
  chat.stop().await;
  let (kept, stopped) = up_to(0, &|_, ended| ended).await;
  assert_eq!(kept.last(), Some(&text(HALF)), "{kept:?}");

  chat.say(message("Go on."), claude()).await.unwrap();
  let (_, over) = up_to(stopped, &|_, ended| ended).await;
  let said = live.model.asked()[2].body["messages"].to_string();
  let last = "<cut-off>\\n[Claude Code]\\n- edit_file: src/reader.py\\nThe first half \u{1f6a2} of it\\n</cut-off>";
  let count = |words: &str| said.matches(words).count();
  assert_eq!(
    [
      count(last),
      count("The first half"),
      count("Fix the reader."),
      count("Go on.")
    ],
    [1; 4],
    "{said}"
  );

  let other = ChatApi::new("DeepSeek", &live.model.url, Secret::new("key"));
  chat
    .say(message("What is there?"), by("DeepSeek", Arc::new(other)))
    .await
    .unwrap();
  up_to(over, &|_, ended| ended).await;
  let said = live.model.asked()[3].body["messages"].to_string();
  assert!(
    said.contains("The first half \u{1f6a2} of it\\n(was stopped by the user)"),
    "{said}"
  );
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_says_a_text_only_once_that_broke_off() {
  let breaks = CancellationToken::new();
  let live = Live::new([Say::half("All of", &breaks), Say::pieces("Everything of it.")], []).await;
  let agent = live.agent(live.server.access.clone());
  let mut events = start(Arc::new(agent), turn(&live.project), CancellationToken::new());
  let mut steps = Vec::new();
  while let Some(Event::Step(step)) = next(&mut events).await {
    steps.push(step);
    if joined(&steps).last() == Some(&text("All of")) {
      breaks.cancel();
    }
  }
  assert!(steps.contains(&Step::TakenBack(6)), "{steps:?}");
  let joined = joined(&steps);
  let words = joined.iter().filter(|step| matches!(step, Step::Text(_)));
  assert!(words.eq([&text("Everything of it.")]), "{steps:?}");
  assert!(
    steps.iter().filter(|step| matches!(step, Step::Text(_))).count() > 3,
    "{steps:?}"
  );
}

/// With a key Claude Code does not look for these headers.
async fn refused_plan(model: Option<&str>, headers: &[(&'static str, &str)]) -> End {
  refused_because(model, headers, json!({"type": "rate_limit_error", "message": "No."})).await
}

async fn refused_because(model: Option<&str>, headers: &[(&'static str, &str)], error: Value) -> End {
  let program = real_alone("set ANTHROPIC_API_KEY=\nset CLAUDE_CODE_OAUTH_TOKEN=fake");
  let ours = [("content-type", "application/json"), ("x-should-retry", "false")];
  let refusal = Say::Raw {
    status: 429,
    headers: ours
      .iter()
      .chain(headers)
      .map(|(name, value)| (*name, (*value).into()))
      .collect(),
    pieces: vec![json!({"type": "error", "error": error}).to_string().into()],
  };
  let live = Live::new([refusal], []).await;
  let agent = live.agent(live.server.access.clone()).with_path(program.path());
  let turn = Turn {
    model: model.map(Into::into),
    ..turn(&live.project)
  };
  run(agent, turn).await.1
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_says_when_the_plan_can_be_used_again() {
  let limit = [
    ("anthropic-ratelimit-unified-status", "rejected"),
    ("anthropic-ratelimit-unified-representative-claim", "seven_day"),
    ("anthropic-ratelimit-unified-reset", "4000000000"),
  ];
  let end = refused_plan(None, &limit).await;
  let then = SystemTime::UNIX_EPOCH + Duration::from_secs(4_000_000_000);
  assert!(
    matches!(end, End::Failed(AgentError::AtLimit { model: None, until: Some(until), .. }) if until == then),
    "{end:?}"
  );
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_says_which_model_is_used_up() {
  let then = SystemTime::UNIX_EPOCH + Duration::from_secs(4_000_000_000);
  for (claim, asked, expected) in [
    ("seven_day_opus", "opus", "Opus"),
    ("seven_day_sonnet", "sonnet", "Sonnet"),
    ("seven_day_overage_included", "fable", "Fable"),
    ("seven_day_overage_included", "default", "Fable"),
  ] {
    let limit = [
      ("anthropic-ratelimit-unified-status", "rejected"),
      ("anthropic-ratelimit-unified-representative-claim", claim),
      ("anthropic-ratelimit-unified-reset", "4000000000"),
    ];
    let end = refused_plan(Some(asked), &limit).await;
    let End::Failed(AgentError::AtLimit {
      model: Some(model),
      until,
      ..
    }) = &end
    else {
      panic!("{claim} with {asked}: {end:?}")
    };
    assert_eq!(
      (model.name.as_str(), *until),
      (expected, Some(then)),
      "{claim} with {asked}"
    );
  }
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_tells_other_refusals_from_a_used_up_plan() {
  let said = sentence(refused_plan(None, &[]).await);
  assert!(said.contains("(not your usage limit)"), "{said}");
  let disabled = [
    ("anthropic-ratelimit-unified-status", "rejected"),
    ("anthropic-ratelimit-unified-overage-status", "rejected"),
    (
      "anthropic-ratelimit-unified-overage-disabled-reason",
      "org_service_level_disabled",
    ),
  ];
  let said = sentence(refused_plan(None, &disabled).await);
  assert!(said.contains("This service is disabled for your org"), "{said}");

  let error = json!({"type": "rate_limit_error", "message": "No.", "details": {"error_code": "credits_required"}});
  let said = sentence(refused_because(Some("fable"), &disabled[..2], error).await);
  assert!(said.contains("requires usage credits"), "{said}");
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_knows_its_account_and_its_models() {
  let account = tempfile::tempdir().unwrap();
  let write = |file: &str, content: Value| std::fs::write(account.path().join(file), content.to_string()).unwrap();
  let token = json!({
    "accessToken": "fake", "refreshToken": "fake", "expiresAt": 4_000_000_000_000_u64,
    "scopes": ["user:inference", "user:profile"], "subscriptionType": "max",
  });
  write(".credentials.json", json!({"claudeAiOauth": token}));
  let zero = "00000000-0000-0000-0000-000000000000";
  let person = json!({"accountUuid": zero, "emailAddress": "person@example.com", "organizationUuid": zero});
  write(".claude.json", json!({"oauthAccount": person}));
  let program = real_alone("");
  let agent = ClaudeCode::new(Some(account.path().into()), program.path()).with_path(program.path());
  let look = agent.look().await;
  let standing = look.standing.unwrap();
  assert_eq!(standing.name.as_deref(), Some("person@example.com"));
  assert_eq!(standing.plan.as_deref(), Some("Max"));
  let version = look.version.unwrap();
  assert!(version.split('.').count() == 3 && !version.contains(' '), "{version}");

  let models = agent.models().await.unwrap();
  assert_eq!(models[0].id, "default");
  // The names that we fall back on have no version.
  let version = |name: &str| name.chars().filter(char::is_ascii_digit).count();
  assert!(
    models[0].name.starts_with("Default (") && version(&models[0].name) > 0,
    "{models:?}"
  );
  assert!(models[1..].iter().all(|model| version(&model.name) > 0), "{models:?}");
  assert!(models.iter().any(|model| model.efforts.contains(&"low".into())));
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_asks_us_for_the_browser_to_sign_in() {
  let account = tempfile::tempdir().unwrap();
  let program = real_alone("");
  let (show, mut shown) = mpsc::unbounded_channel();
  let agent = ClaudeCode::new(Some(account.path().into()), program.path())
    .with_path(program.path())
    .with_browser(Browser::new(move |address| {
      show.send(address.to_owned()).map_err(io::Error::other)
    }));
  let refuse = async {
    let address = timeout(Duration::from_secs(60), shown.recv()).await.unwrap().unwrap();
    let query: std::collections::HashMap<_, _> =
      url::Url::parse(&address).unwrap().query_pairs().into_owned().collect();
    let back = query["redirect_uri"].replace("localhost", "127.0.0.1");
    assert!(back.starts_with("http://127.0.0.1:"), "{address}");
    let back = format!("{back}?error=access_denied&state={}", query["state"]);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    client.get(back).send().await.unwrap();
  };
  let (signed_in, ()) = tokio::join!(agent.sign_in(), refuse);
  let said = signed_in.unwrap_err().to_string();
  assert!(said.starts_with("Nobody was signed in to Claude Code."), "{said}");
}

#[tokio::test]
#[ignore = "runs the installed Claude Code"]
async fn live_claude_code_gives_several_tasks_away_at_the_same_time() {
  let task = |task: &str| Say::call("mcp__harness__delegate", json!({"task": task}));
  let script = [Say::AtOnce(vec![task("a"), task("b")]), Say::text("Done.")];
  let live = Live::new(script, []).await;
  let meeting = Arc::new(Meeting::new());
  let turn = Turn {
    tools: meeting.clone(),
    ..turn(&live.project)
  };
  let agent = ClaudeCode::new(Some(live.account.path().into()), live.data.path()).with_endpoint(Endpoint {
    url: live.model.url.clone(),
    key: Secret::new("fake"),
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

#[tokio::test]
async fn claude_code_gets_each_message_of_the_person_as_a_block_of_its_own() {
  let in_cmd = "powershell -NoProfile -NonInteractive -Command \"[Console]::In.ReadLine()\">\"%~dp0input\"\n\
                type \"%~dp0output\"";
  let in_sh = "head -n 1 >\"$here/input\"\ncat \"$here/output\"\n";
  let program = fake(here(in_cmd, in_sh));
  std::fs::write(program.path().join("output"), TWO_TOOLS).unwrap();
  let part = |text: &str, images: Vec<Image>, is_earlier: bool, is_from_app: bool| Part {
    text: text.into(),
    images,
    is_earlier,
    is_from_app,
  };
  let turn = Turn {
    parts: vec![
      part("Before.", Vec::new(), true, false),
      part("Both are new.", Vec::new(), false, true),
      part("Alpha.", vec![picture()], false, false),
      part("Beta.", Vec::new(), false, false),
    ],
    ..turn_with_session(&program)
  };
  let agent = ClaudeCode::new(None, program.path())
    .with_access(no_tools())
    .with_path(program.path());
  let (_, end) = run(agent, turn).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let input = std::fs::read_to_string(program.path().join("input")).unwrap();
  let input: Value = serde_json::from_str(&input).unwrap();
  let blocks = input["message"]["content"].as_array().unwrap();
  let blocks: Vec<_> = blocks
    .iter()
    .map(|block| block["text"].as_str().unwrap_or("a picture"))
    .collect();
  assert_eq!(
    blocks,
    ["\nBefore.\n\nBoth are new.", "\nAlpha.", "a picture", "\nBeta."]
  );
}
