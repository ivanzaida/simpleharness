use std::time::Duration;

use lurq::app::theme::MotionDuration;
use lurq::core::ElementRect;
use serde_json::json;
use simpleharness::chat::transcript::{Transcript, TranscriptProps};
use simpleharness_link::chat::{Message, What};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind};
use simpleharness_ui::screen::time;

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, Far};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const ROW: f32 = 24.0;
const GAP: f32 = 8.0;
const ABOVE_THE_ROW: f32 = 12.0;
const BELOW_THE_ROW: f32 = 4.0;
const BETWEEN: f32 = GAP + ROW + GAP;
const REST: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);

fn with(chat: Conversation) -> Stage {
  Stage::with(scene::world_with(chat))
}

fn empty() -> Conversation {
  Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0)
}

fn asked() -> Conversation {
  let mut chat = empty();
  chat.said("Check it.");
  chat.begins(&scene::codex());
  chat
}

#[test]
fn under_messages_say_always_on_which_phone_one_was_written() {
  let mut chat = asked();
  chat.text("All is well.");
  chat.ends(Ended::Done);
  chat.said_as(&Message {
    text: "From the sofa.".into(),
    device: Some("Kim’s iPhone".into()),
    ..Message::default()
  });
  let stage = with(chat);
  let mut screen = opened(&stage);
  let froms = |screen: &Screen<'_>| {
    let mut ids = screen.ids("under-");
    ids.retain(|id| id.ends_with("-from"));
    ids
  };
  let from = froms(&screen);
  assert_eq!(from.len(), 1, "nothing is said of what was written here: {from:?}");
  assert_eq!(screen.text(&from[0]), "From Kim’s iPhone");
  assert!(screen.is_seen(&from[0]), "without the pointer on it");

  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  screen.picture("message-from-a-phone");
}

pub fn rows(screen: &Screen<'_>) -> Vec<String> {
  let mut rows = screen.ids("under-");
  rows.retain(|id| id["under-".len()..].parse::<u64>().is_ok());
  rows
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.hold_still();
  screen.open(CSV);
  screen.settle();
  screen
}

#[track_caller]
fn bottom(screen: &mut Screen<'_>, id: &str) -> f32 {
  let stands = screen.bounds(id);
  stands.y + stands.height
}

fn failed() -> Ended {
  Ended::Failed(Failure {
    kind: FailureKind::Other,
    told: Told::said("It broke."),
  })
}

fn has_the_row_of_the_reply(screen: &mut Screen<'_>) {
  assert!(bottom(screen, "under-2") <= bottom(screen, "lines-in-sight"));
  assert_eq!(screen.text("under-2-when"), "just now");
  assert_eq!(
    screen.label("under-2-copy"),
    "Copy the reply of Codex: All is **well**."
  );
  screen.click("under-2-copy");
  assert_eq!(screen.copied().as_deref(), Some("All is **well**."));
}

fn only_end(screen: &Screen<'_>) -> String {
  let whole = |id: &String| id["end-".len()..].parse::<u64>().is_ok();
  screen.ids("end-").into_iter().find(whole).expect("the reason is there")
}

