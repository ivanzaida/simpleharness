use simpleharness_ios::made_up::{ALL_OFFLINE, NO_CHATS, NO_PROJECTS, ONE_OFFLINE, TWO_COMPUTERS};
use simpleharness_link::settings::Theme;
use simpleharness_ui::theme;

use crate::support::{connected, connected_with, keyboard_comes, presses, searches};

#[test]
fn iphone_lists_the_chats() {
  let (mut screen, _) = connected();
  screen.picture_of_a_moment("iphone-chats");
  assert!(!screen.is_there("chat-stop-search"), "it was not begun yet");
  assert!(!screen.is_there("chat-rename-photos-by-date"), "it is archived");
  assert!(!screen.shows("ferry-times · STUDIO"), "there is only one computer");
}

#[test]
fn iphone_names_the_computer_of_each_chat_if_there_are_several() {
  let (mut screen, _) = connected_with(TWO_COMPUTERS);
  assert!(screen.shows("2 computers"));
  assert!(screen.shows("ferry-times · Mini PC"));
  screen.picture_of_a_moment("iphone-chats-of-two");
  let (mut screen, _) = connected_with(ONE_OFFLINE);
  assert!(screen.shows("Running the tests"));
  presses(&mut screen, "settings");
  assert!(screen.shows("Connected") && screen.shows("Offline"));
  screen.picture_of_a_moment("iphone-settings-of-two");
}

#[test]
fn iphone_finds_chats_and_projects_by_their_names() {
  let (mut screen, _) = connected();
  searches(&mut screen, "");
  assert!(
    screen.is_there("chat-csv-row-missing"),
    "it begins with the ones used last"
  );
  assert!(!screen.is_there("chat-rename-photos-by-date"));
  screen.write("photo");
  keyboard_comes(&mut screen);
  screen.picture_of_a_moment("iphone-search");
  assert!(screen.shows("photo-sorter, archived"));
  assert!(screen.is_there("chat-photos-on-the-start-page"));
  assert!(!screen.is_there("chat-winter-timetable"));
  presses(&mut screen, "chat-photos-on-the-start-page");
  assert!(screen.shows("They stand below the newest note"));
  presses(&mut screen, "back");
  assert!(screen.shows("photo-sorter, archived"), "it is where it was");
  presses(&mut screen, "search-close");
  assert!(screen.shows("Needs You"));
}

#[test]
fn iphone_says_what_it_does_not_search() {
  let (mut screen, _) = connected();
  searches(&mut screen, "blank line");
  assert!(screen.is_there("nothing-found"));
  screen.picture_of_a_moment("iphone-search-nothing");
}

#[test]
fn iphone_says_why_the_list_is_empty() {
  let (mut screen, _) = connected_with(NO_CHATS);
  assert!(screen.shows("No Chats Yet"));
  assert!(screen.is_there("new-chat"));
  screen.picture_of_a_moment("iphone-no-chats");
  let (mut screen, _) = connected_with(NO_PROJECTS);
  assert!(screen.shows("No Projects Yet"));
  assert!(!screen.is_there("new-chat") && !screen.is_there("search"));
  screen.picture_of_a_moment("iphone-no-projects");
}

#[test]
fn iphone_says_that_it_loads() {
  let (mut screen, phone) = connected_with(TWO_COMPUTERS);
  phone.is_loaded.set(false);
  screen.settle();
  assert!(screen.shows("From STUDIO and Mini PC."));
  screen.picture_of_a_moment("iphone-loading");
  screen.press_without_a_pointer("new-chat");
  screen.settle();
  assert!(!screen.is_there("start-chat"), "there is no project to choose yet");
}

#[test]
fn iphone_keeps_its_look_and_its_switches() {
  let (mut screen, phone) = connected();
  presses(&mut screen, "settings");
  screen.picture_of_a_moment("iphone-settings");
  presses(&mut screen, "appearance");
  screen.picture_of_a_moment("iphone-appearance");
  presses(&mut screen, "appearance-1");
  assert!(!screen.is_there("appearance-menu"));
  assert!(screen.is_light());
  presses(&mut screen, "notices");
  presses(&mut screen, "face-id");
  assert!(!phone.tells.get_untracked() && !phone.asks_the_face.get_untracked());
  presses(&mut screen, "back");
  presses(&mut screen, "settings");
  assert!(screen.shows("Light"));
}

#[test]
fn iphone_asks_before_it_disconnects() {
  let (mut screen, phone) = connected();
  presses(&mut screen, "settings");
  presses(&mut screen, "disconnect");
  assert!(screen.shows("Disconnect This iPhone?"));
  screen.picture_of_a_moment("iphone-disconnect");
  presses(&mut screen, "stay");
  assert!(!screen.is_there("leave"));
  presses(&mut screen, "disconnect");
  presses(&mut screen, "leave");
  assert!(phone.connection.phone.get_untracked().is_none());
  assert!(screen.shows("Connect to Your Computers"));
}

#[test]
fn iphone_has_nothing_that_sticks_out() {
  let (mut screen, _) = connected_with(TWO_COMPUTERS);
  assert_eq!(screen.sticks_out_of("chats"), Vec::<String>::new());
  presses(&mut screen, "chat-csv-row-missing");
  assert_eq!(screen.sticks_out_of("talk"), Vec::<String>::new());
  let (mut screen, _) = connected_with(ALL_OFFLINE);
  presses(&mut screen, "settings");
  assert_eq!(screen.sticks_out_of("settings-list"), Vec::<String>::new());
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
