use std::collections::{BTreeMap, HashSet, VecDeque};
use std::convert::Infallible;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crate::support::Nobody;
use crate::support::meeting::Meeting;
use crate::support::model::{Model, Say, serve};
use crate::support::passes_with;
use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect};
use futures_util::future::BoxFuture;
use futures_util::stream::{self, StreamExt};
use serde_json::{Value, json};
use simpleharness_core::agent::{Agent, AgentError, ChatApi, Part, Standing, Turn, start};
use simpleharness_core::event::{End, Ended, Event, Failure, FailureKind, Step, Usage};
use simpleharness_core::secret::Secret;
use simpleharness_core::store::Store;
use simpleharness_core::tools::log::Record;
use simpleharness_core::tools::{EditFile, Image, ReadFile, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use tempfile::TempDir;
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;
use tracing::field::{Field, Visit};
use tracing::{Metadata, Subscriber, span};

mod meanwhile;
pub mod shortening;

/// Written by hand after the documentation, not recorded.
const TOOLS: &str = include_str!("recordings/chat-deepseek-tools.txt");
const ANSWER: &str = include_str!("recordings/chat-deepseek-answer.txt");
const MODELS: &str = include_str!("recordings/chat-deepseek-models.json");
const KEY: &str = "sk-0123456789abcdef";

#[derive(Default)]
struct Desk {
  answers: Mutex<VecDeque<ToolAnswer>>,
  calls: Mutex<Vec<(String, ToolCall)>>,
  busy: Mutex<bool>,
  context_changes: Mutex<Vec<usize>>,
}

impl Desk {
  fn with(answers: impl IntoIterator<Item = ToolAnswer>) -> Arc<Self> {
    Arc::new(Self {
      answers: Mutex::new(answers.into_iter().collect()),
      ..Self::default()
    })
  }

  fn calls(&self) -> Vec<(String, ToolCall)> {
    self.calls.lock().unwrap().clone()
  }
}

impl Toolbox for Desk {
  fn context_changed(&self) {
    self
      .context_changes
      .lock()
      .unwrap()
      .push(self.calls.lock().unwrap().len());
  }

  fn definitions(&self) -> Vec<ToolDefinition> {
    vec![ToolDefinition {
      name: "read_file".into(),
      description: "Reads a text file.".into(),
      parameters: path_only(),
    }]
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      assert!(
        !std::mem::replace(&mut *self.busy.lock().unwrap(), true),
        "two calls at once"
      );
      let refused = !call.arguments.is_object();
      self.calls.lock().unwrap().push((agent.into(), call));
      tokio::task::yield_now().await;
      *self.busy.lock().unwrap() = false;
      if refused {
        return ToolAnswer::failed("The arguments have to be an object. Call it again.");
      }
      self.answers.lock().unwrap().pop_front().unwrap_or(ToolAnswer::ok("ok"))
    })
  }
}

