#![expect(dead_code, reason = "the tests of what is saved need the rest")]

use simpleharness_core::event::SumsUp;

use super::*;

pub const SUMMARY: &str = "The user wants the rows fixed. `src/rows.rs` was read. Next: `src/last.rs`.";
pub const MODEL: &str = "some-model";
pub const WISH: &str = "Find out why the last row is lost. Never touch `ferries.lock`.";

pub struct Small {
  pub url: String,
  asked: Arc<Mutex<Vec<Asked>>>,
  _server: AbortOnDropHandle<()>,
}

#[derive(Clone)]
pub struct Asked {
  pub body: Value,
  tokens: u64,
  is_refused: bool,
}

impl Asked {
  fn is_question(&self) -> bool {
    self.body.get("tools").is_none()
  }

  fn messages(&self) -> Vec<Value> {
    let messages = self.body["messages"].as_array().unwrap().clone();
    accepted(&messages);
    messages
  }

  pub fn text(&self) -> String {
    self.body["messages"].to_string()
  }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Counts {
  Tokens,
  Zeros,
  Nothing,
}

pub struct Size {
  pub tokens: u64,
  bytes_of_a_token: u64,
  is_listed: bool,
  counts: Counts,
}

pub const LISTED: Size = Size {
  tokens: 8_000,
  bytes_of_a_token: 4,
  is_listed: true,
  counts: Counts::Tokens,
};
const UNKNOWN: Size = Size {
  is_listed: false,
  ..LISTED
};

#[derive(Clone)]
pub enum Says {
  Piece(Value, Option<&'static str>),
  Refuses(u16, &'static str),
  Holds(Value),
}

pub fn said(text: &str) -> Says {
  Says::Piece(json!({"content": text}), Some("stop"))
}

pub fn reads(path: &str) -> Says {
  reads_all(&[path])
}

/// The server counts its calls anew with every answer.
fn reads_all(paths: &[&str]) -> Says {
  let calls = paths.iter().enumerate().map(|(index, path)| {
    let function = json!({"name": "read_file", "arguments": json!({"path": path}).to_string()});
    json!({"index": index, "id": format!("call_{index}"), "function": function})
  });
  let thought = format!("I have to see {}.", paths.join(" and "));
  let delta = json!({"reasoning_content": thought, "tool_calls": calls.collect::<Vec<_>>()});
  Says::Piece(delta, Some("tool_calls"))
}

impl Small {
  pub async fn start(size: Size, answers: impl IntoIterator<Item = Says>) -> Self {
    let answers = Arc::new(Mutex::new(answers.into_iter().collect::<VecDeque<_>>()));
    let asked = Arc::new(Mutex::new(Vec::<Asked>::new()));
    let log = asked.clone();
    let Size {
      tokens: window,
      bytes_of_a_token,
      is_listed,
      counts,
    } = size;
    let router = Router::new().fallback(move |request: Request| async move {
      if request.uri().path().ends_with("/models") {
        let listed = is_listed.then(|| json!({"id": MODEL, "context_length": window}));
        return json!({"data": listed.into_iter().collect::<Vec<_>>()})
          .to_string()
          .into_response();
      }
      let body = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap();
      let body: Value = serde_json::from_slice(&body).unwrap();
      let count = |sent: &Value| sent.to_string().len() as u64 / bytes_of_a_token;
      let tokens = count(&body["messages"]) + count(&body["tools"]);
      let is_refused = tokens > window;
      log.lock().unwrap().push(Asked {
        body,
        tokens,
        is_refused,
      });
      if is_refused {
        let why = format!("This model's maximum context length is {window} tokens. You requested {tokens}.");
        let error = json!({"error": {"message": why}}).to_string();
        return (StatusCode::BAD_REQUEST, error).into_response();
      }
      let says = answers.lock().unwrap().pop_front().expect("one more answer");
      let (delta, finish) = match says {
        Says::Piece(delta, finish) => (delta, finish),
        Says::Refuses(status, body) => return (StatusCode::from_u16(status).unwrap(), body).into_response(),
        Says::Holds(delta) => return endless(chunk(delta, None), ": keep-alive\n\n".into()).into_response(),
      };
      let usage = match counts {
        Counts::Tokens => Some((tokens, count(&delta))),
        Counts::Zeros => Some((0, 0)),
        Counts::Nothing => None,
      };
      let usage = usage.map(|(sent, back)| json!({"prompt_tokens": sent, "completion_tokens": back}));
      let choice = json!({"index": 0, "delta": delta, "finish_reason": finish});
      format!("data: {}\n\n", json!({"choices": [choice], "usage": usage})).into_response()
    });
    let (url, server) = serve(router).await;
    Self {
      url,
      asked,
      _server: server,
    }
  }

  pub fn asked(&self) -> Vec<Asked> {
    self.asked.lock().unwrap().clone()
  }

  pub fn questions(&self) -> Vec<String> {
    let asked = self.asked().into_iter().filter(Asked::is_question);
    asked.map(|asked| asked.text()).collect()
  }
}

fn file(name: &str, bytes: usize) -> ToolAnswer {
  let line = format!("{name} has one more line of code.\n");
  let text = line.repeat(bytes.div_ceil(line.len()));
  ToolAnswer::ok(format!("{name} begins.\n{text}{name} ends."))
}

fn sums_up(steps: &[Step]) -> Vec<SumsUp> {
  let sums_up = steps.iter().filter_map(|step| match step {
    Step::SumsUp(how) => Some(*how),
    _ => None,
  });
  sums_up.collect()
}

async fn said_before(kept: &Kept, small: &Small, prompts: &[&str]) -> String {
  let mut id = None;
  for prompt in prompts {
    let (steps, end) = finish(kept.api(&small.url), turn(prompt, Desk::with([]), id.as_deref())).await;
    assert!(matches!(end, End::Done), "{end:?}");
    id = Some(session(&steps));
  }
  id.unwrap()
}

pub fn long(what: &str, bytes: usize) -> String {
  format!("{what} {}", "So it is. ".repeat(bytes / 10))
}

#[tokio::test]
async fn chat_sums_up_the_older_part_before_the_context_is_full() {
  let small = Small::start(
    LISTED,
    [
      reads("src/a.rs"),
      reads("src/b.rs"),
      reads("src/c.rs"),
      reads("src/d.rs"),
      said(SUMMARY),
      said("It is fixed."),
    ],
  )
  .await;
  let files = ["a", "b", "c", "d"].map(|name| file(name, 6_200));
  let turn = Turn {
    instructions: "It is Monday.".into(),
    effort: Some("high".into()),
    ..turn(WISH, Desk::with(files.clone()), None)
  };
  let (steps, end) = finish(agent(&small.url, &Desk::with([])).chat, turn).await;
  assert!(matches!(end, End::Done), "{end:?}");

  let asked = small.asked();
  assert_eq!(asked.len(), 6);
  let question = &asked[4];
  assert!(question.is_question() && !asked[5].is_question());
  assert_eq!(question.body["model"], "some-model");
  assert_eq!(question.body["reasoning_effort"], "high");
  let [told] = &question.messages()[..] else {
    panic!("{:?}", question.body)
  };
  let told = told["content"].as_str().unwrap();
  let older = [
    WISH,
    "I have to see src/a.rs.",
    " You called read_file]\n{\"path\":\"src/b.rs\"}",
    &files[0].text,
    &files[2].text,
  ];
  for part in older {
    assert!(told.contains(part), "{part}: {told}");
  }
  assert!(!told.contains("d begins.") && !told.contains("It is Monday."), "{told}");

  let after = asked[5].messages();
  assert_eq!(after.len(), 4, "{after:#?}");
  assert_eq!(after[0]["content"], "It is Monday.");
  let summary = after[1]["content"].as_str().unwrap();
  assert_eq!(after[1]["role"], "user");
  assert!(summary.contains(SUMMARY) && summary.contains(WISH), "{summary}");
  assert_eq!(after[2]["reasoning_content"], "I have to see src/d.rs.");
  assert_eq!(after[3]["content"], files[3].text.as_str());

  assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::Done]);
  assert_eq!(text(&steps), "It is fixed.");
  let begins = steps
    .iter()
    .position(|step| *step == Step::SumsUp(SumsUp::Begun))
    .unwrap();
  assert!(matches!(&steps[begins - 1], Step::ToolResult { answer, .. } if *answer == files[3]));
  let context: Vec<_> = steps
    .iter()
    .filter_map(|step| match step {
      Step::Context(tokens) => Some(*tokens),
      _ => None,
    })
    .collect();
  assert_eq!(context.len(), 5, "the summary is not the conversation");
  assert!(context[4] < context[3] / 2, "{context:?}");
  let Some(Step::Usage(usage)) = steps.last() else {
    panic!("{steps:?}")
  };
  assert_eq!(usage.input, asked.iter().map(|asked| asked.tokens).sum::<u64>());
  assert_eq!(usage.context_window, Some(8_000));
}

#[tokio::test]
async fn chat_sums_up_twice_in_one_long_turn() {
  let paths: Vec<_> = (0..9).map(|number| format!("src/{number}.rs")).collect();
  let mut answers: Vec<_> = paths.iter().map(|path| reads(path)).collect();
  answers.insert(4, said("FIRST SUMMARY"));
  answers.insert(8, said("SECOND SUMMARY"));
  answers.push(said("All are read."));
  let small = Small::start(LISTED, answers).await;
  let files = paths.iter().map(|path| file(path, 6_200));
  let api = agent(&small.url, &Desk::with([])).chat;
  let (steps, end) = finish(api, turn(WISH, Desk::with(files), None)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(text(&steps), "All are read.");

  let asked = small.asked();
  let questions = small.questions();
  assert_eq!(questions.len(), 2);
  assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::Done].repeat(2));
  let ids = steps.iter().filter_map(|step| match step {
    Step::ToolCall(call) => Some(&call.id),
    _ => None,
  });
  assert_eq!(ids.collect::<HashSet<_>>().len(), paths.len(), "{steps:?}");
  assert!(asked.iter().all(|asked| !asked.is_refused && asked.tokens <= 6_600));
  assert!(
    asked
      .windows(2)
      .all(|two| !two[0].is_question() || !two[1].is_question())
  );
  assert!(questions[1].contains(" Your summary of what came before]\\nFIRST SUMMARY"));
  assert!(questions[1].contains(WISH) && !questions[1].contains("src/0.rs begins."));
  let last = asked.last().unwrap();
  assert!(last.text().contains(WISH) && !last.text().contains("FIRST SUMMARY"));
  asked.iter().for_each(|asked| _ = asked.messages());
}

