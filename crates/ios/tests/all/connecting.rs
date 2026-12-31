use simpleharness_link::devices::{Ask, Source};
use simpleharness_link::told;

use crate::support::{RELAY, alone};

const LINE: &str = "relay.kim.dev/418206";

#[test]
fn iphone_connects_by_the_code() {
  let mut app = alone();
  assert!(app.shows("Connect to Your Computers"));
  app.picture_of_a_moment("iphone-connect");
  app.presses("scan");
  app.picture_of_a_moment("iphone-scan");
  app.relay.holds();
  app.iphone.sees(LINE);
  app.rests();
  assert!(app.shows("Over relay.kim.dev. This takes a moment."));
  app.picture_of_a_moment("iphone-connecting");
  app.iphone.sees(LINE);
  app.relay.lets_go();
  app.awaits_id("chat-1");
  let connect = Ask::Connect {
    line: LINE.into(),
    name: String::new(),
    from: Source::Computer,
  };
  assert_eq!(app.relay.asked(), [connect], "the camera sees it again and again");
}

#[test]
fn iphone_gives_back_a_connection_that_was_given_up() {
  let mut app = alone();
  app.presses("scan");
  app.relay.holds();
  app.iphone.sees(LINE);
  app.rests();
  app.presses("cancel");
  assert!(app.shows("Connect to Your Computers"));
  app.relay.lets_go();
  app.rests();
  assert!(app.connection.phone.get_untracked().is_none());
  assert_eq!(app.relay.asked().last(), Some(&Ask::Disconnect));
  assert!(app.relay.stands().relay.is_none());
}

#[test]
fn iphone_refuses_what_was_typed_and_keeps_it() {
  let mut app = alone();
  app.presses("by-hand");
  app.keyboard_comes();
  assert_eq!(app.focus().as_deref(), Some("code"));
  app.picture_of_a_moment("iphone-by-hand");
  app.presses("connect");
  assert!(app.shows("Enter the Code"), "there is nothing to connect with");

  app.relay.refuses(told!("device.code_refused"));
  app.writes("code", "relay.kim.dev/418260");
  app.presses("connect");
  app.rests();
  assert!(app.shows("This code is wrong or used up."));
  app.picture_of_a_moment("iphone-code-refused");
  assert_eq!(app.connection.line.get_untracked(), "relay.kim.dev/418260");
  app.writes("code", "1");
  assert!(!app.is_there("refusal"), "another line was not refused yet");

  app.relay.refuses(told!("device.not_reached", relay = RELAY));
  app.presses("connect");
  app.rests();
  assert!(app.shows("relay.kim.dev doesn’t answer."));
  app.picture_of_a_moment("iphone-typed-relay-silent");

  app.relay.refuses(None);
  app.presses("connect");
  app.awaits_id("chat-1");
}

#[test]
fn iphone_asks_no_relay_with_a_line_that_is_none() {
  let mut app = alone();
  app.presses("by-hand");
  app.writes("code", "418206");
  app.presses("connect");
  app.rests();
  assert!(app.shows("The line has the address of the relay and the code"));
  assert_eq!(app.relay.asked(), []);
}

#[test]
fn iphone_says_that_a_line_is_for_a_computer() {
  let mut app = alone();
  app.presses("by-hand");
  app.relay.refuses(told!("device.code_for_a_computer"));
  app.writes("code", "relay.kim.dev/7hk2m9x4pqrs3tvw8yza");
  app.presses("connect");
  app.rests();
  assert!(app.shows("This line is for a computer."));
  assert!(app.shows("It ends with six digits."));
}

#[test]
fn iphone_shows_what_can_go_wrong_with_a_scanned_code() {
  let mut app = alone();
  app.presses("scan");
  app.iphone.sees("https://example.com/");
  app.rests();
  assert!(app.shows("This code is not from simpleharness."));
  app.picture_of_a_moment("iphone-scan-of-another");

  app.relay.refuses(told!("device.code_refused"));
  app.iphone.sees(LINE);
  app.rests();
  app.rests();
  assert!(app.shows("This Code No Longer Works"));
  app.picture_of_a_moment("iphone-code-is-over");
  app.presses("scan-again");

  app.relay.refuses(told!("device.not_reached", relay = RELAY));
  app.iphone.sees(LINE);
  app.rests();
  app.rests();
  assert!(app.shows("The Relay Doesn’t Answer"));
  app.picture_of_a_moment("iphone-relay-silent");

  app.iphone.has_no_camera();
  app.presses("another-code");
  app.rests();
  assert!(app.shows("No Access to the Camera"));
  app.picture_of_a_moment("iphone-no-camera");
  app.presses("open-settings");
  assert_eq!(app.iphone.did(), ["opens its settings"]);
  app.presses("by-hand");
  assert!(app.shows("Enter the Code"));
}

#[test]
fn iphone_tries_the_same_code_again() {
  let mut app = alone();
  app.presses("scan");
  app.relay.refuses(told!("device.not_reached", relay = RELAY));
  app.iphone.sees(LINE);
  app.rests();
  app.rests();
  app.relay.refuses(None);
  app.presses("again");
  app.awaits_id("chat-1");
  let asked = app.relay.asked();
  assert_eq!(asked[0], asked[1]);
}
