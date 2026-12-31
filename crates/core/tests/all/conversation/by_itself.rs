use simpleharness_link::commands::Command;
use simpleharness_link::goal::{OfGoal, State};
use simpleharness_link::woken::Held;

use super::back::{answers, go_back};
use super::later::{at, looks, morning, now, once, plans_by_itself, plans_unallowed, when};
use super::meanwhile::{Played, read};
use super::picked::codex;
use super::waiting::{Shown, begins_next, begun_by};
use super::woken::{STOPPED, kinds, of_task, tells, until_untold, wakes};
use super::*;
use simpleharness_core::conversation::ToPlan;
use simpleharness_core::times::Rule;

async fn ends_so_often(shown: &mut Shown, turns: &mut usize) {
  *turns += 1;
  shown.until_ended(*turns).await;
}

#[tokio::test]
async fn by_itself_an_agent_goes_on_twenty_times_with_tasks_and_plans_together() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let mut turns = 0;
  let agent = Script::new((0..23).map(|_| answers("And the next one.")));
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  ends_so_often(&mut shown, &mut turns).await;
  plans_unallowed(&chat, "Look at the log.", &when("2026-12-10T09:00", None)).await;
  for task in 0..19 {
    tells(&chat, "Codex", &of_task(task));
    assert!(wakes(&chat, by("Codex", &agent)).await);
    ends_so_often(&mut shown, &mut turns).await;
  }
  assert!(looks(&chat, &morning(0)).await);
  begins_next(&chat, by("Codex", &agent)).await;
  ends_so_often(&mut shown, &mut turns).await;
  tells(&chat, "Codex", &of_task(20));
  until_untold(&mut shown, &[(20, Some(Held::Enough(20)))]).await;
  assert!(!chat.is_answering());

  once(&chat, "Mine.", "2026-12-10T10:00").await;
  assert!(looks(&chat, &at("2026-12-10T10:00")).await);
  begins_next(&chat, by("Codex", &agent)).await;
  ends_so_often(&mut shown, &mut turns).await;
  assert_eq!(
    kinds(&shown.entries)[63..],
    ["woken [20]", "says Mine.", "begins Codex", "ends done"]
  );
  tells(&chat, "Codex", &of_task(21));
  assert!(
    wakes(&chat, by("Codex", &agent)).await,
    "what the person has planned is a word of theirs"
  );
}

#[tokio::test]
async fn by_itself_an_agent_goes_on_more_than_twenty_times_while_a_goal_is_at_work() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new((0..30).map(|_| answers("And the next one.")));
  let sets_goal = Message {
    command: Some(Command::Goal),
    ..message("/goal All tests pass")
  };
  chat.say(sets_goal, codex(&agent)).await.unwrap();
  let mut turns = 0;
  ends_so_often(&mut shown, &mut turns).await;
  for task in 0..25 {
    tells(&chat, "Codex", &of_task(task));
    assert!(wakes(&chat, by("Codex", &agent)).await);
    ends_so_often(&mut shown, &mut turns).await;
  }
  assert_eq!(chat.goal().unwrap().state, State::AtWork);

  chat.change_goal(OfGoal::Pause, None).await.unwrap();
  tells(&chat, "Codex", &of_task(25));
  until_untold(&mut shown, &[(25, Some(Held::Enough(20)))]).await;
  assert!(!chat.is_answering() && chat.next_to_wake().is_none());
}

#[tokio::test]
async fn by_itself_a_planned_message_goes_after_a_stop_and_leaves_the_chat_quiet() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([plans_by_itself(&chat), answers("Both."), answers("Yes.")]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  shown.until_ended(1).await;
  in_time(chat.stop()).await;
  tells(&chat, "Codex", &of_task(1));
  until_untold(&mut shown, &[(1, STOPPED)]).await;
  assert!(looks(&chat, &morning(0)).await);
  begins_next(&chat, by("Codex", &agent)).await;
  shown.until_ended(2).await;
  let prompt = agent.prompts().pop().unwrap();
  let (from_app, planned) = prompt.split_once("\n\nThis is the new message to you:\n\n").unwrap();
  assert!(from_app.contains("printed by 1"), "{prompt}");
  assert!(planned.starts_with("[`Codex` has planned this message"), "{prompt}");
  assert!(!prompt.contains("the user's new message"), "{prompt}");

  tells(&chat, "Codex", &of_task(2));
  until_untold(&mut shown, &[(2, STOPPED)]).await;
  assert!(
    chat.next_to_wake().is_none(),
    "the person has not said anything since the stop"
  );
}

#[tokio::test]
async fn by_itself_an_agent_reads_in_one_step_of_a_task_and_what_was_planned() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let (first, mut plays) = Played::new();
  let agent = Script::taking([first]);
  chat.say(message("Go."), by("Codex", &agent)).await.unwrap();
  let to_plan = ToPlan {
    message: message("Look."),
    by: begun_by("Codex"),
    rule: Rule::of(&when("2026-12-10T09:00", None), &now()).unwrap(),
    agent: Some("Codex".into()),
  };
  let planned = chat.plan(to_plan, &now()).await.unwrap();
  tells(&chat, "Codex", &of_task(1));
  until_untold(&mut shown, &[(1, None)]).await;
  assert_ne!(
    shown.untold[0].number, planned.number,
    "a planned one keeps its number when it waits"
  );
  assert!(!looks(&chat, &morning(0)).await);
  plays.sends(read("a")).await;
  let given = plays.looks().await;
  let [from_app, letter] = &given[..] else {
    panic!("{given:?}")
  };
  assert!(
    from_app.text.ends_with("\n\nWhat was sent to you meanwhile comes now."),
    "{}",
    from_app.text
  );
  assert!(letter.text.starts_with("[`Codex` has planned"), "{}", letter.text);
  plays.has(from_app).await;
  plays.has(letter).await;
  drop(plays);
  shown.until_ended(1).await;
  let expected = [
    "says Go.",
    "begins Codex",
    "woken meanwhile [1]",
    "says meanwhile Look.",
    "ends done",
  ];
  assert_eq!(kinds(&shown.entries), expected);
}

#[tokio::test]
async fn by_itself_nothing_goes_when_somebody_goes_back_before_both() {
  let runner = Runner::new().await;
  let chat = runner.chat().await;
  let mut shown = Shown::of(&chat);
  let agent = Script::new([answers("Yes."), plans_by_itself(&chat)]);
  for (words, turn) in [("One", 1), ("Two", 2)] {
    chat.say(message(words), by("Codex", &agent)).await.unwrap();
    shown.until_ended(turn).await;
  }
  tells(&chat, "Codex", &of_task(1));
  until_untold(&mut shown, &[(1, None)]).await;
  chat.hold_back();
  shown.until(|shown| shown.planned.len() == 1).await;
  let two = shown.entries.iter().rfind(|entry| matches!(entry.what, What::Said(_)));
  go_back(&chat, two.unwrap().number).await.unwrap();
  shown
    .until(|shown| shown.planned.is_empty() && shown.untold.is_empty())
    .await;
  assert!(!looks(&chat, &morning(0)).await && !chat.is_answering());
}