#[tokio::test]
async fn chat_does_not_need_to_be_told_how_much_a_model_holds() {
  let small = Small::start(
    UNKNOWN,
    [
      reads("src/a.rs"),
      reads("src/b.rs"),
      reads("src/c.rs"),
      said(SUMMARY),
      said("It is fixed."),
    ],
  )
  .await;
  let files = ["a", "b", "c"].map(|name| file(name, 11_000));
  let (steps, end) = finish(
    agent(&small.url, &Desk::with([])).chat,
    turn(WISH, Desk::with(files.clone()), None),
  )
  .await;
  assert!(matches!(end, End::Done), "{end:?}");
  let asked = small.asked();
  let refused: Vec<_> = asked.iter().map(|asked| asked.is_refused).collect();
  assert_eq!(refused, [false, false, false, true, false, false]);
  assert!(asked[4].is_question());
  let last = asked[5].messages();
  assert!(last[0]["content"].as_str().unwrap().contains(SUMMARY));
  assert_eq!(last.last().unwrap()["content"], files[2].text.as_str());
  assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::Done]);
}

#[tokio::test]
async fn chat_ends_if_nothing_makes_it_short_enough() {
  let too_long = "has become too long for this model";
  let kept = Kept::new();
  let small = Small::start(UNKNOWN, [said("Hello.")]).await;
  let id = said_before(&kept, &small, &["Hi."]).await;
  let (steps, end) = finish(
    kept.api(&small.url),
    turn(&long("Read this.", 40_000), Desk::with([]), Some(&id)),
  )
  .await;
  assert!(failure(end).contains(too_long));
  assert_eq!(steps, []);
  assert_eq!(small.asked().len(), 2, "there is nothing to sum up and nothing to cut");

  // What the tools gave is short, but there is too much of it.
  let paths: Vec<_> = (0..60).map(|number| format!("{number}")).collect();
  let paths: Vec<_> = paths.iter().map(String::as_str).collect();
  let small = Small::start(UNKNOWN, [reads_all(&paths)]).await;
  let files = paths.iter().map(|path| file(path, 800));
  let (steps, end) = finish(
    agent(&small.url, &Desk::with([])).chat,
    turn(WISH, Desk::with(files), None),
  )
  .await;
  assert!(failure(end).contains(too_long));
  assert_eq!(sums_up(&steps), []);
}

