use std::time::Duration;

use simpleharness::chat::attached::Read;
use simpleharness::known::OpenChat;
use simpleharness::place::Pane;
use simpleharness_link::changes::{Edited, How};
use simpleharness_link::chat::Message;
use simpleharness_link::messages::Ask;
use simpleharness_link::project::{Found, Named};
use simpleharness_ui::presses::DOUBLE;

use crate::message_box::{both, reads_slowly};
use crate::support::conversation::who;
use crate::support::scene::{CSV, FERRY_TIMES, Far, csv, world_with};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const TEXT: &str = "message-text";
const MENU: &str = "message-files";
const FIRST: &str = "message-files-0";
const DRAWN: [&str; 6] = [
  "src/import/csv.rs",
  "tests/csv_rows.rs",
  "tests/csv-samples/",
  "tests/csv-samples/harbours.csv",
  "tests/csv-samples/north-harbours.csv",
  r"E:\shared\customers\northwind-ferries\timetables\winter-2026\checked-by-hand\winter-2026.csv",
];

fn named(files: &[&str]) -> Vec<Named> {
  let named = files.iter().map(|path| Named {
    path: path.trim_end_matches('/').to_owned(),
    is_folder: path.ends_with('/'),
  });
  named.collect()
}

fn finds(stage: &Stage, letters: &str, files: &[&str], is_reading: bool) {
  let files = named(files);
  stage.change(|world| world.found_for.insert(letters.to_owned(), Found { files, is_reading }));
}

