use simpleharness_link::chat::ChatId;
use simpleharness_link::phone::Ask;

use crate::support::computer::{CSV_ROW_MISSING, SEARCH_IN_HEADER, WINTER_TIMETABLE};
use crate::support::{App, opens};

#[track_caller]
fn renames(app: &mut App) {
  app.presses("more");
  app.presses("menu-rename");
  app.keyboard_comes();
  assert_eq!(app.focus().as_deref(), Some("rename-field"));
}

fn title(app: &App) -> String {
  app.studio().chat(SEARCH_IN_HEADER).unwrap().chat.title
}

fn is_put_away(app: &App, chat: ChatId) -> bool {
  app.studio().chat(chat).unwrap().chat.put_away
}

#[test]
fn iphone_opens_the_menu_of_a_chat_and_a_touch_beside_it_closes_it() {
  let mut app = opens(SEARCH_IN_HEADER);
  assert!(!app.is_there("menu"));
  app.presses("more");
  let menu = app.bounds("menu");
  assert_eq!(
    (menu.x, menu.y, menu.width),
    (136.0, 119.0, 250.0),
    "it hangs below its button"
  );
  app.tap_at(60.0, 600.0);
  assert!(!app.is_there("menu"));
  assert!(app.is_there("more"));
}

#[test]
fn iphone_renames_a_chat() {
  let mut app = opens(SEARCH_IN_HEADER);
  renames(&mut app);
  assert!(!app.is_there("message"), "the box is not over the keyboard");
  app.write(" again");
  app.presses("rename-save");
  assert_eq!(
    title(&app),
    "Search in header again",
    "it begins at the end of the name"
  );
  assert!(app.shows("Search in header again"));
  assert!(app.is_there("message"));

  renames(&mut app);
  app.write(" and again");
  app.presses("rename-cancel");
  assert_eq!(title(&app), "Search in header again", "X does not save it");

  renames(&mut app);
  app.write("!");
  app.key("Enter");
  app.rests();
  assert_eq!(title(&app), "Search in header again!");

  renames(&mut app);
  app.write("!");
  app.tap_at(200.0, 400.0);
  app.rests();
  assert_eq!(title(&app), "Search in header again!!", "a touch elsewhere saves it");

  app.presses("back");
  assert!(app.shows("Search in header again!!"));
  app.searches("again!!");
  assert!(app.is_there("chat-8"));
}

#[test]
fn iphone_keeps_what_was_begun_to_write_while_a_chat_is_renamed() {
  let mut app = opens(SEARCH_IN_HEADER);
  app.click("message");
  app.write("Make it wider.");
  renames(&mut app);
  app.presses("rename-cancel");
  app.presses("send");
  assert_eq!(app.studio().last_said(SEARCH_IN_HEADER), "Make it wider.");
}

#[test]
fn iphone_says_why_a_name_is_refused() {
  let mut app = opens(SEARCH_IN_HEADER);
  renames(&mut app);
  app.write(" again");
  app
    .studio()
    .refuses(Some("The chat cannot be saved: database or disk is full."));
  app.presses("rename-save");
  assert!(app.shows("The chat cannot be saved: database or disk is full."));
  assert!(app.is_there("rename-field"));
  assert_eq!(title(&app), "Search in header");
  app.presses("rename-cancel");
  assert!(!app.is_there("rename-refused"));
}

#[test]
fn iphone_archives_a_chat_and_brings_it_back() {
  let mut app = opens(SEARCH_IN_HEADER);
  app.presses("more");
  app.presses("menu-archive");
  assert!(app.shows("Chats"));
  assert!(!app.is_there("chat-8"));
  app.searches("header");
  app.presses("chat-8");
  app.presses("more");
  assert!(!app.is_there("menu-archive"));
  app.presses("menu-bring-back");
  assert!(!is_put_away(&app, SEARCH_IN_HEADER));
  assert!(app.is_there("message"), "the chat stays open");

  app
    .studio()
    .changes(SEARCH_IN_HEADER, |known| known.chat.put_away = true);
  app.settle();
  app.click("message");
  app.write("Go on.");
  app.presses("send");
  assert!(!is_put_away(&app, SEARCH_IN_HEADER), "a message brings it back too");
}

#[test]
fn iphone_does_not_archive_a_chat_that_works_or_waits() {
  let mut app = opens(CSV_ROW_MISSING);
  app.presses("more");
  assert!(app.shows("still working"));
  app.tap_with_finger("menu-archive");
  assert!(app.is_there("menu"));
  assert!(!is_put_away(&app, CSV_ROW_MISSING));

  let mut app = opens(WINTER_TIMETABLE);
  app.presses("sheet-close");
  app.presses("more");
  assert!(app.shows("waits for you"));
}

#[test]
fn iphone_asks_before_it_deletes_a_chat() {
  let mut app = opens(SEARCH_IN_HEADER);
  app.presses("more");
  app.presses("menu-delete");
  assert!(app.shows("Delete This Chat?"));
  assert!(app.shows("All that was said in it is gone for good. The files it changed stay as they are."));
  app.presses("keep-chat");
  assert!(!app.is_there("delete-chat"));
  assert!(app.is_there("message"));

  app.presses("more");
  app.presses("menu-delete");
  app.presses("delete-chat");
  assert!(app.shows("Chats"));
  assert!(!app.is_there("chat-8"));
  let asked = app.studio().asked();
  assert!(
    matches!(
      &asked[..],
      [Ask::Delete {
        chat: SEARCH_IN_HEADER,
        ..
      }]
    ),
    "{asked:?}"
  );
  app.searches("header");
  assert!(!app.is_there("chat-8"));
}

#[test]
fn iphone_names_what_is_lost_with_a_worktree() {
  let mut app = opens(CSV_ROW_MISSING);
  app.presses("more");
  app.presses("menu-delete");
  assert!(app.shows(
    "The agent in it is stopped. All that was said in it is gone for good, and the folder of its worktree is deleted, \
     also what git ignores there, such as .env. Its 2 commits stay on the branch csv-row-missing."
  ));
  assert!(app.shows("7 files are not committed and will be lost:"));
  assert!(app.shows("notes.md"));
  assert!(!app.shows("README.md"));
  app.presses("show-more");
  assert!(app.shows("README.md"));
  assert!(app.shows("src/import/line.rs"));
  assert!(!app.is_there("show-more"));
}

#[test]
fn iphone_keeps_the_buttons_when_much_would_be_lost() {
  let mut app = opens(WINTER_TIMETABLE);
  app.presses("sheet-close");
  app.presses("more");
  app.presses("menu-delete");
  assert!(app.shows("The agent in it and its 2 helpers are stopped."));
  assert!(app.shows("still working · 1 commit"));
  assert!(app.shows("merged"));
  let before = app.bounds("delete-middle").height;
  app.presses("show-more");
  let middle = app.bounds("delete-middle").height;
  assert!(
    middle >= before && middle <= 874.0 - 390.0,
    "the middle scrolls: {middle}"
  );
  assert!(app.is_there("keep-chat") && app.is_there("delete-chat"));
}
