//! Our own loop against a scripted model: the steps of a turn, and what the model is sent.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::support::model::{Model, Say, serve};
use axum::Router;
use axum::body::Body;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect};
use futures_util::future::BoxFuture;
use futures_util::stream::{self, StreamExt};
use serde_json::{Value, json};
use simpleharness_core::agent::{AgentError, ChatApi, Turn, start};
use simpleharness_core::event::{End, Event, Step, Usage};
use simpleharness_core::secret::Secret;
use simpleharness_core::tools::log::Record;
use simpleharness_core::tools::{EditFile, ReadFile, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;

/// By hand after the documentation, until somebody with a key records real ones.
const TOOLS: &str = include_str!("recordings/chat-deepseek-tools.txt");
const ANSWER: &str = include_str!("recordings/chat-deepseek-answer.txt");
const KEY: &str = "sk-0123456789abcdef";

/// Answers each call with the next of its answers, and with "ok" when there is none left. Arguments that are not an
/// object are refused, as the real tools do.
#[derive(Default)]
struct Desk {
  answers: Mutex<VecDeque<ToolAnswer>>,
  calls: Mutex<Vec<(String, ToolCall)>>,
  busy: Mutex<bool>,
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

/// An API with the tools its turns will have.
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
      Event::End(end) => return (steps, end),
    }
  }
}

/// A turn against this script, with what the model was sent.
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

/// One line of an answer.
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
    End::Failed(AgentError::Failed(sentence)) => sentence,
    end => panic!("no failure with a sentence: {end:?}"),
  }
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
    Step::Text("I read ".into()),
    Step::Text("both files.".into()),
    Step::ToolCall(a.clone()),
    result("call_a", ToolAnswer::ok("fn a() {}")),
    Step::ToolCall(b.clone()),
    result("call_b", ToolAnswer::failed("There is no `ü.txt`.")),
    Step::ToolCall(c.clone()),
    result("call_2", ToolAnswer::ok("b")),
    Step::Text("Grüße: ".into()),
    Step::Text("文件 🦀 is".into()),
    Step::Text(" fixed.".into()),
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
  // Each request has all of the one before it, and the thinking where there was some.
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

  // After the first piece of a call, which has no arguments yet, then inside its arguments, between two lines and in one.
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
    assert_eq!(steps, [Step::Text("I read ".into()), Step::Text("both files.".into())]);
    assert_eq!(asked.len(), 1);
  }

  // While the model had not begun.
  let (_, end, _) = play([answer(": keep-alive\n\n: keep-alive\n\n")], &Desk::with([])).await;
  assert!(failure(end).contains("broke off"));

  // The connection itself is gone, once the first piece has arrived.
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
  // The usage comes in a chunk without a choice, and nothing is said about a cache.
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
  assert_eq!(steps, [Step::Text("Done.".into()), Step::Usage(usage)]);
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
  // What was wrong and where, and then what the tools say.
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
  // Both went through the tools, so both are in their log.
  let calls = [
    call("call_x", json!("{\"path\": \"a")),
    call("call_2", json!({"path": "a"})),
  ];
  assert_eq!(desk.calls(), calls.map(|call| ("DeepSeek".to_owned(), call)));
}

/// The same with the real tools: they refuse the call and put it into their log as it came.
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

  // A call that was cut off is not run, and what was used is still told.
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
  assert!(matches!(steps.last(), Some(Step::Usage(usage)) if usage.output == 40));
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
  assert_eq!(asked.len(), 4);
  assert!(asked.iter().all(|body| *body == asked[0]));

  for (status, expected) in [(429, "asked too often"), (500, "a fault"), (503, "overloaded")] {
    let busy = refusal(status, r#"{"error": {"message": "Slow down."}}"#);
    let (_, end, asked) = play(vec![busy; 9], &Desk::with([])).await;
    let sentence = failure(end);
    assert!(
      sentence.contains(expected) && sentence.ends_with("Slow down."),
      "{sentence}"
    );
    assert_eq!(asked.len(), 4);
  }
}

#[tokio::test]
async fn chat_waits_longer_before_each_repetition() {
  let first = Duration::from_millis(20);
  for (status, times) in [(StatusCode::SERVICE_UNAVAILABLE, 1), (StatusCode::TOO_MANY_REQUESTS, 5)] {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let router = Router::new().fallback(move || {
      log.lock().unwrap().push(Instant::now());
      async move { status }
    });
    let (url, _server) = serve(router).await;
    let agent = agent(&url, &Desk::with([])).with_first_wait(first);
    run_to_end(agent, Some("some-model")).await;
    let waits: Vec<_> = asked.lock().unwrap().windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert_eq!(waits.len(), 3);
    for (wait, factor) in waits.iter().zip([1, 2, 4]) {
      assert!(*wait >= first * times * factor, "{status}: {waits:?}");
    }
  }
}