#[test]
fn under_messages_a_reply_has_its_row_once_it_has_ended() {
  for how in [Ended::Done, Ended::Stopped, Ended::Interrupted, failed()] {
    let mut chat = asked();
    chat.text("All is **well**.");
    chat.uses("look", "server__tool", json!({"path": "a"}), "It is done");
    chat.ends_at(scene::now());
    let stage = with(chat);
    let mut screen = opened(&stage);
    assert_eq!(rows(&screen), ["under-1"], "it works still");
    let words = screen.ids("reply-").remove(0);
    let stood = screen.bounds(&words);

    stage.chat(CSV, |chat| chat.ends(how.clone()));
    match how {
      Ended::Done => {
        screen.awaits_id("under-2");
        screen.settle();
        let last = screen.ids("step-").remove(0);
        assert_eq!(screen.bounds("under-2").y, bottom(&mut screen, &last) + ABOVE_THE_ROW);
        assert_eq!(screen.bounds(&words), stood, "nothing moves for it");
        has_the_row_of_the_reply(&mut screen);
      }
      Ended::Stopped | Ended::Interrupted | Ended::Failed(_) => {
        screen.awaits_id("under-2");
        screen.settle();
        let end = only_end(&screen);
        let (end, row) = (screen.bounds(&end), screen.bounds("under-2"));
        assert_eq!(row.y + row.height / 2.0, end.y + end.height / 2.0);
        assert!(row.x > end.x);
        assert_eq!(screen.bounds(&words), stood, "nothing moves for it");
        has_the_row_of_the_reply(&mut screen);
      }
    }
  }
}

#[test]
fn under_messages_what_was_copied_ends_above_where_it_says_from_which_chat() {
  let mut chat = asked();
  chat.text("All is well.");
  chat.ends(Ended::Done);
  let title = "Ferry times".into();
  let from = chat.add(What::GoesOnFrom { chat: 99, title });
  let stage = with(chat);
  let mut screen = opened(&stage);
  assert_eq!(rows(&screen), ["under-1", "under-2"]);
  let words = screen.ids("reply-").remove(0);
  let row = screen.bounds("under-2");
  assert_eq!(row.y, bottom(&mut screen, &words) + ABOVE_THE_ROW);
  let line = screen.bounds(&format!("goes-on-{from}"));
  assert_eq!(line.y, bottom(&mut screen, &words) + 48.0);
  assert_eq!(screen.label(&format!("goes-on-{from}")), "Goes on from Ferry times");

  stage.chat(CSV, |chat| {
    chat.goes_back(from);
    chat.said("And now?");
  });
  screen.until("only the message is new", |screen| {
    screen.shows("And now?") && !screen.shows("Goes on from")
  });
  assert_eq!(rows(&screen).len(), 3);
  assert_eq!(screen.bounds("under-2"), row);
}

#[test]
fn under_messages_blocks_are_as_far_apart_without_a_row_between_them() {
  let mut chat = asked();
  chat.text("I look at it.");
  chat.said("Look at both.");
  let stage = with(chat);
  let mut screen = opened(&stage);
  let (words, rows) = (screen.ids("reply-").remove(0), rows(&screen));
  assert_eq!(rows.len(), 2, "it works still");
  let next = message_of(&rows[1]);
  let stood = screen.bounds(&next);
  assert_eq!(stood.y, bottom(&mut screen, &words) + BETWEEN);
  stage.chat(CSV, |chat| chat.ends(Ended::Done));
  screen.awaits_id("under-2");
  screen.settle();
  assert_eq!(screen.bounds("under-2").y, bottom(&mut screen, &words) + ABOVE_THE_ROW);
  assert_eq!(screen.bounds(&next), stood, "nothing moves for it");

  let [with_a_row, without] = [true, false].map(|has_ended| {
    let mut chat = asked();
    chat.text("I look at it.");
    if has_ended {
      chat.ends(Ended::Done);
    }
    let title = "Ferry times".into();
    chat.add(What::GoesOnFrom { chat: 7, title });
    chat.said("And now?");
    let stage = with(chat);
    let mut screen = opened(&stage);
    assert_eq!(screen.is_there("under-2"), has_ended);
    let (words, next) = (screen.ids("reply-").remove(0), screen.ids("message-").remove(1));
    screen.bounds(&next).y - bottom(&mut screen, &words)
  });
  assert!(with_a_row > 2.0 * BETWEEN, "{with_a_row}");
  assert_eq!(without, with_a_row);
}

