use std::time::Duration;

use lurq::app::biometry::AuthError;
use simpleharness_link::approval::Mode;
use simpleharness_link::phone::{Answer, Answered, Ask, Asked, Asks, Line, Now, Picked};

use crate::support::computer::{Computer, SEARCH_IN_HEADER, SPEED_UP_SEARCH, WINTER_TIMETABLE};
use crate::support::{App, connected, opens};

fn answers(computer: &Computer) -> Vec<(u64, Answer)> {
  let asked = computer.asked().into_iter().map(|ask| match ask {
    Ask::Answer { question, answer, .. } => (question, answer),
    ask => panic!("{ask:?}"),
  });
  asked.collect()
}

fn opens_a_plan() -> App {
  let mut app = connected();
  app.studio().changes(SEARCH_IN_HEADER, |known| {
    known.chat.now = Now::HasPlan;
    known.asks.push(Asked {
      question: 7,
      who: "DeepSeek".into(),
      what: Asks::Plan {
        title: "Search that finds a stop while you type".into(),
        plan: "1. Write all stops into `stops.json`\n2. Find by the start of each word, also without accents\n3. Add \
               tests for names with a hyphen"
          .into(),
      },
    });
  });
  app.settle();
  app.presses("chat-8");
  app
}

#[test]
fn iphone_asks_for_the_next_thing_when_one_is_allowed() {
  let mut app = opens(WINTER_TIMETABLE);
  assert!(app.shows("Run a Command?"));
  app.picture_of_a_moment("iphone-command");
  app.presses("allow-once");
  assert_eq!(app.iphone.looked(), 1);
  // Its time begins only when the computer has answered.
  app.until("the next thing is asked", |screen| {
    screen.draws_in(Duration::from_millis(700));
    screen.shows("Change a File?")
  });
  app.rests();
  app.picture_of_a_moment("iphone-change");
  app.presses("deny");
  assert_eq!(app.iphone.looked(), 0, "whoever says no needs no face");
  assert!(!app.is_there("deny"));
  let said = [(200, Answer::Allow { in_chat: false }), (201, Answer::Deny)];
  assert_eq!(answers(&app.studio()), said);
}

#[test]
fn iphone_allows_nothing_to_a_stranger() {
  let mut app = opens(WINTER_TIMETABLE);
  app.iphone.sees_a_stranger(AuthError::Failed);
  app.presses("allow-in-chat");
  assert!(app.shows("This was not recognized as you, so nothing was allowed."));
  assert!(app.is_there("allow-once"));
  app.iphone.sees_a_stranger(AuthError::Cancelled);
  app.presses("allow-once");
  assert!(!app.is_there("asks-trouble") && app.is_there("allow-once"));
  assert_eq!(app.studio().asked(), []);

  app.connection.around.kept.asks_the_face(false);
  app.iphone.looked();
  app.presses("allow-in-chat");
  assert_eq!(app.iphone.looked(), 0);
  assert_eq!(answers(&app.studio()), [(200, Answer::Allow { in_chat: true })]);
}

#[test]
fn iphone_asks_again_if_the_answer_was_refused() {
  let mut app = opens(WINTER_TIMETABLE);
  app.studio().refuses(Some("The chat cannot be saved."));
  app.presses("deny");
  app.rests();
  assert!(app.shows("The chat cannot be saved."));
  assert!(app.is_there("review") || app.is_there("deny"));
}

#[test]
fn iphone_puts_away_what_was_answered_at_the_computer() {
  let mut app = opens(WINTER_TIMETABLE);
  app.studio().changes(WINTER_TIMETABLE, |known| {
    known.asks.clear();
    known.chat.now = Now::AtWork;
  });
  app.rests();
  assert!(!app.is_there("allow-once") && !app.is_there("review"));
}

#[test]
fn iphone_leads_back_to_what_was_only_put_away() {
  let mut app = opens(WINTER_TIMETABLE);
  app.presses("sheet-close");
  assert!(!app.is_there("allow-once"));
  assert!(app.shows("Codex wants to run a command"));
  app.picture_of_a_moment("iphone-put-away");
  app.presses("review");
  assert!(app.is_there("allow-once"));
  app.presses("sheet-close");
  app.presses("stop");
  assert!(!app.is_there("waits"));
  assert!(app.shows("Codex was stopped here."));
  let stop = Ask::Stop { chat: WINTER_TIMETABLE };
  assert_eq!(app.studio().asked(), [stop]);
}

