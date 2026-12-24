use simpleharness_core::agent::start_with_mail;

use super::*;
use crate::support::letters::{Hold, Letterbox, Told, to_the_end};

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
  let is_full = async {
    // Nobody hears it, so it stands still in the middle of them.
    while events.len() < events.max_capacity() {
      tokio::task::yield_now().await;
    }
  };
  timeout(Duration::from_secs(60), is_full)
    .await
    .expect("it is full in time");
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
