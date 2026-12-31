use simpleharness_link::devices::Line;
use simpleharness_link::phone::Now;
use simpleharness_link::settings::Theme;
use simpleharness_ui::theme;

use crate::support::computer::{HARBOUR_PAGE, SEARCH_IN_HEADER};
use crate::support::{MINI, STUDIO, connected, connected_to, connected_to_two, studio};

#[test]
fn iphone_lists_the_chats() {
  let mut app = connected();
  app.picture_of_a_moment("iphone-chats");
  assert!(app.shows("Needs You") && app.shows("Wants to run a command"));
  assert!(app.shows("Run the tests"), "an agent at work says what its plan is at");
  assert!(!app.is_there("chat-12"), "it is archived");
  assert!(!app.shows("ferry-times · STUDIO"), "there is only one computer");
}

#[test]
fn iphone_shows_at_once_what_changes_at_the_computer() {
  let mut app = connected();
  app.studio().changes(SEARCH_IN_HEADER, |known| {
    known.chat.title = "Search on top".into();
    known.chat.now = Now::HasPlan;
  });
  app.awaits("Search on top");
  assert!(app.shows("Has a plan"));
}

#[test]
fn iphone_says_which_answers_nobody_has_looked_at() {
  let mut app = connected();
  assert!(!app.shows("New answer"), "all of them were there before this iPhone");
  let later = app.backstage.clock.now() + 60_000;
  app.studio().changes(HARBOUR_PAGE, |known| known.chat.changed = later);
  app.awaits("New answer");
  app.presses("chat-11");
  app.presses("back");
  assert!(!app.shows("New answer"));
}

#[test]
fn iphone_names_the_computer_of_each_chat_if_there_are_several() {
  let mut app = connected_to_two();
  assert!(app.shows("2 computers"));
  assert!(app.shows("ferry-times · Mini PC"));
  app.picture_of_a_moment("iphone-chats-of-two");
  app.relay.has(MINI, false);
  app.rests();
  assert!(app.is_there("chat-1"), "what was seen of it stays");
  app.presses("settings");
  assert!(app.shows("Connected") && app.shows("Offline"));
  app.picture_of_a_moment("iphone-settings-of-two");
}

#[test]
fn iphone_finds_chats_and_projects_by_their_names() {
  let mut app = connected();
  app.searches("");
  assert!(app.is_there("chat-1"), "it begins with the ones used last");
  assert!(!app.is_there("chat-12"));
  app.write("photo");
  app.keyboard_comes();
  app.picture_of_a_moment("iphone-search");
  assert!(app.shows("photo-sorter, archived"));
  assert!(app.is_there("chat-13"));
  assert!(!app.is_there("chat-2"));
  app.presses("chat-13");
  assert!(app.shows("They stand below the newest note"));
  app.presses("back");
  assert!(app.shows("photo-sorter, archived"), "it is where it was");
  app.presses("search-close");
  assert!(app.shows("Needs You"));
}

#[test]
fn iphone_says_what_it_does_not_search() {
  let mut app = connected();
  app.searches("blank line");
  assert!(app.is_there("nothing-found"));
  app.picture_of_a_moment("iphone-search-nothing");
}

#[test]
fn iphone_says_why_the_list_is_empty() {
  let computer = studio();
  computer.has_no_chats();
  let mut app = connected_to(vec![computer]);
  assert!(app.shows("No Chats Yet"));
  assert!(app.is_there("new-chat"));
  app.picture_of_a_moment("iphone-no-chats");

  let computer = studio();
  computer.has_no_projects();
  let mut app = connected_to(vec![computer]);
  assert!(app.shows("No Projects Yet"));
  assert!(!app.is_there("new-chat") && !app.is_there("search"));
  app.picture_of_a_moment("iphone-no-projects");
}

#[test]
fn iphone_says_that_it_loads() {
  let computer = studio();
  computer.is_silent();
  let mut app = connected_to(vec![computer]);
  assert!(app.shows("From STUDIO."));
  app.picture_of_a_moment("iphone-loading");
}

#[test]
fn iphone_keeps_its_look_and_its_switches() {
  let mut app = connected();
  app.presses("settings");
  app.picture_of_a_moment("iphone-settings");
  app.presses("appearance");
  app.picture_of_a_moment("iphone-appearance");
  app.presses("appearance-1");
  assert!(!app.is_there("appearance-menu"));
  assert!(app.is_light());
  app.presses("face-id");
  let kept = &app.connection.around.kept;
  assert_eq!(kept.theme.get_untracked(), Some(Theme::Light));
  assert!(!kept.asks_the_face.get_untracked());
  app.presses("back");
  app.presses("settings");
  assert!(app.shows("Light"));
}

#[test]
fn iphone_asks_before_it_disconnects() {
  let mut app = connected();
  app.presses("settings");
  app.presses("disconnect");
  assert!(app.shows("Disconnect This iPhone?"));
  app.picture_of_a_moment("iphone-disconnect");
  app.presses("stay");
  assert!(!app.is_there("leave"));
  app.presses("disconnect");
  app.presses("leave");
  assert!(app.relay.stands().relay.is_none());
  assert!(app.shows("Connect to Your Computers"));
  assert!(app.connection.around.kept.seen.get_untracked().is_empty());
}

#[test]
fn iphone_says_that_another_device_has_removed_it() {
  let mut app = connected();
  app.relay.changes(|stands| {
    stands.relay = None;
    stands.devices.clear();
    stands.removed_from = Some("relay.kim.dev".into());
  });
  app.awaits_id("was-removed");
  assert!(app.shows("This iPhone was removed from relay.kim.dev on another device."));
}

#[test]
fn iphone_has_nothing_that_sticks_out() {
  let mut app = connected_to_two();
  assert_eq!(app.sticks_out_of("chats"), Vec::<String>::new());
  app.presses("chat-1");
  assert_eq!(app.sticks_out_of("talk"), Vec::<String>::new());
  app.presses("back");
  for computer in [STUDIO, MINI] {
    app.relay.has(computer, false);
  }
  app.rests();
  app.presses("settings");
  assert_eq!(app.sticks_out_of("settings-list"), Vec::<String>::new());
}

#[test]
fn iphone_says_that_the_relay_does_not_answer() {
  let mut app = connected();
  app.relay.is_reached(Line::NotReached);
  app.awaits_id("relay-says");
  assert!(app.shows("relay.kim.dev doesn’t answer. This iPhone tries again by itself."));
  assert!(app.is_there("chat-1"), "what was seen stays");
  app.picture_of_a_moment("iphone-relay-away");
  app.relay.is_reached(Line::Connected);
  app.rests();
  assert!(!app.is_there("relay-says"));
}

#[test]
fn iphone_is_light_as_well() {
  let mut app = connected();
  theme::show(app.app().theme(), Theme::Light);
  app.settle();
  app.picture_of_a_moment("iphone-chats-light");
  app.presses("chat-1");
  assert!(app.is_light());
  app.picture_of_a_moment("iphone-at-work-light");
}
