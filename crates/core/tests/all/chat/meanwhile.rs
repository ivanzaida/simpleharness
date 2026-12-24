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
    letters.put(8, "And be quick.", Vec::new());
    hold.let_go();
  };
  let (_, (told, end)) = tokio::join!(put, finish(kept.api(&model.url), &hold, &letters, None));
  assert!(matches!(end, End::Done), "{end:?}");
  let is_after = |told: &&Told| !matches!(told, Told::Step(Step::Context(_) | Step::Usage(_)));
  let behind: Vec<_> = told.iter().filter(is_after).skip(2).collect();
  let [
    Told::Step(Step::ToolResult { .. }),
    Told::Took(7),
    Told::Took(8),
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
  assert_eq!(roles(messages), ["user", "assistant", "tool", "user", "user"]);
  accepted(messages.as_array().unwrap());
  let said = said_by_person(messages);
  assert!(said[1].contains("Also the tests.") && said[1].contains("data:image/png;base64,"));
  assert!(said[2].contains("And be quick."));

  // It is a part of the conversation from then on.
  let id = names(&told);
  let (_, end) = super::finish(kept.api_of_next_runner(&model.url), turn("Sure?", hold, Some(&id))).await;
  assert!(matches!(end, End::Done), "{end:?}");
  let asked = model.asked();
  let messages = &asked[2].body["messages"];
  assert_eq!(said_by_person(messages)[..3], said);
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
