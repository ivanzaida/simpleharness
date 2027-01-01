use std::time::Duration;

use simpleharness_ios::computer::Reached;
use simpleharness_link::phone::Ask;

use crate::support::computer::CSV_ROW_MISSING;
use crate::support::{STUDIO, connected, opens};

#[test]
fn iphone_keeps_what_was_written_for_a_computer_that_is_offline() {
  let mut app = opens(CSV_ROW_MISSING);
  app.relay.has(STUDIO, false);
  app.rests();
  assert!(app.shows("STUDIO has been offline"));
  assert!(!app.is_there("stop"));
  assert!(app.shows("The import loses the last row."), "what was seen stays");
  app.writes("message", "Say it in the README too.");
  app.picture_of_a_moment("iphone-offline");
  app.presses("send");
  assert_eq!(app.value("message"), "Say it in the README too.");
  assert_eq!(app.studio().asked(), []);

  app.relay.has(STUDIO, true);
  app.rests();
  assert!(!app.is_there("waits"));
  app.presses("send");
  let asked = app.studio().asked();
  assert!(matches!(&asked[..], [Ask::Say { .. }]), "{asked:?}");
}

#[test]
fn iphone_comes_back_to_a_computer_whose_program_ended() {
  let mut app = opens(CSV_ROW_MISSING);
  app.studio().ends();
  app.settle();
  app
    .studio()
    .changes(CSV_ROW_MISSING, |known| known.chat.title = "Last row".into());
  assert!(!app.shows("Last row"), "nobody has told it");
  app.wait(Duration::from_secs(2));
  app.awaits("Last row");
  app.presses("stop");
  assert!(app.shows("Claude Code was stopped here."));
}

#[test]
fn iphone_does_not_wait_for_the_next_attempt_when_somebody_wants_it() {
  let mut app = connected();
  app.studio().ends();
  app.settle();
  app.connection.phone.get_untracked().unwrap().tries_again();
  app.settle();
  let computers = app.connection.phone.get_untracked().unwrap().computers.get_untracked();
  app.until("it is reached again", |_| {
    computers[0].reached.get_untracked() == Reached::There
  });
}
