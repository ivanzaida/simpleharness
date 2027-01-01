use simpleharness_link::settings::Theme;
use simpleharness_ui::theme;

use crate::support::{connected, iphone, keyboard_comes, opens, presses};

#[test]
fn iphone_connects_by_the_code() {
  let (mut screen, phone) = iphone();
  assert!(screen.shows("Connect to Your Computer"));
  screen.picture_of_a_moment("iphone-connect");
  presses(&mut screen, "scan");
  screen.picture_of_a_moment("iphone-scan");
  presses(&mut screen, "finder");
  assert!(phone.is_connected.get_untracked());
  assert!(screen.is_there("chat-winter-timetable"));
}

#[test]
fn iphone_does_not_find_the_computer_and_tries_again() {
  let (mut screen, _) = iphone();
  presses(&mut screen, "address");
  assert!(screen.shows("STUDIO Isn’t Here"));
  screen.picture_of_a_moment("iphone-not-found");
  presses(&mut screen, "again");
  assert!(screen.shows("Needs You"));
}

#[test]
fn iphone_lists_the_chats_and_finds_one() {
  let (mut screen, _) = connected();
  screen.picture_of_a_moment("iphone-chats");
  assert!(!screen.is_there("chat-stop-search"), "it was not begun yet");
  screen.click("search");
  screen.write("broken");
  screen.settle();
  assert!(screen.is_there("chat-broken-links"));
  assert!(!screen.is_there("chat-winter-timetable"));
  assert!(!screen.shows("Needs You"));
}

#[test]
fn iphone_asks_for_the_next_thing_when_one_is_allowed() {
  let (mut screen, _) = opens("winter-timetable");
  assert!(screen.shows("Run a Command?"));
  screen.picture_of_a_moment("iphone-command");
  presses(&mut screen, "allow-once");
  assert!(screen.shows("Change a File?"));
  screen.picture_of_a_moment("iphone-change");
  presses(&mut screen, "deny");
  assert!(!screen.is_there("deny"));
  presses(&mut screen, "back");
  assert!(screen.shows("Brings in the winter timetable"));
}

#[test]
fn iphone_asks_again_what_was_only_put_away() {
  let (mut screen, _) = opens("winter-timetable");
  presses(&mut screen, "sheet-close");
  assert!(!screen.is_there("allow-once"));
  presses(&mut screen, "back");
  assert!(screen.shows("Wants to run a command"));
  presses(&mut screen, "chat-winter-timetable");
  assert!(screen.is_there("allow-once"));
}

#[test]
fn iphone_answers_a_question() {
  let (mut screen, _) = opens("speed-up-search");
  presses(&mut screen, "choice-1");
  screen.picture_of_a_moment("iphone-question");
  presses(&mut screen, "answer");
  presses(&mut screen, "back");
  assert!(screen.shows("Changes the search"));
  assert!(!screen.shows("Has a question"));
}

#[test]
fn iphone_stops_an_agent_and_writes_to_it() {
  let (mut screen, phone) = opens("csv-row-missing");
  assert!(screen.is_there("at-work"));
  screen.picture_of_a_moment("iphone-at-work");
  presses(&mut screen, "stop");
  assert!(!screen.is_there("at-work"));

  presses(&mut screen, "send");
  assert!(
    phone.live("csv-row-missing").sent.get_untracked().is_empty(),
    "there is nothing to send"
  );
  presses(&mut screen, "attach");
  screen.click("message");
  keyboard_comes(&mut screen);
  screen.write("Say it in the README too.");
  screen.settle();
  assert_eq!(
    screen.focus().as_deref(),
    Some("message"),
    "it grows and keeps the keyboard"
  );
  let room = screen.bounds("room");
  assert!(
    room.height > 302.0 + 34.0 + 150.0,
    "it is as high as what covers it: {room:?}"
  );
  let end = room.y + room.height;
  assert!(
    (end - 874.0).abs() < 1.0,
    "the end of the talk stays above the box and the keyboard: {end}"
  );
  screen.picture_of_a_moment("iphone-writing");
  presses(&mut screen, "send");
  assert!(screen.shows("Say it in the README too."));
  assert!(!screen.is_there("picture-away"));
  assert!(phone.live("csv-row-missing").works.get_untracked());
}

#[test]
fn iphone_starts_a_chat_that_shows_its_plan() {
  let (mut screen, _) = connected();
  presses(&mut screen, "new-chat");
  screen.picture_of_a_moment("iphone-new-chat");
  screen.click("first-message");
  screen.write("Also for the harbours.");
  presses(&mut screen, "start-chat");
  assert!(screen.shows("Search that finds a stop while you type"));
  screen.picture_of_a_moment("iphone-plan");
  presses(&mut screen, "start");
  assert!(screen.shows("Also for the harbours."));
  presses(&mut screen, "back");
  assert!(screen.is_there("chat-stop-search"));
}

#[test]
fn iphone_changes_its_look_and_disconnects() {
  let (mut screen, phone) = connected();
  presses(&mut screen, "settings");
  assert!(screen.shows("Connected"));
  screen.picture_of_a_moment("iphone-settings");
  for look in ["Automatic", "Light", "Dark"] {
    let before = screen.shows(look);
    presses(&mut screen, "appearance");
    assert!(!before && screen.shows(look), "{look}");
  }
  presses(&mut screen, "disconnect");
  assert!(!phone.is_connected.get_untracked());
  assert!(screen.shows("Connect to Your Computer"));
  presses(&mut screen, "address");
  presses(&mut screen, "again");
  assert!(screen.shows("Needs You"), "it begins with the chats again");
}

#[test]
fn iphone_has_nothing_that_sticks_out() {
  let (mut screen, _) = connected();
  assert_eq!(screen.sticks_out_of("chats"), Vec::<String>::new());
  presses(&mut screen, "chat-csv-row-missing");
  assert_eq!(screen.sticks_out_of("talk"), Vec::<String>::new());
}

#[test]
fn iphone_is_light_as_well() {
  let (mut screen, _) = connected();
  theme::show(screen.app().theme(), Theme::Light);
  screen.settle();
  screen.picture_of_a_moment("iphone-chats-light");
  presses(&mut screen, "chat-csv-row-missing");
  assert!(screen.is_light());
  screen.picture_of_a_moment("iphone-at-work-light");
}