struct ManyTools {
  each_gives: usize,
}

impl Toolbox for ManyTools {
  fn definitions(&self) -> Vec<ToolDefinition> {
    let tool = |number: usize| ToolDefinition {
      name: format!("tool_{number}"),
      description: long("It does something.", 1_000),
      parameters: path_only(),
    };
    (0..30).map(tool).collect()
  }

  fn call<'a>(&'a self, _: &'a str, _: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async { file("a", self.each_gives) })
  }
}

#[tokio::test]
async fn chat_says_when_the_tools_alone_are_too_much() {
  for size in [LISTED, UNKNOWN] {
    let small = Small::start(size, []).await;
    let kept = Kept::new();
    let (steps, end) = finish(
      kept.api(&small.url),
      turn(WISH, Arc::new(ManyTools { each_gives: 0 }), None),
    )
    .await;
    let why = failure(end);
    assert!(
      why.contains("told of the tools and the project") && why.contains("already too much"),
      "{why}"
    );
    assert_eq!(steps, []);
    assert_eq!(small.asked().len(), 1);
  }

  // That is a limit in bytes, and the tools have few of them.
  let size = Size {
    tokens: 100_000,
    ..UNKNOWN
  };
  let small = Small::start(size, [Says::Refuses(413, "")]).await;
  let shown = Turn {
    images: vec![picture()],
    ..turn(WISH, Arc::new(ManyTools { each_gives: 0 }), None)
  };
  let chat = agent(&small.url, &Desk::with([])).chat.with_sight(true);
  let why = failure(finish(chat, shown).await.1);
  assert!(why.contains("The conversation has become too long"), "{why}");
}

