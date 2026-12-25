use simpleharness_core::question::AskedInPage;
use simpleharness_link::messages::Until;

use super::back::answers;
use super::*;

pub fn sign_in() -> AskedInPage {
  AskedInPage {
    call: 5,
    site: "https://harbour-office.example".into(),
    words: "Please sign in.".into(),
  }
}

fn asks_to_sign_in(chat: &Chat) -> Part {
  asks(chat.questions(), async |questions| {
    format!("{:?}", questions.ask_in_page(&who(), sign_in()).await)
  })
}

async fn question(chat: &Chat, after: u64) -> u64 {
  let entries = up_to(&mut chat.watch(after), |what| matches!(what, What::Asked { .. })).await;
  let asked = asked(&entries);
  let What::Asked { question, .. } = &asked.what else {
    unreachable!()
  };
  assert_eq!(*question, Question::InPage(sign_in()));
  asked.number
}

#[tokio::test]
async fn conversation_retells_what_the_person_was_asked_in_a_page() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let agent = Script::new([
    asks_to_sign_in(&chat),
    asks_to_sign_in(&chat),
    answers("Three."),
    answers("Four."),
  ]);
  let mut window = Window::new(chat.clone(), 0);
  for done in [true, false] {
    chat.say(message("Look."), by("Codex", &agent)).await.unwrap();
    let question = question(&chat, window.last).await;
    chat.answer(question, Reply::InPage { done }).unwrap();
    window.see().await;
  }
  window.ask("And you?", by("Claude Code", &agent)).await;
  runner.is_quiet().await;
  let through = Until::ThroughReply(window.last);
  let copied = in_time(runner.chats.begin_from(chat.id(), through)).await.unwrap().chat;
  let copied = runner.chats.chat(copied.id).await.unwrap();
  let last = copied.newest();
  Window::new(copied, last).ask("And here?", by("DeepSeek", &agent)).await;
  for told in &agent.prompts()[2..] {
    for answer in ["done", "not now"] {
      let line = format!("(was asked in a page at https://harbour-office.example: \"Please sign in.\": {answer})");
      assert_eq!(told.matches(&line).count(), 1, "{told}");
    }
  }
}

#[tokio::test]
async fn conversation_forgets_what_was_asked_in_a_page_with_the_runner() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let id = chat.id();
  let agent = Script::new([asks_to_sign_in(&chat)]);
  chat.say(message("Look."), by("Codex", &agent)).await.unwrap();
  let question = question(&chat, 0).await;
  runner.has_saved("in_page").await;
  // A copy of the file as it is now is what a runner that was killed leaves behind.
  let left = tempfile::tempdir().unwrap();
  runner
    .look()
    .execute("VACUUM INTO ?", [left.path().join("a.db").to_str().unwrap()])
    .unwrap();
  let next = Runner::on(left).await;
  let chat = next.chats.chat(id).await.unwrap();
  let rest = story(&to_the_end(&mut chat.watch(question)).await);
  assert_eq!(rest, [What::Withdrawn { question }, What::Ended(Ended::Interrupted)]);
  assert!(matches!(
    chat.answer(question, Reply::InPage { done: true }),
    Err(ChatError::Answered)
  ));
}
