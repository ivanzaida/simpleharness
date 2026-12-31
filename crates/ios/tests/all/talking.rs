use simpleharness_ios::made_up::{ALL_OFFLINE, Entry};

use crate::support::{holds, keyboard_comes, last_sent, opens, opens_with, presses};

#[test]
fn iphone_stops_an_agent_and_writes_to_it() {
  let (mut screen, phone) = opens("csv-row-missing");
  assert!(screen.is_there("at-work"));
  screen.picture_of_a_moment("iphone-at-work");
  presses(&mut screen, "stop");
  assert!(screen.shows("You stopped Claude Code here."));
  screen.picture_of_a_moment("iphone-stopped");
  let before = phone.live("csv-row-missing").talk.get_untracked();
  presses(&mut screen, "send");
  assert_eq!(
    phone.live("csv-row-missing").talk.get_untracked(),
    before,
    "there is nothing to send"
  );

  presses(&mut screen, "attach");
  screen.picture_of_a_moment("iphone-attach");
  presses(&mut screen, "attach-library");
  screen.begins_to_write_in("message");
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
  assert_eq!(last_sent(&phone, "csv-row-missing"), "Say it in the README too.");
  assert!(!screen.is_there("picture-away-0"));
  assert!(!screen.is_there("broke"));
  assert!(phone.live("csv-row-missing").works.get_untracked());
}

#[test]
fn iphone_lets_messages_wait_while_an_agent_works() {
  let (mut screen, phone) = opens("csv-row-missing");
  let live = phone.live("csv-row-missing");
  for text in ["Say it in the README too.", "Then make a release.", "And tell Ines."] {
    screen.begins_to_write_in("message");
    screen.write(text);
    presses(&mut screen, "send");
  }
  assert_eq!(live.waiting.get_untracked().len(), 3);
  assert!(screen.shows("when Claude Code is done"));
  screen.picture_of_a_moment("iphone-waiting");

  presses(&mut screen, "waiting-1");
  screen.picture_of_a_moment("iphone-waiting-menu");
  presses(&mut screen, "waiting-away");
  assert!(!screen.shows("Then make a release."));

  presses(&mut screen, "waiting-1");
  presses(&mut screen, "waiting-change");
  assert_eq!(screen.value("message"), "And tell Ines.");
  presses(&mut screen, "change-away");
  assert_eq!(live.waiting.get_untracked()[1].text, "And tell Ines.");
  assert_eq!(screen.value("message"), "");

  presses(&mut screen, "waiting-0");
  presses(&mut screen, "waiting-steer");
  assert!(screen.shows("Claude Code hasn’t read this yet"));
  assert_eq!(last_sent(&phone, "csv-row-missing"), "Say it in the README too.");
  screen.picture_of_a_moment("iphone-steered");
  let unread = screen.ids("unread-");
  presses(&mut screen, &unread[0]);
  presses(&mut screen, "waiting-away");
  assert!(!screen.shows("Say it in the README too."));
}

#[test]
fn iphone_changes_a_message_that_was_read() {
  let (mut screen, phone) = opens("search-in-header");
  holds(&mut screen, "says-0");
  screen.picture_of_a_moment("iphone-held");
  presses(&mut screen, "held-copy");
  assert_eq!(screen.copied().as_deref(), Some("Move the search into the header."));
  holds(&mut screen, "says-2");
  assert!(screen.is_there("held-copy") && !screen.is_there("held-change"));
  screen.tap_at(200.0, 860.0);
  screen.settle();
  assert!(!screen.is_there("held-menu"));

  holds(&mut screen, "says-0");
  presses(&mut screen, "held-change");
  assert!(screen.shows("Once you send it, all that came after is removed."));
  screen.picture_of_a_moment("iphone-changing");
  screen.begins_to_write_in("message");
  screen.write(" On every page.");
  presses(&mut screen, "send");
  let talk = phone.live("search-in-header").talk.get_untracked();
  assert_eq!(talk.len(), 1);
  assert_eq!(
    last_sent(&phone, "search-in-header"),
    "Move the search into the header. On every page."
  );
}

