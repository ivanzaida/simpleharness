use std::collections::BTreeMap;
use std::time::Duration;

use lurq::app::theme::MotionDuration;
use serde_json::json;
use simpleharness_link::turn::Ended;

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::under_messages::rows;

const MINUTE: Duration = Duration::from_secs(60);

const OF_THE_CHAT: [&str; 12] = [
  "Transcript",
  "Lines",
  "LineRow",
  "UnderRow",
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
  screen.hold_still();
  let rows = rows(&screen);
  let (message, reply) = (screen.bounds(&rows[2]), screen.bounds(&rows[3]));
  let (x, below) = (reply.x + 200.0, message.y + message.height + 8.0);
  screen.hover_at(x, below + 4.0);
  screen.rest();
  let renders = screen.renders(|screen| {
    let mut y = below + 4.0;
    while y < reply.y + reply.height {
      screen.hover_at(x, y);
      y += 3.0;
    }
  });
  assert!(renders.is_empty(), "it stays on one reply: {renders:?}");

  let on_message = (message.x + 4.0, message.y + 4.0);
  let beside_it = (x, message.y + 4.0);
  for to in [Some(on_message), Some(beside_it), Some((x, below + 4.0)), None] {
    let renders = screen.renders(|screen| match to {
      Some((x, y)) => screen.hover_at(x, y),
      None => screen.leave(),
    });
    assert_eq!(renders, [("UnderRow", 1)].into(), "{to:?}");
    let fades = screen.renders(|screen| {
      let whole = screen.lasts(MotionDuration::Base);
      for _ in 0..4 {
        screen.after(whole / 4);
      }
    });
    assert!(fades.is_empty(), "{fades:?}");
  }
}
