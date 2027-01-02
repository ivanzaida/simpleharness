use std::path::PathBuf;
use std::time::Duration;

use lurq::app::events::{ClipboardContent, ClipboardImage};
use simpleharness_ui::motion::OPENS;
use simpleharness_ui::screen::Screen;

use crate::support::{handbook, turn_to};

const PREPARED: Duration = Duration::from_secs(5);
const DONE: Duration = Duration::from_secs(9);
const PICTURE: &str = concat!(
  env!("CARGO_MANIFEST_DIR"),
  "/../../designs/pictures/timetable-printed.jpg"
);

fn boxes() -> Screen {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "message_box");
  screen.click("message-text");
  screen
}

fn attached(screen: &Screen) -> usize {
  let ids = screen.ids("message-picture-");
  ids
    .iter()
    .filter(|id| !id.ends_with("-remove") && !id.ends_with("-sent"))
    .count()
}

#[test]
fn handbook_lets_one_write_to_an_agent() {
  let mut screen = boxes();
  screen.write("A");
  let renders = screen.renders(|screen| screen.write("dd the night bus."));
  assert!(renders.is_empty(), "{renders:?}");
  screen.key("Enter");
  assert!(screen.shows("Add the night bus.") && screen.shows("Codex is working"));
  assert_eq!(screen.value("message-text"), "");
  screen.write("And the ferry.");
  assert!(screen.is_there("message-stop") && screen.is_there("message-send"));
  screen.wait(DONE);
  assert!(screen.shows("Nobody reads the handbook"));
  assert_eq!(screen.value("message-text"), "And the ferry.");
  assert_eq!(screen.focus().as_deref(), Some("message-text"));

  screen.key("Enter");
  screen.write("And the bridge.");
  screen.key("Enter");
  assert!(screen.shows("And the ferry.") && screen.shows("And the bridge."));
  assert_eq!(screen.value("message-text"), "", "it is sent while the agent works");
  screen.picture("handbook-message_box-works");
  screen.click("message-stop");
  assert!(screen.shows("You stopped Codex here."));
  screen.wait(DONE);
  assert_eq!(screen.texts().matches("Nobody reads the handbook").count(), 1);
}

#[test]
fn handbook_lets_one_send_pictures() {
  let mut screen = boxes();
  screen.click("message-attach");
  screen.click("message-attach");
  let pixels = ClipboardImage::from_rgba(2, 2, vec![200; 16]).unwrap();
  screen.paste(ClipboardContent::image(pixels));
  assert_eq!(attached(&screen), 3);
  let files = [PathBuf::from(PICTURE), PathBuf::from("C:/maps/timetable.pdf")];
  assert!(screen.drop_files("message", files));
  assert_eq!(attached(&screen), 4);
  assert!(screen.shows("timetable.pdf was left out."));
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.click("message-close");
  assert!(!screen.shows("timetable.pdf"));
  screen.click("message-picture-0-remove");
  assert_eq!(attached(&screen), 3);

  screen.write("Which ferry is missing?");
  screen.key("Enter");
  assert!(screen.text("message-note").contains("Preparing 3 pictures"));
  screen.click("message-take-back");
  screen.wait(PREPARED);
  assert_eq!(attached(&screen), 3);
  assert_eq!(screen.value("message-text"), "Which ferry is missing?");

  screen.key("Enter");
  screen.wait(PREPARED);
  assert_eq!(attached(&screen), 0);
  assert!(screen.is_there("message-picture-1-sent") && screen.is_there("message-stop"));
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.picture("handbook-message_box-sent");
}

#[test]
fn handbook_lets_one_change_what_stands_with_the_box() {
  let mut screen = boxes();
  screen.click("message-attach");
  screen.click("message-agent");
  screen.picture("handbook-message_box-agents");
  let (button, menu) = (screen.bounds("message-agent"), screen.bounds("message-agent-menu"));
  assert_eq!(
    (menu.width, menu.x + menu.width),
    (300.0, button.x + button.width - 2.0)
  );
  assert_eq!(menu.y + menu.height, button.y - 14.0);
  screen.click("message-agent-2");
  assert!(screen.text("message-agent").contains("Ollama in the studio"));
  assert!(screen.text("message-note").contains("This model can’t see pictures"));

  let row = screen.bounds("row");
  for (part, chosen, says, width) in [
    ("row-project", "row-project-1", "photo-sorter", 280.0),
    ("row-account", "row-account-1", "Work", 240.0),
    ("row-mode", "row-mode-2", "Autopilot", 372.0),
  ] {
    screen.click(part);
    screen.picture(&format!("handbook-message_box-{part}"));
    let (button, menu) = (screen.bounds(part), screen.bounds(&format!("{part}-menu")));
    assert_eq!((menu.x, menu.width), (button.x - 8.0, width), "{part}");
    assert_eq!(menu.y + menu.height, row.y - 4.0, "{part}");
    screen.click(chosen);
    assert!(screen.text(part).contains(says), "{part}");
    assert!(!screen.is_there(chosen), "{part} is closed");
  }
  screen.click("row-tools");
  screen.picture("handbook-message_box-row-tools");
  let menu = screen.bounds("row-tools-menu");
  assert_eq!((menu.width, menu.x + menu.width), (284.0, row.x + row.width));
  assert_eq!(menu.y + menu.height, row.y - 8.0);
  screen.click("row-tools-0");
  assert!(screen.text("row-tools").contains("33 tools on"));
  screen.click("row-tools-0");
  assert!(screen.text("row-tools").contains("45 tools on"));
}

fn writes_six_lines(screen: &mut Screen, id: &str) {
  screen.click(&format!("{id}-text"));
  screen.key("Ctrl+A");
  screen.write("1");
  for line in 2..=6 {
    screen.key("Shift+Enter");
    screen.write(&line.to_string());
  }
}

#[test]
fn handbook_lowers_only_the_box_whose_message_is_taken_by_and_by() {
  let mut screen = handbook((1200, 6000));
  turn_to(&mut screen, "message_box");
  let high = |screen: &mut Screen, id: &str| screen.bounds(id).height;
  let low = high(&mut screen, "message");
  writes_six_lines(&mut screen, "message-edited");
  writes_six_lines(&mut screen, "message");
  screen.hold_still();
  let (from, other) = (high(&mut screen, "message"), high(&mut screen, "message-edited"));
  assert!(from > low + 60.0, "{from} and {low}");

  screen.key("Enter");
  screen.after(Duration::ZERO);
  assert_eq!(screen.value("message-text"), "");
  assert_eq!(high(&mut screen, "message"), from);
  screen.after(OPENS / 2);
  let half = high(&mut screen, "message");
  assert!(half > low + 1.0 && half < from - 1.0, "{half}");
  assert_eq!(high(&mut screen, "message-edited"), other);
  screen.after(OPENS / 2);
  assert_eq!(high(&mut screen, "message"), low);
  assert_eq!(high(&mut screen, "message-edited"), other);

  screen.click("message-edited-text");
  screen.key("Escape");
  screen.after(Duration::ZERO);
  assert_eq!(screen.value("message-edited-text"), "");
  let left = high(&mut screen, "message-edited");
  assert!(left < other - 60.0, "{left} and {other}: nothing was taken");
  screen.after(OPENS);
  assert_eq!(high(&mut screen, "message-edited"), left);
}
