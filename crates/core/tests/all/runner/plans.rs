use std::sync::Arc;

use serde_json::json;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Now, Question, Reply, What};
use simpleharness_link::messages::Ask;
use simpleharness_link::question::PlanReply;
use simpleharness_link::turn::Ended;

use super::means;
use super::near::{near, near_in};
use super::screen::{Screen, is_a_sentence};
use crate::support::model::Say;

fn shows() -> Say {
  Say::call(
    "present_plan",
    json!({"title": "Skip blank lines", "plan": "1. Skip them."}),
  )
}

async fn shown(screen: &mut Screen, chat: ChatId) -> u64 {
  let plan = |screen: &Screen| {
    let mut entries = screen.open[&chat].entries.iter();
    let is_plan = |what: &What| {
      matches!(
        what,
        What::Asked {
          question: Question::Plan(_),
          ..
        }
      )
    };
    entries.find(|entry| is_plan(&entry.what)).map(|entry| entry.number)
  };
  screen.until(|screen| plan(screen).is_some()).await;
  plan(screen).unwrap()
}

fn starts(chat: ChatId, question: u64) -> Ask {
  Ask::Answer {
    chat,
    question,
    reply: Reply::Plan(PlanReply::Start { allow_edits: true }),
  }
}

#[test]
fn present_plan_is_answered_in_one_window_and_all_show_it() {
  near(Arc::new(OfSettings), async |near| {
    let write = Say::call("write_file", json!({"path": "a.txt", "content": "a"}));
    let script = [shows(), write, Say::text("Done.")];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let mut other = Screen::following(near).await;
    let chat = one.begin(&project, Some(Mode::Read)).await;
    one.open(chat).await;
    other.open(chat).await;
    one.say(chat, &account, "Fix it.").await;
    let question = shown(&mut one, chat).await;
    assert_eq!(shown(&mut other, chat).await, question);

    other.done(starts(chat, question)).await;
    is_a_sentence(&one.refused(starts(chat, question)).await);
    for screen in [&mut one, &mut other] {
      screen.until_ended(chat, 1).await;
      screen
        .until(|screen| screen.shown(chat).chat.mode == Mode::Write && screen.now(chat) == Some(Now::Idle))
        .await;
      let whats = screen.open[&chat].entries.iter().map(|entry| &entry.what);
      let asked = whats.filter(|what| matches!(what, What::Asked { .. }));
      assert_eq!(asked.count(), 1, "it edits without a question");
    }
  });
}

#[test]
fn present_plan_that_a_runner_has_left_open_takes_no_answer() {
  let folder = tempfile::tempdir().unwrap();
  let (mut chat, mut question) = (0, 0);
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let (mut screen, _model, account, project) = near.set_up([shows()]).await;
    chat = screen.begin(&project, Some(Mode::Read)).await;
    screen.open(chat).await;
    screen.say(chat, &account, "Fix it.").await;
    question = shown(&mut screen, chat).await;
  });
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let mut screen = Screen::following(near).await;
    screen.open(chat).await;
    screen.until_ended(chat, 1).await;
    let opened = &screen.open[&chat];
    assert_ne!(opened.ends(), [Ended::Done]);
    assert!(
      opened
        .entries
        .iter()
        .any(|entry| entry.what == What::Withdrawn { question })
    );
    let refusal = screen.refused(starts(chat, question)).await;
    is_a_sentence(&refusal);
    assert!(refusal.told.sentence.contains("no longer waits"), "{refusal:?}");
    assert_eq!(screen.shown(chat).chat.mode, Mode::Read);
  });
}
