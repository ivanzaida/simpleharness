use simpleharness_core::conversation::{Cover, ToPlan};
use simpleharness_core::times::Rule;
use simpleharness_link::woken::OfTask;

use super::back::answers;
use super::later::{looks, morning, now, when};
use super::meanwhile::{Played, read};
use super::memory::Secrets;
use super::waiting::{begins_next, begun_by};
use super::woken::{of_task, tells, wakes};
use super::*;

const UNREAD: &str = "The secrets cannot be read.";

fn hiding(agent: &Arc<Script>) -> Answerer {
  Answerer {
    around: Arc::new(Secrets(Ok(()))),
    ..by("Codex", agent)
  }
}

fn not_hiding(agent: &Arc<Script>) -> Answerer {
  Answerer {
    around: Arc::new(Secrets(Err(UNREAD.into()))),
    ..by("Codex", agent)
  }
}

#[tokio::test]
async fn conversation_told_after_a_lost_session_has_no_secret_but_in_the_new_message() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    does(vec![session("old"), text("I take hun"), text("ter2.")]),
    fails(vec![], lost()),
    answers("Done."),
  ]);
  window.ask("Take hunter2.", by("Codex", &agent)).await;
  window.ask("Now use hunter2.", hiding(&agent)).await;
  let prompts = agent.prompts();
  assert_eq!(prompts[1], "Now use hunter2.");
  let told = &prompts[2];
  assert!(told.contains("[User]\nTake ●●●.\n\n[Codex]\nI take ●●●"), "{told}");
  assert!(told.ends_with("\n\nNow use hunter2."), "{told}");
  assert_eq!(told.matches("hun").count(), 1, "{told}");
}

#[tokio::test]
async fn conversation_is_not_told_if_the_secrets_cannot_be_read_and_goes_on_where_nothing_is_told() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let agent = Script::new([
    does(vec![session("s"), text("I use hunter2.")]),
    answers("Again."),
  ]);
  window.ask("Take hunter2.", not_hiding(&agent)).await;
  window.ask("And again.", not_hiding(&agent)).await;
  assert_eq!(agent.prompts(), ["Take hunter2.", "And again."]);
  let other = Script::new([]);
  let joins = Answerer {
    name: "DeepSeek".into(),
    ..not_hiding(&other)
  };
  let entries = window.ask("What was that?", joins).await;
  let Some(What::Ended(Ended::Failed(failure))) = entries.last().map(|entry| &entry.what) else {
    panic!("{entries:?}")
  };
  assert_eq!(failure.told.sentence, format!("The agent could not begin: {UNREAD}"));
  assert!(other.prompts().is_empty());
}

#[tokio::test]
async fn conversation_told_a_planned_message_has_no_secret_in_it() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut window = Window::new(chat.clone(), 0);
  let plans = async |words: &str, at: &str| {
    let to_plan = ToPlan {
      message: message(words),
      by: begun_by("Codex"),
      rule: Rule::of(&when(at, None), &now()).unwrap(),
      agent: Some("Codex".into()),
    };
    chat.plan(to_plan, &now()).await.unwrap();
  };
  plans("Look at hunter2.", "2026-12-10T09:00").await;
  let (works, mut plays) = Played::new();
  let agent = Script::taking([does(vec![session("s"), text("I see.")]), works]);
  assert!(looks(&chat, &morning(0)).await);
  begins_next(&chat, hiding(&agent)).await;
  window.see().await;
  let prompt = &agent.prompts()[0];
  assert!(prompt.ends_with("\n\nLook at ●●●."), "{prompt}");

  chat.say(message("Use hunter2."), hiding(&agent)).await.unwrap();
  plans("Test hunter2.", "2026-12-10T09:05").await;
  assert!(!looks(&chat, &morning(5)).await);
  plays.sends(read("a")).await;
  let given = plays.takes().await;
  assert_eq!(given.len(), 1, "{given:?}");
  assert!(given[0].text.ends_with("\n\nTest ●●●."), "{}", given[0].text);
  drop(plays);
  window.see().await;
  assert_eq!(agent.prompts()[1], "Use hunter2.");
}

#[tokio::test]
async fn conversation_told_of_a_task_has_no_secret_also_in_the_middle_of_a_turn() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut window = Window::new(chat.clone(), 0);
  let (works, mut plays) = Played::new();
  let agent = Script::taking([answers("I wait."), answers("I see."), works]);
  window.ask("Test it.", hiding(&agent)).await;
  let of = |task| OfTask {
    printed: "It printed hunter2.".into(),
    ..of_task(task)
  };
  tells(&chat, "Codex", &of(1));
  assert!(wakes(&chat, hiding(&agent)).await);
  window.see().await;
  let prompt = &agent.prompts()[1];
  assert!(prompt.contains("It printed ●●●."), "{prompt}");
  assert!(!prompt.contains("hunter2"), "{prompt}");

  chat.say(message("Go on."), hiding(&agent)).await.unwrap();
  plays.sends(read("a")).await;
  tells(&chat, "Codex", &of(2));
  let given = plays.takes().await;
  assert_eq!(given.len(), 1, "{given:?}");
  assert!(given[0].text.contains("It printed ●●●."), "{}", given[0].text);
  assert!(!given[0].text.contains("hunter2"), "{}", given[0].text);
  drop(plays);
  window.see().await;
}

#[tokio::test]
async fn conversation_told_to_a_judge_has_no_half_of_a_secret_that_is_cut() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let printed = format!("{}hunter2{}", "a".repeat(1_330), "b".repeat(50_000));
  let agent = Script::new([does(vec![
    text("It printed hun"),
    call("c1", "read_file", "hunter2.rs"),
    result("c1", ToolAnswer::ok(printed)),
    text("ter2."),
  ])]);
  window.ask("Take hunter2.", by("Codex", &agent)).await;
  let cover: Cover = Arc::new(|text| text.replace("hunter2", "●●●"));
  let told = window.chat.told_to_a_judge(cover).await.unwrap();
  assert!(told.contains("Take ●●●.") && told.contains("●●●.rs"), "{told}");
  assert!(!told.contains("hun") && !told.contains("ter2"), "{told}");
}