#[test]
fn iphone_asks_one_question_after_the_other() {
  let mut app = opens(SPEED_UP_SEARCH);
  assert!(app.shows("Claude Code Asks, 1 of 3"));
  assert!(!app.is_there("question-back"));
  app.presses("answer");
  assert!(app.shows("Claude Code Asks, 1 of 3"), "nothing is chosen");
  app.presses("choice-0");
  app.presses("choice-1");
  app.picture_of_a_moment("iphone-question");
  app.presses("answer");

  assert!(app.shows("Choose all that fit."));
  app.presses("choice-1");
  app.presses("choice-0");
  let own = app.ids("choice-").len() - 1;
  app.presses(&format!("choice-{own}"));
  app.keyboard_comes();
  assert_eq!(app.focus().as_deref(), Some("own-words"));
  app.write("An empty field");
  app.settle();
  app.picture_of_a_moment("iphone-own-words");
  app.presses("own-done");
  app.keyboard_goes();
  assert!(app.shows("An empty field"));
  app.picture_of_a_moment("iphone-question-several");
  app.presses("answer");

  assert!(app.shows("Claude Code Asks, 3 of 3"));
  app.presses("question-back");
  assert!(app.shows("Claude Code Asks, 2 of 3"));
  app.presses("answer");
  app.presses("skip");
  assert!(!app.is_there("skip"));

  let picked = |labels: &[&str], words: Option<&str>| Picked {
    labels: labels.iter().map(|label| (*label).into()).collect(),
    words: words.map(Into::into),
  };
  let all = vec![
    picked(&["Stops and routes"], None),
    picked(&["Names with a hyphen", "Names with accents"], Some("An empty field")),
    Picked::default(),
  ];
  assert_eq!(answers(&app.studio()), [(300, Answer::Picked { all })]);
  assert!(app.shows("Not answered"));
  app.picture_of_a_moment("iphone-answers");
  let lines = app.studio().chat(SPEED_UP_SEARCH).unwrap().lines;
  let Some(Line::Answers { all }) = lines.last() else {
    panic!("{lines:?}");
  };
  assert_eq!(
    all[2],
    Answered {
      said: None,
      ..all[2].clone()
    }
  );
}

#[test]
fn iphone_sends_a_plan_back_with_what_should_be_different() {
  let mut app = opens_a_plan();
  assert!(app.shows("Search that finds a stop while you type"));
  app.picture_of_a_moment("iphone-plan");
  app.begins_to_write_in("different");
  app.keyboard_comes();
  app.write("Leave out the accents, nobody types them.");
  app.settle();
  assert!(!app.is_there("start"));
  app.picture_of_a_moment("iphone-plan-different");
  app.presses("send-back");
  app.rests();
  let different = "Leave out the accents, nobody types them.".into();
  assert_eq!(answers(&app.studio()), [(7, Answer::SendPlanBack { different })]);
}

#[test]
fn iphone_starts_a_plan_that_asks_before_each_edit() {
  let mut app = opens_a_plan();
  app.presses("edits");
  app.picture_of_a_moment("iphone-plan-edits");
  app.presses("edits-1");
  assert!(app.shows("Ask Before Each"));
  app.presses("start");
  assert!(!app.is_there("start"));
  assert_eq!(app.iphone.looked(), 1);
  assert_eq!(answers(&app.studio()), [(7, Answer::StartPlan { allow_edits: false })]);
}

#[test]
fn iphone_changes_the_mode_of_a_chat() {
  let mut app = opens(SEARCH_IN_HEADER);
  app.begins_to_write_in("message");
  app.settle();
  app.presses("agent-choice");
  app.presses("agent-mode");
  app.presses("agent-mode-2");
  let mode = Ask::Mode {
    chat: SEARCH_IN_HEADER,
    mode: Mode::Autopilot,
  };
  assert_eq!(app.studio().asked(), [mode]);
}