#[test]
fn under_messages_stand_in_the_space_that_is_there_anyway() {
  let stage = with(scene::csv(Far::Passed));
  let mut screen = opened(&stage);
  let rows = rows(&screen);
  assert_eq!(rows.len(), 4);
  let words = screen.ids("message-");
  let replies = screen.ids("reply-");
  let steps = |screen: &mut Screen<'_>, says: &str| {
    let mut steps = screen.ids("step-").into_iter();
    steps.find(|id| screen.text(id).contains(says)).expect("it is there")
  };
  let explored = steps(&mut screen, "3 files");
  let (first, last) = (replies[0].clone(), replies.last().unwrap().clone());
  let fixed = replies
    .iter()
    .find(|id| screen.text(id).contains("Fixed."))
    .unwrap()
    .clone();

  assert_eq!(screen.bounds(&words[0]).y, screen.bounds("lines").y + 24.0);
  assert_eq!(screen.bounds(&rows[0]).y, bottom(&mut screen, &words[0]) + GAP);
  assert_eq!(screen.bounds(&rows[1]).y, bottom(&mut screen, &fixed) + ABOVE_THE_ROW);
  assert_eq!(
    screen.bounds(&words[1]).y,
    bottom(&mut screen, &rows[1]) + BELOW_THE_ROW
  );
  assert_eq!(screen.bounds(&rows[2]).y, bottom(&mut screen, &words[1]) + GAP);
  assert_eq!(
    screen.bounds(&explored).y,
    bottom(&mut screen, &rows[2]) + GAP + 16.0 + 12.0
  );
  assert_eq!(screen.bounds(&rows[3]).y, bottom(&mut screen, &last) + ABOVE_THE_ROW);
  for row in &rows {
    assert_eq!(screen.bounds(row).height, ROW);
  }
  let (column, message) = (screen.bounds(&first), screen.bounds(&words[1]));
  assert_eq!(screen.bounds(&format!("{}-copy", rows[3])).x, column.x - 5.0);
  let copies = screen.bounds(&format!("{}-copy", rows[2]));
  assert_eq!(copies.x + copies.width, message.x + message.width);

  let all = |screen: &mut Screen<'_>| -> Vec<_> {
    let ids = [screen.ids("message-"), screen.ids("reply-"), screen.ids("step-")].concat();
    ids.iter().map(|id| screen.bounds(id)).collect()
  };
  let stood = all(&mut screen);
  screen.hover(&words[0]);
  let quarter = screen.lasts(MotionDuration::Base) / 4;
  for _ in 0..4 {
    screen.after(quarter);
    assert_eq!(all(&mut screen), stood);
  }
  assert_eq!(screen.seen(&rows[0]), 1.0);
}

fn seen(screen: &mut Screen<'_>) -> Vec<String> {
  // Those above and below the view have other letters in their place.
  let (begins, ends) = (screen.bounds("lines").y, bottom(screen, "lines-in-sight"));
  let mut rows = rows(screen);
  rows.retain(|row| screen.bounds(row).y >= begins && bottom(screen, row) <= ends && screen.is_seen(row));
  rows
}

#[track_caller]
fn shows(screen: &mut Screen<'_>, (x, y): (f32, f32), row: Option<&String>) {
  screen.hover_at(x, y);
  screen.rest();
  assert_eq!(seen(screen), Vec::from_iter(row.cloned()), "at {x}, {y}");
}

fn message_of(row: &str) -> String {
  row.replace("under-", "message-")
}

#[test]
fn under_messages_none_shows_before_the_pointer_or_the_focus_comes() {
  let stage = with(scene::csv(Far::Passed));
  let mut screen = opened(&stage);
  screen.click("lines");
  screen.leave();
  screen.rest();
  assert_eq!(seen(&mut screen), [""; 0]);
  for row in rows(&screen) {
    let copy = format!("{row}-copy");
    assert!(screen.label(&copy).starts_with("Copy "));
    for _ in 0..30 {
      if screen.focus().as_ref() == Some(&copy) {
        break;
      }
      screen.key("Tab");
    }
    screen.rest();
    assert_eq!(seen(&mut screen), [row]);
  }
  screen.key("Enter");
  assert!(screen.copied().is_some());
  screen.key("Tab");
  assert!(screen.focus().unwrap().ends_with("-fork"));
  screen.key("Tab");
  screen.rest();
  assert_eq!(seen(&mut screen), [""; 0]);
}

