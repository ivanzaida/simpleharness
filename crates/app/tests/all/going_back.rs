use std::collections::BTreeMap;
use std::time::Duration;

use simpleharness::known::OpenChat;
use simpleharness::place::Pane;
use simpleharness_link::changes::{Lines, Returning, Returns, Stays};
use simpleharness_link::chat::Now;
use simpleharness_link::messages::Ask;
use simpleharness_link::turn::{Ended, Image};
use simpleharness_ui::presses::{DOUBLE, TO_SEE_IT};
use simpleharness_ui::theme::NOT_NOW;

use crate::message_box::has;
use crate::panes::{puts, text};
use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, ROUTES, csv};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::under_messages::rows;

const FIRST: &str = "The timetable import loses the last row of some CSV files. Find out why, fix it and add tests.";
const SECOND: &str = "Run the tests and review the change.";
const CSV_RS: &str = "src/import/csv.rs";
const ROWS_RS: &str = "tests/csv_rows.rs";
const ASKS: &str = "go-back-in-chat";
const TEXT: &str = "message-text";
const TIP: Duration = Duration::from_secs(1);

fn returning(path: &str, what: Returns) -> Returning {
  let path = path.to_owned();
  Returning { path, what }
}

pub fn both_files() -> Vec<Returning> {
  let lines = Some(Lines { added: 1, removed: 1 });
  vec![
    returning(CSV_RS, Returns::AsItWas(lines)),
    returning(ROWS_RS, Returns::IsDeleted),
  ]
}

fn with(returning: Vec<Returning>) -> Stage {
  let mut chat = csv(Far::Passed);
  chat.returning = returning;
  Stage::with(scene::world_with(chat))
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen
}

fn opened_still(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.hold_still();
  screen.open(CSV);
  screen.settle();
  screen
}

fn asks_before<'s>(stage: &'s Stage, says: &str) -> Screen<'s> {
  let mut screen = opened(stage);
  let arrow = arrow(&screen, says);
  screen.click(&arrow);
  screen.settle();
  assert!(screen.is_there(ASKS));
  screen
}

#[track_caller]
fn number(screen: &Screen<'_>, says: &str) -> u64 {
  let ids = screen.ids("message-");
  let mut numbers = ids.iter().filter_map(|id| {
    let number = id["message-".len()..].parse().ok()?;
    (screen.text(id) == says).then_some(number)
  });
  numbers.next().unwrap_or_else(|| panic!("no message says “{says}”"))
}

