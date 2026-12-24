use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::json;
use simpleharness_link::turn::Ended;

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::under_messages::rows;

const MINUTE: Duration = Duration::from_secs(60);

const OF_THE_CHAT: [&str; 11] = [
  "Transcript",
  "Lines",
  "LineRow",
  "Yours",
  "YourMessage",
  "Byline",
  "ReplyText",
  "StepLine",
  "CopyButton",
  "When",
  "ToTheEnd",
];

fn chat(ended_before: u64) -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  for number in 1..=4 {
    chat.said(&format!("Question {number}"));
    chat.begins(&scene::codex());
    chat.text("I look at it.");
    chat.uses("look", "server__tool", json!({"path": "a"}), "It is done");
    chat.text(&format!("Answer {number}"));
    chat.ends(Ended::Done);
  }
  chat.ends_at(scene::now() - ended_before);
  chat
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen.leave();
  screen.settle();
  screen
}

fn of_the_chat(mut renders: BTreeMap<&'static str, usize>) -> Vec<&'static str> {
  renders.retain(|name, _| OF_THE_CHAT.contains(name));
  renders.into_keys().collect()
}

#[test]
fn quick_a_minute_renders_only_the_times_under_messages_that_say_something_else() {
  for (ended_before, rendered) in [(0, &["When"][..]), (2 * 60 * 60_000, &[])] {
    let stage = Stage::with(scene::world_with(chat(ended_before)));
    let mut screen = opened(&stage);
    let renders = screen.renders(|screen| {
      stage.wait(MINUTE);
      screen.settle();
    });
    assert_eq!(of_the_chat(renders.clone()), rendered, "{renders:?}");
  }
}

#[test]
fn quick_a_word_renders_nothing_under_the_messages() {
  let mut chat = chat(0);
  chat.said("Go on.");
  chat.begins(&scene::codex());
  chat.text("It begins");
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let renders = screen.renders(|screen| {
    stage.chat(CSV, |chat| chat.text(" and goes on"));
    screen.awaits("It begins and goes on");
  });
  assert_eq!(of_the_chat(renders.clone()), ["LineRow", "ReplyText"], "{renders:?}");
  assert_eq!(renders["LineRow"], 1, "{renders:?}");
}

#[test]
fn quick_a_pointer_over_the_chat_renders_only_the_rows_that_come_and_go() {
  let stage = Stage::with(scene::world_with(chat(0)));
  let mut screen = opened(&stage);
  let rows = rows(&screen);
  let (message, reply) = (screen.bounds(&rows[2]), screen.bounds(&rows[3]));
  screen.hover_at(message.x + 200.0, message.y + message.height + 4.0);
  screen.settle();
  let renders = screen.renders(|screen| {
    let mut y = message.y + message.height + 4.0;
    while y < reply.y + reply.height {
      screen.hover_at(message.x + 200.0, y);
      y += 3.0;
    }
  });
  assert!(renders.is_empty(), "it stays on one reply: {renders:?}");

  let renders = screen.renders(|screen| screen.hover_at(message.x + 200.0, message.y + 4.0));
  assert_eq!(of_the_chat(renders.clone()), ["LineRow"], "{renders:?}");
  let renders = screen.renders(|screen| screen.leave());
  assert_eq!(of_the_chat(renders.clone()), ["LineRow"], "{renders:?}");
}