#[test]
fn under_messages_one_shows_with_the_pointer_in_its_message_or_reply_and_not_beside_it() {
  let stage = with(scene::csv(Far::Passed));
  let mut screen = opened(&stage);
  let rows = rows(&screen);
  let first = screen.ids("reply-").remove(0);
  let [message, row, words] = [&message_of(&rows[0]), &rows[0], &first].map(|id| screen.bounds(id));
  let (left, right, ends) = (message.x, message.x + message.width, message.y + message.height);
  assert!(row.x > left + 100.0, "the row is narrower than the message");
  let row_ends = ends + GAP + ROW;
  for y in [
    message.y + 2.0,
    ends - 1.0,
    ends + 1.0,
    ends + GAP - 1.0,
    row_ends - 1.0,
  ] {
    shows(&mut screen, (left + 2.0, y), Some(&rows[0]));
    shows(&mut screen, (right - 2.0, y), Some(&rows[0]));
    shows(&mut screen, (left - 2.0, y), None);
    shows(&mut screen, (right + 2.0, y), None);
  }

  assert_eq!(right, words.x + 720.0);
  let (left, right) = (words.x, words.x + 720.0);
  let (begins, ends) = (ends + BETWEEN, bottom(&mut screen, &rows[1]));
  for (below, room) in [(row_ends, GAP), (ends, BELOW_THE_ROW)] {
    for y in [below + 1.0, below + room - 1.0] {
      shows(&mut screen, (left + 2.0, y), None);
      shows(&mut screen, (right - 2.0, y), None);
    }
  }
  let mut y = begins + 1.0;
  while y < ends {
    shows(&mut screen, (left + 2.0, y), Some(&rows[1]));
    shows(&mut screen, (right - 2.0, y), Some(&rows[1]));
    y += 7.0;
  }
  shows(&mut screen, (left - 10.0, begins + 30.0), None);
  shows(&mut screen, (right + 2.0, begins + 30.0), None);
  let below = screen.bounds("message").center();
  shows(&mut screen, below, None);
}

#[test]
fn under_messages_a_message_is_as_wide_as_the_widest_of_its_words_its_pictures_and_its_row() {
  let mut chat = empty();
  chat.said("Hi.");
  chat.begins(&scene::codex());
  chat.text("Hello.");
  chat.ends(Ended::Done);
  chat.said_with("And this?", &[scene::picture(), scene::photo()]);
  chat.begins(&scene::codex());
  chat.text("A ferry.");
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  let stage = with(chat);
  let mut screen = opened(&stage);
  let rows = rows(&screen);

  let (words, row) = (screen.bounds(&message_of(&rows[0])), screen.bounds(&rows[0]));
  assert!(row.x < words.x - 20.0, "the row is the wider one");
  for y in [words.center().1, row.center().1] {
    shows(&mut screen, (row.x + 2.0, y), Some(&rows[0]));
    shows(&mut screen, (row.x - 2.0, y), None);
  }

  let words = message_of(&rows[2]);
  let (picture, words, row) = (
    screen.bounds(&format!("{words}-picture-1")),
    screen.bounds(&words),
    screen.bounds(&rows[2]),
  );
  assert!(picture.x < words.x.min(row.x) - 20.0, "the pictures are the widest");
  assert_eq!(words.y, picture.y + picture.height + 8.0);
  for y in [
    picture.center().1,
    words.y - 4.0,
    words.center().1,
    row.y - 4.0,
    row.center().1,
  ] {
    shows(&mut screen, (picture.x + 2.0, y), Some(&rows[2]));
    shows(&mut screen, (picture.x - 2.0, y), None);
  }
}

