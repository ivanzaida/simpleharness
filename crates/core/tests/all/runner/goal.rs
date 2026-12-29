use std::sync::Arc;

use serde_json::json;
use simpleharness_core::work::Work;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Message, Now};
use simpleharness_link::commands::Command;
use simpleharness_link::goal::{Check, Goal, LONGEST, OfGoal, Run, State, Why};
use simpleharness_link::messages::Ask;
use simpleharness_link::serve::Service;
use simpleharness_link::turn::Ended;
use tokio::runtime::{Handle, Runtime};
use tokio_util::sync::CancellationToken;

use super::near::{Near, near, near_in};
use super::screen::{Screen, is_a_sentence, soon, with};
use super::{means, project};
use crate::support::model::{Model, Say};

pub fn sets_goal(chat: ChatId, account: &str, text: &str) -> Ask {
  Ask::Say {
    thinking_since: None,
    chat,
    message: Message {
      text: text.into(),
      images: Vec::new(),
      command: Some(Command::Goal),
    },
    with: with(account),
    place: None,
  }
}

pub fn judged(holds: bool, why: &str) -> Say {
  Say::text(&json!({"holds": holds, "why": why}).to_string())
}

fn goal(screen: &Screen, chat: ChatId) -> Option<&Goal> {
  screen.open[&chat].goal.as_ref()
}

async fn until_goal(screen: &mut Screen, chat: ChatId, state: State) {
  screen
    .until(|screen| goal(screen, chat).is_some_and(|goal| goal.state == state))
    .await;
}

#[test]
fn runner_leads_a_goal_on_though_no_window_is_there() {
  near(Arc::new(OfSettings), async |near| {
    let go = CancellationToken::new();
    let script = [
      Say::text("I begin."),
      Say::after(&go, judged(false, "Two tests fail.")),
      Say::text("I go on."),
      judged(true, "All pass."),
    ];
    let (mut screen, model, account, project) = near.set_up(script).await;
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.done(sets_goal(chat, &account, "/goal All tests pass")).await;
    until_goal(&mut screen, chat, State::Checking).await;
    drop(screen);
    go.cancel();
    // The runner would end at the first moment in which nothing works.
    super::near::until(|| !near.work.works()).await;
    let mut screen = Screen::following(near).await;
    screen.open(chat).await;
    until_goal(&mut screen, chat, State::Reached).await;
    assert_eq!(screen.open[&chat].ends(), [Ended::Done, Ended::Done]);
    assert_eq!(model.asked().len(), 4);

    screen
      .done(Ask::Goal {
        chat,
        does: OfGoal::End,
      })
      .await;
    screen.until(|screen| goal(screen, chat).is_none()).await;
    let gone = screen
      .refused(Ask::Goal {
        chat,
        does: OfGoal::Pause,
      })
      .await;
    is_a_sentence(&gone);
  });
}

#[test]
fn runner_refuses_a_goal_that_nobody_can_check() {
  near(Arc::new(OfSettings), async |near| {
    let (screen, model, account, project) = near.set_up([]).await;
    let chat = screen.begin(&project, None).await;
    let long = format!("/goal {}", "a".repeat(LONGEST + 1));
    for text in ["/goal", "/goal  \n", &long, "All tests pass"] {
      is_a_sentence(&screen.refused(sets_goal(chat, &account, text)).await);
    }
    let does = OfGoal::CheckWith(Check::Command(Run::in_folder_of_chat("  ")));
    is_a_sentence(&screen.refused(Ask::Goal { chat, does }).await);
    assert!(model.asked().is_empty());
  });
}

async fn works_on_a_goal(near: &Near) -> (ChatId, String, Model) {
  let never = CancellationToken::new();
  let script = [Say::after(&never, Say::text("Too late.")), judged(true, "All pass.")];
  let (mut screen, model, account, project) = near.set_up(script).await;
  let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
  screen.open(chat).await;
  screen.done(sets_goal(chat, &account, "/goal All tests pass")).await;
  let does = OfGoal::CheckWith(Check::Command(Run::in_folder_of_chat("exit 0")));
  screen.done(Ask::Goal { chat, does }).await;
  super::near::until(|| model.asked().len() == 1).await;
  (chat, account, model)
}

