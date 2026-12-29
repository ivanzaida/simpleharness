use std::time::{Duration, Instant};

use simpleharness_core::agent::start_with_mail;
use simpleharness_core::event::SumsUp;

use super::shortening::{LISTED, SUMMARY, Small, WISH, reads, said};
use super::*;
use crate::support::letters::{Hold, Letterbox, TenMinutes, Told, is_full, says_that_it_goes_on, to_the_end};

async fn finish(chat: ChatApi, hold: &Arc<Hold>, letters: &Letterbox, id: Option<&str>) -> (Vec<Told>, End) {
  let turn = turn("Fix it.", hold.clone(), id);
  let mut events = start_with_mail(Arc::new(chat), turn, letters.mail(), CancellationToken::new());
  to_the_end(&mut events).await
}

fn names(told: &[Told]) -> String {
  let name = told.iter().find_map(|told| match told {
    Told::Step(Step::Session(name)) => Some(name.clone()),
    _ => None,
  });
  name.unwrap_or_else(|| panic!("{told:?}"))
}

fn image(bytes: &[u8]) -> Image {
  Image {
    media_type: "image/png".into(),
    bytes: bytes.into(),
  }
}

fn said_by_person(messages: &Value) -> Vec<String> {
  let all = messages.as_array().unwrap().iter();
  let said = all.filter(|message| message["role"] == "user");
  said.map(|message| message["content"].to_string()).collect()
}

#[tokio::test]
async fn chat_has_a_message_behind_the_answers_of_the_tools() {
  let kept = Kept::new();
  let model = Model::start([
    Say::call("hold", json!({})),
    Say::text("Both."),
    Say::text("As I said."),
  ])
  .await;
  let (hold, letters) = (Hold::new(), Letterbox::default());
  let put = async {
    hold.has_come().await;
    letters.put(7, "Also the tests.", vec![image(b"red")]);
    letters.put(8, "", vec![image(b"blue")]);
    letters.put(9, "And be quick.", Vec::new());
    hold.let_go();
  };
  let (_, (told, end)) = tokio::join!(
    put,
    finish(kept.api(&model.url).with_sight(true), &hold, &letters, None)
  );
  assert!(matches!(end, End::Done), "{end:?}");
  let is_after = |told: &&Told| !matches!(told, Told::Step(Step::Context(_) | Step::Usage(_)));
  let behind: Vec<_> = told.iter().filter(is_after).skip(2).collect();
  let [
    Told::Step(Step::ToolResult { .. }),
    Told::Took(7),
    Told::Took(8),
    Told::Took(9),
    Told::Step(Step::Text(text)),
  ] = behind[..]
  else {
    panic!("{told:?}")
  };
  assert_eq!(text, "Both.");

  let roles = |messages: &Value| -> Vec<String> {
    let all = messages.as_array().unwrap().iter();
    all
      .map(|message| message["role"].as_str().unwrap().to_owned())
      .collect()
  };
  let asked = model.asked();
  let messages = &asked[1].body["messages"];
  assert_eq!(roles(messages), ["user", "assistant", "tool", "user"]);
  accepted(messages.as_array().unwrap());
  let said = said_by_person(messages);
  let parts = messages[3]["content"].as_array().unwrap().iter();
  let parts: Vec<_> = parts.map(|part| part["text"].as_str().unwrap_or("a picture")).collect();
  assert_eq!(parts, ["Also the tests.", "a picture", "a picture", "And be quick."]);

  // It is a part of the conversation from then on.
  let id = names(&told);
  let (_, end) = super::finish(
    kept.api_of_next_runner(&model.url).with_sight(true),
    turn("Sure?", hold, Some(&id)),
  )
  .await;
  assert!(matches!(end, End::Done), "{end:?}");
  let asked = model.asked();
  let messages = &asked[2].body["messages"];
  assert_eq!(said_by_person(messages)[..2], said);
}

#[tokio::test]
async fn chat_describes_the_picture_of_a_message_to_a_model_that_sees_none() {
  let kept = Kept::new();
  let model = Model::start([Say::call("hold", json!({})), Say::text("Both.")]).await;
  let (hold, letters) = (Hold::new(), Letterbox::default());
  letters.put(7, "", vec![image(b"red")]);
  hold.let_go();
  let (told, end) = finish(kept.api(&model.url), &hold, &letters, None).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(told.contains(&Told::Took(7)));
  let said = said_by_person(&model.asked()[1].body["messages"]);
  assert!(said[1].contains("image/png") && !said[1].contains("base64"), "{said:?}");
}