#[test]
fn under_messages_a_row_fades_and_stays_while_the_pointer_goes_to_its_buttons() {
  let stage = with(scene::csv(Far::Passed));
  let mut screen = opened(&stage);
  let whole = screen.lasts(MotionDuration::Base);
  for row in rows(&screen).into_iter().take(2) {
    let (copy, words) = (screen.bounds(&format!("{row}-copy")).center(), message_of(&row));
    let (x, y) = match screen.is_there(&words) {
      true => screen.bounds(&words).center(),
      false => (copy.0 + 100.0, copy.1 - 150.0),
    };
    let seen_after = |screen: &mut Screen<'_>, time| {
      screen.after(time);
      screen.seen(&row)
    };
    screen.hover_at(x, y);
    assert_eq!(seen_after(&mut screen, Duration::ZERO), 0.0);
    let half = seen_after(&mut screen, whole / 2);
    assert!(0.0 < half && half < 1.0, "{half}");
    screen.leave();
    let left = seen_after(&mut screen, whole / 8);
    assert!(0.0 < left && left < half, "from {half} to {left}");
    screen.hover_at(x, y);
    assert!((seen_after(&mut screen, Duration::ZERO) - left).abs() < 0.01);
    assert_eq!(seen_after(&mut screen, whole), 1.0);
    let steps = ((copy.1 - y) / 3.0).ceil();
    for step in 0..=steps as usize {
      let far = step as f32 / steps;
      screen.hover_at(x + (copy.0 - x) * far, y + (copy.1 - y) * far);
      assert_eq!(seen_after(&mut screen, whole / 8), 1.0, "after {far} of the way");
    }
    screen.leave();
    assert_eq!(seen_after(&mut screen, whole), 0.0);
  }
}

/// The line at work fades away in the same place, and is drawn before the row.
fn seen_of_the_last_drawn(screen: &mut Screen<'_>, id: &str) -> f32 {
  let (bounds, list) = (screen.bounds(id), screen.drawn());
  let is_in = |x: f32, y: f32| {
    (bounds.x..bounds.x + bounds.width).contains(&x) && (bounds.y..bounds.y + bounds.height).contains(&y)
  };
  let letters = list.glyphs.iter();
  let letters = letters.filter(|glyph| is_in(glyph.x + glyph.width / 2.0, glyph.y + glyph.height / 2.0));
  letters.max_by_key(|glyph| glyph.order).map_or(0.0, |glyph| {
    let around = list.layers.iter();
    let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&glyph.order));
    glyph.color[3] * around.map(|layer| layer.opacity).product::<f32>()
  })
}

#[test]
fn under_messages_a_row_that_comes_under_the_pointer_fades_in() {
  let mut chat = asked();
  chat.text("All is well.");
  let stands = |name: &str| {
    let mut chat = chat.clone();
    chat.ends(Ended::Done);
    let stage = with(chat);
    let mut screen = opened(&stage);
    let id = match name {
      "the words" => screen.ids("reply-").remove(0),
      name => name.to_owned(),
    };
    screen.bounds(&id)
  };
  for (name, rests) in [
    ("the words", ElementRect::center as fn(&ElementRect) -> (f32, f32)),
    ("under-2", |row| (row.x + row.width - 1.0, row.y + 1.0)),
    ("under-2-copy", ElementRect::center),
    ("under-2-when", ElementRect::center),
  ] {
    let (x, y) = rests(&stands(name));
    let stage = with(chat.clone());
    let mut screen = opened(&stage);
    screen.hover_at(x, y);
    screen.rest();

    stage.chat(CSV, |chat| chat.ends(Ended::Done));
    let seen = |screen: &mut Screen<'_>| seen_of_the_last_drawn(screen, "under-2");
    let mut in_first_frame = None;
    screen.until("the row is there", |screen| {
      let is_there = screen.is_there("under-2");
      if is_there {
        in_first_frame.get_or_insert_with(|| seen(screen));
      }
      is_there
    });
    assert_eq!(in_first_frame, Some(0.0), "{name}");
    screen.settle();
    assert_eq!(seen(&mut screen), 0.0, "{name}");
    let whole = screen.lasts(MotionDuration::Base);
    screen.after(whole / 2);
    let half = seen(&mut screen);
    assert!(0.0 < half && half < 1.0, "{name}: {half}");
    screen.after(whole / 2);
    assert_eq!(seen(&mut screen), 1.0, "{name}");
  }
}

