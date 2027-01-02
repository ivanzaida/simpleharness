use simpleharness_link::phone::{Ask, Broke, Line, Now, With};

use crate::support::computer::{
  CSV_ROW_MISSING, Computer, FEED_BREAKS_OFF, HARBOUR_PAGE, OLD_NOTES, PRINT_DEPARTURES, SEARCH_IN_HEADER,
};
use crate::support::{connected, opens};

#[track_caller]
fn number_of_the_first(computer: &Computer) -> u64 {
  let asked = computer.chat(SEARCH_IN_HEADER).unwrap();
  let Some(Line::You { number, .. }) = asked.lines.first() else {
    panic!("{:?}", asked.lines);
  };
  *number
}

#[test]
fn iphone_stops_an_agent_and_writes_to_it() {
  let mut app = opens(CSV_ROW_MISSING);
  assert!(
    app.shows("Runs the tests of the import"),
    "a command says what it is for"
  );
  app.picture_of_a_moment("iphone-at-work");
  app.presses("stop");
  assert!(app.shows("Claude Code was stopped here."));
  let room = app.bounds("room");
  assert!(
    (room.y + room.height - 874.0).abs() < 1.0,
    "a talk that outgrows the screen goes on with its end: {room:?}"
  );
  app.picture_of_a_moment("iphone-stopped");
  app.studio().asked();
  app.presses("send");
  assert_eq!(app.studio().asked(), [], "there is nothing to send");

  app.presses("attach");
  app.picture_of_a_moment("iphone-attach");
  app.presses("attach-library");
  app.awaits_id("picture-away-0");
  app.begins_to_write_in("message");
  app.keyboard_comes();
  app.write("Say it in the README too.");
  app.settle();
  assert_eq!(
    app.focus().as_deref(),
    Some("message"),
    "it grows and keeps the keyboard"
  );
  let room = app.bounds("room");
  assert!(
    room.height > 302.0 + 34.0 + 150.0,
    "it is as high as what covers it: {room:?}"
  );
  let end = room.y + room.height;
  assert!(
    (end - 874.0).abs() < 1.0,
    "the end of the talk stays above the box and the keyboard: {end}"
  );
  app.picture_of_a_moment("iphone-writing");
  app.presses("send");
  let asked = app.studio().asked();
  let [Ask::Say { message, .. }] = &asked[..] else {
    panic!("{asked:?}");
  };
  assert_eq!(
    (&*message.text, message.pictures.len()),
    ("Say it in the README too.", 1)
  );
  assert!(!app.is_there("picture-away-0"));
  assert!(!app.is_there("broke"));
  assert_eq!(app.studio().last_said(CSV_ROW_MISSING), "Say it in the README too.");
}

#[test]
fn iphone_shows_the_words_of_an_agent_as_they_come() {
  let mut app = opens(CSV_ROW_MISSING);
  app.studio().changes(CSV_ROW_MISSING, |known| {
    known.lines.push(Line::Text {
      text: "All three".into(),
    });
  });
  app.awaits("All three");
  app.studio().changes(CSV_ROW_MISSING, |known| {
    known.lines.pop();
    known.lines.push(Line::Text {
      text: "All three tests pass.".into(),
    });
    known.chat.now = Now::Done;
  });
  app.awaits("All three tests pass.");
  assert!(!app.is_there("at-work") && !app.is_there("stop"));
}

#[test]
fn iphone_keeps_the_words_that_the_computer_refused() {
  let mut app = opens(SEARCH_IN_HEADER);
  app.studio().refuses(Some("The disk is full."));
  app.writes("message", "Make it wider.");
  app.presses("send");
  assert!(app.shows("The disk is full."));
  assert_eq!(app.value("message"), "Make it wider.");
  app.presses("trouble-away");
  app.studio().refuses(None);
  app.presses("send");
  assert_eq!(app.value("message"), "");
  assert_eq!(app.studio().last_said(SEARCH_IN_HEADER), "Make it wider.");
}