#[tokio::test]
async fn chat_does_not_sum_up_again_and_again_for_a_small_model() {
  let size = Size {
    tokens: 10_000,
    ..LISTED
  };
  let answers = [reads("a"), reads("b"), reads("c"), said("It is fixed.")];
  let small = Small::start(size, answers).await;
  let turn = turn(WISH, Arc::new(ManyTools { each_gives: 400 }), None);
  let (steps, end) = finish(agent(&small.url, &Desk::with([])).chat, turn).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!((sums_up(&steps).len(), small.asked().len()), (0, 4));
}

fn of_no_use() -> Vec<(&'static str, Says)> {
  let call = json!({"content": SUMMARY, "tool_calls": [
    {"index": 0, "id": "one", "function": {"name": "read_file", "arguments": "{\"path\": \"src/a.rs\"}"}},
  ]});
  vec![
    ("empty", said("")),
    ("nothing but spaces", said(" \n ")),
    (
      "only thought",
      Says::Piece(json!({"reasoning_content": "Well."}), Some("stop")),
    ),
    ("cut off", Says::Piece(json!({"content": SUMMARY}), Some("length"))),
    ("broken off", Says::Piece(json!({"content": SUMMARY}), None)),
    ("a call", Says::Piece(call, Some("tool_calls"))),
    ("longer than before", said(&long(SUMMARY, 30_000))),
    ("refused", Says::Refuses(400, r#"{"error": {"message": "No tools?"}}"#)),
  ]
}

#[tokio::test]
async fn chat_goes_on_without_a_summary_that_is_of_no_use() {
  for (why, says) in of_no_use() {
    let answers = [reads("a"), reads("b"), says, reads("c"), said("It is fixed.")];
    let small = Small::start(LISTED, answers).await;
    let files = [file("a", 13_000), file("b", 13_000), file("c", 100)];
    let (steps, end) = finish(
      agent(&small.url, &Desk::with([])).chat,
      turn(WISH, Desk::with(files.clone()), None),
    )
    .await;
    assert!(matches!(end, End::Done), "{why}: {end:?}");
    assert_eq!(text(&steps), "It is fixed.", "{why}");
    assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::CameToNothing], "{why}");
    let asked = small.asked();
    assert_eq!(
      small.questions().len(),
      1,
      "{why}: it does not try again with every step"
    );
    let last = asked[4].messages();
    assert_eq!(last.len(), 7, "{why}: {last:#?}");
    assert_eq!(last[2]["content"], files[0].text.as_str(), "{why}");
    let Some(Step::Usage(usage)) = steps.last() else {
      panic!("{why}: {steps:?}")
    };
    let sent = asked.iter().map(|asked| asked.tokens);
    let sent: u64 = sent
      .enumerate()
      .filter(|(at, _)| *at != 2 || why != "refused")
      .map(|(_, sent)| sent)
      .sum();
    assert_eq!(usage.input, sent, "{why}");
  }
}

#[tokio::test]
async fn chat_ends_a_turn_that_has_no_money_left_for_a_summary() {
  let answers = [reads("a"), reads("b"), Says::Refuses(402, "{}")];
  let small = Small::start(LISTED, answers).await;
  let files = [file("a", 13_000), file("b", 13_000)];
  let (_, end) = finish(
    agent(&small.url, &Desk::with([])).chat,
    turn(WISH, Desk::with(files), None),
  )
  .await;
  out_of_money(&end);
  assert_eq!(small.asked().len(), 3);
}
