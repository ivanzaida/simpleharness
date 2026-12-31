use simpleharness_ui::screen::Screen;

use crate::support::{holds, iphone, keyboard_comes, presses, rests};

#[track_caller]
fn types(screen: &mut Screen, line: &str) {
  screen.begins_to_write_in("code");
  screen.write(line);
  screen.settle();
  presses(screen, "connect");
}

#[test]
fn iphone_connects_by_the_code() {
  let (mut screen, connection) = iphone();
  assert!(screen.shows("Connect to Your Computers"));
  screen.picture_of_a_moment("iphone-connect");
  presses(&mut screen, "scan");
  screen.picture_of_a_moment("iphone-scan");
  screen.press_without_a_pointer("finder");
  screen.settle();
  assert!(screen.shows("Over relay.kim.dev. This takes a moment."));
  screen.picture_of_a_moment("iphone-connecting");
  rests(&mut screen);
  assert!(connection.phone.get_untracked().is_some());
  rests(&mut screen);
  assert!(screen.is_there("chat-winter-timetable"));
}

#[test]
fn iphone_does_not_connect_after_cancel() {
  let (mut screen, connection) = iphone();
  presses(&mut screen, "scan");
  screen.press_without_a_pointer("finder");
  screen.settle();
  presses(&mut screen, "cancel");
  rests(&mut screen);
  assert!(connection.phone.get_untracked().is_none());
  assert!(screen.shows("Connect to Your Computers"));
}

#[test]
fn iphone_refuses_what_was_typed_and_keeps_it() {
  let (mut screen, connection) = iphone();
  presses(&mut screen, "by-hand");
  keyboard_comes(&mut screen);
  assert_eq!(screen.focus().as_deref(), Some("code"));
  screen.picture_of_a_moment("iphone-by-hand");
  presses(&mut screen, "connect");
  assert!(screen.shows("Enter the Code"), "there is nothing to connect with");

  types(&mut screen, "relay.kim.dev/418260");
  rests(&mut screen);
  assert!(screen.shows("This code is wrong or used up."));
  screen.picture_of_a_moment("iphone-code-refused");
  assert_eq!(connection.line.get_untracked(), "relay.kim.dev/418260");
  screen.begins_to_write_in("code");
  screen.write("1");
  screen.settle();
  assert!(!screen.is_there("refusal"), "another line was not refused yet");

  connection.line.set("relay.kin.dev/418206".into());
  screen.settle();
  presses(&mut screen, "connect");
  rests(&mut screen);
  assert!(screen.shows("relay.kin.dev doesn’t answer."));
  screen.picture_of_a_moment("iphone-typed-relay-silent");

  connection.line.set("relay.kim.dev/418206".into());
  screen.settle();
  presses(&mut screen, "connect");
  rests(&mut screen);
  assert!(connection.phone.get_untracked().is_some());
}

#[test]
fn iphone_shows_what_can_go_wrong_with_a_scanned_code() {
  let (mut screen, _) = iphone();
  presses(&mut screen, "scan");
  holds(&mut screen, "finder");
  assert!(screen.shows("This code is not from simpleharness."));
  screen.picture_of_a_moment("iphone-scan-of-another");

  holds(&mut screen, "finder");
  rests(&mut screen);
  assert!(screen.shows("This Code No Longer Works"));
  screen.picture_of_a_moment("iphone-code-is-over");
  presses(&mut screen, "scan-again");

  holds(&mut screen, "finder");
  rests(&mut screen);
  assert!(screen.shows("The Relay Doesn’t Answer"));
  screen.picture_of_a_moment("iphone-relay-silent");
  presses(&mut screen, "another-code");

  holds(&mut screen, "finder");
  assert!(screen.shows("No Access to the Camera"));
  screen.picture_of_a_moment("iphone-no-camera");
  presses(&mut screen, "by-hand");
  assert!(screen.shows("Enter the Code"));
}

#[test]
fn iphone_tries_the_same_code_again() {
  let (mut screen, connection) = iphone();
  connection.holds.set(2);
  presses(&mut screen, "scan");
  holds(&mut screen, "finder");
  rests(&mut screen);
  presses(&mut screen, "again");
  rests(&mut screen);
  assert!(connection.phone.get_untracked().is_some());
}