/// Those are in the chat, and it is told them again. The others the person can still send.
#[tokio::test]
async fn chat_keeps_no_messages_as_long_as_one_of_them_is_not_told_of() {
  let kept = Kept::new();
  let script = [Say::call("hold", json!({})), Say::text("All."), Say::text("Yes.")];
  let model = Model::start(script).await;
  let (hold, letters) = (Hold::new(), Letterbox::default());
  for number in 1..=200 {
    letters.put(number, "Also the tests.", Vec::new());
  }
  hold.let_go();
  let stop = CancellationToken::new();
  let turn_of = |prompt, id: Option<&str>| turn(prompt, hold.clone(), id);
  let chat = Arc::new(kept.api(&model.url));
  let mut events = start_with_mail(chat, turn_of("Fix it.", None), letters.mail(), stop.clone());
  is_full(&events).await;
  stop.cancel();
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Stopped), "{end:?}");
  let count = told.iter().filter(|told| matches!(told, Told::Took(_))).count();
  assert!((1..200).contains(&count), "{count}");

  let id = names(&told);
  let (_, end) = super::finish(kept.api(&model.url), turn_of("Go on.", Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let asked = model.asked().pop().unwrap().body.to_string();
  assert!(asked.contains("held") && !asked.contains("Also the tests."), "{asked}");
}

#[tokio::test]
async fn chat_has_a_message_as_soon_as_the_model_begins_to_answer() {
  let call = |arguments: &str| {
    let function = json!({"name": "hold", "arguments": arguments});
    json!({"tool_calls": [{"index": 0, "id": "call_1", "function": function}]})
  };
  for begins in [json!({"reasoning_content": "Well"}), call("{\"text\": \"a")] {
    let kept = Kept::new();
    let model = Slow::start([
      Come::Whole(chunk(call("{}"), Some("tool_calls"))),
      Come::Held(chunk(begins, None)),
      Come::Whole(chunk(json!({"content": "Both."}), Some("stop"))),
    ])
    .await;
    let (hold, letters, stop) = (Hold::new(), Letterbox::default(), CancellationToken::new());
    letters.put(7, "Also the tests.", Vec::new());
    hold.let_go();
    let turn_of = |prompt, id: Option<&str>| turn(prompt, hold.clone(), id);
    let chat = Arc::new(kept.api(&model.url));
    let mut events = start_with_mail(chat, turn_of("Fix it.", None), letters.mail(), stop.clone());
    let mut told = Vec::new();
    loop {
      match next(&mut events).await {
        Event::Took(7) => break,
        Event::Step(step) => told.push(Told::Step(step)),
        event => panic!("{event:?}"),
      }
    }
    stop.cancel();
    let (rest, end) = to_the_end(&mut events).await;
    assert!(matches!(end, End::Stopped), "{end:?}");
    assert!(
      rest
        .iter()
        .all(|event| matches!(event, Told::Step(Step::Thought(piece)) if piece == "Well")),
      "{rest:?}"
    );

    // It is not in the conversation, so the chat has to tell it again.
    let id = names(&told);
    let (_, end) = super::finish(kept.api(&model.url), turn_of("Go on.", Some(&id))).await;
    assert!(matches!(end, End::Done), "{end:?}");
    let asked = Value::from(model.messages(2)).to_string();
    assert!(asked.contains("held") && !asked.contains("Also the tests."), "{asked}");
  }
}

#[tokio::test]
async fn chat_has_no_message_that_the_api_did_not_answer() {
  let kept = Kept::new();
  let refuses = Say::Raw {
    status: 401,
    headers: Vec::new(),
    pieces: vec![b"{}".to_vec()],
  };
  let model = Model::start([Say::call("hold", json!({})), refuses, Say::text("Done.")]).await;
  let (hold, letters) = (Hold::new(), Letterbox::default());
  letters.put(7, "Also the tests.", Vec::new());
  hold.let_go();
  let (told, end) = finish(kept.api(&model.url), &hold, &letters, None).await;
  assert!(matches!(end, End::Failed(AgentError::KeyRefused { .. })), "{end:?}");
  assert!(!told.contains(&Told::Took(7)));
  assert!(model.asked()[1].body.to_string().contains("Also the tests."));

  let id = names(&told);
  let (_, end) = super::finish(kept.api(&model.url), turn("Go on.", hold, Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(!model.asked()[2].body.to_string().contains("Also the tests."));
}

struct WritesAtTheLastCall {
  desk: Arc<Desk>,
  letters: Letterbox,
}

impl Toolbox for WritesAtTheLastCall {
  fn definitions(&self) -> Vec<ToolDefinition> {
    self.desk.definitions()
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      let answer = self.desk.call(agent, call).await;
      if self.desk.answers.lock().unwrap().is_empty() {
        self.letters.put(7, "Also the tests.", Vec::new());
      }
      answer
    })
  }
}

#[tokio::test]
async fn chat_keeps_a_message_word_for_word_when_it_has_to_sum_up_before_it() {
  let paths = ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs"];
  let answers = paths.map(reads).into_iter().chain([said(SUMMARY), said("Both.")]);
  let small = Small::start(LISTED, answers).await;
  let letters = Letterbox::default();
  let tools = WritesAtTheLastCall {
    desk: Desk::with(paths.map(|path| ToolAnswer::ok(format!("{path} has a line.\n").repeat(300)))),
    letters: letters.clone(),
  };
  let chat = agent(&small.url, &Desk::with([])).chat;
  let turn = turn(WISH, Arc::new(tools), None);
  let mut events = start_with_mail(Arc::new(chat), turn, letters.mail(), CancellationToken::new());
  let (told, end) = to_the_end(&mut events).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let is_after = |told: &&Told| {
    !matches!(
      told,
      Told::Step(Step::ToolCall(_) | Step::ToolResult { .. } | Step::Context(_) | Step::Thought(_))
    )
  };
  let behind: Vec<_> = told.into_iter().filter(|told| is_after(&told)).collect();
  let expected = [
    Told::Step(Step::SumsUp(SumsUp::Begun)),
    Told::Step(Step::SumsUp(SumsUp::Done)),
    Told::Took(7),
    Told::Step(Step::Text("Both.".into())),
  ];
  assert_eq!(behind[..4], expected);

  let asked = small.asked();
  assert_eq!(asked.len(), 6);
  assert!(!asked[4].text().contains("Also the tests."));
  let messages = asked[5].body["messages"].as_array().unwrap();
  accepted(messages);
  let last = messages.last().unwrap()["content"].as_str().unwrap();
  assert!(
    last.contains(SUMMARY) && last.ends_with("\n\nAlso the tests."),
    "{last}"
  );
}

#[tokio::test]
async fn chat_has_what_the_app_says_behind_the_answers_of_the_tools() {
  let kept = Kept::new();
  let model = Model::start([Say::call("hold", json!({})), Say::text("Both.")]).await;
  let (hold, letters) = (Hold::new(), Letterbox::default());
  let put = async {
    hold.has_come().await;
    letters.put_from_app(7, "[From the app] It has ended.");
    letters.put(8, "And be quick.", Vec::new());
    hold.let_go();
  };
  let (_, (told, end)) = tokio::join!(put, finish(kept.api(&model.url), &hold, &letters, None));
  assert!(matches!(end, End::Done), "{end:?}");
  let took: Vec<_> = told.iter().filter(|told| matches!(told, Told::Took(_))).collect();
  assert_eq!(took, [&Told::Took(7), &Told::Took(8)]);
  let said = said_by_person(&model.asked()[1].body["messages"]);
  let last = said.last().unwrap();
  let (app, person) = (last.find("It has ended."), last.find("And be quick."));
  assert!(app.is_some() && app < person, "{last}");
}

#[tokio::test]
async fn chat_has_a_steered_message_within_a_second_while_its_command_takes_ten_minutes() {
  let kept = Kept::new();
  // It has them one after the other, and each of the last three would wait for ten minutes too.
  let waits = || Say::call("task_output", json!({"task": 1, "wait_for": "end"}));
  let calls = Say::AtOnce(vec![Say::call("hold", json!({})), waits(), waits(), waits()]);
  let model = Model::start([calls, Say::text("Both.")]).await;
  let letters = Letterbox::default();
  let tools = TenMinutes::of(&letters);
  let turn = turn("Fix it.", tools.clone(), None);
  let api = Arc::new(kept.api(&model.url));
  let mut events = start_with_mail(api, turn, letters.mail(), CancellationToken::new());
  let steers = async {
    tools.has_begun().await;
    let since = Instant::now();
    letters.steer(7, "Also the tests.");
    since
  };
  let (since, (told, end)) = tokio::join!(steers, to_the_end(&mut events));
  assert!(since.elapsed() < Duration::from_secs(1), "{:?}", since.elapsed());
  assert!(matches!(end, End::Done), "{end:?}");
  assert!(told.contains(&Told::Took(7)), "{told:?}");
  let asked = model.asked();
  let messages = asked[1].body["messages"].as_array().unwrap();
  let [.., answer, first, second, third, message] = &messages[..] else {
    panic!("{messages:?}")
  };
  for waited in [first, second, third] {
    let said = waited["content"].as_str().unwrap();
    assert!(said.contains("You were let go before that"), "{said}");
  }
  says_that_it_goes_on(answer["content"].as_str().unwrap());
  assert_eq!(
    (&message["role"], &message["content"]),
    (&json!("user"), &json!("Also the tests."))
  );
  assert!(tools.goes_on());
}
