use std::time::Duration;

use serde_json::json;
use simpleharness::chat::transcript::{Transcript, TranscriptProps};
use simpleharness_link::chat::What;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind};
use simpleharness_ui::screen::time;

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, Far};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const ROW: f32 = 24.0;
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

#[test]
fn under_messages_a_reply_has_its_row_below_its_last_line_once_it_has_ended() {
  for how in [Ended::Done, Ended::Stopped, Ended::Interrupted, failed()] {
    let mut chat = asked();
    chat.text("All is **well**.");
    chat.uses("look", "server__tool", json!({"path": "a"}), "It is done");
    let ends_with = match how {
      Ended::Done => "step-",
      _ => "end-",
    };
    chat.ends_at(scene::now());
    let stage = with(chat);
    let mut screen = opened(&stage);
    assert_eq!(rows(&screen), ["under-1"], "it works still");
    let words = screen.ids("reply-").remove(0);
    let stood = screen.bounds(&words);

    stage.chat(CSV, |chat| chat.ends(how.clone()));
    screen.awaits_id("under-2");
    screen.settle();
    let last = screen.ids(ends_with).remove(0);
    assert_eq!(screen.bounds("under-2").y, bottom(&mut screen, &last), "{how:?}");
    if how == Ended::Done {
      assert_eq!(screen.bounds(&words), stood, "nothing moves for it");
    }
    assert!(
      bottom(&mut screen, "under-2") <= bottom(&mut screen, "lines"),
      "{how:?}"
    );
    assert_eq!(screen.text("under-2-when"), "just now");
    assert_eq!(
      screen.label("under-2-copy"),
      "Copy the reply of Codex: All is **well**."
    );
    screen.click("under-2-copy");
    assert_eq!(screen.copied().as_deref(), Some("All is **well**."));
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
  assert_eq!(row.y, bottom(&mut screen, &words));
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

  assert_eq!(screen.bounds(&rows[0]).y, bottom(&mut screen, &words[0]));
  assert_eq!(screen.bounds(&rows[1]).y, bottom(&mut screen, &fixed));
  assert_eq!(screen.bounds(&words[1]).y, bottom(&mut screen, &rows[1]));
  assert_eq!(screen.bounds(&rows[2]).y, bottom(&mut screen, &words[1]));
  assert_eq!(screen.bounds(&explored).y, bottom(&mut screen, &rows[2]) + 16.0 + 8.0);
  assert_eq!(screen.bounds(&rows[3]).y, bottom(&mut screen, &last));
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
  screen.settle();
  assert!(screen.is_seen(&rows[0]));
  assert_eq!(all(&mut screen), stood);
}

#[test]
fn under_messages_an_earlier_one_shows_with_the_pointer_on_its_message_or_reply_or_with_the_focus() {
  let stage = with(scene::csv(Far::Passed));
  let mut screen = opened(&stage);
  let rows = rows(&screen);
  let seen = |screen: &mut Screen<'_>| -> Vec<bool> { rows.iter().map(|row| screen.is_seen(row)).collect() };
  let last = [false, false, true, true];
  screen.leave();
  screen.settle();
  assert_eq!(seen(&mut screen), last);

  let message = screen.ids("message-").remove(0);
  let message = screen.bounds(&message);
  for (x, y) in [
    message.center(),
    (400.0, message.y + 5.0),
    (400.0, message.y + message.height + 12.0),
  ] {
    screen.hover_at(x, y);
    screen.settle();
    assert_eq!(seen(&mut screen), [true, false, true, true], "at {x}, {y}");
  }
  let reply: Vec<_> = [screen.ids("step-"), screen.ids("reply-")].concat();
  let begins = screen.bounds(&rows[0]).y + ROW;
  let ends = screen.bounds(&rows[1]).y;
  let mut lines: Vec<_> = reply.iter().map(|id| screen.bounds(id)).collect();
  lines.retain(|line| line.y >= begins && line.y < ends);
  assert!(lines.len() > 3);
  for line in lines {
    screen.hover_at(line.x + 4.0, line.center().1);
    screen.settle();
    assert_eq!(seen(&mut screen), [false, true, true, true], "at {}", line.y);
  }
  screen.hover_at(700.0, begins + 4.0);
  screen.settle();
  assert_eq!(seen(&mut screen), [false, true, true, true], "at its name");
  screen.hover("message");
  screen.settle();
  assert_eq!(seen(&mut screen), last);

  screen.click("lines");
  screen.leave();
  screen.settle();
  assert_eq!(seen(&mut screen), last);
  screen.key("Tab");
  assert_eq!(screen.focus(), Some(format!("{}-fork", rows[0])));
  screen.settle();
  assert_eq!(seen(&mut screen), [true, false, true, true]);
  screen.key("Tab");
  assert_eq!(screen.focus(), Some(format!("{}-edit", rows[0])));
  screen.key("Tab");
  assert_eq!(screen.focus(), Some(format!("{}-copy", rows[0])));
  screen.key("Enter");
  let copied = screen.copied().expect("it is copied");
  assert!(copied.starts_with("The timetable import loses"), "{copied}");
  screen.key("Tab");
  screen.settle();
  assert_eq!(seen(&mut screen), last);
}

#[test]
fn under_messages_only_the_last_reply_that_goes_on_has_none_and_the_one_before_is_an_earlier_one() {
  let mut chat = scene::csv(Far::Passed);
  chat.said("Go on.");
  chat.begins(&scene::codex());
  chat.text("I go on.");
  let stage = with(chat);
  let mut screen = opened(&stage);
  screen.leave();
  screen.settle();
  let rows = rows(&screen);
  let seen: Vec<_> = rows.iter().filter(|row| screen.is_seen(row)).collect();
  assert_eq!(seen, [rows.last().unwrap()]);
  assert_eq!(screen.label(&format!("{}-copy", seen[0])), "Copy your message: Go on.");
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
  for (chat, name) in [
    (scene::csv(Far::Passed), "earlier"),
    (working, "working"),
    (failing, "failed"),
  ] {
    let stage = with(chat);
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    screen.settle();
    let earlier = format!("{}-copy", rows(&screen)[0]);
    screen.hover(&earlier);
    screen.wait(REST);
    screen.picture(&format!("under-messages-{name}"));
  }
}
