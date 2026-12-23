use std::time::Duration;

use simpleharness_ui::screen::Screen;

use crate::support::{handbook, turn_to};

const HALF_A_SECOND: Duration = Duration::from_millis(500);
const ANSWERS: Duration = Duration::from_millis(700);
const COMPARES: Duration = Duration::from_secs(2);

fn page() -> Screen {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "approval");
  screen.wait(HALF_A_SECOND);
  screen
}

#[track_caller]
fn answered(screen: &mut Screen, answer: &str, next: &str) {
  screen.wait(ANSWERS);
  assert!(screen.shows(&format!("The last answer was “{answer}”.")), "{answer}");
  let shown = screen.text("try-body");
  assert!(shown.contains(next), "{next} is not in {shown}");
  screen.wait(HALF_A_SECOND);
}

#[test]
fn approval_page_shows_the_next_one_after_each_answer() {
  let mut screen = page();
  screen.key("Ctrl+Enter");
  answered(&mut screen, "Allow once", "winter-2019.csv");
  screen.click("try-offers");
  screen.click("try-offer-1");
  answered(&mut screen, "Trust this folder", "csv.rs");
  screen.key("Ctrl+Enter");
  screen.wait(ANSWERS);
  assert!(screen.text("try-body").contains("csv.rs"), "it is still being compared");
  screen.wait(COMPARES);
  screen.wait(HALF_A_SECOND);
  screen.click("try-allow");
  answered(&mut screen, "Allow once", "DeepSeek, for Claude Code");
  screen.click("try-deny");
  answered(&mut screen, "Deny", "create_issue");
  screen.click("try-allow");
  screen.wait(ANSWERS);
  assert!(screen.text("try").contains("has stopped"));
  assert!(screen.text("try-body").contains("create_issue"));
  screen.click("try-allow");
  answered(&mut screen, "Allow once", "North pier");
  screen.click("try-allow");
  answered(&mut screen, "Allow once", "cargo fmt --check");
}

#[test]
fn approval_page_keeps_the_focus_on_allow_from_one_to_the_next() {
  let mut screen = page();
  for _ in 0..50 {
    if screen.focus().as_deref() == Some("try-allow") {
      break;
    }
    screen.key("Tab");
  }
  let shown = ["winter-2019.csv", "csv.rs", "DeepSeek, for Claude Code", "create_issue"];
  for next in shown {
    assert_eq!(screen.focus().as_deref(), Some("try-allow"), "before {next}");
    screen.key("Enter");
    answered(&mut screen, "Allow once", next);
    if next == "csv.rs" {
      screen.wait(COMPARES);
      screen.wait(HALF_A_SECOND);
    }
  }
  assert_eq!(screen.focus().as_deref(), Some("try-allow"));
}

#[test]
fn approval_page_has_the_menu_above_the_row() {
  let mut screen = page();
  screen.click("other-folder-offers");
  screen.settle();
  screen.picture("handbook-approval-menu");
  let (row, menu) = (screen.bounds("other-folder"), screen.bounds("other-folder-menu"));
  assert_eq!((menu.width, menu.x + menu.width), (260.0, row.x + row.width - 6.0));
  assert_eq!(menu.y + menu.height, row.y - 12.0);
}

#[test]
fn approval_page_answers_each_of_its_states() {
  let mut screen = page();
  let busy = |screen: &mut Screen| screen.said("command-allow", "a11y_busy").as_deref() == Some("true");
  screen.click("command-allow");
  screen.settle();
  assert!(busy(&mut screen));
  screen.wait(ANSWERS);
  assert!(!busy(&mut screen));
}