#[derive(Clone, Copy)]
enum Ends {
  Closed,
  LetGo,
  Crashed,
}

#[test]
fn goal_is_kept_when_the_runner_ends_or_crashes_and_goes_on_with_a_word() {
  for ends in [Ends::Closed, Ends::LetGo, Ends::Crashed] {
    let folder = tempfile::tempdir().unwrap();
    let runtime = Runtime::new().unwrap();
    let (chat, account, model) = runtime.block_on(async {
      std::fs::create_dir_all(folder.path().join("data")).unwrap();
      let near = Near {
        work: Arc::new(
          Work::open(&folder.path().join("data"), means(Arc::new(OfSettings)))
            .await
            .unwrap(),
        ),
        folder: folder.path().into(),
      };
      let (chat, account, model) = works_on_a_goal(&near).await;
      let mut begun = (chat, account, Some(model));
      match ends {
        Ends::Closed => {
          soon(near.work.close()).await;
          super::near::until(|| !near.work.works()).await;
        }
        Ends::LetGo => {
          let alive = Handle::current().metrics();
          drop(near);
          drop(begun.2.take());
          // One of them still saves what the chat has come to.
          super::near::until(|| alive.num_alive_tasks() == 0).await;
        }
        Ends::Crashed => {}
      }
      begun
    });
    runtime.shutdown_timeout(std::time::Duration::from_secs(10));
    drop(model);

    near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
      let model = Model::start([]).await;
      let mut screen = Screen::following(near).await;
      screen.open(chat).await;
      until_goal(&mut screen, chat, State::StandsStill(Why::Interrupted)).await;
      let kept = goal(&screen, chat).unwrap();
      assert_eq!(kept.condition, "All tests pass");
      assert_eq!(kept.check, Check::Command(Run::in_folder_of_chat("exit 0")));
      assert_eq!(kept.since, None);
      assert_ne!(screen.now(chat), Some(Now::Working));
      let does = OfGoal::GoOn(with(&account));
      screen.done(Ask::Goal { chat, does }).await;
      until_goal(&mut screen, chat, State::Reached).await;
      assert!(model.asked().is_empty(), "a command needs no model");
    });
  }
}

#[test]
fn goal_of_a_project_that_is_gone_says_why_it_cannot_go_on() {
  near(Arc::new(OfSettings), async |near| {
    let go = CancellationToken::new();
    let script = [Say::after(&go, Say::text("I begin.")), judged(false, "Two tests fail.")];
    let (mut screen, _model, account, id) = near.set_up(script).await;
    let chat = screen.begin(&id, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.done(sets_goal(chat, &account, "/goal All tests pass")).await;
    std::fs::remove_dir_all(project(&near.folder)).unwrap();
    go.cancel();
    let has_stopped =
      |screen: &Screen| goal(screen, chat).is_some_and(|goal| matches!(goal.state, State::StandsStill(Why::Failed(_))));
    screen.until(has_stopped).await;
  });
}

#[test]
fn goal_goes_on_with_all_that_waits_in_one_turn() {
  near(Arc::new(OfSettings), async |near| {
    let go = CancellationToken::new();
    let script = [
      Say::after(&go, Say::text("I begin.")),
      Say::text("Both are done."),
      judged(true, "All pass."),
    ];
    let (mut screen, model, account, project) = near.set_up(script).await;
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.done(sets_goal(chat, &account, "/goal All tests pass")).await;
    for words in ["Make it red.", "Make it blue."] {
      screen.say(chat, &account, words).await;
    }
    go.cancel();
    until_goal(&mut screen, chat, State::Reached).await;
    assert_eq!(screen.open[&chat].ends(), [Ended::Done, Ended::Done]);
    let asked = model.asked();
    assert_eq!(asked.len(), 3);
    let messages = asked[1].body["messages"].as_array().unwrap();
    let is_of_user = |words: &str| {
      let mut all = messages.iter().filter(|message| message["role"] == "user");
      all.any(|message| {
        message["content"]
          .to_string()
          .contains(&format!("<message>\\n{words}\\n</message>"))
      })
    };
    assert!(
      is_of_user("Make it red.") && is_of_user("Make it blue."),
      "{messages:#?}"
    );
  });
}