#[test]
fn iphone_lets_messages_wait_while_an_agent_works() {
  let mut app = opens(CSV_ROW_MISSING);
  for text in ["Say it in the README too.", "Then make a release.", "And tell Ines."] {
    app.writes("message", text);
    app.presses("send");
  }
  let waits = app.ids("waiting-");
  assert_eq!(waits.len(), 3);
  assert!(app.shows("when Claude Code is done"));
  app.picture_of_a_moment("iphone-waiting");

  app.presses(&waits[1]);
  app.picture_of_a_moment("iphone-waiting-menu");
  app.presses("waiting-away");
  assert!(!app.shows("Then make a release."));

  app.presses(&waits[2]);
  app.presses("waiting-change");
  app.until("the whole message has come", |app| {
    app.value("message") == "And tell Ines."
  });
  app.presses("change-away");
  assert_eq!(app.value("message"), "");
  app.presses(&waits[2]);
  app.presses("waiting-change");
  app.until("the whole message has come", |app| {
    app.value("message") == "And tell Ines."
  });
  app.begins_to_write_in("message");
  app.write(" Today.");
  app.presses("send");
  assert!(app.shows("And tell Ines. Today."));

  app.presses(&waits[0]);
  app.presses("waiting-steer");
  assert!(app.shows("Claude Code hasn’t read this yet"));
  app.picture_of_a_moment("iphone-steered");
  let unread = app.ids("unread-");
  app.presses(&unread[0]);
  app.presses("waiting-away");
  assert!(!app.shows("Say it in the README too."));
}

#[test]
fn iphone_changes_a_message_that_was_read() {
  let mut app = opens(SEARCH_IN_HEADER);
  app.holds("says-0");
  app.picture_of_a_moment("iphone-held");
  app.presses("held-copy");
  assert_eq!(app.copied().as_deref(), Some("Move the search into the header."));
  app.holds("says-3");
  assert!(app.is_there("held-copy") && !app.is_there("held-change"));
  app.presses("held-beside");
  assert!(!app.is_there("held-menu"));

  app.holds("says-0");
  app.presses("held-change");
  assert!(app.shows("Once you send it, all that came after is removed."));
  app.picture_of_a_moment("iphone-changing");
  app.begins_to_write_in("message");
  app.write(" On every page.");
  let first = number_of_the_first(&app.studio());
  app.presses("send");
  let asked = app.studio().asked();
  assert!(
    matches!(&asked[..], [Ask::SayInstead { of, .. }] if *of == first),
    "{asked:?}"
  );
  assert_eq!(
    app.studio().last_said(SEARCH_IN_HEADER),
    "Move the search into the header. On every page."
  );
  assert!(!app.shows("Moved, and the tests pass."));
}

#[test]
fn iphone_does_not_change_a_message_while_an_agent_works() {
  let mut app = opens(CSV_ROW_MISSING);
  app.holds("says-0");
  assert!(app.shows("Stop the agent first"));
  app.tap_with_finger("held-change");
  assert!(!app.shows("Once you send it"));
}

#[test]
fn iphone_goes_on_after_a_turn_broke_off() {
  let mut app = opens(FEED_BREAKS_OFF);
  assert!(app.shows("Claude Code gave up: API Error: Repeated 529 Overloaded errors."));
  app.picture_of_a_moment("iphone-gave-up");
  app.presses("go-on");
  assert!(!app.is_there("broke"));

  let mut app = opens(OLD_NOTES);
  assert!(app.shows("The Claude Code account Work is at its limit until 16:00."));
  app.picture_of_a_moment("iphone-at-its-limit");
  app.presses("go-on");
  let asked = app.studio().asked();
  let [
    Ask::TryAgain {
      with: With { account, .. },
      ..
    },
  ] = &asked[..]
  else {
    panic!("{asked:?}");
  };
  assert_eq!(account, "claude-client");
}