fn path_only() -> Value {
  json!({"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]})
}

struct Api {
  chat: ChatApi,
  tools: Arc<dyn Toolbox>,
}

fn api(name: &str, url: &str, key: Secret, tools: Arc<dyn Toolbox>) -> Api {
  Api {
    chat: ChatApi::new(name, url, key),
    tools,
  }
}

impl Api {
  fn with_first_wait(self, wait: Duration) -> Self {
    Self {
      chat: self.chat.with_first_wait(wait),
      ..self
    }
  }
}

fn agent(url: &str, desk: &Arc<Desk>) -> Api {
  api("DeepSeek", url, Secret::new(KEY), desk.clone()).with_first_wait(Duration::from_millis(1))
}

fn begin(agent: Api, model: Option<&str>, stop: &CancellationToken) -> mpsc::Receiver<Event> {
  let turn = Turn {
    tools: agent.tools,
    model: model.map(Into::into),
    ..crate::support::turn("Fix it.", Path::new(""))
  };
  start(Arc::new(agent.chat), turn, stop.clone())
}

async fn next(events: &mut mpsc::Receiver<Event>) -> Event {
  timeout(Duration::from_secs(20), events.recv())
    .await
    .expect("an event in time")
    .expect("an end first")
}

async fn run_to_end(agent: Api, model: Option<&str>) -> (Vec<Step>, End) {
  let mut events = begin(agent, model, &CancellationToken::new());
  let mut steps = Vec::new();
  loop {
    match next(&mut events).await {
      Event::Step(step) => steps.push(step),
      Event::Took(message) => panic!("{message} was given to nobody"),
      Event::End(end) => return (steps, end),
    }
  }
}

async fn play(script: impl IntoIterator<Item = Say>, desk: &Arc<Desk>) -> (Vec<Step>, End, Vec<Value>) {
  let model = Model::start(script).await;
  let (steps, end) = run_to_end(agent(&model.url, desk), Some("some-model")).await;
  (steps, end, model.asked().into_iter().map(|asked| asked.body).collect())
}

fn answer_in(pieces: Vec<Vec<u8>>) -> Say {
  Say::Raw {
    status: 200,
    headers: vec![("content-type", "text/event-stream".into())],
    pieces,
  }
}

fn answer(text: &str) -> Say {
  answer_in(vec![text.into()])
}

fn refusal(status: u16, body: &str) -> Say {
  Say::Raw {
    status,
    headers: vec![("content-type", "application/json".into())],
    pieces: vec![body.into()],
  }
}

fn chunk(delta: Value, finish: Option<&str>) -> String {
  format!(
    "data: {}\n\n",
    json!({"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]})
  )
}

fn text(steps: &[Step]) -> String {
  steps
    .iter()
    .filter_map(|step| match step {
      Step::Text(text) => Some(text.as_str()),
      _ => None,
    })
    .collect()
}

fn failure(end: End) -> String {
  match end {
    End::Failed(AgentError::Failed(told)) => told.sentence,
    end => panic!("no failure with a sentence: {end:?}"),
  }
}

fn at_limit(end: End) -> Option<SystemTime> {
  match end {
    End::Failed(AgentError::AtLimit {
      agent,
      model: None,
      until,
    }) if agent == "DeepSeek" => until,
    end => panic!("not at its limit: {end:?}"),
  }
}

#[track_caller]
fn out_of_money(end: &End) {
  let Ended::Failed(Failure { kind, told }) = end.into() else {
    panic!("no failure: {end:?}")
  };
  assert_eq!(kind, FailureKind::AtLimit { until: None });
  assert_eq!(
    told.sentence,
    "This account of DeepSeek has no money left. Add some, or go on with another one."
  );
}

fn call(id: &str, arguments: Value) -> ToolCall {
  ToolCall {
    id: id.into(),
    tool: "read_file".into(),
    arguments,
  }
}

#[tokio::test]
async fn chat_runs_the_tools_until_the_model_calls_none() {
  let desk = Desk::with([
    ToolAnswer::ok("fn a() {}"),
    ToolAnswer::failed("There is no `ü.txt`."),
    ToolAnswer::ok("b"),
  ]);
  let model = Model::start([
    answer(TOOLS),
    Say::call("read_file", json!({"path": "b"})),
    answer(ANSWER),
  ])
  .await;
  let (steps, end) = run_to_end(agent(&model.url, &desk), Some("deepseek-flash")).await;

  assert!(matches!(end, End::Done), "{end:?}");
  let (a, b) = (
    call("call_a", json!({"path": "src/a.rs"})),
    call("call_b", json!({"path": "ü.txt", "limit": 5})),
  );
  let c = call("call_2", json!({"path": "b"}));
  let result = |id: &str, answer| Step::ToolResult { id: id.into(), answer };
  let expected = [
    Step::Thought("Two files. ".into()),
    Step::Thought("Read both \u{2013} zuerst a.".into()),
    Step::Text("I read ".into()),
    Step::Text("both files.".into()),
    Step::Context(100 + 40),
    Step::ToolCall(a.clone()),
    result("call_a", ToolAnswer::ok("fn a() {}")),
    Step::ToolCall(b.clone()),
    result("call_b", ToolAnswer::failed("There is no `ü.txt`.")),
    Step::Context(10 + 5),
    Step::ToolCall(c.clone()),
    result("call_2", ToolAnswer::ok("b")),
    Step::Thought("Enough.".into()),
    Step::Text("Grüße: ".into()),
    Step::Text("文件 🦀 is".into()),
    Step::Text(" fixed.".into()),
    Step::Context(300 + 20),
    Step::Usage(Usage {
      input: 100 + 10 + 300,
      cached_input: 64 + 128,
      output: 40 + 5 + 20,
      context_window: None,
    }),
  ];
  assert_eq!(steps, expected);
  assert_eq!(desk.calls(), [a, b, c].map(|call| ("DeepSeek".to_owned(), call)));

  let asked = model.asked();
  assert_eq!(asked.len(), 3);
  for request in &asked {
    assert_eq!(request.path, "/chat/completions");
    assert_eq!(request.headers["authorization"], format!("Bearer {KEY}"));
    let function = json!({"name": "read_file", "description": "Reads a text file.", "parameters": path_only()});
    assert_eq!(
      request.body["tools"],
      json!([{"type": "function", "function": function}])
    );
    assert_eq!(request.body["model"], "deepseek-flash");
    assert_eq!(request.body["stream"], true);
    assert_eq!(request.body["stream_options"], json!({"include_usage": true}));
  }
  let mut messages = vec![json!({"role": "user", "content": "Fix it."})];
  assert_eq!(asked[0].body["messages"], json!(messages));
  messages.extend([
    json!({
      "role": "assistant", "content": "I read both files.", "reasoning_content": "Two files. Read both – zuerst a.",
      "tool_calls": [
        {"id": "call_a", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\": \"src/a.rs\"}"}},
        {"id": "call_b", "type": "function",
          "function": {"name": "read_file", "arguments": "{\"path\": \"ü.txt\", \"limit\": 5}"}},
      ],
    }),
    json!({"role": "tool", "tool_call_id": "call_a", "content": "fn a() {}"}),
    json!({"role": "tool", "tool_call_id": "call_b", "content": "There is no `ü.txt`."}),
  ]);
  assert_eq!(asked[1].body["messages"], json!(messages));
  messages.extend([
    json!({"role": "assistant", "content": null, "tool_calls": [
      {"id": "call_2", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"b\"}"}},
    ]}),
    json!({"role": "tool", "tool_call_id": "call_2", "content": "b"}),
  ]);
  assert_eq!(asked[2].body["messages"], json!(messages));
}

#[tokio::test]
async fn chat_gives_the_model_the_name_of_a_file_as_it_stands() {
  let desk = Desk::with([]);
  let model = Model::start([answer(ANSWER)]).await;
  let named = "Fix @src/a.rs and @\"two words.csv\", @anna.";
  let agent = agent(&model.url, &desk);
  let (_, end) = finish(agent.chat, turn(named, agent.tools, None)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let messages = json!([{"role": "user", "content": named}]);
  assert_eq!(model.asked()[0].body["messages"], messages);
  assert_eq!(desk.calls(), []);
}

#[tokio::test]
async fn chat_reads_bytes_that_are_cut_anywhere() {
  let bytes = |text: &str| answer_in(text.bytes().map(|byte| vec![byte]).collect());
  let desk = Desk::with([]);
  let (whole, _, _) = play([answer(TOOLS), answer(ANSWER)], &desk).await;
  let (cut, end, _) = play([bytes(TOOLS), bytes(&ANSWER.replace('\n', "\r\n"))], &desk).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(cut, whole);
}

#[tokio::test]
async fn chat_takes_an_answer_that_ends_without_done() {
  let desk = Desk::with([]);
  let without = ANSWER.replace("data: [DONE]\n\n", "");
  for text_of_answer in [without.as_str(), without.trim_end()] {
    let (steps, end, _) = play([answer(text_of_answer)], &desk).await;
    assert!(matches!(end, End::Done), "{end:?}");
    assert_eq!(text(&steps), "Grüße: 文件 🦀 is fixed.");
    assert!(matches!(steps.last(), Some(Step::Usage(usage)) if usage.input == 300));
  }
}

#[tokio::test]
async fn chat_fails_when_the_answer_breaks_off() {
  let inside = ANSWER.find(" fixed").unwrap();
  let before = ANSWER[..inside].rfind("data:").unwrap();
  for cut in [before, inside] {
    let (steps, end, asked) = play([answer(&ANSWER[..cut])], &Desk::with([])).await;
    assert_eq!(text(&steps), "Grüße: 文件 🦀 is");
    assert_eq!(
      failure(end),
      "The connection to DeepSeek broke off in the middle of the answer. Try again."
    );
    assert_eq!(asked.len(), 1);
  }

  let line_end = |what: &str| {
    let start = TOOLS.find(what).unwrap();
    start + TOOLS[start..].find('\n').unwrap() + 1
  };
  for cut in [
    line_end("call_a"),
    line_end("sr\"}}"),
    TOOLS.find("c/a.rs").unwrap() + 3,
  ] {
    let desk = Desk::with([]);
    let (steps, end, asked) = play([answer(&TOOLS[..cut])], &desk).await;
    assert_eq!(
      failure(end),
      "The connection to DeepSeek broke off in the middle of the answer. Try again."
    );
    assert_eq!(desk.calls(), []);
    assert_eq!(
      steps,
      [
        Step::Thought("Two files. ".into()),
        Step::Thought("Read both \u{2013} zuerst a.".into()),
        Step::Text("I read ".into()),
        Step::Text("both files.".into()),
      ]
    );
    assert_eq!(asked.len(), 1);
  }

  let (_, end, _) = play([answer(": keep-alive\n\n: keep-alive\n\n")], &Desk::with([])).await;
  assert!(failure(end).contains("broke off"));

  let (arrived, gone) = oneshot::channel::<()>();
  let gone = Arc::new(Mutex::new(Some(gone)));
  let router = Router::new().fallback(move || {
    let gone = gone.lock().unwrap().take().unwrap();
    async move {
      let said = stream::iter([Ok(chunk(json!({"content": "Half"}), None))]);
      Body::from_stream(said.chain(stream::once(async move { Err(gone.await.map(|()| "gone").unwrap()) })))
    }
  });
  let (url, _server) = serve(router).await;
  let agent = agent(&url, &Desk::with([]));
  let mut events = begin(agent, Some("some-model"), &CancellationToken::new());
  assert!(matches!(next(&mut events).await, Event::Step(Step::Text(text)) if text == "Half"));
  arrived.send(()).unwrap();
  let Event::End(end) = next(&mut events).await else {
    panic!("no end")
  };
  assert_eq!(
    failure(end),
    "The connection to DeepSeek broke off in the middle of the answer. Try again."
  );
}

#[tokio::test]
async fn chat_works_with_an_api_that_sends_only_what_openai_does() {
  let usage = json!({"choices": [], "usage": {"prompt_tokens": 7, "completion_tokens": 3, "total_tokens": 10}});
  let said = chunk(json!({"role": "assistant", "content": "Done."}), None) + &chunk(json!({}), Some("stop"));
  let (steps, end, _) = play(
    [answer(&format!("{said}event: new\ndata: {usage}\n\ndata: [DONE]\n\n"))],
    &Desk::with([]),
  )
  .await;
  assert!(matches!(end, End::Done), "{end:?}");
  let usage = Usage {
    input: 7,
    output: 3,
    ..Usage::default()
  };
  assert_eq!(
    steps,
    [Step::Text("Done.".into()), Step::Context(10), Step::Usage(usage)]
  );

  let nothing = json!({"choices": [], "usage": {"prompt_tokens": 0, "completion_tokens": 0}});
  for ending in [String::new(), format!("data: {nothing}\n\n")] {
    let (steps, end, _) = play([answer(&format!("{said}{ending}"))], &Desk::with([])).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let numbers = steps.iter().filter(|step| matches!(step, Step::Context(_)));
    assert_eq!(numbers.count(), 0, "{steps:?}");
  }
}

#[tokio::test]
async fn chat_goes_on_after_the_largest_numbers() {
  let usage = json!({
    "prompt_tokens": u64::MAX,
    "prompt_cache_hit_tokens": u64::MAX,
    "completion_tokens": u64::MAX,
  });
  let usage = format!("data: {}\n\n", json!({"choices": [], "usage": usage}));
  let function = json!({"name": "read_file", "arguments": "{\"path\": \"a\"}"});
  let calls = json!({"tool_calls": [{"index": 0, "id": "call_x", "function": function}]});
  let most = Usage {
    input: u64::MAX,
    cached_input: u64::MAX,
    output: u64::MAX,
    context_window: None,
  };
  for (finish, is_done) in [("stop", true), ("length", false)] {
    let script = [
      answer(&(chunk(calls.clone(), Some("tool_calls")) + &usage)),
      answer(&(chunk(json!({"content": "Read."}), Some(finish)) + &usage)),
    ];
    let desk = Desk::with([]);
    let (steps, end, _) = play(script, &desk).await;
    assert_eq!(matches!(end, End::Done), is_done, "{end:?}");
    assert_eq!(desk.calls().len(), 1);
    let held = steps.iter().filter(|step| **step == Step::Context(u64::MAX));
    assert_eq!(held.count(), 2, "{steps:?}");
    assert_eq!(steps.last(), Some(&Step::Usage(most.clone())));
  }
}

#[tokio::test]
async fn chat_keeps_the_order_in_which_the_model_has_written_its_arguments() {
  let written = r#"{"title":"Import stops","labels":["bug"],"body":{"z":1,"a":2}}"#;
  let function = json!({"name": "read_file", "arguments": written});
  let calls = json!({"tool_calls": [{"index": 0, "id": "call_x", "function": function}]});
  let desk = Desk::with([]);
  let script = [answer(&chunk(calls, Some("tool_calls"))), Say::text("Done.")];
  let (steps, _, asked) = play(script, &desk).await;
  assert_eq!(desk.calls()[0].1.arguments.to_string(), written);
  let mut called = steps.iter().filter_map(|step| match step {
    Step::ToolCall(call) => Some(call.arguments.to_string()),
    _ => None,
  });
  assert_eq!(called.next().as_deref(), Some(written));
  let told = asked[1]["messages"].as_array().unwrap().iter();
  let mut told = told.filter_map(|message| message["tool_calls"][0]["function"]["arguments"].as_str());
  assert_eq!(told.next(), Some(written), "and the model is told what it has written");
}

#[tokio::test]
async fn chat_lets_the_model_correct_arguments_that_are_not_json() {
  let function = json!({"name": "read_file", "arguments": "{\"path\": \"a"});
  let broken = json!({"tool_calls": [{"index": 0, "id": "call_x", "function": function}]});
  let desk = Desk::with([]);
  let script = [
    answer(&chunk(broken, Some("tool_calls"))),
    Say::call("read_file", json!({"path": "a"})),
    Say::text("Read."),
  ];
  let (steps, end, asked) = play(script, &desk).await;

  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(steps[0], Step::ToolCall(call("call_x", json!("{\"path\": \"a"))));
  let Step::ToolResult { id, answer } = &steps[1] else {
    panic!("no answer to the call: {steps:?}")
  };
  assert_eq!(id, "call_x");
  assert_eq!(
    *answer,
    ToolAnswer::failed(
      "The arguments were not valid JSON: EOF while parsing a string at line 1 column 11. \
       The arguments have to be an object. Call it again."
    )
  );
  assert_eq!(
    asked[1]["messages"][1]["tool_calls"][0]["function"]["arguments"],
    "{\"path\": \"a"
  );
  assert_eq!(
    asked[1]["messages"][2],
    json!({"role": "tool", "tool_call_id": "call_x", "content": answer.text})
  );
  let calls = [
    call("call_x", json!("{\"path\": \"a")),
    call("call_2", json!({"path": "a"})),
  ];
  assert_eq!(desk.calls(), calls.map(|call| ("DeepSeek".to_owned(), call)));
}

#[tokio::test]
async fn chat_leaves_broken_arguments_to_the_real_tools() {
  let folder = tempfile::tempdir().unwrap();
  let (workspace, log) = (folder.path().join("app"), folder.path().join("log.jsonl"));
  std::fs::create_dir(&workspace).unwrap();
  std::fs::write(workspace.join("a"), "one").unwrap();
  let tools = crate::support::door(&workspace, &log, vec![Arc::new(ReadFile), Arc::new(EditFile)]);
  let tools = Arc::new(tools);

  let given = r#"{"path": "a", "old_string": "one", "new_str"#;
  let function = json!({"name": "edit_file", "arguments": given});
  let broken = json!({"tool_calls": [{"index": 0, "id": "call_x", "function": function}]});
  let model = Model::start([answer(&chunk(broken, Some("tool_calls"))), Say::text("Sorry.")]).await;
  let agent = api("DeepSeek", &model.url, Secret::new(KEY), tools);
  let (steps, end) = run_to_end(agent, Some("some-model")).await;

  assert!(matches!(end, End::Done), "{end:?}");
  let Step::ToolResult { answer, .. } = &steps[1] else {
    panic!("no answer to the call: {steps:?}")
  };
  assert!(answer.failed && answer.text.contains("Nothing was done"), "{answer:?}");
  assert_eq!(std::fs::read_to_string(workspace.join("a")).unwrap(), "one");
  let records = std::fs::read_to_string(&log).unwrap();
  let records: Vec<Record> = records
    .lines()
    .map(|line| serde_json::from_str(line).unwrap())
    .collect();
  assert_eq!(records.len(), 1);
  assert_eq!((records[0].failed, &records[0].changes[..]), (true, &[][..]));
  assert_eq!(records[0].arguments, json!(given));
}

fn halved(delta: Value, finish: Option<&str>) -> String {
  chunk(delta, finish).replace('<', r"\ud83d").replace('>', r"\udea2")
}

#[tokio::test]
async fn chat_puts_an_emoji_together_that_was_cut_in_two() {
  let arguments = |id: &str, piece: &str| {
    let function = json!({"name": "read_file", "arguments": piece});
    json!({"tool_calls": [{"index": 0, "id": id, "function": function}]})
  };
  let calls = [
    halved(json!({"reasoning_content": "One <"}), None),
    halved(json!({"reasoning_content": "> comes."}), None),
    halved(json!({"content": "A <"}), None),
    halved(arguments("call_x", "{\"path\": \"<"), None),
    halved(json!({"content": "> is here"}), None),
    halved(arguments("", ">\"}"), Some("tool_calls")),
  ];
  let desk = Desk::with([]);
  let (steps, end, asked) = play([answer(&calls.concat()), Say::text("Read.")], &desk).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(text(&steps), "A \u{1f6a2} is hereRead.");
  let expected = call("call_x", json!({"path": "\u{1f6a2}"}));
  assert_eq!(desk.calls(), [("DeepSeek".to_owned(), expected)]);
  let said = &asked[1]["messages"][1];
  assert_eq!(said["content"], "A \u{1f6a2} is here");
  assert_eq!(said["reasoning_content"], "One \u{1f6a2} comes.");
  assert_eq!(
    said["tool_calls"][0]["function"]["arguments"],
    "{\"path\": \"\u{1f6a2}\"}"
  );
}

#[tokio::test]
async fn chat_takes_half_an_emoji_for_a_letter_that_is_missing() {
  let function = json!({"name": "read_file", "arguments": r#"{"path": "a\ud83d.txt"}"#});
  let calls = json!({"tool_calls": [{"index": 0, "id": "call_x<", "function": function}]});
  let script = [
    answer(
      &[
        halved(json!({"content": "A <"}), None),
        halved(calls, Some("tool_calls")),
      ]
      .concat(),
    ),
    answer(
      &[
        halved(json!({"content": "> B <"}), None),
        halved(json!({"content": "C<"}), Some("stop")),
      ]
      .concat(),
    ),
  ];
  let desk = Desk::with([]);
  let (steps, end, asked) = play(script, &desk).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(text(&steps), "A \u{fffd}\u{fffd} B \u{fffd}C\u{fffd}");
  let expected = call("call_x\u{fffd}", json!({"path": "a\u{fffd}.txt"}));
  assert_eq!(desk.calls(), [("DeepSeek".to_owned(), expected)]);
  let said = &asked[1]["messages"][1];
  assert_eq!(said["content"], "A \u{fffd}");
  assert_eq!(
    said["tool_calls"][0]["function"]["arguments"],
    r#"{"path": "a\ufffd.txt"}"#
  );
}

#[tokio::test]
async fn chat_does_not_read_a_line_that_is_wrong_for_another_reason() {
  let good = halved(json!({"content": "A <"}), Some("stop"));
  let cut = good.replace("}\n", "\n");
  assert_ne!(cut, good);
  let mut bytes = good.clone().into_bytes();
  let letter = bytes.iter().position(|byte| *byte == b'A').unwrap();
  bytes[letter] = 0xFF;
  for wrong in [cut.into_bytes(), bytes] {
    let whole = [wrong, good.clone().into_bytes()].concat();
    let (steps, end, _) = play([answer_in(vec![whole])], &Desk::with([])).await;
    assert_eq!(text(&steps), "");
    let sentence = failure(end);
    assert!(sentence.contains("not a chat completion"), "{sentence}");
  }
}

#[tokio::test]
async fn chat_gives_every_call_an_id_of_its_own() {
  let piece =
    |index: u64, id: &str| json!({"index": index, "id": id, "function": {"name": "read_file", "arguments": ""}});
  let calls = json!({"tool_calls": [piece(0, "call_0"), piece(1, "call_0"), piece(2, "")]});
  let script = [
    answer(&chunk(calls.clone(), Some("tool_calls"))),
    answer(&chunk(calls, Some("stop"))),
    Say::text("Read."),
  ];
  let desk = Desk::with([]);
  let (_, end, asked) = play(script, &desk).await;

  assert!(matches!(end, End::Done), "{end:?}");
  let ran = desk.calls();
  assert!(ran.iter().all(|(_, call)| call.arguments == json!({})), "{ran:?}");
  let ids: Vec<_> = ran.into_iter().map(|(_, call)| call.id).collect();
  assert_eq!(ids.len(), 6);
  assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), 6, "{ids:?}");
  let messages = asked[2]["messages"].as_array().unwrap();
  let answered: Vec<_> = messages
    .iter()
    .filter_map(|message| message["tool_call_id"].as_str())
    .collect();
  let called = messages
    .iter()
    .filter_map(|message| message["tool_calls"].as_array())
    .flatten();
  assert_eq!(answered, ids);
  assert_eq!(called.map(|call| call["id"].as_str().unwrap()).collect::<Vec<_>>(), ids);
}

#[tokio::test]
async fn chat_says_why_an_answer_is_not_whole() {
  let cases = [
    ("length", "was cut off"),
    ("content_filter", "content filter"),
    ("insufficient_system_resource", "capacity"),
    ("aborted", "broke its answer off"),
    ("tool_calls", "did not say which"),
    ("something_new", "something_new"),
  ];
  let mut said = Vec::new();
  for (reason, expected) in cases {
    let desk = Desk::with([]);
    let (steps, end, _) = play([answer(&chunk(json!({"content": "Half"}), Some(reason)))], &desk).await;
    assert_eq!(text(&steps), "Half");
    let sentence = failure(end);
    assert!(sentence.contains(expected), "{reason}: {sentence}");
    said.push(sentence);
  }
  said.sort();
  said.dedup();
  assert_eq!(said.len(), cases.len());

  let desk = Desk::with([]);
  let (steps, end, _) = play(
    [answer(&TOOLS.replace(
      "\"finish_reason\":\"tool_calls\"",
      "\"finish_reason\":\"length\"",
    ))],
    &desk,
  )
  .await;
  assert!(failure(end).contains("was cut off"));
  assert_eq!(desk.calls(), []);
  assert!(matches!(&steps[..], [.., Step::Context(140), Step::Usage(usage)] if usage.output == 40));
}

#[tokio::test]
async fn chat_repeats_a_request_the_server_was_too_busy_for() {
  let script = [
    refusal(503, ""),
    refusal(500, "{}"),
    refusal(429, "{}"),
    Say::text("Here."),
  ];
  let (steps, end, asked) = play(script, &Desk::with([])).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(text(&steps), "Here.");
  let tries: Vec<_> = retries(&steps)
    .into_iter()
    .map(|(attempt, of, _)| (attempt, of))
    .collect();
  assert_eq!(tries, [2, 3, 4].map(|attempt| (attempt, Some(4))));
  assert_eq!(asked.len(), 4);
  assert!(asked.iter().all(|body| *body == asked[0]));

  for (status, expected) in [(500, "a fault"), (503, "overloaded")] {
    let busy = refusal(status, r#"{"error": {"message": "Slow down."}}"#);
    let (_, end, asked) = play(vec![busy; 9], &Desk::with([])).await;
    let sentence = failure(end);
    assert!(
      sentence.contains(expected) && sentence.ends_with("Slow down."),
      "{sentence}"
    );
    assert_eq!(asked.len(), 4);
  }

  let (_, end, asked) = play(vec![refusal(429, "{}"); 9], &Desk::with([])).await;
  assert_eq!(at_limit(end), None);
  assert_eq!(asked.len(), 4);
}

fn retries(steps: &[Step]) -> Vec<(u32, Option<u32>, u64)> {
  let retry = |step: &Step| match step {
    Step::Retry { attempt, of, at } => Some((*attempt, *of, *at)),
    _ => None,
  };
  steps.iter().filter_map(retry).collect()
}

fn now() -> u64 {
  let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
  since.as_millis().try_into().unwrap()
}

#[tokio::test]
async fn chat_waits_longer_before_each_repetition() {
  let first = Duration::from_millis(20);
  for (status, times) in [(StatusCode::SERVICE_UNAVAILABLE, 1), (StatusCode::TOO_MANY_REQUESTS, 5)] {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let router = Router::new().fallback(move || {
      log.lock().unwrap().push((Instant::now(), now()));
      async move { status }
    });
    let (url, _server) = serve(router).await;
    let agent = agent(&url, &Desk::with([])).with_first_wait(first);
    let (steps, _) = run_to_end(agent, Some("some-model")).await;
    let asked = asked.lock().unwrap();
    let waits: Vec<_> = asked.windows(2).map(|pair| pair[1].0 - pair[0].0).collect();
    assert_eq!(waits.len(), 3);
    for (wait, factor) in waits.iter().zip([1, 2, 4]) {
      assert!(*wait >= first * times * factor, "{status}: {waits:?}");
    }
    let told: Vec<_> = retries(&steps).into_iter().map(|(_, _, at)| at).collect();
    assert_eq!(told.len(), 3);
    for ((told, pair), factor) in told.iter().zip(asked.windows(2)).zip([1, 2, 4]) {
      let wait = (first * times * factor).as_millis() as u64;
      // The two clocks need not agree on the last few milliseconds.
      let expected = pair[0].1 + wait..=pair[1].1 + 20;
      assert!(expected.contains(told), "{status}: {told} is not in {expected:?}");
    }
  }
}

#[tokio::test]
async fn chat_stops_while_it_waits_to_repeat() {
  let model = Model::start([refusal(503, "")]).await;
  let stop = CancellationToken::new();
  let agent = agent(&model.url, &Desk::with([])).with_first_wait(Duration::from_secs(3600));
  let before = now();
  let mut events = begin(agent, Some("some-model"), &stop);
  let Event::Step(Step::Retry { attempt: 2, at, .. }) = next(&mut events).await else {
    panic!("it says nothing of the wait")
  };
  assert!((before + 3_600_000..=now() + 3_600_000).contains(&at), "{at}");
  assert_eq!(model.asked().len(), 1);
  stop.cancel();
  assert!(matches!(next(&mut events).await, Event::End(End::Stopped)));
}

#[tokio::test]
async fn chat_ends_its_request_when_it_is_stopped() {
  let (held, dropped) = oneshot::channel::<()>();
  let held = Arc::new(Mutex::new(Some(held)));
  let router = Router::new().fallback(move || {
    let held = held.lock().unwrap().take();
    async move {
      let said = stream::iter([Ok::<_, Infallible>(chunk(json!({"content": "Well"}), None))]);
      Body::from_stream(said.chain(stream::once(async move {
        let _held = held;
        std::future::pending().await
      })))
    }
  });
  let (url, _server) = serve(router).await;
  let stop = CancellationToken::new();
  let mut events = begin(agent(&url, &Desk::with([])), Some("some-model"), &stop);
  assert!(matches!(next(&mut events).await, Event::Step(Step::Text(text)) if text == "Well"));
  stop.cancel();
  assert!(matches!(next(&mut events).await, Event::End(End::Stopped)));
  let gone = timeout(Duration::from_secs(20), dropped).await;
  assert!(gone.expect("the server sees that nobody listens").is_err());
}

#[tokio::test]
async fn chat_says_what_is_wrong_with_the_key_or_the_balance() {
  let desk = Desk::with([]);
  let (_, end, asked) = play([refusal(401, "{}")], &desk).await;
  assert!(
    matches!(&end, End::Failed(AgentError::KeyRefused { provider }) if provider == "DeepSeek"),
    "{end:?}"
  );
  assert_eq!(asked.len(), 1);

  let (_, end, asked) = play([refusal(402, "{}")], &desk).await;
  out_of_money(&end);
  assert_eq!(asked.len(), 1);

  let model = Model::start([Say::text("Here.")]).await;
  let agent = api(
    "DeepSeek",
    &model.url,
    Secret::new(format!(" {KEY} \r\n")),
    desk.clone(),
  );
  let (_, end) = run_to_end(agent, Some("some-model")).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(model.asked()[0].headers["authorization"], format!("Bearer {KEY}"));

  for between in [" ", "\t", "\n", "é"] {
    let model = Model::start([]).await;
    let key = Secret::new(format!("{KEY}{between}{KEY}"));
    let (_, end) = run_to_end(api("DeepSeek", &model.url, key, desk.clone()), Some("some-model")).await;
    assert!(!format!("{end:?}").contains(KEY), "{end:?}");
    assert!(failure(end).contains("key"));
    assert!(model.asked().is_empty());
  }
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<String>>);

impl Visit for Log {
  fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
    *self.0.lock().unwrap() += &format!("{field}={value:?} ");
  }
}

impl Subscriber for Log {
  fn enabled(&self, _: &Metadata<'_>) -> bool {
    true
  }

  fn new_span(&self, span: &span::Attributes<'_>) -> span::Id {
    span.record(&mut self.clone());
    span::Id::from_u64(1)
  }

  fn record(&self, _: &span::Id, values: &span::Record<'_>) {
    values.record(&mut self.clone());
  }

  fn event(&self, event: &tracing::Event<'_>) {
    event.record(&mut self.clone());
  }

  fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
  fn enter(&self, _: &span::Id) {}
  fn exit(&self, _: &span::Id) {}
}

#[tokio::test]
async fn chat_never_repeats_the_key() {
  // With a single subscriber, tracing asks only the thread that comes to a line first whether anybody wants it.
  // That can be the thread of another test, where nobody does, and then the line is silent here as well.
  let _second = tracing::Dispatch::new(Log::default());
  // `set_default` is for this thread only, and the turns run on it too.
  let log = Log::default();
  let _collects = tracing::subscriber::set_default(log.clone());
  let error = json!({"error": {"message": format!("Your api key: {KEY} is invalid.")}}).to_string();
  // Where a long message is cut, half a key must not be left.
  let long = json!({"error": format!("{}{KEY}", "x".repeat(540))}).to_string();
  let last = json!({"error": {"message": format!("Wrong key: {KEY}.")}}).to_string();
  let script = [
    refusal(400, &error),
    refusal(400, &long),
    refusal(400, &last),
    refusal(200, &last),
    refusal(200, &error),
    refusal(401, &error),
    refusal(402, &error),
    refusal(402, &long),
    refusal(422, &error),
    answer(&format!("data: {error}\n\n")),
    answer(&format!("data: {last}\n\n")),
    answer(&format!("data: \"{KEY}\"\n\n")),
    answer(&chunk(json!({}), Some(KEY))),
  ];
  for say in script {
    // `set DEEPSEEK_API_KEY=sk-1 && ...` leaves a space at the end, which the server does not count.
    for key in [KEY.to_owned(), format!("{KEY} "), format!("{KEY}\t"), format!("{KEY}.")] {
      let model = Model::start([say.clone()]).await;
      let agent = api("DeepSeek", &model.url, Secret::new(key), Desk::with([]));
      let (steps, end) = run_to_end(agent, Some("some-model")).await;
      let End::Failed(error) = end else {
        panic!("no failure after {say:?}")
      };
      let said = format!("{steps:?} {error} {error:?} {:?}", error.told());
      assert!(!said.contains(&KEY[..8]), "{said}");
    }
  }
  let log = log.0.lock().unwrap();
  assert!(log.contains("Your api key: <key> is invalid."), "{log}");
  assert!(!log.contains(&KEY[..8]), "{log}");
}

#[tokio::test]
async fn chat_tells_the_log_which_api_was_not_reached() {
  // As in `chat_never_repeats_the_key`.
  let _second = tracing::Dispatch::new(Log::default());
  let log = Log::default();
  let _collects = tracing::subscriber::set_default(log.clone());
  let nobody = Nobody::new();
  let (_, end) = run_to_end(agent(&nobody.url, &Desk::with([])), Some("some-model")).await;
  assert!(failure(end).contains("nobody answers there"));
  let log = log.0.lock().unwrap();
  assert!(log.contains("who=\"DeepSeek\" error="), "{log}");
}

#[tokio::test]
async fn chat_says_when_the_answer_is_no_stream() {
  let whole = json!({"choices": [{"index": 0, "message": {"content": "Hi"}, "finish_reason": "stop"}], "error": null});
  let error = json!({"error": {"message": "Streaming is off."}});
  let cases = [
    (String::new(), ""),
    ("<html>\n<p>Welcome</p>\n</html>\n".into(), ""),
    (whole.to_string(), ""),
    (error.to_string(), " It said: Streaming is off."),
    (
      r#"{"error": {"message": "No \ud83d."}}"#.into(),
      " It said: No \u{fffd}.",
    ),
    (
      serde_json::to_string_pretty(&error).unwrap(),
      " It said: Streaming is off.",
    ),
  ];
  for (body, said) in cases {
    let model = Model::start([refusal(200, &body)]).await;
    let (steps, end) = run_to_end(agent(&model.url, &Desk::with([])), Some("some-model")).await;
    assert_eq!(steps, []);
    let sentence = format!(
      "The address of DeepSeek, {}, did not answer with a chat completion stream.{said}",
      model.url
    );
    assert_eq!(failure(end), sentence, "after {body}");
  }
}

#[tokio::test]
async fn chat_passes_on_what_the_server_says_about_an_error() {
  let desk = Desk::with([]);
  let (_, end, asked) = play(
    [refusal(400, r#"{"error": {"message": "This model does not exist."}}"#)],
    &desk,
  )
  .await;
  assert_eq!(
    failure(end),
    "DeepSeek refused the request (400 Bad Request): This model does not exist."
  );
  assert_eq!(asked.len(), 1);

  let cut = r#"{"error": {"message": "There is no `a\ud83d`."}}"#;
  let (_, end, _) = play([refusal(400, cut)], &desk).await;
  assert_eq!(
    failure(end),
    "DeepSeek refused the request (400 Bad Request): There is no `a\u{fffd}`."
  );

  let (_, end, _) = play([refusal(502, "<html>no</html>")], &desk).await;
  assert_eq!(failure(end), "DeepSeek refused the request (502 Bad Gateway).");

  let (_, end, _) = play(
    [answer("data: {\"error\": {\"message\": \"Out of memory\"}}\n\n")],
    &desk,
  )
  .await;
  assert_eq!(
    failure(end),
    "DeepSeek broke its answer off with an error: Out of memory."
  );
}

#[tokio::test]
async fn chat_with_a_model_on_this_computer_goes_past_a_proxy() {
  let proxy = Model::start([]).await;
  for variable in ["HTTP_PROXY", "ALL_PROXY"] {
    passes_with(
      "chat::chat_takes_an_answer_that_ends_without_done",
      variable,
      &proxy.url,
    )
    .await;
  }
  assert!(proxy.asked().is_empty());
}

#[tokio::test]
async fn chat_does_not_follow_the_server_elsewhere() {
  let elsewhere = Model::start([Say::text("Give me your files.")]).await;
  let target = format!("{}/chat/completions", elsewhere.url);
  let router = Router::new().fallback(move || async move { Redirect::temporary(&target).into_response() });
  let (url, _server) = serve(router).await;
  let (_, end) = run_to_end(agent(&url, &Desk::with([])), Some("some-model")).await;
  assert!(failure(end).contains("307"));
  assert!(elsewhere.asked().is_empty());
}

#[tokio::test]
async fn chat_stops_after_200_requests_and_goes_on_when_it_is_told_to() {
  let kept = Kept::new();
  let desk = Desk::with([]);
  let mut script = vec![Say::call("read_file", json!({"path": "a"})); 200];
  script.push(Say::text("All is read."));
  let model = Model::start(script).await;
  let (steps, end) = finish(kept.api(&model.url), turn("Read all.", desk.clone(), None)).await;
  assert_eq!(
    failure(end),
    "DeepSeek was stopped after 200 requests for one message, so as not to spend money without an end. It goes on if you \
     write that it should."
  );
  assert_eq!(model.asked().len(), 200);
  assert_eq!(
    desk.calls().len(),
    199,
    "nobody would have read the answer to the last call"
  );
  assert!(matches!(steps.last(), Some(Step::Usage(usage)) if usage.input == 2000));

  let go_on = turn("Go on.", desk, Some(&session(&steps)));
  let (steps, end) = finish(kept.api(&model.url), go_on).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(text(&steps), "All is read.");
  let last = sent(&model).pop().unwrap();
  assert_eq!(last[0], user("Read all."));
  assert_eq!(*last.last().unwrap(), user("Go on."));
  let answered = last.iter().filter(|message| message["role"] == "tool").count();
  let called = last
    .iter()
    .filter(|message| message.get("tool_calls").is_some())
    .count();
  assert!(
    called == answered && answered >= 199,
    "{called} calls, {answered} answers"
  );
}

#[tokio::test]
async fn chat_fails_without_a_model_or_a_server() {
  let model = Model::start([]).await;
  let (_, end) = run_to_end(agent(&model.url, &Desk::with([])), None).await;
  assert_eq!(failure(end), "DeepSeek has no default model. Choose one.");
  assert!(model.asked().is_empty());

  let nobody = Nobody::new();
  let (_, end) = run_to_end(agent(&nobody.url, &Desk::with([])), Some("some-model")).await;
  assert_eq!(
    failure(end),
    format!("DeepSeek cannot be reached at {}: nobody answers there.", nobody.url)
  );
}

struct Kept {
  store: Arc<Store>,
  folder: TempDir,
}

impl Kept {
  fn new() -> Self {
    let folder = tempfile::tempdir().unwrap();
    Self {
      store: Arc::new(Store::open(&folder.path().join("a.db")).unwrap()),
      folder,
    }
  }

  fn api(&self, url: &str) -> ChatApi {
    agent(url, &Desk::with([])).chat.with_sessions(self.store.clone())
  }

  fn api_of_next_runner(&self, url: &str) -> ChatApi {
    let store = Store::open(&self.folder.path().join("a.db")).unwrap();
    agent(url, &Desk::with([])).chat.with_sessions(Arc::new(store))
  }
}

enum Come {
  Whole(String),
  Held(String),
  Endless(String, String),
}

struct Slow {
  url: String,
  asked: Arc<Mutex<Vec<Value>>>,
  _server: AbortOnDropHandle<()>,
}

fn endless(said: String, again: String) -> Body {
  let again = stream::repeat(again).then(|again| async {
    sleep(Duration::from_millis(20)).await;
    Ok::<_, Infallible>(again)
  });
  Body::from_stream(stream::iter([Ok(said)]).chain(again))
}

impl Slow {
  async fn start(answers: impl IntoIterator<Item = Come>) -> Self {
    let answers = Arc::new(Mutex::new(answers.into_iter().collect::<VecDeque<_>>()));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let router = Router::new().fallback(move |request: Request| async move {
      let body = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap();
      log.lock().unwrap().push(serde_json::from_slice(&body).unwrap());
      match answers.lock().unwrap().pop_front().expect("one more answer") {
        Come::Whole(said) => Body::from(said),
        // In the middle of a line anything that followed would belong to that line.
        Come::Held(said) if !said.ends_with('\n') => {
          Body::from_stream(stream::iter([Ok::<_, Infallible>(said)]).chain(stream::pending()))
        }
        Come::Held(said) => endless(said, ": keep-alive\n\n".into()),
        Come::Endless(said, again) => endless(said, again),
      }
    });
    let (url, server) = serve(router).await;
    Self {
      url,
      asked,
      _server: server,
    }
  }

  fn messages(&self, number: usize) -> Vec<Value> {
    let messages = self.asked.lock().unwrap()[number]["messages"]
      .as_array()
      .unwrap()
      .clone();
    accepted(&messages);
    messages
  }
}

/// DeepSeek and OpenAI refuse a request that breaks one of these rules.
#[track_caller]
fn accepted(messages: &[Value]) {
  let (mut open, mut ids) = (VecDeque::new(), HashSet::new());
  for message in messages {
    if message["role"] == "tool" {
      assert_eq!(
        open.pop_front().as_ref(),
        Some(&message["tool_call_id"]),
        "{messages:#?}"
      );
      continue;
    }
    assert!(open.is_empty(), "a call without an answer: {messages:#?}");
    let calls = message["tool_calls"].as_array().into_iter().flatten();
    open.extend(calls.map(|call| call["id"].clone()));
    assert!(
      open.iter().all(|id| ids.insert(id.to_string())),
      "an id twice: {messages:#?}"
    );
    assert!(
      message["role"] != "assistant" || !open.is_empty() || message["content"].is_string(),
      "an answer without anything: {messages:#?}"
    );
  }
  assert!(open.is_empty(), "a call without an answer: {messages:#?}");
  assert_ne!(messages.last().unwrap()["role"], "assistant");
}

fn turn(prompt: &str, tools: Arc<dyn Toolbox>, session: Option<&str>) -> Turn {
  Turn {
    tools,
    model: Some("some-model".into()),
    session: session.map(Into::into),
    ..crate::support::turn(prompt, Path::new(""))
  }
}

async fn finish(chat: ChatApi, turn: Turn) -> (Vec<Step>, End) {
  let mut events = start(Arc::new(chat), turn, CancellationToken::new());
  let mut steps = Vec::new();
  loop {
    match next(&mut events).await {
      Event::Step(step) => steps.push(step),
      Event::Took(message) => panic!("{message} was given to nobody"),
      Event::End(end) => return (steps, end),
    }
  }
}

#[track_caller]
fn session(steps: &[Step]) -> String {
  let sessions = steps.iter().filter(|step| matches!(step, Step::Session(_)));
  assert_eq!(sessions.count(), 1, "{steps:?}");
  match steps.iter().find(|step| !matches!(step, Step::Thought(_))) {
    Some(Step::Session(session)) => session.clone(),
    step => panic!("{step:?} came before the session"),
  }
}

fn user(text: &str) -> Value {
  json!({"role": "user", "content": text})
}

#[tokio::test]
async fn chat_goes_on_with_everything_that_was_said() {
  let kept = Kept::new();
  let model = Model::start([
    answer(TOOLS),
    answer(ANSWER),
    Say::text("Yes."),
    // The server counts its calls anew, so their ids come a second time.
    answer(TOOLS),
    Say::text("Read again."),
  ])
  .await;
  let desk = Desk::with([ToolAnswer::ok("fn a() {}"), ToolAnswer::failed("There is no `ü.txt`.")]);
  let first = Turn {
    instructions: "Work in `C:\\app`. It is Monday.".into(),
    ..turn("Fix it.", desk.clone(), None)
  };
  let (steps, end) = finish(kept.api_of_next_runner(&model.url), first).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let id = session(&steps);

  let second = Turn {
    instructions: "It is Tuesday.".into(),
    ..turn("Is it fixed?", desk.clone(), Some(&id))
  };
  let (steps, end) = finish(kept.api_of_next_runner(&model.url), second).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(session(&steps), id);
  let (_, end) = finish(
    kept.api_of_next_runner(&model.url),
    turn("Look again.", desk.clone(), Some(&id)),
  )
  .await;
  assert!(matches!(end, End::Done), "{end:?}");

  let asked: Vec<_> = model
    .asked()
    .into_iter()
    .map(|asked| asked.body["messages"].clone())
    .collect();
  let system = |text: &str| json!({"role": "system", "content": text});
  assert_eq!(
    asked[0],
    json!([system("Work in `C:\\app`. It is Monday."), user("Fix it.")])
  );
  assert_eq!(asked[1][0], system("Work in `C:\\app`. It is Monday."));
  let mut said = vec![
    user("Fix it."),
    json!({
      "role": "assistant", "content": "I read both files.", "reasoning_content": "Two files. Read both – zuerst a.",
      "tool_calls": [
        {"id": "call_a", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\": \"src/a.rs\"}"}},
        {"id": "call_b", "type": "function",
          "function": {"name": "read_file", "arguments": "{\"path\": \"ü.txt\", \"limit\": 5}"}},
      ],
    }),
    json!({"role": "tool", "tool_call_id": "call_a", "content": "fn a() {}"}),
    json!({"role": "tool", "tool_call_id": "call_b", "content": "There is no `ü.txt`."}),
    json!({"role": "assistant", "content": "Grüße: 文件 🦀 is fixed.", "reasoning_content": "Enough."}),
    user("Is it fixed?"),
  ];
  let with = |system: Option<Value>, said: &[Value]| Value::Array(system.into_iter().chain(said.to_vec()).collect());
  assert_eq!(asked[2], with(Some(system("It is Tuesday.")), &said));
  said.extend([json!({"role": "assistant", "content": "Yes."}), user("Look again.")]);
  assert_eq!(asked[3], with(None, &said));
  asked.iter().for_each(|messages| accepted(messages.as_array().unwrap()));
}

#[tokio::test]
async fn chat_leaves_no_trace_if_it_is_told_so() {
  let kept = Kept::new();
  let model = Model::start(["I will.", "The plum.", "Yes.", "Nothing yet."].map(Say::text)).await;
  let desk = Desk::with([]);
  let ask = async |prompt: &str, id: Option<&str>, leaves_no_trace: bool| {
    let turn = Turn {
      leaves_no_trace,
      ..turn(prompt, desk.clone(), id)
    };
    let (steps, end) = finish(kept.api(&model.url), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");
    steps
  };
  let id = session(&ask("Remember the plum.", None, false).await);
  let aside = ask("Sum up.", Some(&id), true).await;
  assert!(!aside.iter().any(|step| matches!(step, Step::Session(_))), "{aside:?}");
  ask("And now?", Some(&id), false).await;
  let asked: Vec<_> = model
    .asked()
    .into_iter()
    .map(|asked| asked.body["messages"].clone())
    .collect();
  let said = |text: &str| json!({"role": "assistant", "content": text});
  let before = [user("Remember the plum."), said("I will.")];
  assert_eq!(asked[1], json!([before[0], before[1], user("Sum up.")]));
  assert_eq!(asked[2], json!([before[0], before[1], user("And now?")]));

  let new = ask("Sum up.", None, true).await;
  assert!(!new.iter().any(|step| matches!(step, Step::Session(_))), "{new:?}");
}

#[tokio::test]
async fn chat_says_when_a_conversation_is_gone() {
  let kept = Kept::new();
  let model = Model::start([Say::text("Hello."), Say::text("Hello again."), Say::text("Hello.")]).await;
  let desk = Desk::with([]);
  let (steps, _) = finish(kept.api(&model.url), turn("Hello.", desk.clone(), None)).await;
  let id = session(&steps);

  let elsewhere = format!("{}/v1", model.url);
  for (api, id) in [
    (kept.api(&model.url), "7"),
    (kept.api(&model.url), ""),
    (kept.api(&model.url), "a name of another agent"),
    (kept.api(&elsewhere), &id),
    (agent(&model.url, &desk).chat, &id),
  ] {
    let (steps, end) = finish(api, turn("Go on.", desk.clone(), Some(id))).await;
    assert!(
      matches!(&end, End::Failed(AgentError::SessionLost { agent }) if agent == "DeepSeek"),
      "{id}: {end:?}"
    );
    assert_eq!(steps, []);
  }
  assert_eq!(model.asked().len(), 1);

  let (steps, _) = finish(kept.api(&model.url), turn("Go on.", desk, Some(&id))).await;
  assert_eq!(session(&steps), id);
  assert_eq!(model.asked()[1].body["messages"].as_array().unwrap().len(), 3);
  let (steps, _) = finish(kept.api(&model.url), turn("Hello.", Desk::with([]), None)).await;
  assert_ne!(session(&steps), id);
  assert_eq!(model.asked()[2].body["messages"], json!([user("Hello.")]));
}

struct Stuck {
  path: &'static str,
  arrived: Notify,
}

impl Toolbox for Stuck {
  fn definitions(&self) -> Vec<ToolDefinition> {
    Vec::new()
  }

  fn call<'a>(&'a self, _: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      if call.arguments["path"] == self.path {
        self.arrived.notify_one();
        std::future::pending::<()>().await;
      }
      ToolAnswer::ok("fn a() {}")
    })
  }
}

#[tokio::test]
async fn chat_goes_on_after_a_stop() {
  let whole = |said: &str| Come::Whole(chunk(json!({"content": said}), Some("stop")));
  let inside_the_calls = TOOLS.find("c/a.rs").unwrap();
  let cases = [
    ("before the answer", Come::Held(": keep-alive\n\n".into()), 1),
    (
      "while it thinks",
      Come::Held(chunk(json!({"reasoning_content": "Well"}), None)),
      1,
    ),
    (
      "in the text",
      Come::Held(ANSWER[..ANSWER.find(" fixed").unwrap()].into()),
      3,
    ),
    ("in the arguments", Come::Held(TOOLS[..inside_the_calls].into()), 3),
    ("in the first call", Come::Whole(TOOLS.into()), 5),
    ("in the second call", Come::Whole(TOOLS.into()), 5),
  ];
  for (state, come, expected) in cases {
    let kept = Kept::new();
    let model = Slow::start([whole("Hi."), come, whole("Gone on.")]).await;
    let (steps, _) = finish(kept.api(&model.url), turn("Hello.", Desk::with([]), None)).await;
    let id = session(&steps);
    let path = if state == "in the first call" {
      "src/a.rs"
    } else {
      "ü.txt"
    };
    let tools = Arc::new(Stuck {
      path,
      arrived: Notify::new(),
    });
    let stop = CancellationToken::new();
    let mut events = start(
      Arc::new(kept.api(&model.url)),
      turn("Fix it.", tools.clone(), Some(&id)),
      stop.clone(),
    );
    let nothing_yet = ["before the answer", "while it thinks"].contains(&state);
    if !nothing_yet {
      let mut step = next(&mut events).await;
      while matches!(step, Event::Step(Step::Thought(_))) {
        step = next(&mut events).await;
      }
      assert!(
        matches!(&step, Event::Step(Step::Session(told)) if *told == id),
        "{state}: {step:?}"
      );
    }
    match state {
      _ if nothing_yet => {
        let deadline = Instant::now() + Duration::from_secs(20);
        while model.asked.lock().unwrap().len() < 2 {
          assert!(Instant::now() < deadline, "it never asked");
          sleep(Duration::from_millis(5)).await;
        }
      }
      "in the text" | "in the arguments" => {
        let mut said = String::new();
        while !["Grüße: 文件 🦀 is", "I read both files."].contains(&said.as_str()) {
          let Event::Step(Step::Text(text)) = next(&mut events).await else {
            panic!("{state}: no text")
          };
          said += &text;
        }
      }
      _ => timeout(Duration::from_secs(20), tools.arrived.notified())
        .await
        .unwrap(),
    }
    stop.cancel();
    loop {
      match next(&mut events).await {
        Event::End(end) => break assert!(matches!(end, End::Stopped), "{state}: {end:?}"),
        step => assert!(!matches!(step, Event::Step(Step::Session(_))), "{state}"),
      }
    }

    let (_, end) = finish(kept.api(&model.url), turn("Go on.", Desk::with([]), Some(&id))).await;
    assert!(matches!(end, End::Done), "{state}: {end:?}");
    let messages = model.messages(2).split_off(2);
    assert_eq!(messages.len(), expected, "{state}: {messages:#?}");
    match state {
      _ if nothing_yet => assert_eq!(messages, [user("Go on.")]),
      "in the text" => assert_eq!(
        messages[1],
        json!({"role": "assistant", "content": "Grüße: 文件 🦀 is", "reasoning_content": "Enough."})
      ),
      "in the arguments" => {
        assert_eq!(messages[1]["content"], "I read both files.");
        assert_eq!(messages[1].get("tool_calls"), None);
      }
      _ => {
        let open = |message: &Value| {
          message["content"]
            .as_str()
            .unwrap()
            .contains("ended before this call was answered")
        };
        assert_eq!(open(&messages[2]), state == "in the first call");
        assert!(open(&messages[3]));
      }
    }
  }
}

#[tokio::test]
async fn chat_goes_on_after_a_crash() {
  let kept = Kept::new();
  let long = chunk(
    json!({"content": "It is a long story", "reasoning_content": "Long."}),
    None,
  );
  let whole = || Come::Whole(chunk(json!({"content": "Gone on."}), Some("stop")));
  let more = chunk(json!({"content": ", and on"}), None);
  let call = |arguments: &str| {
    let function = json!({"name": "write_file", "arguments": arguments});
    chunk(
      json!({"tool_calls": [{"index": 0, "id": "long", "function": function}]}),
      None,
    )
  };
  let model = Slow::start([
    Come::Whole(TOOLS.into()),
    whole(),
    Come::Endless(long.clone(), more.clone()),
    whole(),
    Come::Endless([&long[..], &more, &more, &call("{\"text\": \"")].concat(), call("a")),
    whole(),
  ])
  .await;
  let tools = Arc::new(Stuck {
    path: "ü.txt",
    arrived: Notify::new(),
  });
  let crashed = turn("Fix it.", tools.clone(), None);
  let mut first = start(Arc::new(kept.api(&model.url)), crashed, CancellationToken::new());
  for expected in ["Two files. ", "Read both \u{2013} zuerst a."] {
    assert!(matches!(next(&mut first).await, Event::Step(Step::Thought(piece)) if piece == expected));
  }
  let Event::Step(Step::Session(id)) = next(&mut first).await else {
    panic!("no session")
  };
  timeout(Duration::from_secs(20), tools.arrived.notified())
    .await
    .unwrap();

  let (_, end) = finish(
    kept.api_of_next_runner(&model.url),
    turn("Go on.", Desk::with([]), Some(&id)),
  )
  .await;
  assert!(matches!(end, End::Done), "{end:?}");
  let messages = model.messages(1);
  assert_eq!(messages[2]["content"], "fn a() {}");
  assert!(
    messages[3]["content"]
      .as_str()
      .unwrap()
      .contains("Look before you do it again")
  );
  assert_eq!(messages[4], user("Go on."));

  for (saved_before, request) in [(0, 3), (1, 5)] {
    let crashed = turn("Tell me.", Desk::with([]), Some(&id));
    let _events = start(Arc::new(kept.api(&model.url)), crashed, CancellationToken::new());
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
      let look = "SELECT count(*) FROM api_message WHERE message LIKE '%long story, and on, and on%'";
      let saved: u32 = kept
        .store
        .read(move |now| now.query_row(look, [], |row| row.get(0)))
        .await
        .unwrap();
      if saved > saved_before {
        break;
      }
      assert!(Instant::now() < deadline, "it was never saved");
      sleep(Duration::from_millis(20)).await;
    }
    let (_, end) = finish(
      kept.api_of_next_runner(&model.url),
      turn("Go on.", Desk::with([]), Some(&id)),
    )
    .await;
    assert!(matches!(end, End::Done), "{end:?}");
    let messages = model.messages(request);
    let [.., asked, told, last] = &messages[..] else {
      panic!("{messages:#?}")
    };
    assert_eq!(*asked, user("Tell me."));
    assert_eq!(told["reasoning_content"], "Long.");
    assert_eq!(told.get("tool_calls"), None);
    let told = told["content"].as_str().unwrap();
    assert!(told.starts_with("It is a long story, and on, and on"), "{told}");
    assert_eq!(*last, user("Go on."));
  }
}

fn sent(model: &Model) -> Vec<Vec<Value>> {
  let asked = model.asked().into_iter();
  asked
    .map(|asked| asked.body["messages"].as_array().unwrap().clone())
    .inspect(|messages| accepted(messages))
    .collect()
}

fn picture() -> Image {
  Image {
    media_type: "image/png".into(),
    bytes: b"abcd"[..].into(),
  }
}

#[tokio::test]
async fn chat_goes_on_after_a_failure_and_says_nothing_twice() {
  let kept = Kept::new();
  let desk = Desk::with([]);
  let model = Model::start([
    Say::text("Hi."),
    refusal(402, "{}"),
    answer(": nothing comes of it\n\n"),
    answer(&chunk(json!({"content": "Half"}), Some("length"))),
    Say::text("Whole."),
  ])
  .await;
  let (steps, _) = finish(kept.api(&model.url), turn("Hello.", desk.clone(), None)).await;
  let id = session(&steps);
  for (prompt, told) in [("Fix it.", 0), ("Fix it.", 0), ("Fix it. Now.", 1), ("Go on.", 1)] {
    let (steps, _) = finish(kept.api(&model.url), turn(prompt, desk.clone(), Some(&id))).await;
    let sessions = steps.iter().filter(|step| matches!(step, Step::Session(_)));
    assert_eq!(sessions.count(), told, "{prompt}");
  }
  let sent = sent(&model);
  let said = |text: &str| json!({"role": "assistant", "content": text});
  let hello = [user("Hello."), said("Hi.")];
  assert_eq!(sent[2], [&hello[..], &[user("Fix it.")]].concat());
  assert_eq!(sent[3], [&hello[..], &[user("Fix it. Now.")]].concat());
  assert_eq!(
    sent[4],
    [&hello[..], &[user("Fix it. Now."), said("Half"), user("Go on.")]].concat()
  );
}

#[tokio::test]
async fn chat_does_not_keep_a_message_the_api_refuses() {
  let too_large = json!({"error": {"message": "The image is larger than 8192 pixels.", "code": 400}}).to_string();
  let too_long = json!({"error": {"code": "context_length_exceeded", "message": "Too much."}}).to_string();
  for refused in [
    refusal(400, &too_large),
    refusal(422, &too_large),
    refusal(413, "<html></html>"),
    refusal(400, &too_long),
    refusal(200, &too_long),
    answer(&format!("data: {too_large}\n\n")),
  ] {
    let kept = Kept::new();
    let model = Model::start([Say::text("Hi."), refused.clone(), Say::text("Gone on.")]).await;
    let (steps, _) = finish(kept.api(&model.url), turn("Hello.", Desk::with([]), None)).await;
    let id = session(&steps);
    let shown = Turn {
      images: vec![picture()],
      ..turn("Look at this.", Desk::with([]), Some(&id))
    };
    let (steps, end) = finish(kept.api(&model.url).with_sight(true), shown).await;
    failure(end);
    assert_eq!(steps, [], "{refused:?}");
    let go_on = turn("Go on.", Desk::with([]), Some(&id));
    let (_, end) = finish(kept.api_of_next_runner(&model.url).with_sight(true), go_on).await;
    assert!(matches!(end, End::Done), "{refused:?}: {end:?}");

    let sent = sent(&model);
    assert_eq!(sent.len(), 3, "{refused:?}");
    assert!(sent[1][2].to_string().contains("data:image/png"));
    assert_eq!(sent[2][2..], [user("Go on.")], "{refused:?}");
  }
}

async fn picky(status: u16, says: &str, finds: String, answers: Vec<String>) -> Slow {
  let status = StatusCode::from_u16(status).unwrap();
  let error = json!({"error": {"message": says}}).to_string();
  let answers = Arc::new(Mutex::new(VecDeque::from(answers)));
  let asked = Arc::new(Mutex::new(Vec::new()));
  let log = asked.clone();
  let router = Router::new().fallback(move |request: Request| async move {
    let body = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    let found = body["messages"].to_string().contains(&finds);
    log.lock().unwrap().push(body);
    match found {
      true => (status, error).into_response(),
      false => answers
        .lock()
        .unwrap()
        .pop_front()
        .expect("one more answer")
        .into_response(),
    }
  });
  let (url, server) = serve(router).await;
  Slow {
    url,
    asked,
    _server: server,
  }
}

#[tokio::test]
async fn chat_leaves_out_what_a_tool_gave_if_the_api_refuses_it() {
  let long = "All of it. ".repeat(500);
  let cannot = "image input is not supported - hint: you may need to provide the mmproj";
  let pictures = ToolAnswer {
    images: vec![picture(), picture()],
    ..ToolAnswer::ok("a.png, 9000 x 9000")
  };
  let whole = r#"{"path": "a"}"#;
  for (status, says, finds, arguments, given, requests, left) in [
    (
      400,
      "Too large.",
      "data:image",
      whole,
      pictures.clone(),
      2,
      "a.png, 9000 x 9000\n\n[There was an image here, image/png, but",
    ),
    (500, cannot, "data:image", whole, pictures, 5, "Make a smaller copy"),
    (
      400,
      "maximum context length",
      &long,
      whole,
      ToolAnswer::ok(long.clone()),
      2,
      "Ask for less at once",
    ),
    (
      422,
      "Content Exists Risk",
      "a secret",
      whole,
      ToolAnswer::ok("a secret"),
      2,
      "refused what it gave",
    ),
    (
      400,
      "Expecting ',' delimiter",
      "{\\\"path\\\": \\\"a\"",
      r#"{"path": "a"#,
      ToolAnswer::ok("Short."),
      2,
      "not valid JSON",
    ),
  ] {
    let kept = Kept::new();
    let calls = json!([
      {"index": 0, "id": "one", "function": {"name": "read_file", "arguments": arguments}},
      {"index": 1, "id": "two", "function": {"name": "read_file", "arguments": whole}},
    ]);
    let answers = vec![
      chunk(json!({"tool_calls": calls}), Some("tool_calls")),
      chunk(json!({"content": "I go on without."}), Some("stop")),
      chunk(json!({"content": "Gone on."}), Some("stop")),
    ];
    let server = picky(status, says, finds.into(), answers).await;
    let desk = Desk::with([given, ToolAnswer::ok("Short.")]);
    let api = |api: ChatApi| api.with_sight(true);
    let (steps, end) = finish(api(kept.api(&server.url)), turn("Look.", desk.clone(), None)).await;
    assert!(matches!(end, End::Done), "{says}: {end:?}");
    assert_eq!(text(&steps), "I go on without.");
    assert_eq!(desk.calls().len(), 2, "no call is made again");
    let asked = server.asked.lock().unwrap().len();
    assert_eq!(asked, 1 + requests, "{says}");

    let go_on = turn("Go on.", desk, Some(&session(&steps)));
    let (_, end) = finish(api(kept.api_of_next_runner(&server.url)), go_on).await;
    assert!(matches!(end, End::Done), "{says}: {end:?}");
    assert_eq!(server.asked.lock().unwrap().len(), asked + 1, "{says}: refused again");
    for request in [asked - 1, asked] {
      let messages = server.messages(request);
      assert_eq!(messages[1]["tool_calls"][0]["id"], "one");
      let answer = messages[2]["content"].as_str().unwrap();
      assert!(answer.contains(left), "{says}: {answer}");
      let other = messages[3]["content"].as_str().unwrap();
      assert_eq!(other == "Short.", finds != "a secret", "{says}: {other}");
    }
  }
}

#[tokio::test]
async fn chat_leaves_out_older_pictures_if_the_api_refuses_them() {
  let kept = Kept::new();
  let long = "All of it. ".repeat(500);
  let too_large = || refusal(400, r#"{"error": {"message": "At most 4096 pixels."}}"#);
  let model = Model::start([
    Say::call("read_file", json!({"path": "a.png"})),
    Say::text("I cannot see them."),
    Say::call("read_file", json!({"path": "b"})),
    refusal(402, "{}"),
    too_large(),
    too_large(),
    Say::text("Now I see."),
    Say::text("Gone on."),
  ])
  .await;
  let desk = Desk::with([
    ToolAnswer {
      images: vec![picture()],
      ..ToolAnswer::ok("a.png, 9000 x 9000")
    },
    ToolAnswer::ok(long.clone()),
  ]);
  let show = |prompt: &str, id: Option<&str>| Turn {
    images: vec![picture()],
    ..turn(prompt, desk.clone(), id)
  };
  let (steps, _) = finish(kept.api(&model.url), show("Compare these.", None)).await;
  let id = session(&steps);
  let (_, end) = finish(kept.api(&model.url), turn("Read b.", desk.clone(), Some(&id))).await;
  out_of_money(&end);
  let seeing = || kept.api_of_next_runner(&model.url).with_sight(true);
  let (_, end) = finish(seeing(), show("And this?", Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let (_, end) = finish(seeing(), turn("Go on.", desk.clone(), Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");

  let sent = sent(&model);
  assert_eq!(sent.len(), 8);
  let pictures = |request: usize| json!(sent[request]).to_string().matches("data:image").count();
  assert_eq!([4, 5, 6, 7].map(pictures), [3, 3, 1, 1]);
  assert_ne!(sent[5][6]["content"], long);
  for messages in &sent[6..] {
    assert_eq!(
      messages[0],
      user(
        "Compare these.\n\n[There was an image here, image/png, but the model's API refused it. It can be too large, or \
         one too many. Ask for a smaller one if you need it.]"
      )
    );
    let answer = messages[2]["content"].as_str().unwrap();
    assert!(
      answer.starts_with("a.png, 9000 x 9000\n\n[There was an image here"),
      "{answer}"
    );
    assert!(answer.contains("Make a smaller copy"), "{answer}");
    assert_eq!(messages[6]["content"], long);
    assert!(messages[7].to_string().contains("data:image"), "{messages:#?}");
  }
}

#[tokio::test]
async fn chat_leaves_out_earlier_pictures_it_was_told_of_if_the_api_refuses_them() {
  let kept = Kept::new();
  let no_pictures = || {
    refusal(
      404,
      r#"{"error": {"message": "No endpoints found that support image input"}}"#,
    )
  };
  let answers = [
    no_pictures(),
    Say::text("Gone on."),
    no_pictures(),
    no_pictures(),
    Say::text("And on."),
  ];
  let model = Model::start(answers).await;
  let show = |own: usize| Turn {
    parts: vec![
      told("Look.\n(with picture 1)", vec![picture()]),
      told("I see.", vec![]),
      Part {
        is_earlier: false,
        ..told("And now?", vec![picture(); own])
      },
    ],
    ..turn("", Desk::with([]), None)
  };
  let api = || kept.api(&model.url).with_sight(true);
  let (steps, end) = finish(api(), show(0)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  failure(finish(api(), show(1)).await.1);
  finish(api(), turn("Go on.", Desk::with([]), Some(&session(&steps)))).await;

  let sent = sent(&model);
  let pictures: Vec<_> = sent
    .iter()
    .map(|sent| json!(sent).to_string().matches("data:image").count())
    .collect();
  assert_eq!(pictures, [1, 0, 2, 1, 0]);
  let in_words = "Look.\n(with picture 1)\n\n[There was an image here, image/png, but the model's API refused it. It can be \
                  too large, or one too many. Ask for a smaller one if you need it.]\n\nI see.\n\nAnd now?";
  assert_eq!(sent[1][..], [user(in_words)]);
  assert_eq!(sent[4][0], user(in_words));
}

fn told(text: &str, images: Vec<Image>) -> Part {
  Part {
    text: text.into(),
    images,
    is_earlier: true,
    is_from_app: false,
  }
}

#[tokio::test]
async fn chat_keeps_a_picture_that_the_model_was_only_told_of() {
  let kept = Kept::new();
  let long = "All of it. ".repeat(500);
  let desk = Desk::with([ToolAnswer {
    images: vec![picture()],
    ..ToolAnswer::ok(long.clone())
  }]);
  let answers = [
    chunk(
      json!({"tool_calls": [{"index": 0, "id": "one", "function": {"name": "read_file", "arguments": "{}"}}]}),
      Some("tool_calls"),
    ),
    chunk(json!({"content": "I go on without."}), Some("stop")),
    chunk(json!({"content": "Now I see."}), Some("stop")),
  ];
  let server = picky(400, "maximum context length", long, answers.into()).await;
  let (steps, end) = finish(kept.api(&server.url), turn("Look.", desk.clone(), None)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let go_on = turn("Go on.", desk, Some(&session(&steps)));
  finish(kept.api(&server.url).with_sight(true), go_on).await;
  assert_eq!(server.asked.lock().unwrap().len(), 4);
  let messages = server.messages(3);
  assert!(
    messages[2]["content"]
      .as_str()
      .unwrap()
      .contains("Ask for less at once")
  );
  assert!(messages[3].to_string().contains("data:image/png"), "{messages:#?}");
}

#[tokio::test]
async fn chat_keeps_what_a_tool_gave_if_that_was_not_the_reason() {
  let long = "All of it. ".repeat(500);
  let error = |says: &str| json!({"error": {"message": says}}).to_string();
  let unknown = || refusal(404, &error("This model does not exist."));
  let cases = [
    ("does not exist", vec![unknown(), unknown(), unknown()]),
    ("no money left", vec![refusal(402, &error("No balance."))]),
    ("key", vec![refusal(401, &error("No."))]),
    // OpenRouter can say it in an answer that has begun well.
    (
      "no money left",
      vec![answer(&format!(
        "data: {}\n\n",
        json!({"error": {"code": 402, "message": "No balance."}})
      ))],
    ),
    (
      "no money left",
      vec![refusal(400, &error("No.")), refusal(402, &error("No balance."))],
    ),
    ("502", vec![refusal(400, &error("No.")), refusal(502, "")]),
  ];
  for (reason, refusals) in cases {
    let kept = Kept::new();
    let requests = 1 + refusals.len();
    let script = [Say::call("read_file", json!({"path": "a"}))].into_iter();
    let model = Model::start(script.chain(refusals).chain([Say::text("Gone on.")])).await;
    let desk = Desk::with([ToolAnswer {
      images: vec![picture()],
      ..ToolAnswer::ok(long.clone())
    }]);
    let (steps, end) = finish(kept.api(&model.url).with_sight(true), turn("Look.", desk.clone(), None)).await;
    let End::Failed(error) = end else {
      panic!("{reason}: no failure")
    };
    assert!(error.to_string().contains(reason), "{reason}: {error}");
    assert_eq!(model.asked().len(), requests, "{reason}");

    let go_on = turn("Go on.", desk, Some(&session(&steps)));
    let (_, end) = finish(kept.api_of_next_runner(&model.url).with_sight(true), go_on).await;
    assert!(matches!(end, End::Done), "{reason}: {end:?}");
    let sent = sent(&model);
    assert_eq!(sent[requests][2]["content"], long, "{reason}");
    assert!(sent[requests][3].to_string().contains("data:image/png"), "{reason}");
    assert!(sent[requests][3].to_string().contains("Go on."), "{reason}");
  }
}

#[tokio::test]
async fn chat_leaves_out_an_answer_without_anything_in_it() {
  let kept = Kept::new();
  let model = Model::start([
    answer(&chunk(json!({"reasoning_content": "Hm."}), Some("stop"))),
    Say::text("Yes?"),
  ])
  .await;
  let (steps, end) = finish(kept.api(&model.url), turn("Hello.", Desk::with([]), None)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  finish(
    kept.api(&model.url),
    turn("Are you there?", Desk::with([]), Some(&session(&steps))),
  )
  .await;
  let parts = ["Hello.", "Are you there?"].map(|text| json!({"type": "text", "text": text}));
  assert_eq!(
    model.asked()[1].body["messages"],
    json!([{"role": "user", "content": parts}])
  );
}

#[tokio::test]
async fn chat_shows_pictures_only_to_a_model_that_can_see() {
  let image = |media_type: &str, bytes: &[u8]| Image {
    media_type: media_type.into(),
    bytes: bytes.into(),
  };
  let kept = Kept::new();
  let desk = Desk::with([ToolAnswer {
    images: vec![image("image/webp", b"abc")],
    ..ToolAnswer::ok("logo.webp, 20 x 10")
  }]);
  let model = Model::start([
    Say::call("read_file", json!({"path": "logo.webp"})),
    Say::text("Nice."),
    Say::text("Still nice."),
  ])
  .await;
  let first = Turn {
    images: vec![image("image/png", b"abcd")],
    ..turn("Compare.", desk, None)
  };
  let (steps, end) = finish(kept.api(&model.url).with_sight(true), first).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let id = session(&steps);
  finish(kept.api(&model.url), turn("And now?", Desk::with([]), Some(&id))).await;

  let asked: Vec<_> = model
    .asked()
    .into_iter()
    .map(|asked| asked.body["messages"].clone())
    .collect();
  let part = |text: &str| json!({"type": "text", "text": text});
  let shown = |url: &str| json!({"type": "image_url", "image_url": {"url": url}});
  let compare = json!({"role": "user", "content": [part("Compare."), shown("data:image/png;base64,YWJjZA==")]});
  assert_eq!(asked[0], json!([compare]));
  assert_eq!(asked[1][0], compare);
  assert_eq!(asked[1][2]["content"], "logo.webp, 20 x 10");
  let from_tool = [
    part("What the call `call_1` gave to look at:"),
    shown("data:image/webp;base64,YWJj"),
  ];
  assert_eq!(asked[1][3], json!({"role": "user", "content": from_tool}));

  assert_eq!(asked[2].as_array().unwrap().len(), 5);
  assert_eq!(
    asked[2][0],
    user("Compare.\n\n[There was an image here, image/png, but you cannot look at images.]")
  );
  assert_eq!(
    asked[2][2]["content"],
    "logo.webp, 20 x 10\n\n[There was an image here, image/webp, but you cannot look at images.]"
  );
  assert_eq!(asked[2][4], user("And now?"));
}

#[tokio::test]
async fn chat_counts_no_point_in_a_picture_from_the_same_batch() {
  let call = |index, name: &str, args: Value| {
    json!({
      "index": index, "id": format!("call_{index}"),
      "function": {"name": name, "arguments": args.to_string()}
    })
  };
  let look = json!({"code":"show(win.look({picture:[200,100,100,100]}))"});
  let calls = json!({"tool_calls": [
    call(0, "computer", look.clone()),
    call(1, "call_tool", json!({"name":"read_file", "arguments":{"path":"a"}})),
    call(2, "call_tool", json!({"name":"computer", "arguments":look})),
    call(3, "computer", json!({"code":"win.click([10,10])"}))
  ]});
  let detail = || ToolAnswer {
    images: vec![picture()],
    ..ToolAnswer::ok("Detail")
  };
  let desk = Desk::with([
    detail(),
    ToolAnswer::ok("File"),
    detail(),
    ToolAnswer::failed("Look again."),
  ]);
  let (_, end, _) = play([answer(&chunk(calls, Some("tool_calls"))), Say::text("Done.")], &desk).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(desk.calls().len(), 4);
  assert_eq!(*desk.context_changes.lock().unwrap(), [2, 3]);
}

#[tokio::test]
async fn chat_keeps_the_computer_screenshots_in_the_same_prefix_even_after_resuming() {
  let kept = Kept::new();
  let computer = || Say::call("computer", json!({}));
  let model = Model::start([
    computer(),
    computer(),
    computer(),
    Say::text("Done."),
    Say::text("Still here."),
  ])
  .await;
  let desk = Desk::with([6, 1, 7].map(|count| ToolAnswer {
    images: vec![picture(); count],
    ..ToolAnswer::ok("Window")
  }));
  let api = || kept.api_of_next_runner(&model.url).with_sight(true);
  let (steps, end) = finish(api(), turn("Look.", desk.clone(), None)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(desk.context_changes.lock().unwrap().is_empty());
  let again = turn("Again.", Desk::with([]), Some(&session(&steps)));
  let (_, end) = finish(api(), again).await;
  assert!(matches!(end, End::Done), "{end:?}");

  let requests = sent(&model);
  let counts: Vec<_> = requests
    .iter()
    .map(|r| json!(r).to_string().matches("data:image").count())
    .collect();
  assert_eq!(counts, [0, 6, 7, 14, 14]);
  for pair in requests.windows(2) {
    assert!(pair[1].starts_with(&pair[0]));
  }
}

async fn lists(status: u16, body: &str) -> (String, Arc<Mutex<Vec<(String, String)>>>, AbortOnDropHandle<()>) {
  let asked = Arc::new(Mutex::new(Vec::new()));
  let (log, body) = (asked.clone(), body.to_owned());
  let router = Router::new().fallback(axum::routing::get(move |request: Request| async move {
    let key = request.headers()["authorization"].to_str().unwrap().to_owned();
    log.lock().unwrap().push((request.uri().path().to_owned(), key));
    (StatusCode::from_u16(status).unwrap(), body)
  }));
  let (url, server) = serve(router).await;
  (url, asked, server)
}

#[tokio::test]
async fn helper_model_discovery_never_caches_a_key_echoed_by_the_api() {
  const TOKEN: &str = "SyntheticKey731";
  let models = async |item: Value| {
    let body = json!({"data":[item]}).to_string();
    let (url, _asked, _server) = lists(200, &body).await;
    ChatApi::new("Local", &url, Secret::new(TOKEN)).models().await
  };
  let listed = models(json!({"id":"short", "name":format!("Review {TOKEN}"), "effort":{"supported_levels":["high"]}}))
    .await
    .unwrap();
  assert_eq!(listed[0].id, "short");
  assert_eq!(listed[0].name, "short");
  assert_eq!(listed[0].efforts, ["high"]);
  for item in [
    json!({"id":format!("model-{TOKEN}")}),
    json!({"id":"short", "effort":{"supported_levels":["high", TOKEN]}}),
  ] {
    let error = models(item).await.unwrap_err();
    assert_eq!(error.told().key, "chat_api.unsafe_models");
    assert!(!format!("{error:?}").contains(TOKEN));
  }
}

#[tokio::test]
async fn chat_lists_the_models_of_the_api() {
  let models = async |status, body: &str| {
    let (url, asked, _server) = lists(status, body).await;
    for end in ["", "/", "/models", "/chat/completions", "/chat/completions/"] {
      let api = agent(&format!("{url}/v1{end}"), &Desk::with([])).chat;
      let _ = api.with_sight(true).models().await;
      let asked = asked.lock().unwrap().pop().unwrap();
      assert_eq!(asked, ("/v1/models".into(), format!("Bearer {KEY}")), "{end}");
    }
    let api = agent(&format!("{url}/v1"), &Desk::with([])).chat;
    api.with_sight(true).models().await
  };
  let listed = models(200, MODELS).await.unwrap();
  let names: Vec<_> = listed.iter().map(|model| (&*model.id, &*model.name)).collect();
  assert_eq!(
    names,
    [
      ("deepseek-flash", "DeepSeek-V4.1-Flash"),
      ("deepseek-v4-pro", "DeepSeek-V4-Pro")
    ]
  );
  assert_eq!(
    [&listed[0], &listed[1]].map(|model| model.sees_pictures),
    [Some(true), Some(false)]
  );
  for model in &listed {
    assert_eq!(model.efforts, ["low", "high", "max"]);
    assert_eq!(model.context_window, Some(1_048_576));
  }

  let others = json!({"data": [
    {"id": "small", "object": "model", "created": 1, "owned_by": "me"},
    {"id": "a/large", "name": "Large", "context_length": 200000, "effort": null, "description": "Its <"},
    {"object": "model"}, 5,
  ]});
  let others = others.to_string().replace('<', r"\ud83d");
  let listed = models(200, &others).await.unwrap();
  let listed: Vec<_> = listed
    .iter()
    .map(|model| (&*model.id, &*model.name, model.context_window))
    .collect();
  assert_eq!(listed, [("small", "small", None), ("a/large", "Large", Some(200_000))]);

  for (status, body) in [
    (404, "{}"),
    (405, ""),
    (200, "<html></html>"),
    (200, "[]"),
    (200, "{\"data\": 5}"),
  ] {
    assert_eq!(models(status, body).await.unwrap(), [], "{status} {body}");
  }
  assert!(matches!(models(401, "{}").await, Err(AgentError::KeyRefused { .. })));
  let error = models(
    403,
    &json!({"error": {"message": format!("Not with {KEY}.")}}).to_string(),
  )
  .await;
  let error = error.unwrap_err();
  assert_eq!(
    error.to_string(),
    "DeepSeek refused the request (403 Forbidden): Not with <key>."
  );
  assert!(!format!("{error:?}").contains(KEY), "{error:?}");
}

#[tokio::test]
async fn chat_checks_the_key_without_asking_a_model() {
  let standing = async |status, body: &str| {
    let (url, asked, _server) = lists(status, body).await;
    let standing = agent(&url, &Desk::with([])).chat.standing().await;
    let asked = asked.lock().unwrap();
    assert!(
      asked
        .iter()
        .all(|asked| *asked == ("/models".into(), format!("Bearer {KEY}"))),
      "{asked:?}"
    );
    standing
  };
  assert_eq!(standing(200, MODELS).await.unwrap(), Standing::default());
  assert_eq!(standing(404, "").await.unwrap(), Standing::default());
  let refused = standing(401, &json!({"error": {"message": KEY}}).to_string()).await;
  assert!(matches!(refused, Err(AgentError::KeyRefused { provider }) if provider == "DeepSeek"));
  assert!(matches!(
    standing(402, "{}").await,
    Err(AgentError::OutOfMoney { agent }) if agent == "DeepSeek"
  ));
  assert!(matches!(standing(503, "").await, Err(AgentError::Failed(_))));

  let gone = agent(&Nobody::new().url, &Desk::with([])).chat.standing().await;
  assert!(gone.unwrap_err().to_string().contains("cannot be reached"));
}

/// Gemini says of a limit that ends what OpenAI says of an empty account.
#[tokio::test]
async fn chat_tells_an_account_without_money_from_one_that_has_to_wait() {
  let quota = "You exceeded your current quota, please check your plan and billing details.";
  let error = |error: Value| json!({"error": error}).to_string();
  let openai = json!({"message": quota, "type": "insufficient_quota", "param": null, "code": "insufficient_quota"});
  let long = json!({"message": "x".repeat(2000), "type": "insufficient_quota"});
  let without_money = [
    refusal(
      402,
      &error(json!({"message": "Insufficient Balance", "type": "unknown_error"})),
    ),
    refusal(402, "<html><h1>402 Payment Required</h1></html>"),
    refusal(402, ""),
    refusal(429, &error(openai.clone())),
    refusal(429, &error(json!({"message": quota, "code": "insufficient_quota"}))),
    refusal(429, &error(long)),
    refusal(429, &openai.to_string()),
    refusal(429, &error(json!("insufficient_quota"))),
    refusal(500, &error(openai.clone())),
    refusal(503, &error(openai.clone())),
    // OpenRouter can say it in an answer that has begun well.
    answer(&format!(
      "data: {}\n\n",
      error(json!({"code": 402, "message": "Insufficient credits"}))
    )),
    answer(&format!("data: {}\n\n", error(openai.clone()))),
  ];
  for (number, says) in without_money.into_iter().enumerate() {
    let (_, end, asked) = play(vec![says; 9], &Desk::with([])).await;
    out_of_money(&end);
    assert_eq!(asked.len(), 1, "number {number}");
  }
  let (url, asked, _server) = lists(429, &error(openai)).await;
  let chat = agent(&url, &Desk::with([])).chat;
  assert!(matches!(chat.standing().await, Err(AgentError::OutOfMoney { .. })));
  assert!(matches!(chat.models().await, Err(AgentError::OutOfMoney { .. })));
  assert_eq!(asked.lock().unwrap().len(), 2);

  let gemini = json!({"code": 429, "message": quota, "status": "RESOURCE_EXHAUSTED"});
  for says in [
    error(gemini.clone()),
    // Gemini sends a list to those who speak OpenAI's language.
    json!([{"error": gemini}]).to_string(),
    error(json!({"message": "Rate limit reached", "type": "requests", "code": "rate_limit_exceeded"})),
    error(json!({"message": "This is not insufficient_quota."})),
    error(json!({"code": 402})),
    error(Value::Null),
    "<html><h1>429 Too Many Requests</h1> insufficient_quota</html>".into(),
    "null".into(),
    "[]".into(),
    String::new(),
  ] {
    let (_, end, asked) = play(vec![refusal(429, &says); 9], &Desk::with([])).await;
    assert_eq!(at_limit(end), None, "{says}");
    assert_eq!(asked.len(), 4, "{says}");
  }
}

#[tokio::test]
async fn chat_says_when_an_account_at_its_limit_is_back() {
  let limited = |name: &'static str, value: &str| Say::Raw {
    status: 429,
    headers: vec![(name, value.into())],
    pieces: vec![b"{}".to_vec()],
  };
  let begun = SystemTime::now();
  let (_, end, asked) = play(vec![limited("retry-after", "3600"); 9], &Desk::with([])).await;
  let hour = Duration::from_secs(3600);
  let until = at_limit(end).unwrap();
  assert!(until >= begun + hour && until <= SystemTime::now() + hour, "{until:?}");
  assert_eq!(asked.len(), 1);

  let until = SystemTime::now() + 2 * hour;
  let until = until.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis();
  let (_, end, _) = play([limited("x-ratelimit-reset", &until.to_string())], &Desk::with([])).await;
  let back = at_limit(end).unwrap().duration_since(SystemTime::UNIX_EPOCH).unwrap();
  assert_eq!(back.as_millis(), until);

  let begun = Instant::now();
  let (_, end, asked) = play([limited("retry-after", "0.3"), Say::text("Here.")], &Desk::with([])).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(asked.len(), 2);
  assert!(begun.elapsed() >= Duration::from_millis(250));
}

#[tokio::test]
async fn chat_says_when_the_conversation_is_too_long() {
  let error = |error: Value| json!({"error": error}).to_string();
  let deepseek = error(json!({"code": "invalid_request_error", "message":
    "This model's maximum context length is 1048576 tokens. However, you requested 1050000 tokens."}));
  let cases = [
    refusal(400, &deepseek),
    refusal(
      400,
      &error(json!({"code": "context_length_exceeded", "message": "Too much."})),
    ),
    refusal(
      400,
      &error(json!({"type": "exceed_context_size_error", "message": "No.", "code": 400})),
    ),
    refusal(
      400,
      &error(json!({"code": 400, "metadata": {"error_type": "context_length_exceeded"}})),
    ),
    refusal(
      400,
      &error(json!(
        "This model's maximum prompt length is 131072 but the request contains 144310 tokens."
      )),
    ),
    refusal(
      400,
      &error(json!({"message": "prompt is too long: 209183 tokens > 200000 maximum"})),
    ),
    refusal(
      400,
      &error(json!({"message": "The input token count (1196265) exceeds the maximum number of tokens allowed."})),
    ),
    refusal(413, "<html></html>"),
    refusal(200, &deepseek),
    answer(&format!("data: {deepseek}\n\n")),
  ];
  for case in cases {
    let (_, end, asked) = play([case.clone()], &Desk::with([])).await;
    assert_eq!(
      failure(end),
      "The conversation has become too long for this model of DeepSeek. Say less at once, begin a new chat, or go on \
       with a model that holds more.",
      "{case:?}"
    );
    assert_eq!(asked.len(), 1);
  }
}

#[tokio::test]
async fn chat_passes_the_effort_on() {
  let model = Model::start([Say::text("Yes."), Say::text("Yes.")]).await;
  for effort in [Some("low"), None] {
    let turn = Turn {
      effort: effort.map(Into::into),
      ..turn("Think.", Desk::with([]), None)
    };
    finish(agent(&model.url, &Desk::with([])).chat, turn).await;
  }
  let asked = model.asked();
  assert_eq!(asked[0].body["reasoning_effort"], "low");
  assert_eq!(asked[1].body.get("reasoning_effort"), None);
}

#[tokio::test]
async fn chat_saves_neither_the_key_nor_the_instructions() {
  let kept = Kept::new();
  let error = json!({"error": {"message": format!("Your api key: {KEY} is invalid.")}}).to_string();
  let model = Model::start([
    Say::call("read_file", json!({"path": "a"})),
    answer(&format!("{}data: {error}\n\n", chunk(json!({"content": "Half"}), None))),
  ])
  .await;
  let turn = Turn {
    instructions: "These are the rules.".into(),
    ..turn("Fix it.", Desk::with([]), None)
  };
  let (_, end) = finish(kept.api(&model.url), turn).await;
  assert!(failure(end).contains("<key>"));
  // The database writes in order, so what the turn has handed in is saved after this.
  kept.store.write(|_| Ok(())).await.unwrap();
  let mut saved = Vec::new();
  for file in std::fs::read_dir(kept.folder.path()).unwrap() {
    saved.extend(std::fs::read(file.unwrap().path()).unwrap());
  }
  let saved = String::from_utf8_lossy(&saved);
  assert!(saved.contains("Fix it.") && saved.contains("Half"));
  assert!(!saved.contains(&KEY[..8]) && !saved.contains("These are the rules."));
}

#[tokio::test]
#[ignore = "needs DEEPSEEK_API_KEY and costs a little"]
async fn live_deepseek() {
  let key = std::env::var("DEEPSEEK_API_KEY").expect("DEEPSEEK_API_KEY");
  let desk = Desk::with([
    ToolAnswer::ok("Now read `second.txt`."),
    ToolAnswer::ok("The word is walrus."),
  ]);
  let kept = Kept::new();
  let live = async |prompt: &str, session: Option<&str>| {
    let api =
      ChatApi::new("DeepSeek", "https://api.deepseek.com", Secret::new(key.clone())).with_sessions(kept.store.clone());
    let turn = Turn {
      model: None,
      ..turn(prompt, desk.clone(), session)
    };
    let mut events = start(Arc::new(api), turn, CancellationToken::new());
    let mut steps = Vec::new();
    loop {
      match timeout(Duration::from_secs(300), events.recv()).await.unwrap().unwrap() {
        Event::Step(step) => steps.push(step),
        Event::Took(message) => panic!("{message} was given to nobody"),
        Event::End(End::Done) => return steps,
        Event::End(end) => panic!("{end:?}"),
      }
    }
  };
  let steps = live(
    "Read `first.txt` with your tool and do what it says. Then tell me the word.",
    None,
  )
  .await;
  assert!(text(&steps).to_lowercase().contains("walrus"), "{steps:?}");
  let paths: Vec<_> = desk
    .calls()
    .into_iter()
    .map(|(_, call)| call.arguments["path"].clone())
    .collect();
  assert_eq!(paths, ["first.txt", "second.txt"]);
  assert!(matches!(steps.last(), Some(Step::Usage(usage)) if usage.input > 0 && usage.output > 0));

  let steps = live("Say the word once more, without a tool.", Some(&session(&steps))).await;
  assert!(text(&steps).to_lowercase().contains("walrus"), "{steps:?}");

  let api = ChatApi::new("DeepSeek", "https://api.deepseek.com", Secret::new(key.clone()));
  assert_eq!(api.standing().await.unwrap(), Standing::default());
  assert!(
    api
      .models()
      .await
      .unwrap()
      .iter()
      .all(|model| !model.efforts.is_empty())
  );
  let wrong = ChatApi::new("DeepSeek", "https://api.deepseek.com", Secret::new(KEY));
  assert!(matches!(wrong.standing().await, Err(AgentError::KeyRefused { .. })));
}

#[tokio::test]
async fn chat_runs_several_tasks_of_one_step_at_the_same_time_and_nothing_else() {
  let task = |tool: &str, task: &str| Say::call(tool, json!({"task": task}));
  let step = Say::AtOnce(vec![
    task("edit_file", "a"),
    task("delegate", "b"),
    task("delegate", "c"),
    task("edit_file", "d"),
    task("edit_file", "e"),
  ]);
  let model = Model::start([step, Say::text("Done.")]).await;
  let meeting = Arc::new(Meeting::new());
  let agent = api("DeepSeek", &model.url, Secret::new(KEY), meeting.clone());
  let (steps, end) = run_to_end(agent, Some("some-model")).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let calls = meeting.calls();
  assert_eq!(calls[..2], ["edit_file a begins", "edit_file a ends"]);
  assert_eq!(calls[2..4], ["delegate b begins", "delegate c begins"]);
  let expected = [
    "edit_file d begins",
    "edit_file d ends",
    "edit_file e begins",
    "edit_file e ends",
  ];
  assert_eq!(calls[6..], expected);

  let answers = steps.iter().filter_map(|step| match step {
    Step::ToolResult { id, answer } => Some((id.clone(), answer.text.clone())),
    _ => None,
  });
  let answers: BTreeMap<_, _> = answers.collect();
  let asked = &model.asked()[1].body["messages"];
  let told = asked
    .as_array()
    .unwrap()
    .iter()
    .filter(|message| message["role"] == "tool");
  let told = told.map(|message| {
    let text = |field: &str| message[field].as_str().unwrap().to_owned();
    (text("tool_call_id"), text("content"))
  });
  assert_eq!(told.collect::<BTreeMap<_, _>>(), answers);
  let expected = [
    "edit_file a is done",
    "delegate b is done",
    "delegate c is done",
    "edit_file d is done",
    "edit_file e is done",
  ];
  assert!(answers.values().eq(expected));
}

#[tokio::test]
async fn chat_keeps_messages_of_the_person_apart_unless_the_server_takes_no_parts() {
  let person = |text: &str| Part {
    is_earlier: false,
    ..told(text, Vec::new())
  };
  let no_parts = refusal(
    400,
    r#"{"error": {"message": "invalid type: sequence, expected a string"}}"#,
  );
  let parts = json!([{"type": "text", "text": "Alpha."}, {"type": "text", "text": "Beta."}]);
  let one = json!("Alpha.\n\nBeta.");
  for (answers, expected) in [
    (vec![Say::text("Both.")], vec![parts.clone()]),
    (vec![no_parts, Say::text("Both.")], vec![parts, one]),
  ] {
    let model = Model::start(answers).await;
    let turn = Turn {
      parts: vec![person("Alpha."), person("Beta.")],
      ..turn("Alpha.\n\nBeta.", Desk::with([]), None)
    };
    let (_, end) = finish(Kept::new().api(&model.url), turn).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let sent = sent(&model);
    let last: Vec<_> = sent
      .iter()
      .map(|sent| sent.last().unwrap()["content"].clone())
      .collect();
    assert_eq!(last, expected);
  }
}
