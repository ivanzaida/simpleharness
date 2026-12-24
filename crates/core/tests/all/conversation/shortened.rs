use simpleharness_core::agent::ChatApi;
use simpleharness_core::event::SumsUp;
use simpleharness_core::secret::Secret;
use simpleharness_link::messages::Until;

use super::back::{all, go_back, number};
use super::*;
use crate::chat::shortening::{LISTED, MODEL, SUMMARY, Says, Small, WISH, long, said};

fn deep_seek(runner: &Runner, small: &Small) -> Answerer {
  let api = ChatApi::new("DeepSeek", &small.url, Secret::new("a-key"));
  Answerer {
    agent: Arc::new(api.with_sessions(runner.store.clone())),
    model: Some(MODEL.into()),
    ..by("DeepSeek", &Script::new([]))
  }
}

async fn three_turns_and_a_summary(runner: &Runner, last: Vec<Says>) -> (Small, Window, Vec<Entry>) {
  let answers = [
    said(&long("First answer.", 13_000)),
    said(&long("Second answer.", 13_000)),
    said(SUMMARY),
    said("Third answer."),
  ];
  let small = Small::start(LISTED, answers.into_iter().chain(last)).await;
  let mut window = Window::new(runner.chat().await, 0);
  let mut entries = Vec::new();
  for text in [WISH, "Two?", "Three?"] {
    entries.extend(window.ask(text, deep_seek(runner, &small)).await);
    assert_eq!(entries.last().unwrap().what, What::Ended(Ended::Done));
  }
  assert_eq!(small.questions().len(), 1);
  runner.is_quiet().await;
  (small, window, entries)
}

#[track_caller]
fn has_the_first_two_turns(told: &str) {
  for said in [
    WISH,
    &long("First answer.", 13_000),
    "Two?",
    &long("Second answer.", 13_000),
  ] {
    assert!(told.contains(said.trim_end()), "{said}: {told}");
  }
  assert!(!told.contains(SUMMARY), "{told}");
}

#[tokio::test]
async fn conversation_shows_that_it_was_summed_up_and_keeps_all() {
  let runner = Runner::new().await;
  let (_small, window, entries) = three_turns_and_a_summary(&runner, vec![]).await;
  let sums_up = |how| What::Step(Step::SumsUp(how));
  let begun = number(&entries, |what| *what == sums_up(SumsUp::Begun));
  assert!(number(&entries, |what| *what == What::Said("Three?".into())) < begun);
  assert!(begun < number(&entries, |what| *what == sums_up(SumsUp::Done)));
  let id = window.chat.id();
  drop(window);
  let runner = runner.restart().await;
  let chat = runner.chats.chat(id).await.unwrap();
  assert_eq!(story(&all(&chat).await), story(&entries));
}

#[tokio::test]
async fn conversation_goes_back_to_before_a_summary() {
  let runner = Runner::new().await;
  let (small, window, entries) = three_turns_and_a_summary(&runner, vec![said("Fourth answer.")]).await;
  let third = number(&entries, |what| *what == What::Said("Three?".into()));
  go_back(&window.chat, third).await.unwrap();
  let mut window = Window::new(window.chat.clone(), window.chat.newest());
  let entries = window.ask("Four?", deep_seek(&runner, &small)).await;
  assert_eq!(entries.last().unwrap().what, What::Ended(Ended::Done));
  let asked = small.asked().pop().unwrap().body["messages"].clone();
  let told = asked[0]["content"].as_str().unwrap();
  has_the_first_two_turns(told);
  assert!(told.ends_with("Four?") && !told.contains("Three?"), "{told}");
}

#[tokio::test]
async fn conversation_begins_from_a_message_before_a_summary() {
  let runner = Runner::new().await;
  let last = vec![said("Of a copy."), said("Of a copy."), said("Of the old one.")];
  let (small, mut window, entries) = three_turns_and_a_summary(&runner, last).await;
  let first = entries
    .iter()
    .find(|entry| entry.what == What::Ended(Ended::Done))
    .unwrap();
  for (last, knows) in [(first, 1), (entries.last().unwrap(), 3)] {
    let until = Until::ThroughReply(last.number);
    let copy = in_time(runner.chats.begin_from(window.chat.id(), until)).await.unwrap();
    let copy = runner.chats.chat(copy.chat.id).await.unwrap();
    let known = all(&copy).await;
    let messages = known.iter().filter(|entry| matches!(entry.what, What::Said(_)));
    assert_eq!(messages.count(), knows);
    let mut copy = Window::new(copy.clone(), copy.newest());
    copy.ask("In the copy?", deep_seek(&runner, &small)).await;
    let asked = small.asked().pop().unwrap().body["messages"].clone();
    let told = asked[0]["content"].as_str().unwrap();
    assert!(
      told.contains(long("First answer.", 13_000).trim_end()) && told.ends_with("In the copy?"),
      "{told}"
    );
    assert_eq!(
      (told.contains("Second answer."), told.contains(SUMMARY)),
      (knows == 3, false),
      "{told}"
    );
  }

  window.ask("In the old one?", deep_seek(&runner, &small)).await;
  let told = small.asked().pop().unwrap().text();
  assert!(told.contains(SUMMARY) && told.contains("Third answer."), "{told}");
  assert!(
    !told.contains("First answer.") && !told.contains("In the copy?"),
    "{told}"
  );
}

#[tokio::test]
async fn conversation_tells_the_next_agent_all_that_was_summed_up() {
  let runner = Runner::new().await;
  let (small, mut window, _) = three_turns_and_a_summary(&runner, vec![said("Fifth answer.")]).await;
  let codex = Script::new([does(vec![text("Fourth answer.")])]);
  window.ask("Four?", by("Codex", &codex)).await;
  let told = codex.prompts().pop().unwrap();
  has_the_first_two_turns(&told);
  assert!(told.contains("Third answer."), "{told}");
  assert_eq!(told.matches("[DeepSeek]").count(), 3, "{told}");

  window.ask("Five?", deep_seek(&runner, &small)).await;
  let told = small.asked().pop().unwrap().text();
  assert!(told.contains(SUMMARY) && told.contains("Fourth answer."), "{told}");
  assert!(!told.contains("First answer."), "{told}");
}
