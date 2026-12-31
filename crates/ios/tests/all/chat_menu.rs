use simpleharness_ui::screen::Screen;

use crate::support::{keyboard_comes, opens, presses};

const TOO_LONG: &str = " in the header of every page of the ferry times";

fn renames(screen: &mut Screen) {
  presses(screen, "more");
  presses(screen, "menu-rename");
  keyboard_comes(screen);
  assert_eq!(screen.focus().as_deref(), Some("rename-field"));
}

#[test]
fn iphone_opens_the_menu_of_a_chat_and_a_touch_beside_it_closes_it() {
  let (mut screen, _) = opens("search-in-header");
  assert!(!screen.is_there("menu"));
  presses(&mut screen, "more");
  let menu = screen.bounds("menu");
  assert_eq!(
    (menu.x, menu.y, menu.width),
    (136.0, 119.0, 250.0),
    "it hangs below its button"
  );
  screen.tap_at(60.0, 600.0);
  assert!(!screen.is_there("menu"));
  assert!(screen.is_there("more"));
}

#[test]
fn iphone_renames_a_chat() {
  let (mut screen, phone) = opens("search-in-header");
  let title = &phone.live("search-in-header").title;
  renames(&mut screen);
  assert!(!screen.is_there("message"), "the box is not over the keyboard");
  screen.write(" again");
  presses(&mut screen, "rename-save");
  assert_eq!(
    title.get_untracked(),
    "Search in header again",
    "it begins at the end of the name"
  );
  assert!(screen.shows("Search in header again"));
  assert!(screen.is_there("message"));

  renames(&mut screen);
  screen.write(" and again");
  presses(&mut screen, "rename-cancel");
  assert_eq!(title.get_untracked(), "Search in header again", "X does not save it");

  renames(&mut screen);
  screen.write("!");
  screen.key("Enter");
  assert_eq!(title.get_untracked(), "Search in header again!");

  renames(&mut screen);
  screen.write("!");
  screen.tap_at(200.0, 400.0);
  assert_eq!(
    title.get_untracked(),
    "Search in header again!!",
    "a touch elsewhere saves it"
  );

  presses(&mut screen, "back");
  assert!(screen.shows("Search in header again!!"));
  screen.click("search");
  screen.write("again!!");
  screen.settle();
  assert!(screen.is_there("chat-search-in-header"));
}

#[test]
fn iphone_keeps_what_was_begun_to_write_while_a_chat_is_renamed() {
  let (mut screen, phone) = opens("search-in-header");
  screen.click("message");
  screen.write("Make it wider.");
  renames(&mut screen);
  presses(&mut screen, "rename-cancel");
  presses(&mut screen, "send");
  let sent = phone.live("search-in-header").sent.get_untracked();
  assert_eq!(sent[0].text, "Make it wider.");
}

#[test]
fn iphone_says_why_a_name_is_refused() {
  let (mut screen, phone) = opens("search-in-header");
  renames(&mut screen);
  screen.write(TOO_LONG);
  presses(&mut screen, "rename-save");
  assert!(screen.shows("The chat cannot be saved: database or disk is full."));
  assert!(screen.is_there("rename-field"));
  let title = &phone.live("search-in-header").title;
  assert_eq!(title.get_untracked(), "Search in header");
  presses(&mut screen, "rename-cancel");
  assert!(!screen.is_there("rename-refused"));
}

#[test]
fn iphone_archives_a_chat_and_brings_it_back() {
  let (mut screen, phone) = opens("search-in-header");
  presses(&mut screen, "more");
  presses(&mut screen, "menu-archive");
  assert!(screen.shows("Chats"));
  assert!(!screen.is_there("chat-search-in-header"));
  screen.click("search");
  screen.write("header");
  screen.settle();
  presses(&mut screen, "chat-search-in-header");
  presses(&mut screen, "more");
  assert!(!screen.is_there("menu-archive"));
  presses(&mut screen, "menu-bring-back");
  let archived = &phone.live("search-in-header").is_archived;
  assert!(!archived.get_untracked());
  assert!(screen.is_there("message"), "the chat stays open");

  archived.set(true);
  screen.click("message");
  screen.write("Go on.");
  presses(&mut screen, "send");
  assert!(!archived.get_untracked(), "a message brings it back too");
}

#[test]
fn iphone_does_not_archive_a_chat_that_works_or_waits() {
  let (mut screen, phone) = opens("csv-row-missing");
  presses(&mut screen, "more");
  assert!(screen.shows("still working"));
  screen.tap_with_finger("menu-archive");
  assert!(screen.is_there("menu"));
  assert!(!phone.live("csv-row-missing").is_archived.get_untracked());

  let (mut screen, _) = opens("winter-timetable");
  presses(&mut screen, "sheet-close");
  presses(&mut screen, "more");
  assert!(screen.shows("waits for you"));
}

#[test]
fn iphone_asks_before_it_deletes_a_chat() {
  let (mut screen, _) = opens("search-in-header");
  presses(&mut screen, "more");
  presses(&mut screen, "menu-delete");
  assert!(screen.shows("Delete This Chat?"));
  assert!(screen.shows("All that was said in it is gone for good. The files it changed stay as they are."));
  presses(&mut screen, "keep-chat");
  assert!(!screen.is_there("delete-chat"));
  assert!(screen.is_there("message"));

  presses(&mut screen, "more");
  presses(&mut screen, "menu-delete");
  presses(&mut screen, "delete-chat");
  assert!(screen.shows("Chats"));
  assert!(!screen.is_there("chat-search-in-header"));
  screen.click("search");
  screen.write("header");
  screen.settle();
  assert!(!screen.is_there("chat-search-in-header"));
}

#[test]
fn iphone_names_what_is_lost_with_a_worktree() {
  let (mut screen, _) = opens("csv-row-missing");
  presses(&mut screen, "more");
  presses(&mut screen, "menu-delete");
  assert!(screen.shows(
    "The agent in it is stopped. All that was said in it is gone for good, and the folder of its worktree is deleted, \
     also what git ignores there, such as .env. Its 2 commits stay on the branch csv-row-missing."
  ));
  assert!(screen.shows("7 files are not committed and will be lost:"));
  assert!(screen.shows("notes.md"));
  assert!(!screen.shows("README.md"));
  presses(&mut screen, "show-more");
  assert!(screen.shows("README.md"));
  assert!(screen.shows("src/import/line.rs"));
  assert!(!screen.is_there("show-more"));
}

#[test]
fn iphone_keeps_the_buttons_when_much_would_be_lost() {
  let (mut screen, _) = opens("winter-timetable");
  presses(&mut screen, "sheet-close");
  presses(&mut screen, "more");
  presses(&mut screen, "menu-delete");
  assert!(screen.shows("The agent in it and its 2 helpers are stopped."));
  assert!(screen.shows("still working · 1 commit"));
  assert!(screen.shows("merged"));
  let before = screen.bounds("delete-middle").height;
  presses(&mut screen, "show-more");
  let middle = screen.bounds("delete-middle").height;
  assert!(
    middle >= before && middle <= 874.0 - 390.0,
    "the middle scrolls: {middle}"
  );
  assert!(screen.is_there("keep-chat") && screen.is_there("delete-chat"));
}