pub fn finds_what_is_drawn(stage: &Stage) {
  finds(stage, "csv", &DRAWN, false);
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.click(TEXT);
  screen.settle();
  screen
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn asked(stage: &Stage) -> Vec<(String, bool)> {
  let asked = stage.asked(|ask| match ask {
    Ask::Find {
      project,
      letters,
      reads_again,
      ..
    } => {
      assert_eq!(project, FERRY_TIMES);
      Some((letters.clone(), *reads_again))
    }
    _ => None,
  });
  stage.forget_asked();
  asked
}

fn is_find(letters: &'static str) -> impl Fn(&Ask) -> bool + Send + Sync + 'static {
  move |ask| matches!(ask, Ask::Find { letters: asked, .. } if asked == letters)
}

fn asks(letters: &str, reads_again: bool) -> (String, bool) {
  (letters.to_owned(), reads_again)
}

fn said(stage: &Stage) -> Vec<Message> {
  stage.asked(|ask| match ask {
    Ask::Say { message, .. } | Ask::SayInstead { message, .. } => Some(message.clone()),
    _ => None,
  })
}

#[test]
fn naming_finds_a_file_and_sends_its_path_as_it_stands() {
  let stage = Stage::drawn();
  finds_what_is_drawn(&stage);
  let mut screen = opened(&stage);
  screen.write("Does ");
  assert_eq!(asked(&stage), []);
  screen.write("@csv");
  screen.awaits_id(FIRST);
  assert_eq!(asked(&stage), [asks("csv", true)]);
  screen.key("Enter");
  assert!(!screen.is_there(MENU) && said(&stage).is_empty());
  screen.write("keep it?");
  assert_eq!(screen.value(TEXT), "Does @src/import/csv.rs keep it?");
  screen.key("Enter");
  screen.settle();
  let said: Vec<String> = said(&stage).into_iter().map(|message| message.text).collect();
  assert_eq!(said, ["Does @src/import/csv.rs keep it?"]);
}

#[test]
fn naming_enter_takes_the_first_match_where_the_menu_opens_under_a_mouse_that_rests() {
  let stage = Stage::drawn();
  finds_what_is_drawn(&stage);
  let mut screen = opened(&stage);
  screen.write("@csv");
  screen.awaits_id(FIRST);
  let third = screen.bounds("message-files-2");
  let (x, y) = (third.x + third.width / 2.0, third.y + third.height / 2.0);
  let is_marked = |screen: &mut Screen<'_>, id: &str| screen.said(id, "a11y_selected").as_deref() == Some("true");
  for (moves, marked, chosen) in [(0.0, FIRST, DRAWN[0]), (1.0, "message-files-2", DRAWN[2])] {
    screen.key("Ctrl+A");
    screen.key("Backspace");
    screen.settle();
    assert!(!screen.is_there(MENU));
    screen.hover_at(x, y);
    screen.write("@csv");
    screen.awaits_id(FIRST);
    if moves > 0.0 {
      screen.hover_at(x + moves, y);
    }
    assert!(is_marked(&mut screen, marked), "{marked}");
    screen.key("Enter");
    assert_eq!(screen.value(TEXT), format!("@{chosen} "));
  }
}

#[test]
fn naming_asks_once_for_the_files_and_then_only_for_letters() {
  let stage = Stage::drawn();
  finds(&stage, "", &["src/import/csv.rs"], false);
  finds(&stage, "c", &["src/import/csv.rs"], false);
  let mut screen = opened(&stage);
  for letters in ["@", "c"] {
    screen.write(letters);
    screen.settle();
  }
  screen.key("Escape");
  screen.write(" @");
  screen.settle();
  assert_eq!(asked(&stage), [asks("", true), asks("c", false), asks("", true)]);
}

#[test]
fn naming_asks_on_while_the_runner_reads() {
  let stage = Stage::drawn();
  finds(&stage, "csv", &[], true);
  let mut screen = opened(&stage);
  screen.write("@csv");
  screen.settle();
  assert!(!screen.is_there(MENU));
  finds(&stage, "csv", &DRAWN[1..], true);
  screen.wait(Duration::from_millis(100));
  screen.awaits_id(FIRST);
  assert!(screen.text(FIRST).contains("csv_rows.rs"));
  finds_what_is_drawn(&stage);
  screen.wait(Duration::from_millis(200));
  screen.until("the better match stands first", |screen| {
    screen.text(FIRST).contains("csv.rs")
  });
  assert_eq!(
    asked(&stage),
    [asks("csv", true), asks("csv", false), asks("csv", false)]
  );
  screen.wait(Duration::from_secs(60));
  assert_eq!(asked(&stage), [], "all is read");

  finds(&stage, "csv_", &[], true);
  screen.write("_");
  screen.settle();
  screen.key("Escape");
  stage.forget_asked();
  screen.wait(Duration::from_secs(60));
  assert_eq!(asked(&stage), [], "nobody looks any more");
}

#[test]
fn naming_ends_once_something_else_is_opened() {
  type Opens = fn(&mut Screen<'_>);
  let opens: [(&str, Opens); 2] = [
    ("agent-menu", |screen| screen.click("agent")),
    ("search-chats", |screen| screen.key("Ctrl+K")),
  ];
  for (opened_id, open) in opens {
    let stage = Stage::drawn();
    finds(&stage, "csv", &[], true);
    let mut screen = opened(&stage);
    screen.write("@csv");
    screen.settle();
    open(&mut screen);
    screen.awaits_id(opened_id);
    stage.forget_asked();
    finds_what_is_drawn(&stage);
    screen.wait(Duration::from_secs(60));
    screen.settle();
    assert_eq!(asked(&stage), [], "{opened_id}");
    assert!(screen.is_there(opened_id) && !screen.is_there(MENU), "{opened_id}");
  }
}

#[test]
fn naming_passes_over_an_answer_that_comes_late() {
  let stage = Stage::drawn();
  finds(&stage, "c", &["late.rs"], false);
  finds(&stage, "cs", &["src/import/csv.rs"], false);
  let mut screen = opened(&stage);
  let held = stage.holds_replies(is_find("c"));
  screen.write("@c");
  screen.write("s");
  screen.awaits_id(FIRST);
  drop(held);
  screen.settle();
  assert!(screen.text(FIRST).contains("csv.rs"));

  let held = stage.holds_replies(is_find("cs"));
  screen.key("Escape");
  screen.write(" @cs");
  shown(&screen).in_box().text.set(String::new());
  screen.settle();
  drop(held);
  screen.settle();
  assert!(!screen.is_there(MENU), "the box was cleared");
}

#[test]
fn naming_forgets_an_enter_that_was_pressed_while_a_picture_was_on_its_way() {
  for key in ["Enter", "Tab"] {
    let stage = Stage::drawn();
    finds(&stage, "c", &["Cargo.toml", "src/import/csv.rs"], false);
    finds(&stage, "cs", &["src/import/csv.rs"], false);
    let mut screen = opened(&stage);
    let read = Read {
      pictures: both().into_iter().take(1).collect(),
      ..Read::default()
    };
    let reads = reads_slowly(&screen, 1, read);
    screen.write("@c");
    screen.awaits_id(FIRST);
    let held = stage.holds_replies(is_find("cs"));
    screen.write("s");
    screen.settle();
    assert!(screen.is_there(MENU), "the list before is still there");
    screen.key(key);
    screen.settle();
    drop(reads);
    let draft = shown(&screen).draft.clone();
    screen.until("it is read", |_| draft.pictures.with_untracked(|all| !all.is_empty()));
    screen.settle();
    drop(held);
    screen.until("the answer is there", |screen| {
      screen.is_there(FIRST) && screen.text(FIRST).contains("csv.rs")
    });
    stage.rests();
    screen.settle();
    assert_eq!(screen.value(TEXT), "@cs", "{key}");
    screen.key(key);
    screen.settle();
    assert_eq!(screen.value(TEXT), "@src/import/csv.rs ", "{key}");
    assert!(said(&stage).is_empty());
  }
}

#[test]
fn naming_tells_what_was_changed_last_and_is_there() {
  let stage = Stage::drawn();
  stage.chat(CSV, |chat| {
    let edited = |path: &str, how| Edited {
      path: path.to_owned(),
      from: None,
      how,
      lines: None,
      who: who("Codex"),
    };
    chat.files = vec![
      edited("src/import/csv.rs", How::Changed),
      edited("old.rs", How::Deleted),
      edited("tests/new.rs", How::New),
    ];
  });
  let mut screen = opened(&stage);
  screen.write("@");
  screen.settle();
  let changed = stage.asked(|ask| match ask {
    Ask::Find { changed, .. } => Some(changed.clone()),
    _ => None,
  });
  assert_eq!(changed, [["tests/new.rs", "src/import/csv.rs"]]);
}

#[test]
fn naming_says_nothing_where_the_runner_refuses() {
  let stage = Stage::drawn();
  stage.refuses(is_find("csv"), "The folder is gone.");
  let mut screen = opened(&stage);
  screen.write("@csv");
  screen.settle();
  assert!(!screen.is_there(MENU) && !screen.shows("The folder is gone."));
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage).len(), 1, "it is sent as it stands");
}

#[test]
fn naming_works_in_a_message_that_is_edited() {
  let stage = Stage::drawn();
  finds_what_is_drawn(&stage);
  let mut screen = opened(&stage);
  let pencil = screen
    .ids("under-")
    .into_iter()
    .rfind(|id| id.ends_with("edit"))
    .unwrap();
  screen.click(&pencil);
  screen.awaits_id("message-editing");
  screen.wait(DOUBLE);
  screen.click(TEXT);
  screen.key("Ctrl+End");
  screen.write(" See @csv");
  screen.awaits_id(FIRST);
  screen.key("Escape");
  assert!(!screen.is_there(MENU) && screen.is_there("message-editing"));
  screen.write(" and @csv");
  screen.awaits_id(FIRST);
  screen.key("Tab");
  let whole = "Run the tests and review the change. See @csv and @src/import/csv.rs ";
  assert_eq!(screen.value(TEXT), whole);
  screen.key("Escape");
  assert!(!screen.is_there("message-editing"));
}

#[test]
fn naming_opens_the_file_from_a_message_that_was_sent() {
  let mut chat = csv(Far::Passed);
  chat.said("Does @src/import/csv.rs keep @tests/csv-samples/ and what @anna wrote?");
  let stage = Stage::with(world_with(chat));
  let mut screen = opened(&stage);
  let mut links = screen.ids("message-");
  links.retain(|id| id.contains("-file-"));
  assert_eq!(links.len(), 1, "{links:?}");
  screen.click(&links[0]);
  screen.settle();
  let file = Pane::File {
    path: "src/import/csv.rs".to_owned(),
  };
  assert!(screen.desk.side.shows(&file));
  assert!(screen.shows("while input.read_line(&mut line)? > 0 {"));
}