#[test]
fn iphone_does_not_change_a_message_while_an_agent_works() {
  let (mut screen, _) = opens("csv-row-missing");
  holds(&mut screen, "says-0");
  assert!(screen.shows("Stop the agent first"));
  screen.tap_with_finger("held-change");
  assert!(!screen.shows("Once you send it"));
}

#[test]
fn iphone_goes_on_after_a_turn_broke_off() {
  let (mut screen, phone) = opens("feed-breaks-off");
  assert!(screen.shows("Claude Code gave up: API Error: Repeated 529 Overloaded errors."));
  screen.picture_of_a_moment("iphone-gave-up");
  presses(&mut screen, "go-on");
  assert!(!screen.is_there("broke"));
  assert!(phone.live("feed-breaks-off").works.get_untracked());

  let (mut screen, phone) = opens("old-notes");
  screen.picture_of_a_moment("iphone-at-its-limit");
  presses(&mut screen, "go-on");
  let live = phone.live("old-notes");
  assert_eq!(live.choice.get_untracked().account, "Client");
  assert!(live.works.get_untracked());
}

#[test]
fn iphone_opens_what_a_step_did() {
  let (mut screen, _) = opens("csv-row-missing");
  presses(&mut screen, "steps-4");
  screen.picture_of_a_moment("iphone-steps");
  presses(&mut screen, "steps-4-0");
  assert!(screen.shows("Change"));
  screen.picture_of_a_moment("iphone-step-change");
  presses(&mut screen, "sheet-close");
  presses(&mut screen, "steps-4-2");
  assert!(screen.shows("Command"));
  screen.picture_of_a_moment("iphone-step-command");
  presses(&mut screen, "sheet-close");
  presses(&mut screen, "steps-4");
  assert!(!screen.is_there("steps-4-0"));
}

#[test]
fn iphone_shows_code_and_pictures() {
  let (mut screen, _) = opens("print-departures");
  screen.picture_of_a_moment("iphone-code");
  let (mut screen, _) = opens("harbour-page");
  screen.picture_of_a_moment("iphone-pictures");
  presses(&mut screen, "picture-0-0");
  assert!(screen.shows("1 of 2"));
  screen.picture_of_a_moment("iphone-picture");
  presses(&mut screen, "pictures-close");
  assert!(!screen.is_there("pictures"));
}

#[test]
fn iphone_writes_what_it_hears() {
  let (mut screen, _) = opens("search-in-header");
  presses(&mut screen, "dictate");
  assert!(screen.is_there("listening"));
  screen.picture_of_a_moment("iphone-dictating");
  assert!(screen.value("message").starts_with("The page still"));
  presses(&mut screen, "dictate");
  assert!(!screen.is_there("listening"));
}

#[test]
fn iphone_keeps_what_was_written_for_a_computer_that_is_offline() {
  let (mut screen, phone) = opens_with(ALL_OFFLINE, "csv-row-missing");
  assert!(screen.shows("STUDIO has been offline since 9:25."));
  assert!(!screen.is_there("stop"));
  let live = phone.live("csv-row-missing");
  live.draft.text.set("Say it in the README too.".into());
  screen.settle();
  screen.picture_of_a_moment("iphone-offline");
  presses(&mut screen, "send");
  assert_eq!(live.draft.text.get_untracked(), "Say it in the README too.");
  presses(&mut screen, "try-again");
  assert!(!screen.is_there("waits"));
  presses(&mut screen, "send");
  let waits = live.waiting.get_untracked();
  assert_eq!(waits[0].text, "Say it in the README too.");
  let talk = live.talk.get_untracked();
  assert!(talk.iter().any(|entry| matches!(entry, Entry::AtWork { .. })));
}