#[tokio::test]
async fn chat_stops_while_it_waits_to_repeat() {
  let model = Model::start([refusal(503, "")]).await;
  let stop = CancellationToken::new();
  let agent = agent(&model.url, &Desk::with([])).with_first_wait(Duration::from_secs(3600));
  let mut events = begin(agent, Some("some-model"), &stop);
  let deadline = Instant::now() + Duration::from_secs(20);
  while model.asked().is_empty() {
    assert!(Instant::now() < deadline, "it never asked");
    sleep(Duration::from_millis(5)).await;
  }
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
  assert!(failure(end).contains("balance"));
  assert_eq!(asked.len(), 1);

  // What comes along at the end when a key is copied or set carelessly does not matter.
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

  // Inside it does: the server would take a part of it for the key, and might repeat that.
  for between in [" ", "\t", "\n", "é"] {
    let model = Model::start([]).await;
    let key = Secret::new(format!("{KEY}{between}{KEY}"));
    let (_, end) = run_to_end(api("DeepSeek", &model.url, key, desk.clone()), Some("some-model")).await;
    let sentence = failure(end);
    assert!(sentence.contains("key") && !sentence.contains(KEY), "{sentence}");
    assert!(model.asked().is_empty());
  }
}

#[tokio::test]
async fn chat_never_repeats_the_key() {
  let error = json!({"error": {"message": format!("Your api key: {KEY} is invalid.")}}).to_string();
  // Where a long message is cut, half a key must not be left.
  let long = json!({"error": format!("{}{KEY}", "x".repeat(540))}).to_string();
  let script = [
    refusal(400, &error),
    refusal(400, &long),
    refusal(200, &error),
    refusal(401, &error),
    refusal(402, &error),
    refusal(422, &error),
    answer(&format!("data: {error}\n\n")),
    answer(&format!("data: \"{KEY}\"\n\n")),
    answer(&chunk(json!({}), Some(KEY))),
  ];
  for say in script {
    // `set DEEPSEEK_API_KEY=sk-1 && ...` leaves a space at the end, which the server does not count.
    for key in [KEY.to_owned(), format!("{KEY} "), format!("{KEY}\t")] {
      let model = Model::start([say.clone()]).await;
      let agent = api("DeepSeek", &model.url, Secret::new(key), Desk::with([]));
      let (steps, end) = run_to_end(agent, Some("some-model")).await;
      let End::Failed(error) = end else {
        panic!("no failure after {say:?}")
      };
      let said = format!("{steps:?} {error} {error:?}");
      assert!(!said.contains(&KEY[..8]), "{said}");
    }
  }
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
async fn chat_stops_after_fifty_requests() {
  let desk = Desk::with([]);
  let script = vec![Say::call("read_file", json!({"path": "a"})); 60];
  let (steps, end, asked) = play(script, &desk).await;
  assert!(failure(end).contains("50 requests"));
  assert_eq!(asked.len(), 50);
  assert_eq!(
    desk.calls().len(),
    49,
    "nobody would have read the answer to the last call"
  );
  assert!(matches!(steps.last(), Some(Step::Usage(usage)) if usage.input == 500));
}

#[tokio::test]
async fn chat_fails_without_a_model_or_a_server() {
  let model = Model::start([]).await;
  let (_, end) = run_to_end(agent(&model.url, &Desk::with([])), None).await;
  assert_eq!(failure(end), "DeepSeek has no default model. Choose one.");
  assert!(model.asked().is_empty());

  let url = model.url.clone();
  drop(model);
  // The port was ours a moment ago, and now nobody listens there.
  let (_, end) = run_to_end(agent(&url, &Desk::with([])), Some("some-model")).await;
  let sentence = failure(end);
  assert!(
    sentence.starts_with(&format!("DeepSeek cannot be reached at {url}: ")),
    "{sentence}"
  );
}

/// The rules for the thinking are only seen with the real API: it refuses the second request if they are broken.
#[tokio::test]
#[ignore = "needs DEEPSEEK_API_KEY and costs a little"]
async fn live_deepseek() {
  let key = std::env::var("DEEPSEEK_API_KEY").expect("DEEPSEEK_API_KEY");
  let desk = Desk::with([
    ToolAnswer::ok("Now read `second.txt`."),
    ToolAnswer::ok("The word is walrus."),
  ]);
  let agent = api("DeepSeek", "https://api.deepseek.com", Secret::new(key), desk.clone());
  let turn = Turn {
    tools: agent.tools,
    ..crate::support::turn(
      "Read `first.txt` with your tool and do what it says. Then tell me the word.",
      Path::new(""),
    )
  };
  let mut events = start(Arc::new(agent.chat), turn, CancellationToken::new());
  let mut steps = Vec::new();
  let end = loop {
    match timeout(Duration::from_secs(300), events.recv()).await.unwrap().unwrap() {
      Event::Step(step) => steps.push(step),
      Event::End(end) => break end,
    }
  };
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(text(&steps).to_lowercase().contains("walrus"), "{steps:?}");
  let paths: Vec<_> = desk
    .calls()
    .into_iter()
    .map(|(_, call)| call.arguments["path"].clone())
    .collect();
  assert_eq!(paths, ["first.txt", "second.txt"]);
  assert!(matches!(steps.last(), Some(Step::Usage(usage)) if usage.input > 0 && usage.output > 0));
}