#[test]
fn under_messages_a_row_that_is_scrolled_away_and_back_waits_for_the_pointer_again() {
  let mut chat = empty();
  // So many that what is above the view is let go of, although it was pressed.
  for number in 1..=100 {
    chat.said(&format!("Question {number}"));
    chat.begins(&scene::codex());
    chat.text(&format!("Answer {number}"));
    chat.ends(Ended::Done);
  }
  chat.said("Go on.");
  chat.begins(&scene::codex());
  chat.text("I go on.");
  let stage = with(chat);
  let mut screen = opened(&stage);
  screen.click("lines");
  screen.leave();
  screen.key("Home");
  screen.rest();
  assert_eq!(seen(&mut screen), [""; 0]);

  // Below the last line nothing takes the pointer, and there it is when the message is gone from under it.
  let nothing = bottom(&mut screen, "lines-in-sight") - 16.0;
  let rows = rows(&screen);
  let row = rows.iter().find(|row| {
    let message = message_of(row);
    screen.is_there(&message) && screen.bounds(&message).center().1 > nothing
  });
  let row = row.expect("some below the view are built");
  let message = message_of(row);
  let by = screen.bounds(&message).center().1 - nothing;
  screen.scroll("lines", by);
  screen.rest();
  let (x, _) = screen.bounds(&message).center();
  screen.hover_at(x, nothing);
  screen.rest();
  screen.key("End");
  screen.rest();
  assert!(!screen.is_there(&message));
  assert_eq!(seen(&mut screen), [""; 0]);
  screen.leave();
  screen.key("Home");
  while bottom(&mut screen, row) > nothing {
    screen.key("Down");
    screen.rest();
  }
  assert_eq!(seen(&mut screen), [""; 0]);
}

#[test]
fn under_messages_without_words_there_is_nothing_to_copy() {
  let mut chat = empty();
  chat.said_with("", &[scene::picture()]);
  chat.begins(&scene::claude());
  chat.uses("look", "server__tool", json!({"path": "a"}), "It is done");
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  let stage = with(chat);
  let screen = opened(&stage);
  for row in ["under-1", "under-2"] {
    assert_eq!(screen.text(&format!("{row}-when")), "just now");
    assert!(!screen.is_there(&format!("{row}-copy")), "{row}");
  }
}

#[test]
fn under_messages_copy_a_reply_as_it_was_written_and_a_message_as_it_is_shown() {
  let mut chat = empty();
  chat.said("Check all 10\u{202f}000 rows.");
  chat.begins(&scene::codex());
  chat.text("First I look.");
  chat.uses("look", "server__tool", json!({"path": "a"}), "It is done");
  let written = "\n## 10\u{202f}000 rows\n\nIt took 5\u{a0}s, a\u{200b}b.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n";
  chat.text(written);
  chat.uses("again", "server__tool", json!({"path": "b"}), "It is done");
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  let stage = with(chat);
  let mut screen = opened(&stage);
  assert_eq!(
    screen.label("under-2-copy"),
    r"Copy the reply of Codex: ## 10\u{202F}000 rows"
  );
  screen.click("under-2-copy");
  assert_eq!(screen.copied().as_deref(), Some(written));
  screen.wait(Duration::from_secs(2));
  screen.click("under-1-copy");
  let shown = r"Check all 10\u{202F}000 rows.";
  assert_eq!(screen.text("message-1"), shown);
  assert_eq!(screen.copied().as_deref(), Some(shown));
}