#[test]
fn iphone_opens_what_a_step_did() {
  let mut app = opens(CSV_ROW_MISSING);
  app.presses("steps-5");
  app.picture_of_a_moment("iphone-steps");
  app.presses("steps-5-0");
  assert!(app.shows("Change"));
  assert!(app.is_there("diff"));
  app.picture_of_a_moment("iphone-step-change");
  app.presses("sheet-close");
  app.presses("steps-5-2");
  assert!(app.shows("Command"));
  app.picture_of_a_moment("iphone-step-command");
  app.presses("sheet-close");
  app.presses("steps-5");
  assert!(!app.is_there("steps-5-0"));
}

#[test]
fn iphone_shows_code_and_pictures() {
  let mut app = opens(PRINT_DEPARTURES);
  app.picture_of_a_moment("iphone-code");
  let mut app = opens(HARBOUR_PAGE);
  app.awaits_id("picture-0-0");
  app.picture_of_a_moment("iphone-pictures");
  app.presses("picture-0-0");
  assert!(app.shows("1 of 2"));
  app.picture_of_a_moment("iphone-picture");
  app.presses("picture-share");
  assert_eq!(app.iphone.did(), ["shares"]);
  app.presses("pictures-close");
  assert!(!app.is_there("pictures"));
}

#[test]
fn iphone_brings_the_older_lines_when_they_are_wanted() {
  let mut app = connected();
  app.studio().shows_at_first(3);
  app.presses("chat-1");
  assert!(app.is_there("older"));
  assert!(!app.is_there("says-0"));
  app.presses("older");
  app.awaits_id("says-0");
  assert!(!app.is_there("older"));
}

#[test]
fn iphone_says_that_a_chat_was_deleted_elsewhere() {
  let mut app = opens(CSV_ROW_MISSING);
  app.studio().deletes(CSV_ROW_MISSING);
  app.awaits("This chat was deleted.");
}

#[test]
fn iphone_shows_what_broke_only_at_the_end() {
  let mut app = opens(SEARCH_IN_HEADER);
  app.studio().changes(SEARCH_IN_HEADER, |known| {
    known.lines.push(Line::Broke {
      broke: Broke::Interrupted,
    });
  });
  app.awaits("DeepSeek was cut off here.");
  app.studio().changes(SEARCH_IN_HEADER, |known| {
    known.lines.push(Line::Text {
      text: "I go on.".into(),
    });
  });
  app.awaits("I go on.");
  assert!(!app.is_there("broke"));
}

const FROM_THE_EDGE: (f32, f32) = (10.0, 400.0);

#[test]
fn iphone_goes_back_when_it_is_swiped_from_the_left_edge() {
  let mut app = opens(CSV_ROW_MISSING);
  app.swipe(FROM_THE_EDGE, (60.0, 400.0));
  app.rests();
  assert!(app.is_there("message"), "it was let go too early");
  app.swipe(FROM_THE_EDGE, (300.0, 400.0));
  app.rests();
  assert!(!app.is_there("message"));
  assert!(app.is_there("search"));
  app.swipe(FROM_THE_EDGE, (300.0, 400.0));
  app.rests();
  assert!(app.is_there("search"), "nothing is behind the first one");
}

#[test]
fn iphone_is_not_swiped_back_below_a_sheet() {
  let mut app = opens(CSV_ROW_MISSING);
  app.presses("more");
  app.presses("menu-delete");
  assert!(app.is_there("sheet-close"));
  for height in [150.0, 800.0] {
    app.swipe((10.0, height), (300.0, height));
    app.rests();
    assert!(app.is_there("message") && app.is_there("sheet-close"), "at {height}");
  }
  app.presses("sheet-close");
  app.swipe(FROM_THE_EDGE, (300.0, 400.0));
  app.rests();
  assert!(!app.is_there("message"));
}