#[track_caller]
fn arrow(screen: &Screen<'_>, says: &str) -> String {
  format!("under-{}-back", number(screen, says))
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

#[derive(Debug, PartialEq)]
enum Asked {
  GoBack(u64),
  WithFiles(u64, Vec<String>),
}

fn gone(stage: &Stage) -> Vec<Asked> {
  stage.asked(|ask| match ask {
    Ask::GoBack { before, .. } => Some(Asked::GoBack(*before)),
    Ask::GoBackWithFiles { before, files, .. } => Some(Asked::WithFiles(*before, files.clone())),
    _ => None,
  })
}

fn goes_back(ask: &Ask) -> bool {
  matches!(ask, Ask::GoBack { .. } | Ask::GoBackWithFiles { .. })
}

fn looks(stage: &Stage) -> usize {
  let looks = stage.asked(|ask| matches!(ask, Ask::FilesOfGoingBack { .. }).then_some(()));
  looks.len()
}

#[test]
fn going_back_asks_first_and_puts_the_words_into_the_box() {
  let stage = with(both_files());
  let mut screen = asks_before(&stage, FIRST);
  let says = screen.texts();
  for part in [
    "Go back to before this message?",
    FIRST,
    "Put 2 files back as they were",
    "new, is deleted",
  ] {
    assert!(says.contains(part), "“{part}” in {says}");
  }
  assert!(gone(&stage).is_empty());

  screen.click("go-back");
  screen.awaits_id("message-text");
  screen.until("the question is closed", |screen| !screen.is_there(ASKS));
  screen.settle();
  let both = [CSV_RS, ROWS_RS].map(str::to_owned).to_vec();
  assert_eq!(gone(&stage), [Asked::WithFiles(1, both)]);
  assert_eq!(screen.value(TEXT), FIRST);
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  assert!(rows(&screen).is_empty() && screen.ids("reply-").is_empty());
  let files = shown(&screen).files.get_untracked();
  assert!(files.is_empty(), "no file is changed any more: {files:?}");
}

#[test]
fn going_back_takes_a_double_click_for_one() {
  let stage = with(both_files());
  let mut screen = opened(&stage);
  let arrow = arrow(&screen, SECOND);
  screen.double_click(&arrow);
  screen.settle();
  assert!(screen.is_there(ASKS) && gone(&stage).is_empty());
  screen.wait(Duration::from_secs(1));
  screen.double_click("go-back");
  screen.until("the question is closed", |screen| !screen.is_there(ASKS));
  screen.settle();
  assert_eq!(gone(&stage).len(), 1);
  assert_eq!(screen.value(TEXT), SECOND);
}

#[test]
fn going_back_asks_only_for_the_files_that_are_to_go_back() {
  let stays = returning("README.md", Returns::Stays(Stays::ChangedSince));
  let mixed = [&[stays.clone()][..], &both_files()].concat();
  for (files, switches_off, puts_back) in [
    (mixed.clone(), false, true),
    (mixed, true, false),
    (vec![stays], false, false),
    (Vec::new(), false, false),
  ] {
    let stage = with(files.clone());
    let mut screen = asks_before(&stage, SECOND);
    let has_switch = files.iter().any(|file| !file.stays());
    assert_eq!(screen.is_there("going-back-files"), has_switch, "{files:?}");
    if switches_off {
      screen.click("going-back-files");
      screen.settle();
    }
    let before = number(&screen, SECOND);
    screen.click("go-back");
    screen.until("the question is closed", |screen| !screen.is_there(ASKS));
    screen.settle();
    let both = [CSV_RS, ROWS_RS].map(str::to_owned).to_vec();
    let asked = match puts_back {
      true => Asked::WithFiles(before, both),
      false => Asked::GoBack(before),
    };
    assert_eq!(gone(&stage), [asked], "{files:?}");
    assert_eq!(screen.value(TEXT), SECOND);
    assert!(
      screen.shows(FIRST) && !screen.is_there("stay-close"),
      "what is before it stays"
    );
  }
}

fn with_pictures(images: &[Image]) -> Stage {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.said_with("Look at this.", images);
  chat.begins(&scene::codex());
  chat.text("A ferry.");
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  Stage::with(scene::world_with(chat))
}

#[test]
fn going_back_puts_the_message_before_what_stands_in_the_box() {
  let stage = with_pictures(&[scene::photo()]);
  let mut screen = asks_before(&stage, "Look at this.");
  let own = scene::attached();
  has(&shown(&screen), "And the README.", [own.clone()]);
  assert!(screen.shows("Its text and its pictures are put back into the message box."));
  screen.click("go-back");
  screen.until("the question is closed", |screen| !screen.is_there(ASKS));
  screen.settle();
  assert_eq!(screen.value(TEXT), "Look at this.\n\nAnd the README.");
  let pictures = shown(&screen).draft.pictures.get_untracked();
  let images: Vec<_> = pictures.iter().map(|picture| &picture.image).collect();
  assert_eq!(images, [&scene::photo(), &own.image]);
}

#[test]
fn going_back_leaves_no_words_of_a_message_that_is_edited_behind() {
  let behind_all = |words: &str| format!("{words}\n\nAnd the README.");
  for (edits, writes, goes_to, in_box, is_edited) in [
    (
      SECOND,
      " All.",
      FIRST,
      behind_all(&format!("{FIRST}\n\n{SECOND} All.")),
      false,
    ),
    (
      SECOND,
      " All.",
      SECOND,
      behind_all(&format!("{SECOND}\n\n{SECOND} All.")),
      false,
    ),
    (SECOND, "", SECOND, behind_all(SECOND), false),
    (FIRST, " All.", SECOND, format!("{FIRST} All."), true),
  ] {
    let stage = with(Vec::new());
    let mut screen = opened(&stage);
    let chat = shown(&screen);
    has(&chat, "And the README.", []);
    let pencil = format!("under-{}-edit", number(&screen, edits));
    screen.click(&pencil);
    screen.write(writes);
    screen.wait(DOUBLE);
    let arrow = arrow(&screen, goes_to);
    screen.click(&arrow);
    screen.settle();
    screen.click("go-back");
    screen.until("the question is closed", |screen| !screen.is_there(ASKS));
    screen.settle();
    assert_eq!(chat.editing.get_untracked().is_some(), is_edited);
    assert_eq!(screen.value(TEXT), in_box);
    if is_edited {
      let draft = chat.draft.text.get_untracked();
      assert_eq!(draft, behind_all(SECOND));
    }
  }
}

#[test]
fn going_back_brings_the_pictures_of_a_message_that_is_edited_once() {
  let stage = with_pictures(&[scene::picture(), scene::photo()]);
  let mut screen = opened(&stage);
  let of = number(&screen, "Look at this.");
  screen.click(&format!("under-{of}-edit"));
  let edited = shown(&screen).in_box_untracked().pictures;
  screen.until("its pictures are in the box", |_| edited.get_untracked().len() == 2);
  screen.wait(DOUBLE);
  screen.click(&format!("under-{of}-back"));
  screen.settle();
  screen.click("go-back");
  screen.until("the question is closed", |screen| !screen.is_there(ASKS));
  screen.settle();
  let chat = shown(&screen);
  let pictures = chat.draft.pictures.get_untracked();
  let images: Vec<_> = pictures.iter().map(|picture| &picture.image).collect();
  assert_eq!(images, [&scene::picture(), &scene::photo()]);
  assert!(chat.editing.get_untracked().is_none());
  assert_eq!(screen.value(TEXT), "Look at this.");
}

#[test]
fn going_back_counts_the_pictures_that_are_no_longer_kept() {
  let stage = with_pictures(&[scene::picture(), scene::photo()]);
  let mut screen = asks_before(&stage, "Look at this.");
  stage.chat(CSV, |chat| _ = chat.pictures.pop_first());
  screen.click("go-back");
  screen.until("the question is closed", |screen| !screen.is_there(ASKS));
  screen.awaits("1 picture of this message was left out, because it is no longer kept.");
  assert_eq!(shown(&screen).draft.pictures.get_untracked().len(), 1);
}

#[test]
fn going_back_puts_the_words_into_the_box_of_its_chat_when_another_one_is_shown() {
  let stage = with(both_files());
  let mut screen = asks_before(&stage, SECOND);
  let chat = shown(&screen);
  let held = stage.holds(goes_back);
  screen.click("go-back");
  screen.settle();
  screen.open(ROUTES);
  screen.settle();
  held.go();
  screen.until("the chat has gone back", |_| !chat.draft.is_empty());
  screen.settle();
  assert_eq!(screen.value(TEXT), "");
  screen.open(CSV);
  screen.settle();
  assert_eq!(screen.value(TEXT), SECOND);
}

#[test]
fn going_back_waits_until_nothing_works_in_the_chat() {
  let stage = Stage::with(scene::world_with(csv(Far::Delegated)));
  let mut screen = opened_still(&stage);
  let arrow = arrow(&screen, FIRST);
  assert_eq!(
    screen.label(&arrow),
    "Go back to before your message: The timetable import loses the last row of some CSV files. F…"
  );
  screen.hover(&arrow);
  screen.wait(TIP);
  assert!(screen.shows("Stop the agent first"));
  let dimmed = screen.seen(&arrow);
  assert!((dimmed - NOT_NOW).abs() < 0.01, "{dimmed}");
  screen.click(&arrow);
  screen.settle();
  assert!(!screen.is_there(ASKS) && looks(&stage) == 0);

  stage.chat(CSV, |chat| scene::stands(chat, Now::Idle, None));
  screen.leave();
  screen.rest();
  screen.hover(&arrow);
  screen.wait(TIP);
  assert!(screen.shows("Go back to before this message"));
  assert_eq!(screen.seen(&arrow), 1.0);
  screen.click(&arrow);
  screen.awaits_id(ASKS);
}

#[test]
fn going_back_works_by_keyboard_and_gives_the_arrow_the_focus_back() {
  let stage = with(both_files());
  let mut screen = opened_still(&stage);
  let arrow = arrow(&screen, SECOND);
  screen.click("lines");
  screen.leave();
  for _ in 0..60 {
    if screen.focus().as_ref() == Some(&arrow) {
      break;
    }
    screen.key("Tab");
  }
  assert_eq!(screen.focus().as_ref(), Some(&arrow));
  let row = arrow.strip_suffix("-back").unwrap().to_owned();
  for ends in ["Escape", "cancel"] {
    screen.key("Enter");
    screen.awaits_id(ASKS);
    screen.settle();
    assert_ne!(screen.focus().as_ref(), Some(&arrow));
    match ends {
      "Escape" => screen.key("Escape"),
      button => {
        screen.click(button);
        screen.leave();
      }
    }
    screen.until("the question is closed", |screen| !screen.is_there(ASKS));
    screen.rest();
    assert_eq!(screen.focus().as_ref(), Some(&arrow), "after {ends}");
    assert!(screen.is_seen(&row), "after {ends}");
  }
  assert!(gone(&stage).is_empty() && screen.value(TEXT).is_empty());

  screen.key("Enter");
  screen.awaits_id(ASKS);
  screen.settle();
  for _ in 0..8 {
    if screen.focus().as_deref() == Some("go-back") {
      break;
    }
    screen.key("Tab");
  }
  screen.key("Enter");
  screen.until("the question is closed", |screen| !screen.is_there(ASKS));
  screen.settle();
  screen.key("Enter");
  screen.settle();
  assert_eq!(gone(&stage).len(), 1);
  assert_eq!(screen.value(TEXT), SECOND, "a second Enter sends nothing");
}

#[test]
fn going_back_says_why_it_was_refused_and_changes_nothing() {
  let stage = with(both_files());
  let mut screen = asks_before(&stage, FIRST);
  let refusal = "The chat could not be saved: the disk is full.";
  stage.refuses(goes_back, refusal);
  screen.click("go-back");
  screen.awaits(refusal);
  assert!(screen.is_there(ASKS) && screen.value(TEXT).is_empty());
  assert!(screen.shows(SECOND));
  stage.obeys();
  screen.wait(Duration::from_secs(1));
  screen.click("go-back");
  screen.until("the question is closed", |screen| !screen.is_there(ASKS));
  screen.settle();
  assert_eq!(screen.value(TEXT), FIRST);
}

#[test]
fn going_back_names_the_files_that_stay_after_all() {
  for ends in ["its cross", "the next message"] {
    let stage = with(both_files());
    let mut screen = asks_before(&stage, FIRST);
    stage.chat(CSV, |chat| {
      for file in &mut chat.returning {
        file.what = Returns::Stays(Stays::CannotBeWritten);
      }
    });
    screen.click("go-back");
    screen.awaits_id("stay-close");
    screen.settle();
    assert!(screen.shows(&format!(
      "{CSV_RS}, {ROWS_RS} could not be put back and stay as they are."
    )));
    assert_eq!(screen.value(TEXT), FIRST);
    assert_eq!(shown(&screen).files.get_untracked().len(), 2);
    screen.wait(DOUBLE);
    match ends {
      "its cross" => screen.click("stay-close"),
      _ => screen.key("Enter"),
    }
    screen.until(ends, |screen| !screen.is_there("stay-close"));
  }
}

#[test]
fn going_back_looks_at_the_files_again_while_it_asks() {
  let stage = with(both_files());
  let held = stage.holds(|ask| matches!(ask, Ask::FilesOfGoingBack { .. }));
  let mut screen = opened(&stage);
  let arrow = arrow(&screen, SECOND);
  screen.click(&arrow);
  screen.awaits("Looking at the files");
  screen.click("go-back");
  screen.settle();
  assert!(gone(&stage).is_empty(), "nobody has seen yet what happens to the files");
  held.go();
  screen.awaits("Put 2 files back as they were");

  let changed = || returning(CSV_RS, Returns::Stays(Stays::ChangedSince));
  let in_front = screen.desk.places.in_front().clone();
  in_front.set(false);
  stage.chat(CSV, |chat| {
    chat.returning = vec![changed(), returning(ROWS_RS, Returns::IsDeleted)];
  });
  screen.settle();
  assert!(screen.shows("Put 2 files back as they were"));
  in_front.set(true);
  screen.awaits("Put 1 file back as it was");
  assert!(screen.shows("changed since, stays as it is"));

  let begun = scene::codex();
  stage.chat(CSV, |chat| {
    chat.said("Go on.");
    chat.begins(&begun);
  });
  screen.settle();
  screen.click("go-back");
  screen.awaits("An agent is still working in this chat.");
  assert!(screen.is_there(ASKS) && screen.value(TEXT).is_empty());
}

#[test]
fn going_back_is_no_longer_asked_when_its_message_is_gone() {
  let stage = with(both_files());
  for how in ["another window goes back", "another window deletes the chat"] {
    let mut screen = asks_before(&stage, SECOND);
    match how {
      "another window goes back" => {
        let first = number(&screen, FIRST);
        stage.chat(CSV, |chat| chat.goes_back(first + 1));
      }
      _ => stage.change(|world| world.chats.retain(|chat| chat.listed.id != CSV)),
    }
    screen.until(how, |screen| !screen.is_there(ASKS));
    if how == "another window goes back" {
      assert_eq!(screen.value(TEXT), "", "it was not this window that went back");
      stage.change(|world| *world.chat_mut(CSV).unwrap() = csv(Far::Passed));
    }
  }
}

#[test]
fn going_back_loses_no_words_when_the_runner_goes_before_it_answers() {
  for (is_done, in_box) in [(true, "Look at this."), (false, "")] {
    let stage = with_pictures(&[scene::picture()]);
    let mut screen = asks_before(&stage, "Look at this.");
    match is_done {
      true => stage.breaks_once_done(goes_back),
      false => stage.breaks(goes_back),
    }
    screen.click("go-back");
    screen.until("the runner is there again", |screen| {
      !screen.desk.known.is_away() && gone(&stage).len() == 1
    });
    screen.settle();
    let chat = shown(&screen);
    assert_eq!(chat.draft.text.get_untracked(), in_box, "done: {is_done}");
    if is_done {
      screen.until("its picture is there", |_| {
        chat.draft.pictures.get_untracked().len() == 1
      });
    }
    assert_eq!(screen.is_there(ASKS), !is_done);
    assert_eq!(screen.is_there("message-1"), !is_done);
    if !is_done {
      stage.obeys();
      screen.click("go-back");
      screen.until("the question is closed", |screen| !screen.is_there(ASKS));
      screen.settle();
      assert_eq!(screen.value(TEXT), "Look at this.", "its words come once");
    }
  }
}

#[test]
fn going_back_needs_the_runner() {
  let stage = with(both_files());
  let mut screen = asks_before(&stage, FIRST);
  stage.reach(Reach::Waits);
  stage.crash();
  screen.settle();
  screen.click("go-back");
  screen.settle();
  assert!(screen.is_there(ASKS) && gone(&stage).is_empty());
  stage.reach(Reach::Works);
  screen.until("the runner is there again", |screen| !screen.desk.known.is_away());
  screen.settle();
  screen.click("go-back");
  screen.until("the question is closed", |screen| !screen.is_there(ASKS));
  assert_eq!(screen.value(TEXT), FIRST);
}

#[test]
fn going_back_has_the_panes_agree_with_the_files() {
  let file = Pane::File {
    path: CSV_RS.to_owned(),
  };
  for (pane, before, after) in [
    (file, "An agent has written this", "It is as it was"),
    (
      Pane::Changes { file: None },
      "keeps_last_row_with_newline",
      "csv_rows.rs is as it was again",
    ),
  ] {
    let stage = with(both_files());
    puts(&stage, CSV_RS, text("An agent has written this\n"));
    let mut screen = opened(&stage);
    screen.desk.side.open(pane);
    if before.starts_with("keeps") {
      screen.awaits_id(&format!("changed-file-{ROWS_RS}"));
      screen.wait(TO_SEE_IT);
      screen.click(&format!("changed-file-{ROWS_RS}"));
    }
    screen.awaits(before);
    let arrow = arrow(&screen, FIRST);
    screen.click(&arrow);
    screen.settle();
    puts(&stage, CSV_RS, text("It is as it was\n"));
    screen.click("go-back");
    screen.until("the question is closed", |screen| !screen.is_there(ASKS));
    screen.settle();
    let panes = screen.text("place-of-panes");
    assert!(panes.contains(after) && !panes.contains(before), "{panes}");
  }
}

#[test]
fn going_back_renders_only_what_the_switch_changes() {
  let stage = with(both_files());
  let mut screen = asks_before(&stage, FIRST);
  let renders = screen.renders(|screen| screen.click("going-back-files"));
  assert_eq!(renders, BTreeMap::from([("Drawn", 1), ("Unfolding", 1)]));
}