#[test]
fn under_messages_name_a_long_message_by_its_beginning() {
  let mut chat = empty();
  let long = "word ".repeat(300);
  chat.said(&format!("{long}\nand more"));
  chat.begins(&scene::codex());
  chat.ends_at(scene::now());
  let stage = with(chat);
  let mut screen = opened(&stage);
  let label = screen.label("under-1-copy");
  assert!(
    label.starts_with("Copy your message: word word") && label.ends_with("word…"),
    "{label}"
  );
  assert!(label.chars().count() < 100, "{label}");
  assert!(!screen.is_there("message-1-copy"));
  screen.click("under-1-copy");
  assert_eq!(screen.copied(), Some(format!("{long}\nand more")));
}

#[test]
fn under_messages_the_time_goes_on_by_itself() {
  let mut chat = asked();
  chat.text("It is well.");
  chat.wait(3 * 60);
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  let stage = with(chat);
  let mut screen = opened(&stage);
  let says = |screen: &Screen<'_>| ["under-1-when", "under-2-when"].map(|id| screen.text(id));
  assert_eq!(says(&screen), ["3 minutes ago", "just now"]);
  stage.wait(MINUTE);
  screen.until("a minute has passed", |screen| {
    says(screen) == ["4 minutes ago", "1 minute ago"]
  });
  stage.at("2026-03-25 09:00");
  screen.until("days have passed", |screen| says(screen) == ["12 March", "12 March"]);
  screen.hover("under-1-when");
  screen.wait(REST);
  assert!(screen.shows("Thursday, 12 March 2026, 14:17"), "{}", screen.texts());
  assert_eq!(scene::now(), time("2026-03-12 14:20"));
}

#[test]
fn under_messages_the_pane_of_a_helper_has_none() {
  let stage = with(scene::csv(Far::Passed));
  let screen = Screen::of(&stage, (400, 800), |ctx| {
    let desk = simpleharness::desk::Desk::of(ctx);
    let props = TranscriptProps {
      chat: desk.known.shown().get(),
      helper: Some(1),
    };
    ctx.mount_keyed::<Transcript>("helper", props)
  });
  let mut screen = screen;
  screen.open(CSV);
  screen.awaits_id("lines-of-1");
  screen.settle();
  assert!(!screen.ids("step-").is_empty());
  assert_eq!(rows(&screen), [""; 0]);
}

#[test]
fn under_messages_have_their_pictures() {
  let mut failing = scene::csv(Far::Passed);
  failing.said("Go on.");
  failing.begins(&scene::codex());
  failing.text("I go on.");
  let working = failing.clone();
  failing.ends(failed());
  let message = |screen: &Screen<'_>| Some(format!("{}-copy", rows(screen)[0]));
  let reply = |screen: &Screen<'_>| screen.ids("reply-").into_iter().next();
  let last_reply = |screen: &Screen<'_>| screen.ids("reply-").pop();
  type On = fn(&Screen<'_>) -> Option<String>;
  let pictures: [(Conversation, On, &str); 6] = [
    (scene::csv(Far::Passed), |_| None, "without-a-pointer"),
    (scene::csv(Far::Passed), message, "on-a-message"),
    (scene::csv(Far::Passed), reply, "on-a-reply"),
    (scene::csv(Far::Passed), last_reply, "on-the-last-reply"),
    (working, message, "working"),
    (failing, last_reply, "failed"),
  ];
  for (chat, on, name) in pictures {
    let stage = with(chat);
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    screen.settle();
    if let Some(on) = on(&screen) {
      screen.hover(&on);
    }
    screen.wait(REST);
    screen.picture(&format!("under-messages-{name}"));
  }
}
