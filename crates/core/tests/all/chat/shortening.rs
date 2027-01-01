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

  /// So that a turn which is stopped next does not leave its answer to another one.
  async fn has_heard(&self, words: &str) {
    let heard = async {
      while !self
        .asked()
        .last()
        .is_some_and(|asked| !asked.is_refused && asked.text().contains(words))
      {
        sleep(Duration::from_millis(5)).await;
      }
    };
    timeout(Duration::from_secs(60), heard)
      .await
      .expect("a request in time");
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
async fn chat_cuts_an_answer_that_is_too_much_by_itself() {
  for size in [LISTED, UNKNOWN] {
    let small = Small::start(
      size,
      [
        reads("src/a.rs"),
        reads("log.txt"),
        said(SUMMARY),
        reads("src/b.rs"),
        said("It is fixed."),
      ],
    )
    .await;
    let files = [file("a", 14_000), file("log", 60_000), file("b", 100)];
    let kept = Kept::new();
    let first = turn(WISH, Desk::with(files.clone()), None);
    let (steps, end) = finish(kept.api(&small.url), first).await;
    assert!(matches!(end, End::Done), "{end:?}");
    assert_eq!(small.questions().len(), 1);
    let last = small.asked().last().unwrap().messages();
    let log = last[2]["content"].as_str().unwrap();
    assert!(log.starts_with("log begins.") && log.ends_with("log ends."), "{log}");
    assert!(log.contains("characters are left out here") && log.contains("Ask for less at once"));
    assert!((7_000..9_000).contains(&log.len()), "{}", log.len());
    assert_eq!(last[4]["content"], files[2].text.as_str());
    let whole = steps
      .iter()
      .any(|step| matches!(step, Step::ToolResult { answer, .. } if *answer == files[1]));
    assert!(whole, "the chat keeps all of it");
  }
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
  assert!(why.contains("The picture in your message is too large"), "{why}");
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
async fn chat_ends_with_the_first_refusal_if_the_summary_is_of_no_use() {
  for (why, says) in of_no_use() {
    let kept = Kept::new();
    let answers = [
      said(&long("Yes.", 9_000)),
      said(&long("Yes.", 9_000)),
      says,
      said("Shorter."),
    ];
    let small = Small::start(UNKNOWN, answers).await;
    let id = said_before(&kept, &small, &["One?", "Two?"]).await;
    let much = turn(&long("Read this.", 18_000), Desk::with([]), Some(&id));
    let (steps, end) = finish(kept.api(&small.url), much).await;
    assert!(failure(end).contains("has become too long for this model"), "{why}");
    assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::CameToNothing], "{why}");

    let (_, end) = finish(
      kept.api_of_next_runner(&small.url),
      turn("Three?", Desk::with([]), Some(&id)),
    )
    .await;
    assert!(matches!(end, End::Done), "{why}: {end:?}");
    let last = small.asked().last().unwrap().messages();
    let said: Vec<_> = last.iter().filter(|message| message["role"] == "user").collect();
    assert_eq!(said, [&user("One?"), &user("Two?"), &user("Three?")], "{why}");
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

fn rows(kept: &Kept) -> Vec<String> {
  let look = rusqlite::Connection::open(kept.folder.path().join("a.db")).unwrap();
  let mut rows = look
    .prepare("SELECT number || message FROM api_message ORDER BY session, number")
    .unwrap();
  let rows = rows.query_map([], |row| row.get(0)).unwrap();
  rows.map(Result::unwrap).collect()
}

/// Before a third one there is more to sum up than fits.
async fn two_turns(kept: &Kept, last: Vec<Says>) -> (Small, String) {
  let answers = [
    said(&long("First answer.", 13_000)),
    said(&long("Second answer.", 13_000)),
  ];
  let small = Small::start(LISTED, answers.into_iter().chain(last)).await;
  let id = said_before(kept, &small, &[WISH, "And the first row?"]).await;
  (small, id)
}

#[tokio::test]
async fn chat_is_as_it_was_after_a_stop_while_it_is_summed_up() {
  let kept = Kept::new();
  let holds = Says::Holds(json!({"content": "The user wants"}));
  let (small, id) = two_turns(&kept, vec![holds, said(SUMMARY), said("Gone on.")]).await;
  let before = rows(&kept);
  let stop = CancellationToken::new();
  let mut events = start(
    Arc::new(kept.api(&small.url)),
    turn("Third?", Desk::with([]), Some(&id)),
    stop.clone(),
  );
  let begun = next(&mut events).await;
  assert!(matches!(begun, Event::Step(Step::SumsUp(SumsUp::Begun))), "{begun:?}");
  let deadline = Instant::now() + Duration::from_secs(20);
  while small.asked().len() < 3 {
    assert!(Instant::now() < deadline, "it never asked");
    sleep(Duration::from_millis(5)).await;
  }
  stop.cancel();
  let end = next(&mut events).await;
  assert!(matches!(end, Event::End(End::Stopped)), "{end:?}");
  kept.store.write(|_| Ok(())).await.unwrap();
  assert_eq!(rows(&kept), before);

  let (_, end) = finish(kept.api(&small.url), turn("Go on.", Desk::with([]), Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(small.questions()[1].contains("First answer."));
}

#[tokio::test]
async fn chat_goes_on_from_a_saved_summary() {
  let kept = Kept::new();
  let (small, id) = two_turns(&kept, vec![said(SUMMARY), said("Third answer."), said("Gone on.")]).await;
  let desk = || Desk::with([]);
  let (steps, end) = finish(kept.api(&small.url), turn("Third?", desk(), Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(session(&steps[2..]), id);
  let saved = rows(&kept);
  assert_eq!(saved.len(), 3, "{saved:#?}");
  assert!(saved[0].starts_with("0{\"summary\"") && saved[0].contains(SUMMARY));

  let (_, end) = finish(kept.api_of_next_runner(&small.url), turn("Go on.", desk(), Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let asked = small.asked();
  assert_eq!(asked.len(), 5);
  let last = asked[4].messages();
  assert_eq!(
    last[0],
    asked[3].messages()[0],
    "the summary stays the same, for the cache of the server"
  );
  let summary = last[0]["content"].as_str().unwrap();
  assert!(summary.contains(SUMMARY) && summary.ends_with("Third?"));
  assert_eq!(
    last[1..],
    [json!({"role": "assistant", "content": "Third answer."}), user("Go on.")]
  );
}

#[tokio::test]
async fn chat_saves_a_summary_whole_or_not_at_all() {
  let kept = Kept::new();
  let (small, id) = two_turns(&kept, vec![said(SUMMARY), said(SUMMARY), said("Gone on.")]).await;
  let before = rows(&kept);
  let breaks = "CREATE TRIGGER breaks AFTER INSERT ON api_message BEGIN SELECT raise(ABORT, 'the disk is full'); END";
  kept.store.write(|change| change.execute_batch(breaks)).await.unwrap();
  let third = || turn("Third?", Desk::with([]), Some(&id));
  let (_, end) = finish(kept.api(&small.url), third()).await;
  let why = failure(end);
  assert!(
    why.contains("cannot be saved") && why.contains("the disk is full"),
    "{why}"
  );
  assert_eq!(rows(&kept), before);

  let mends = "DROP TRIGGER breaks";
  kept.store.write(|change| change.execute_batch(mends)).await.unwrap();
  let (_, end) = finish(kept.api(&small.url), third()).await;
  assert!(matches!(end, End::Done), "{end:?}");
}

#[tokio::test]
async fn chat_keeps_the_summary_but_not_a_message_the_api_refuses() {
  let kept = Kept::new();
  let too_large = r#"{"error": {"message": "The image is larger than 8192 pixels."}}"#;
  let last = vec![said(SUMMARY), Says::Refuses(400, too_large), said("Gone on.")];
  let (small, id) = two_turns(&kept, last).await;
  let shown = Turn {
    images: vec![picture()],
    ..turn("Look at this.", Desk::with([]), Some(&id))
  };
  let (steps, end) = finish(kept.api(&small.url).with_sight(true), shown).await;
  assert!(failure(end).contains("larger than 8192"));
  assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::Done]);
  let (_, end) = finish(kept.api(&small.url), turn("Go on.", Desk::with([]), Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let last = small.asked().last().unwrap().text();
  assert!(last.contains(SUMMARY) && !last.contains("Look at this."), "{last}");
}

#[tokio::test]
async fn chat_sums_up_older_computer_screenshots_when_they_fill_the_context() {
  let kept = Kept::new();
  let call = json!({"index": 0, "id": "one", "function": {"name": "computer", "arguments": "{}"}});
  let look = Says::Piece(json!({"tool_calls": [call]}), Some("tool_calls"));
  // Six pictures fit below the summary threshold, seven do not.
  let size = Size {
    tokens: 12_500,
    ..LISTED
  };
  let small = Small::start(size, [look.clone(), look, said(SUMMARY), said("Done.")]).await;
  let screenshot = Image {
    bytes: vec![0; 4_500].into(),
    ..picture()
  };
  let desk = Desk::with([6, 1].map(|count| ToolAnswer {
    images: vec![screenshot.clone(); count],
    ..ToolAnswer::ok("Window")
  }));
  let (steps, end) = finish(kept.api(&small.url).with_sight(true), turn(WISH, desk.clone(), None)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::Done]);
  assert_eq!(desk.context_changes.lock().unwrap().len(), 1);
  let asked = small.asked();
  assert_eq!(asked[1].text().matches("data:image").count(), 6);
  assert!(asked[2].is_question());
  assert!(asked[3].text().contains(SUMMARY));
  assert_eq!(asked[3].text().matches("data:image").count(), 1);
}

#[tokio::test]
async fn chat_only_tells_of_the_pictures_that_it_sums_up() {
  let kept = Kept::new();
  let answers = [
    reads("map.png"),
    said(&long("I see it.", 26_000)),
    said(SUMMARY),
    said("Gone on."),
  ];
  let small = Small::start(LISTED, answers).await;
  let map = ToolAnswer {
    images: vec![picture()],
    ..ToolAnswer::ok("A map.")
  };
  let first = Turn {
    images: vec![picture()],
    ..turn("Look at this.", Desk::with([map]), None)
  };
  let (steps, end) = finish(kept.api(&small.url).with_sight(true), first).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let second = turn("And now?", Desk::with([]), Some(&session(&steps)));
  let (_, end) = finish(kept.api(&small.url).with_sight(true), second).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(small.asked()[1].text().contains("data:image/png"));
  let questions = small.questions();
  let [question] = &questions[..] else {
    panic!("{questions:?}")
  };
  assert!(!question.contains("data:image"), "{question}");
  assert_eq!(
    question
      .matches("(a picture, image/png, that you do not get here)")
      .count(),
    2
  );
}

#[tokio::test]
async fn chat_sums_up_calls_together_with_their_answers() {
  for (each, stays) in [(3_000, false), (200, true)] {
    let kept = Kept::new();
    let small = Small::start(
      LISTED,
      [
        said(&long("Before.", 24_500)),
        reads_all(&["1", "2", "3", "4", "5"]),
        said(SUMMARY),
        said("Gone on."),
      ],
    )
    .await;
    let id = said_before(&kept, &small, &[WISH]).await;
    let tools = Arc::new(StopsAt {
      path: "3",
      gives: file("x", each),
      arrived: Notify::new(),
    });
    let stop = CancellationToken::new();
    let mut events = start(
      Arc::new(kept.api(&small.url)),
      turn("Read all five.", tools.clone(), Some(&id)),
      stop.clone(),
    );
    timeout(Duration::from_secs(20), tools.arrived.notified())
      .await
      .unwrap();
    stop.cancel();
    while !matches!(next(&mut events).await, Event::End(_)) {}

    let (_, end) = finish(kept.api(&small.url), turn("Go on.", Desk::with([]), Some(&id))).await;
    assert!(matches!(end, End::Done), "{each}: {end:?}");
    let asked = small.asked();
    let after = asked[3].messages();
    let has_calls = after.iter().any(|message| message.get("tool_calls").is_some());
    let questions = small.questions();
    let mentions = questions[0].matches("ended before this call was answered").count();
    assert_eq!(
      (has_calls, mentions),
      if stays { (true, 0) } else { (false, 3) },
      "{each}"
    );
  }
}

struct StopsAt {
  path: &'static str,
  gives: ToolAnswer,
  arrived: Notify,
}

impl Toolbox for StopsAt {
  fn definitions(&self) -> Vec<ToolDefinition> {
    Desk::with([]).definitions()
  }

  fn call<'a>(&'a self, _: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      if call.arguments["path"] == self.path {
        self.arrived.notify_one();
        std::future::pending::<()>().await;
      }
      self.gives.clone()
    })
  }
}

#[tokio::test]
async fn chat_sums_up_whatever_the_server_counts() {
  for (bytes_of_a_token, counts) in [
    (2, Counts::Tokens),
    (6, Counts::Tokens),
    (4, Counts::Zeros),
    (4, Counts::Nothing),
  ] {
    let size = Size {
      bytes_of_a_token,
      counts,
      ..LISTED
    };
    let kept = Kept::new();
    let many = 12;
    let answers = (0..2 * many).map(|_| said(&long("Yes.", 4_000)));
    let small = Small::start(size, answers).await;
    let mut id = None;
    for number in 0..many {
      let prompt = format!("Question {number}?");
      let (steps, end) = finish(kept.api(&small.url), turn(&prompt, Desk::with([]), id.as_deref())).await;
      assert!(matches!(end, End::Done), "{end:?}");
      let told = steps.iter().find_map(|step| match step {
        Step::Session(id) => Some(id.clone()),
        _ => None,
      });
      id = told;
    }
    let asked = small.asked();
    assert!(asked.iter().all(|asked| !asked.is_refused), "{bytes_of_a_token}");
    assert!(asked.iter().any(Asked::is_question), "{bytes_of_a_token}");
  }
}

#[tokio::test]
async fn chat_goes_on_with_a_model_that_holds_less() {
  let kept = Kept::new();
  let first = Small::start(
    large(),
    [
      reads("a"),
      reads("b"),
      said(&long("I have read them.", 60_000)),
      said("Fine."),
    ],
  )
  .await;
  let files = [file("a", 60_000), file("b", 60_000)];
  let (steps, end) = finish(kept.api(&first.url), turn(WISH, Desk::with(files), None)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let id = session(&steps);
  // The address belongs to the conversation, and the size to the model.
  let address = "UPDATE api_session SET address = ?";
  let small = Small::start(LISTED, [said(SUMMARY), said("Gone on.")]).await;
  let url = small.url.clone();
  kept
    .store
    .write(move |change| change.execute(address, [url]))
    .await
    .unwrap();

  let (steps, end) = finish(kept.api(&small.url), turn("Go on.", Desk::with([]), Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::Done]);
  let asked = small.asked();
  assert_eq!(asked.len(), 2);
  assert!(asked.iter().all(|asked| !asked.is_refused));
  let question = &small.questions()[0];
  for part in [WISH, "a begins.", "b ends.", "I have read them.", "are left out here"] {
    assert!(question.contains(part), "{part}: {question}");
  }
}

#[tokio::test]
async fn chat_sums_up_two_chats_at_once() {
  let kept = Kept::new();
  let rounds = async |mark: &str| {
    let (small, id) = two_turns(&kept, vec![said(mark), said("Gone on.")]).await;
    let (_, end) = finish(kept.api(&small.url), turn("Third?", Desk::with([]), Some(&id))).await;
    assert!(matches!(end, End::Done), "{end:?}");
    small.asked().last().unwrap().text()
  };
  let (one, two) = tokio::join!(rounds("SUMMARY ONE"), rounds("SUMMARY TWO"));
  assert!(one.contains("SUMMARY ONE") && !one.contains("SUMMARY TWO"));
  assert!(two.contains("SUMMARY TWO") && !two.contains("SUMMARY ONE"));
}

#[tokio::test]
async fn chat_sums_up_what_is_too_large_for_the_server() {
  let kept = Kept::new();
  let answers = [
    said(&long("Yes.", 12_000)),
    Says::Refuses(413, "<html></html>"),
    said(SUMMARY),
    said("Gone on."),
  ];
  let small = Small::start(UNKNOWN, answers).await;
  let id = said_before(&kept, &small, &[WISH]).await;
  let (_, end) = finish(kept.api(&small.url), turn("Go on.", Desk::with([]), Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(small.asked()[3].text().contains(SUMMARY));
}

pub fn large() -> Size {
  Size {
    tokens: 1_000_000,
    ..LISTED
  }
}

fn too_large() -> Says {
  Says::Refuses(413, "<html></html>")
}

#[tokio::test]
async fn chat_leaves_out_only_the_picture_of_a_tool_that_is_too_large_for_the_server() {
  let kept = Kept::new();
  let answers = [
    reads("src/a.rs"),
    said(&long("First answer.", 160_000)),
    reads("map.png"),
    too_large(),
    said("I go on without."),
    said("Gone on."),
  ];
  let small = Small::start(large(), answers).await;
  let a = file("a", 20_000);
  let map = ToolAnswer {
    images: vec![picture()],
    ..ToolAnswer::ok("A map.")
  };
  let api = || kept.api(&small.url).with_sight(true);
  let (steps, _) = finish(api(), turn(WISH, Desk::with([a.clone()]), None)).await;
  let id = session(&steps);
  let desk = Desk::with([map]);
  let (steps, end) = finish(api(), turn("Look at the map.", desk.clone(), Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(sums_up(&steps), []);
  assert_eq!(desk.context_changes.lock().unwrap().len(), 1);
  finish(api(), turn("Go on.", Desk::with([]), Some(&id))).await;

  let asked = small.asked();
  assert_eq!(asked.len(), 6);
  let has_picture = |asked: &Asked| asked.text().contains("data:image");
  assert_eq!([3, 4, 5].map(|at| has_picture(&asked[at])), [true, false, false]);
  for asked in &asked[4..] {
    let messages = asked.messages();
    assert_eq!(messages[2]["content"], a.text.as_str());
    assert_eq!(messages[3]["content"], long("First answer.", 160_000).as_str());
    let map = messages[6]["content"].as_str().unwrap();
    assert!(map.starts_with("A map.\n\n[There was an image here"), "{map}");
  }
}

#[tokio::test]
async fn chat_knows_all_of_it_after_a_picture_of_the_person_that_is_too_large_for_the_server() {
  let kept = Kept::new();
  let answers = [
    said(&long("First answer.", 160_000)),
    too_large(),
    too_large(),
    said("Gone on."),
  ];
  let small = Small::start(large(), answers).await;
  let api = || kept.api(&small.url).with_sight(true);
  let shown = |prompt: &str, id: Option<&str>| Turn {
    images: vec![picture()],
    ..turn(prompt, Desk::with([]), id)
  };
  let (steps, _) = finish(api(), shown(WISH, None)).await;
  let id = session(&steps);
  let before = rows(&kept);
  let (steps, end) = finish(api(), shown("And this?", Some(&id))).await;
  assert_eq!(
    failure(end),
    "The picture in your message is too large for DeepSeek. Send a smaller one, or the message without it."
  );
  assert_eq!(steps, []);
  assert_eq!(rows(&kept), before);

  finish(api(), turn("Go on.", Desk::with([]), Some(&id))).await;
  let asked = small.asked();
  let pictures = asked.iter().map(|asked| asked.text().matches("data:image").count());
  assert_eq!(
    pictures.collect::<Vec<_>>(),
    [1, 2, 1, 1],
    "first without the older one"
  );
  let last = asked[3].messages();
  assert_eq!(last[1]["content"], long("First answer.", 160_000).as_str());
  assert_eq!(last[2..], [user("Go on.")]);
}

#[tokio::test]
async fn chat_says_of_a_first_message_too_that_its_pictures_are_too_large_for_the_server() {
  let kept = Kept::new();
  let small = Small::start(large(), [too_large()]).await;
  let two = Turn {
    images: vec![picture(), picture()],
    ..turn(WISH, Desk::with([]), None)
  };
  let (_, end) = finish(kept.api(&small.url).with_sight(true), two).await;
  let why = failure(end);
  assert!(why.contains("The 2 pictures in your message are too large"), "{why}");
  assert_eq!(small.asked().len(), 1);
}

#[tokio::test]
async fn chat_sums_up_what_is_too_large_for_the_server_without_its_pictures_too() {
  let answers = [
    reads("map.png"),
    said(&long("First answer.", 12_000)),
    reads("map.png"),
    too_large(),
    too_large(),
    too_large(),
    said(SUMMARY),
    said("Gone on."),
  ];
  let small = Small::start(large(), answers).await;
  let kept = Kept::new();
  let map = || ToolAnswer {
    images: vec![picture()],
    ..ToolAnswer::ok("A map.")
  };
  let api = || kept.api(&small.url).with_sight(true);
  let (steps, _) = finish(api(), turn(WISH, Desk::with([map()]), None)).await;
  let second = turn("And now?", Desk::with([map()]), Some(&session(&steps)));
  let (steps, end) = finish(api(), second).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::Done]);
  let asked = small.asked();
  let pictures = asked.iter().map(|asked| asked.text().matches("data:image").count());
  assert_eq!(pictures.collect::<Vec<_>>(), [0, 1, 1, 2, 1, 0, 0, 0]);
  assert!(asked[6].is_question() && asked[7].text().contains(SUMMARY));
  let saved = rows(&kept);
  assert!(saved[0].starts_with("0{\"summary\""), "{saved:#?}");
}

#[tokio::test]
async fn chat_knows_all_of_it_after_a_message_that_is_too_long_by_itself() {
  for size in [LISTED, UNKNOWN] {
    let kept = Kept::new();
    let answer = long("First answer.", 12_000);
    let small = Small::start(size, [said(&answer), said(SUMMARY), said("Gone on.")]).await;
    let id = said_before(&kept, &small, &[WISH]).await;
    let before = rows(&kept);
    let much = turn(&long("Read this.", 40_000), Desk::with([]), Some(&id));
    let (_, end) = finish(kept.api(&small.url), much).await;
    assert!(failure(end).contains("has become too long"));
    assert_eq!(small.questions().len(), 1);
    assert_eq!(rows(&kept), before);

    let (_, end) = finish(kept.api(&small.url), turn("Go on.", Desk::with([]), Some(&id))).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let last = small.asked().last().unwrap().messages();
    assert_eq!(last[1]["content"], answer.as_str());
  }
}

#[tokio::test]
async fn chat_saves_a_summary_with_the_answer_if_the_new_message_was_too_much() {
  let kept = Kept::new();
  let answers = [
    said(&long("First answer.", 16_000)),
    said(SUMMARY),
    Says::Holds(json!({"reasoning_content": "Well."})),
    said(SUMMARY),
    said("Read."),
    said("Gone on."),
  ];
  let small = Small::start(LISTED, answers).await;
  let id = said_before(&kept, &small, &[WISH]).await;
  let before = rows(&kept);
  let much = long("Read this.", 12_000);
  let stop = CancellationToken::new();
  let mut events = start(
    Arc::new(kept.api(&small.url)),
    turn(&much, Desk::with([]), Some(&id)),
    stop.clone(),
  );
  for expected in [SumsUp::Begun, SumsUp::Done] {
    let event = next(&mut events).await;
    assert!(
      matches!(event, Event::Step(Step::SumsUp(how)) if how == expected),
      "{event:?}"
    );
  }
  assert_eq!(rows(&kept), before, "the API can still refuse the message");
  small.has_heard(SUMMARY).await;
  stop.cancel();
  let end = loop {
    match next(&mut events).await {
      Event::Step(_) => {}
      end => break end,
    }
  };
  assert!(matches!(end, Event::End(End::Stopped)), "{end:?}");

  let (steps, end) = finish(kept.api(&small.url), turn(&much, Desk::with([]), Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::Done]);
  assert_eq!(session(&steps[2..]), id);
  let saved = rows(&kept);
  assert_eq!(saved.len(), 3, "{saved:#?}");
  assert!(saved[0].starts_with("0{\"summary\"") && saved[1].contains("Read this."));

  let (_, end) = finish(
    kept.api_of_next_runner(&small.url),
    turn("Go on.", Desk::with([]), Some(&id)),
  )
  .await;
  assert!(matches!(end, End::Done), "{end:?}");
  let last = small.asked().last().unwrap().text();
  assert!(last.contains(SUMMARY) && last.contains("Read this.") && !last.contains("First answer."));
}

fn told_of_a_chat(first: usize, second: usize) -> Turn {
  Turn {
    parts: vec![
      told(&format!("Here is what was said.\n\n<chat>\n[User]\n{WISH}"), vec![]),
      told(&long("[Codex]\nFirst answer.", first), vec![]),
      told("[User]\nAnd now?", vec![]),
      told(
        &format!("{}\n</chat>\n\nNew:", long("[Codex]\nSecond answer.", second)),
        vec![],
      ),
      Part {
        is_earlier: false,
        ..told("Three?", vec![])
      },
    ],
    ..turn("", Desk::with([]), None)
  }
}

#[tokio::test]
async fn chat_sums_up_what_it_was_told_of_the_chat_before() {
  let kept = Kept::new();
  let small = Small::start(LISTED, [said(SUMMARY), said("Third answer."), said("Gone on.")]).await;
  let (steps, end) = finish(kept.api(&small.url), told_of_a_chat(40_000, 1_000)).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::Done]);
  let question = &small.questions()[0];
  assert!(
    question.contains(WISH) && question.contains("First answer."),
    "{question}"
  );
  assert!(
    !question.contains("And now?") && !question.contains("Three?"),
    "{question}"
  );
  let asked = small.asked();
  let now = asked[1].messages();
  let now = now[0]["content"].as_str().unwrap();
  let (summary, newest) = now.split_once("\n\n<chat>\n").unwrap();
  assert!(
    summary.contains(SUMMARY) && !summary.contains("First answer."),
    "{summary}"
  );
  let answer = long("[Codex]\nSecond answer.", 1_000);
  assert_eq!(
    newest,
    format!("[User]\nAnd now?\n\n{answer}\n</chat>\n\nNew:\n\nThree?")
  );

  let go_on = turn("Go on.", Desk::with([]), Some(&session(&steps[2..])));
  finish(kept.api_of_next_runner(&small.url), go_on).await;
  assert_eq!(small.asked()[2].messages()[0]["content"], now);

  let (small, id) = two_turns(&kept, vec![said(SUMMARY), said("Third answer.")]).await;
  let others_went_on = Turn {
    session: Some(id),
    ..told_of_a_chat(300, 300)
  };
  let (_, end) = finish(kept.api(&small.url), others_went_on).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let now = small.asked().last().unwrap().text();
  assert!(now.contains(SUMMARY) && now.contains("Here is what was said."), "{now}");
  assert_eq!(now.matches("<chat>").count(), 1, "{now}");
}

#[tokio::test]
async fn chat_cuts_what_it_was_told_if_it_cannot_sum_it_up() {
  for size in [LISTED, UNKNOWN] {
    let small = Small::start(size, [said(""), said("Third answer.")]).await;
    let (steps, end) = finish(agent(&small.url, &Desk::with([])).chat, told_of_a_chat(30_000, 20_000)).await;
    assert!(matches!(end, End::Done), "{end:?}");
    assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::CameToNothing]);
    let now = small.asked().last().unwrap().messages();
    let now = now[0]["content"].as_str().unwrap();
    for part in [
      WISH,
      "First answer.",
      "And now?",
      "Second answer.",
      "</chat>\n\nNew:\n\nThree?",
    ] {
      assert!(now.contains(part), "{part}: {now}");
    }
    assert_eq!(
      now
        .matches("are left out here, because all of it was too long for you ...]")
        .count(),
      2
    );
  }
}

#[tokio::test]
async fn chat_says_again_that_it_sums_up_once_a_busy_server_takes_the_question() {
  let kept = Kept::new();
  let busy = || Says::Refuses(429, "");
  let last = vec![busy(), busy(), said(SUMMARY), busy(), said("Third answer.")];
  let (small, id) = two_turns(&kept, last).await;
  let api = kept.api(&small.url).with_first_wait(Duration::from_millis(1));
  let (steps, end) = finish(api, turn("Third?", Desk::with([]), Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let told = steps.iter().filter_map(|step| match step {
    Step::SumsUp(how) => Some(format!("{how:?}")),
    Step::Retry { attempt, .. } => Some(format!("attempt {attempt}")),
    Step::Text(text) => Some(text.clone()),
    _ => None,
  });
  assert_eq!(
    told.collect::<Vec<_>>(),
    [
      "Begun",
      "attempt 2",
      "attempt 3",
      "Begun",
      "Done",
      "attempt 2",
      "Third answer."
    ]
  );
}

#[tokio::test]
async fn chat_takes_half_of_it_if_the_server_refuses_the_question_too() {
  let kept = Kept::new();
  let too_long = r#"{"error": {"code": "context_length_exceeded", "message": "No."}}"#;
  let answers = [
    said(&long("One.", 12_000)),
    said(&long("Two.", 12_000)),
    Says::Refuses(400, too_long),
    Says::Refuses(400, too_long),
    said(SUMMARY),
    said("Gone on."),
  ];
  let small = Small::start(UNKNOWN, answers).await;
  let id = said_before(&kept, &small, &["One?", "Two?"]).await;
  let (steps, end) = finish(kept.api(&small.url), turn("Three?", Desk::with([]), Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert_eq!(sums_up(&steps), [SumsUp::Begun, SumsUp::Done]);
  let questions = small.questions();
  assert_eq!(questions.len(), 2);
  assert!(questions[1].len() < questions[0].len() * 2 / 3);
}
