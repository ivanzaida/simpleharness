use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use lurq::app::events::{ClipboardContent, ClipboardImage, ImeEvent};
use lurq::layout::quad::Quad;
use lurq::node::color::Color;
use serde_json::json;
use simpleharness::chat::attached::{Attaching, Read};
use simpleharness::known::{Attached, OpenChat, Opening, Said};
use simpleharness::place::{Dialog, Page, Pane, Place, Seen};
use simpleharness_link::changes::Lines;
use simpleharness_link::chat::{ChatId, Message, Now, Question};
use simpleharness_link::messages::{Ask, With};
use simpleharness_link::question::{Choice, ChoiceOption};
use simpleharness_link::settings::{AgentKind, Theme};
use simpleharness_link::turn::{Ended, Image};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::screen::REDO;
use simpleharness_ui::theme::Shade;
use tempfile::TempDir;
use tokio::sync::oneshot;

use crate::support::conversation::{Conversation, who};
use crate::support::scene::{
  self, CLAUDE, CODEX, CSV, DEEPSEEK, FERRY_TIMES, Far, NOTES_SITE, OLLAMA, OPENROUTER, PARSER, PHOTO_SORTER, ROUTES,
  codex, csv, now,
};
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::{Reach, Stage};
use crate::support::world::{World, refusal};

const TEXT: &str = "message-text";
const SEND: &str = "message-send";
const STOP: &str = "message-stop";
const TAKE_BACK: &str = "message-take-back";
const NOTE: &str = "message-note";
const CHANGES: &str = "changes-line";

pub const LOST: &str =
  "The page still ends at 17:20, but the printed timetable has a ferry at 19:05. Where does it get lost?";
pub const GONE: &str = "The folder of this project is no longer there: `E:\\code\\ferry-times`. Put it back, or go on in a chat of another project.";

fn opened(stage: &Stage, chat: ChatId) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(chat);
  screen.settle();
  screen
}

fn new_chat(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.awaits_id(TEXT);
  screen.settle();
  screen
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn said(stage: &Stage) -> Vec<(ChatId, Message, With)> {
  stage.asked(|ask| match ask {
    Ask::Say {
      chat, message, with, ..
    } => Some((*chat, message.clone(), with.clone())),
    _ => None,
  })
}

fn is_say(ask: &Ask) -> bool {
  matches!(ask, Ask::Say { .. })
}

fn stops(stage: &Stage) -> Vec<ChatId> {
  stage.asked(|ask| match ask {
    Ask::Stop(chat) => Some(*chat),
    _ => None,
  })
}

/// The hint is drawn only while the field is empty.
fn hint(screen: &mut Screen<'_>) -> String {
  screen.settle();
  screen.text(TEXT).trim().to_owned()
}

pub fn drawn(name: &str) -> PathBuf {
  let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../designs/pictures");
  folder.join(name)
}

fn attached(name: &str, media_type: &str, bytes: Vec<u8>) -> Attached {
  Attached {
    image: Image {
      media_type: media_type.to_owned(),
      bytes: bytes.into(),
    },
    name: Some(name.to_owned()),
  }
}

pub fn both() -> [Attached; 2] {
  let read = |name| fs::read(drawn(name)).unwrap();
  [
    attached("timetable.png", "image/png", read("timetable-page-after.png")),
    attached("timetable.jpg", "image/jpeg", read("timetable-printed.jpg")),
  ]
}

pub fn has(chat: &OpenChat, text: &str, pictures: impl IntoIterator<Item = Attached>) {
  chat.draft.text.set(text.to_owned());
  chat.draft.pictures.set(pictures.into_iter().collect());
}

fn names(chat: &OpenChat) -> Vec<Option<String>> {
  let pictures = chat.draft.pictures.get_untracked();
  pictures.iter().map(|picture| picture.name.clone()).collect()
}

fn pictures(screen: &Screen<'_>) -> Vec<String> {
  let ids = screen.ids("message-picture-");
  ids.into_iter().filter(|id| !id.ends_with("-remove")).collect()
}

pub fn pixels() -> ClipboardImage {
  ClipboardImage::from_rgba(2, 1, vec![255; 8]).unwrap()
}

fn files(all: &[(&str, &[u8])]) -> (TempDir, Vec<PathBuf>) {
  let folder = tempfile::tempdir().unwrap();
  let paths = all.iter().map(|(name, bytes)| {
    let path = folder.path().join(name);
    fs::write(&path, bytes).unwrap();
    path
  });
  let paths = paths.collect();
  (folder, paths)
}

fn attaching(screen: &Screen<'_>) -> Attaching {
  Attaching {
    desk: screen.desk.clone(),
    chat: shown(screen),
  }
}

/// It goes on once what this gives is dropped.
#[must_use]
/// For this the message waits once it is sent. For what a person attaches it cannot be sent at all.
pub fn looks_up_slowly(screen: &Screen<'_>, pictures: usize, read: Read) -> oneshot::Sender<()> {
  let (reads, wait) = oneshot::channel();
  attaching(screen).looks_up_first(pictures, async {
    let _ = wait.await;
    read
  });
  reads
}

pub fn reads_slowly(screen: &Screen<'_>, pictures: usize, read: Read) -> oneshot::Sender<()> {
  let (reads, wait) = oneshot::channel();
  attaching(screen).reads(pictures, async {
    let _ = wait.await;
    read
  });
  reads
}

#[test]
fn thought_time_survives_reopening_during_and_after_a_delayed_first_send() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  let begin = stage.holds(|ask| matches!(ask, Ask::Begin { .. }));
  screen.write("Read the timetable");
  screen.key("Enter");
  screen.awaits_id(TAKE_BACK);
  screen.wait(Duration::from_secs(5));
  begin.go();
  screen.awaits_id(STOP);
  let id = shown(&screen).number.get_untracked().unwrap();
  stage.chat(id, |chat| {
    chat.step(simpleharness_link::turn::Step::Thought("Check times.".into()))
  });
  screen.awaits("Check times.");
  screen.wait(Duration::from_secs(1));
  screen.awaits("Thinking 6 s");
  drop(screen);

  let mut reopened = opened(&stage, id);
  reopened.awaits("Thinking 6 s");
  stage.chat(id, |chat| {
    chat.text("Here.");
    chat.ends(Ended::Done);
  });
  reopened.awaits("Thought 6 s");
  drop(reopened);
  opened(&stage, id).awaits("Thought 6 s");
}

#[test]
fn thought_counts_from_send_through_begin_say_and_the_first_news() {
  for first in [true, false] {
    let stage = Stage::drawn();
    let mut screen = if first { new_chat(&stage) } else { opened(&stage, CSV) };
    let begin = stage.holds(|ask| matches!(ask, Ask::Begin { .. }));
    let say = stage.holds(is_say);
    screen.write("Read the winter timetable");
    screen.key("Enter");
    screen.awaits_id(TAKE_BACK);
    assert_eq!(screen.shows("Thinking"), !first, "{}", screen.texts());
    screen.wait(Duration::from_secs(4));
    if !first {
      screen.awaits("Thinking 4 s");
      assert!(screen.in_view("at-work"));
    }
    begin.go();
    screen.until("the chat has a number", |s| shown(s).number.get_untracked().is_some());
    screen.wait(Duration::from_secs(1));
    screen.awaits("Thinking 5 s");
    assert!(screen.in_view("at-work"));
    let news = stage.holds_news();
    say.go();
    screen.until("Say returned", |s| !shown(s).sending.get_untracked());
    assert!(screen.shows("Thinking 5 s"));
    news.go();
    screen.awaits_id(STOP);
    screen.settle();
    assert!(screen.shows("Thinking 5 s"), "{}", screen.texts());
    let chat = shown(&screen).number.get_untracked().unwrap();
    stage.chat(chat, |chat| chat.ends(Ended::Done));
    screen.until("turn ended", |s| !s.shows("Thinking"));
  }
}

#[test]
fn message_box_keeps_the_message_until_it_is_taken_and_sends_it_once() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  assert_eq!(hint(&mut screen), "Ask for a follow-up");
  screen.key("Enter");
  screen.click(SEND);
  screen.write("Fix that");
  screen.key("Shift+Enter");
  screen.write("as well.");
  let held = stage.holds(is_say);
  screen.key("Ctrl+Enter");
  screen.settle();
  assert!(screen.is_there(TAKE_BACK));
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.value(TEXT), "Fix that\nas well.");

  held.go();
  screen.until("the agent works", |screen| {
    assert!(!screen.is_there(SEND), "between the two it cannot be sent once more");
    screen.is_there(STOP)
  });
  assert_eq!(hint(&mut screen), "Codex is working");
  let said = said(&stage);
  let [(chat, message, with)] = &said[..] else {
    panic!("it was sent {} times", said.len());
  };
  assert_eq!(
    (*chat, &*message.text, &*with.account),
    (CSV, "Fix that\nas well.", CODEX)
  );
}

#[test]
fn message_box_keeps_what_is_typed_while_a_new_chat_begins() {
  let stage = Stage::drawn();
  let begins = stage.holds(|ask| matches!(ask, Ask::Begin { .. }));
  let says = stage.holds(is_say);
  let mut screen = new_chat(&stage);
  screen.write("Read the timetable");
  screen.key("Enter");
  screen.awaits_id(TAKE_BACK);
  screen.key("Ctrl+Home");
  screen.write("on");
  screen.settle();
  begins.go();
  screen.until("the chat has a number", |s| shown(s).number.get_untracked().is_some());
  screen.settle();
  screen.write("e");
  says.go();
  screen.awaits_id(STOP);
  screen.settle();
  screen.write("+");
  assert_eq!(screen.value(TEXT), "one+");
  assert_eq!(said(&stage)[0].1.text, "Read the timetable");
}

#[test]
fn message_box_sends_what_stood_there_at_enter_although_it_still_waits() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  screen.write("Look at this");
  let read = looks_up_slowly(&screen, 0, Read::default());
  screen.key("Enter");
  screen.settle();
  assert!(said(&stage).is_empty());
  screen.write(" and that");
  screen.key("Ctrl+A");
  screen.key("Backspace");
  screen.key("Ctrl+Z");
  assert_eq!(screen.value(TEXT), "Look at this and that");
  drop(read);
  screen.awaits_id(STOP);
  screen.settle();
  assert_eq!(said(&stage)[0].1.text, "Look at this");
  assert_eq!(screen.value(TEXT), " and that");
}

#[test]
fn message_box_tells_what_was_typed_from_the_same_letters_that_were_sent() {
  for (undoes, left) in [(false, "gone"), (true, "")] {
    let stage = Stage::drawn();
    let held = stage.holds(is_say);
    let mut screen = opened(&stage, CSV);
    screen.write("go");
    screen.key("Enter");
    screen.awaits_id(TAKE_BACK);
    screen.key("Ctrl+A");
    ["g", "o", "n", "e"].iter().for_each(|letter| screen.write(letter));
    if undoes {
      screen.key("Ctrl+Z");
      assert_eq!(screen.value(TEXT), "go");
    }
    held.go();
    screen.awaits_id(STOP);
    screen.settle();
    assert_eq!(screen.value(TEXT), left);
  }
}

#[test]
fn message_box_undoes_what_was_typed_since_and_never_brings_back_what_was_sent() {
  type Types = fn(&mut Screen<'_>);
  let cases: [(Types, &[&str]); 4] = [
    (|screen| screen.write("typo"), &["typo", "", ""]),
    (
      |screen| {
        screen.key("Ctrl+Home");
        screen.write("one");
        screen.key("Ctrl+End");
        screen.write("two");
      },
      &["onetwo", "one", "", ""],
    ),
    (
      |screen| {
        screen.write("x");
        screen.key("Backspace");
      },
      &["", "x", "", ""],
    ),
    (
      |screen| {
        screen.key("Ctrl+A");
        screen.key("Backspace");
      },
      &["", "", ""],
    ),
  ];
  for (types, texts) in cases {
    let stage = Stage::drawn();
    let held = stage.holds(is_say);
    let mut screen = opened(&stage, CSV);
    screen.write("next");
    screen.key("Left");
    screen.key("End");
    screen.write(" again");
    screen.key("Enter");
    screen.awaits_id(TAKE_BACK);
    types(&mut screen);
    held.go();
    screen.until("it is out of the box", |s| !shown(s).sending.get_untracked());
    screen.settle();
    assert_eq!(screen.value(TEXT), texts[0]);
    for text in &texts[1..] {
      screen.key("Ctrl+Z");
      assert_eq!(screen.value(TEXT), *text, "{texts:?}");
    }
    for _ in texts {
      screen.key(REDO);
    }
    assert_eq!(screen.value(TEXT), texts[0], "{texts:?}");
  }
}

#[test]
fn message_box_lets_a_word_of_an_input_method_end_before_the_message_goes_out_of_it() {
  for (ends, left) in [
    (Some(ImeEvent::Commit("\u{65e5}".to_owned())), "\u{65e5}bcdef"),
    (
      Some(ImeEvent::Preedit {
        text: String::new(),
        cursor: None,
      }),
      "abcdef",
    ),
    (None, "abcdef"),
  ] {
    let stage = Stage::drawn();
    let held = stage.holds(is_say);
    let mut screen = opened(&stage, CSV);
    screen.write("go");
    screen.key("Enter");
    screen.awaits_id(TAKE_BACK);
    screen.write("abcdef");
    (0..5).for_each(|_| screen.key("Left"));
    screen.key("Shift+Left");
    screen.compose(ImeEvent::Preedit {
      text: "\u{306b}".to_owned(),
      cursor: None,
    });
    held.go();
    let answers = |stage: &Stage| stage.world(|world| world.chat(CSV).unwrap().listed.now != Now::Idle);
    screen.until("the runner has it", |_| answers(&stage));
    screen.settle();
    screen.awaits_id(STOP);
    assert_eq!(shown(&screen).draft.text.get_untracked(), "goabcdef");
    match ends {
      Some(ends) => screen.compose(ends),
      None => {
        screen.click(STOP);
        screen.until("its turn is stopped", |_| stops(&stage) == [CSV]);
      }
    }
    screen.wait(Duration::from_millis(100));
    screen.until("it is out of the box", |s| !shown(s).sending.get_untracked());
    screen.settle();
    assert_eq!(screen.value(TEXT), left);
  }
}

#[test]
fn message_box_gives_the_message_back_while_its_pictures_are_prepared() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  has(&shown(&screen), LOST, both());
  let held = stage.holds(is_say);
  screen.settle();
  screen.key("Enter");
  screen.awaits("Preparing 2 pictures");
  screen.settle();

  screen.click(TAKE_BACK);
  held.go();
  screen.awaits_id(SEND);
  screen.settle();
  assert!(!screen.is_there("refused-close"), "the person wanted it so");
  assert_eq!(screen.value(TEXT), LOST);
  assert_eq!(pictures(&screen).len(), 2);
  for picture in pictures(&screen) {
    screen.click(&format!("{picture}-remove"));
    screen.settle();
  }
  shown(&screen).draft.text.set(String::new());
  assert_eq!(hint(&mut screen), "Ask for a follow-up");
}

#[test]
fn message_box_sends_no_first_message_with_a_second_press_that_takes_it_back() {
  let stage = Stage::drawn();
  let begins = |ask: &Ask| matches!(ask, Ask::Begin { .. });
  let held = stage.holds(begins);
  let mut screen = new_chat(&stage);
  screen.write("Read the winter timetable");
  screen.key("Enter");
  screen.awaits_id(TAKE_BACK);
  screen.settle();
  screen.click(TAKE_BACK);
  screen.settle();
  assert!(!screen.shows("Thinking"));
  held.go();
  screen.awaits_id(SEND);
  screen.settle();
  screen.click(SEND);
  screen.settle();
  assert!(screen.is_there(SEND));
  assert_eq!(screen.value(TEXT), "Read the winter timetable");
  assert_eq!(said(&stage), []);
  assert_eq!(stage.asked(|ask| begins(ask).then_some(())).len(), 1);
}

#[test]
fn message_box_says_why_a_message_was_refused_and_sends_it_once_more() {
  let stage = Stage::drawn();
  stage.refuses(is_say, GONE);
  let mut screen = opened(&stage, CSV);
  screen.write("Do the tests also cover an empty file?");
  screen.key("Enter");
  let why = "The folder of this project is no longer there: E:\\code\\ferry-times. Put it back, or go on in a chat of \
             another project.";
  screen.awaits(why);
  screen.settle();
  assert!(!screen.shows("Thinking"));
  let (notice, message) = (screen.bounds("refused-close"), screen.bounds("message"));
  assert!(notice.y + notice.height < message.y);

  screen.click("refused-close");
  screen.settle();
  assert!(!screen.shows(why));
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  screen.write(" Or one line?");
  screen.key("Enter");
  screen.awaits(why);
  stage.obeys();
  screen.key("Enter");
  screen.awaits_id(STOP);
  assert!(!screen.shows(why));
  let last = said(&stage).pop().unwrap();
  assert_eq!(last.1.text, "Do the tests also cover an empty file? Or one line?");
}

#[test]
fn message_box_leaves_no_empty_chat_behind_when_the_first_message_is_refused() {
  let stage = Stage::drawn();
  stage.refuses(is_say, GONE);
  let mut screen = new_chat(&stage);
  let chats = stage.world(|world| world.chats.len());
  assert_eq!(hint(&mut screen), "Describe a task, / for commands, @ for files");
  screen.write("Read the winter timetable");
  screen.key("Enter");
  screen.awaits("is no longer there");
  screen.settle();
  assert_eq!(stage.world(|world| world.chats.len()), chats);
  assert!(screen.shows("What should we work on in ferry-times?"));
  assert_eq!(screen.value(TEXT), "Read the winter timetable");
  let (notice, message) = (screen.bounds("refused-close"), screen.bounds("message"));
  assert!(notice.y + notice.height < message.y);

  stage.obeys();
  screen.click(TEXT);
  screen.key("Enter");
  screen.awaits_id("lines");
  screen.awaits_id(STOP);
  assert_eq!(hint(&mut screen), "Claude Code is working");
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  assert_eq!(stage.world(|world| world.chats.len()), chats + 1);
}

fn where_to() -> Question {
  let options = [
    ("CHANGELOG.md", "Every fix since 1.4 is listed there."),
    ("The release page on GitHub", "The draft for 1.5 has no text yet."),
    ("Both", "The same two sentences in each."),
  ];
  let options = options.map(|(label, description)| ChoiceOption {
    label: label.to_owned(),
    description: description.to_owned(),
  });
  let choice = Choice {
    question: "Where should the fix be mentioned?".to_owned(),
    options: options.into(),
    several: false,
  };
  Question::Choices(vec![choice])
}

fn release_notes() -> Conversation {
  let mut chat = csv(Far::Passed);
  chat.wait(60);
  chat.said("Put the fix into the release notes as well.");
  chat.begins(&codex());
  chat.uses("e1", "read_file", json!({"path": "CHANGELOG.md"}), "1\t# 1.5\n");
  chat.uses("e2", "read_file", json!({"path": "README.md"}), "1\tferries\n");
  let search = json!({"pattern": "1.5", "path": "."});
  chat.uses("e3", "search", search, "README.md\n12:1.5\n");
  chat.wait(8);
  chat.text("There are two places for that.");
  chat.calls("q", "ask_user", json!({"questions": []}));
  chat.asks(who("Codex"), where_to());
  chat.ends_at(now());
  chat
}

#[test]
fn message_box_says_who_is_at_work_and_stops_them() {
  let of = [
    (
      csv(Far::Delegated),
      "Claude Code is working",
      "message-box-agent-working",
    ),
    (
      csv(Far::Asked),
      "Codex waits for your answer",
      "message-box-approval-needed",
    ),
    (release_notes(), "Answer the question above", "message-box-question"),
  ];
  for (chat, says, name) in of {
    let stage = Stage::with(scene::world_with(chat));
    let mut screen = opened(&stage, CSV);
    shown(&screen).chosen.set(Some(With {
      account: DEEPSEEK.to_owned(),
      model: None,
      effort: None,
    }));
    assert_eq!(hint(&mut screen), says, "whoever is chosen for the next message");
    screen.leave();
    screen.picture(name);
    screen.click(TEXT);
    screen.write("Then the rest");
    screen.settle();
    screen.click(STOP);
    screen.until("nobody works", |screen| !screen.is_there(STOP));
    assert_eq!(stops(&stage), [CSV]);
    assert_eq!((screen.value(TEXT), said(&stage)), ("Then the rest".to_owned(), vec![]));
  }
}

#[test]
fn message_box_takes_pictures_however_they_come() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let chat = shown(&screen);
  let (_folder, dropped) = files(&[
    ("a.GIF", b"GIF89a"),
    ("notes.txt", b"ferries"),
    ("b.webp", b"RIFF"),
    ("c.JPEG", b"\xff\xd8\xff"),
  ]);
  stage.picks_pictures([drawn("timetable-page-after.png")]);
  screen.click("message-attach");
  screen.until("the chosen one is there", |screen| pictures(screen).len() == 1);
  screen.paste(ClipboardContent::image(pixels()));
  screen.until("the pasted one is there", |screen| pictures(screen).len() == 2);
  assert!(screen.drop_files("message", dropped));
  screen.until("the dropped ones are there", |screen| pictures(screen).len() == 5);
  screen.awaits("notes.txt was left out. Only pictures can be sent: PNG, JPEG, GIF and WebP.");

  let all = chat.draft.pictures.get_untracked();
  let kinds = all.iter().map(|picture| &*picture.image.media_type);
  let expected = ["image/png", "image/png", "image/gif", "image/webp", "image/jpeg"];
  assert_eq!(kinds.collect::<Vec<_>>(), expected);
  assert!(all[1].image.bytes.starts_with(b"\x89PNG"));
  let ids = pictures(&screen);
  let labels = ids.iter().map(|id| screen.label(id)).collect::<Vec<_>>();
  let expected = [
    "1 of 5 · timetable-page-after.png",
    "2 of 5",
    "3 of 5 · a.GIF",
    "4 of 5 · b.webp",
    "5 of 5 · c.JPEG",
  ];
  assert_eq!(labels, expected);
}

#[test]
fn message_box_takes_no_more_than_twenty_pictures_however_they_come() {
  const FULL: &str = "20 pictures at most. 1 was left out.";
  let page = drawn("timetable-page-after.png");
  for way in ["plus", "paste", "drop"] {
    let stage = Stage::drawn();
    let mut screen = opened(&stage, CSV);
    screen.drop_files("message", vec![page.clone(); 20]);
    screen.until("all 20 are there", |screen| pictures(screen).len() == 20);
    assert!(!screen.shows("at most"));
    match way {
      "plus" => {
        stage.picks_pictures([page.clone()]);
        screen.click("message-attach");
      }
      "paste" => screen.paste(ClipboardContent::image(pixels())),
      _ => _ = screen.drop_files("message", [page.clone()]),
    }
    screen.awaits(FULL);
    screen.settle();
    assert_eq!(pictures(&screen).len(), 20, "{way}");
    screen.click("over-the-number-close");
    screen.settle();
    assert!(!screen.shows("at most"));
    assert_eq!(screen.focus().as_deref(), Some(TEXT));
  }

  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  screen.drop_files("message", vec![page.clone(); 3]);
  screen.until("three are there", |screen| pictures(screen).len() == 3);
  screen.drop_files("message", vec![page; 25]);
  screen.awaits("20 pictures at most. 8 were left out.");
  screen.settle();
  assert_eq!(pictures(&screen).len(), 20);
  screen.picture("message-box-full-of-pictures");
}

#[test]
fn message_box_takes_no_more_pictures_than_a_message_has_room_for() {
  let stage = Stage::drawn();
  let screen = opened(&stage, CSV);
  let chat = shown(&screen);
  let of = |name: &str, bytes: usize| attached(name, "image/png", vec![0; bytes]);
  let read = Read {
    pictures: vec![of("large", 30_000_000), of("too much", 15_000_001), of("small", 1000)],
    ..Read::default()
  };
  let mut screen = screen;
  drop(reads_slowly(&screen, 3, read));
  screen.awaits("45 MB of pictures at most. 1 was left out.");
  assert_eq!(names(&chat), [Some("large".to_owned()), Some("small".to_owned())]);
}

#[test]
fn message_box_leaves_out_no_picture_that_fits_beside_one_that_is_too_large() {
  for (small, says) in [(19, false), (21, true)] {
    let stage = Stage::drawn();
    let mut screen = opened(&stage, CSV);
    let (folder, mut paths) = files(&[("large.png", b""), ("too-much.png", b"")]);
    for (path, size) in paths.iter().zip([30_000_000, 16_000_000]) {
      fs::File::create(path).unwrap().set_len(size).unwrap();
    }
    for nth in 0..small {
      let path = folder.path().join(format!("{nth}.png"));
      fs::write(&path, b"small").unwrap();
      paths.push(path);
    }
    screen.drop_files("message", paths);
    screen.awaits("45 MB of pictures at most. 1 was left out.");
    screen.settle();
    assert_eq!(pictures(&screen).len(), 20);
    assert!(!names(&shown(&screen)).contains(&Some("too-much.png".to_owned())));
    assert_eq!(screen.shows("20 pictures at most. 2 were left out."), says);
    if says {
      screen.click("over-the-size-close");
      screen.settle();
      assert!(!screen.shows("45 MB") && screen.shows("20 pictures at most."));
    }
  }
}

#[test]
fn message_box_takes_pictures_that_are_dropped_anywhere_on_the_chat() {
  let stage = Stage::drawn();
  let [line, focus] = [Shade::Line, Shade::Focus].map(|shade| shade.value(Theme::Dark));
  for of_new_chat in [false, true] {
    let mut screen = match of_new_chat {
      true => new_chat(&stage),
      false => opened(&stage, CSV),
    };
    let (page, message) = (screen.bounds("page"), screen.bounds("message"));
    let above = (message.x + message.width / 2.0, page.y + 40.0);
    let at_the_side = (page.x + 4.0, message.center().1);
    for (many, at) in [above, at_the_side].into_iter().enumerate() {
      let files = || [drawn("timetable-page-after.png"), PathBuf::from("E:/nowhere/notes.txt")];
      assert_eq!(edge(&mut screen, "message"), line);
      let renders = screen.renders(|screen| screen.drag_files_to(at, files()));
      assert_eq!(renders, [("Whole", 1), ("TooltipHost", 1)].into());
      assert_eq!(edge(&mut screen, "message"), focus, "{of_new_chat}, {at:?}");
      screen.picture(&format!("message-box-takes-files-{of_new_chat}"));
      assert!(screen.drop_files_at(at, files()));
      screen.until("the picture is there", |screen| pictures(screen).len() == many + 1);
      screen.awaits("notes.txt was left out.");
      screen.settle();
    }
    screen.key("Ctrl+K");
    screen.settle();
    screen.drag_files_to(above, [drawn("timetable-page-after.png")]);
    assert_eq!(edge(&mut screen, "message"), line, "a dialog lies over it");
    assert!(!screen.drop_files_at(above, [drawn("timetable-page-after.png")]));
  }
}

#[test]
fn message_box_names_what_it_leaves_out_until_that_is_closed() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let path = |name: &str| PathBuf::from("E:/nowhere").join(name);
  screen.drop_files("message", [path("timetable.pdf")]);
  screen.awaits("timetable.pdf was left out. Only pictures can be sent: PNG, JPEG, GIF and WebP.");
  screen.drop_files("message", [drawn("timetable-printed.jpg")]);
  screen.until("the picture is there", |screen| pictures(screen).len() == 1);
  assert!(screen.shows("timetable.pdf was left out."));

  screen.drop_files("message", [path("a.txt"), drawn(""), path("c.png")]);
  screen.awaits("a.txt, pictures, c.png were left out. Only");
  screen.drop_files("message", ["a.txt", "b.txt", "c.txt", "d.txt"].map(path));
  screen.awaits("a.txt, b.txt, c.txt and 1 other were left out. Only");
  screen.drop_files("message", (0..1203).map(|at| path(&format!("{at}.txt"))));
  screen.awaits("0.txt, 1.txt, 2.txt and 1,200 others were left out. Only");

  let strange = format!("{}\u{202e}gnp.exe", "very".repeat(50));
  screen.drop_files("message", [path(&strange)]);
  screen.awaits("veryvery");
  screen.settle();
  assert!(!screen.shows("\u{202e}"), "it would turn the name around");
  assert_eq!(screen.sticks_out_of("page"), [] as [&str; 0]);

  shown(&screen).refused.set(Some(refusal("The disk is full.").into()));
  screen.awaits("The disk is full.");
  screen.click("left-out-close");
  screen.settle();
  assert!(!screen.shows("left out"));
  assert!(screen.shows("The disk is full."));
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  assert_eq!(pictures(&screen).len(), 1);
}

#[test]
fn message_box_forgets_what_it_has_left_out_once_the_message_is_sent() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let (_folder, paths) = files(&[("notes.txt", b"17:20")]);
  screen.drop_files("message", paths);
  screen.awaits("notes.txt was left out.");
  screen.click(TEXT);
  screen.write("Look here");
  screen.key("Enter");
  screen.awaits_id(STOP);
  screen.settle();
  assert!(!screen.shows("left out"));
}

#[test]
fn message_box_says_what_it_left_out_before_the_message_can_be_sent() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let read = Read {
    pictures: Vec::new(),
    others: vec!["notes.png".to_owned()],
    ..Read::default()
  };
  let reads = reads_slowly(&screen, 1, read);
  screen.write("Look here");
  screen.key("Enter");
  screen.settle();
  drop(reads);
  screen.awaits("notes.png was left out.");
  screen.settle();
  assert_eq!(said(&stage), []);
  assert_eq!(screen.value(TEXT), "Look here");
}

#[test]
fn message_box_closes_what_lies_over_the_chat_with_esc_and_keeps_the_focus() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  screen.resize(760, 760);
  screen.click(TEXT);
  screen.write("Look at ");
  screen.desk.side.open(Pane::Changes { file: None });
  screen.settle();
  assert!(screen.is_there("place-of-panes"));
  for _ in 0..2 {
    screen.key("Esc");
    screen.settle();
    assert!(!screen.is_there("place-of-panes"));
    assert_eq!(screen.focus().as_deref(), Some(TEXT));
  }
  screen.write("the log");
  assert_eq!(screen.value(TEXT), "Look at the log");
}

#[test]
fn message_box_opens_a_picture_and_takes_one_away() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let chat = shown(&screen);
  has(&chat, LOST, both());
  screen.settle();
  let ids = pictures(&screen);
  screen.hover(&ids[1]);
  screen.wait(Duration::from_secs(1));
  assert!(screen.shows("2 of 2 · timetable.jpg"));

  screen.click(&ids[1]);
  screen.settle();
  let open = screen.desk.dialogs.all().get_untracked();
  let Some(Dialog::Picture { pictures: seen, at: 1 }) = open.last().map(|open| open.dialog()) else {
    panic!("the second one is not open");
  };
  let all = chat.draft.pictures.get_untracked();
  let expected: Arc<[Seen]> = all.iter().cloned().map(Seen::Attached).collect();
  assert_eq!(*seen, expected);
  screen.key("Esc");
  screen.settle();

  screen.click(&format!("{}-remove", ids[0]));
  screen.settle();
  assert_eq!(names(&chat), [Some("timetable.jpg".to_owned())]);
  assert_eq!(pictures(&screen), [ids[1].clone()], "it is still the same one");
  assert_eq!(screen.label(&ids[1]), "1 of 1 · timetable.jpg");
}

#[track_caller]
pub fn edge(screen: &mut Screen<'_>, id: &str) -> Color {
  let place = screen.bounds(id);
  let quads = screen.painted();
  let is_there = |quad: &&Quad| (quad.x, quad.y, quad.width) == (place.x, place.y, place.width);
  let edge = quads
    .iter()
    .filter(is_there)
    .find_map(|quad| Some(quad.border?.top?.color));
  edge.expect("each picture has an edge")
}

#[test]
fn message_box_marks_the_picture_that_was_refused() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let [page, _] = both();
  let broken = attached("timetable.jpg", "image/jpeg", b"this is no picture".to_vec());
  has(&shown(&screen), LOST, [page, broken]);
  screen.settle();
  let ids = pictures(&screen);
  let orange = Shade::Attention.value(Theme::Dark);
  assert_ne!(edge(&mut screen, &ids[1]), orange);
  screen.key("Enter");
  let why = "Picture 2 of 2 cannot be sent: it is broken, or neither PNG, JPEG, GIF nor WebP.";
  screen.awaits(why);
  screen.settle();
  let is_orange = |screen: &mut Screen<'_>, id: &str| edge(screen, id) == orange;
  assert!(!is_orange(&mut screen, &ids[0]) && is_orange(&mut screen, &ids[1]));
  screen.click("refused-close");
  screen.settle();
  assert!(!screen.shows(why));
  assert!(is_orange(&mut screen, &ids[1]), "it is still the one to take away");

  screen.click(&format!("{}-remove", ids[1]));
  screen.settle();
  screen.click(TEXT);
  screen.key("Enter");
  screen.awaits_id(STOP);
  assert_eq!(said(&stage).pop().unwrap().1.images.len(), 1);
}

#[test]
fn message_box_says_nothing_more_of_a_refused_picture_that_is_taken_away() {
  let stage = Stage::drawn();
  let why = "Picture 2 of 3 cannot be sent: it is broken, or neither PNG, JPEG, GIF nor WebP.";
  let [page, printed] = both();
  let broken = attached("timetable.jpg", "image/jpeg", b"this is no picture".to_vec());
  let mut screen = opened(&stage, CSV);
  has(&shown(&screen), LOST, [page, broken, printed]);
  screen.settle();
  let ids = pictures(&screen);
  screen.key("Enter");
  screen.awaits(why);
  screen.settle();
  screen.click(&format!("{}-remove", ids[0]));
  screen.settle();
  assert!(screen.shows(why), "it is about another one");
  screen.click(&format!("{}-remove", ids[1]));
  screen.settle();
  assert!(!screen.shows(why));

  shown(&screen).refused.set(Some(refusal("The disk is full.").into()));
  screen.awaits("The disk is full.");
  screen.click(&format!("{}-remove", ids[2]));
  screen.settle();
  assert!(screen.shows("The disk is full."), "it is about no picture");
}

#[test]
fn message_box_sends_what_was_pasted_right_before_enter() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let (width, height) = (1600, 900);
  let noise = (0..width * height * 4).map(|at: u32| (at.wrapping_mul(2_654_435_761) >> 24) as u8);
  let large = ClipboardImage::from_rgba(width, height, noise.collect::<Vec<_>>()).unwrap();
  screen.write("What is wrong here?");
  screen.paste(ClipboardContent::image(large.clone()));
  screen.paste(ClipboardContent::image(pixels()));
  screen.until("both are read", |screen| names(&shown(screen)).len() == 2);
  screen.key("Enter");
  screen.awaits_id(STOP);
  let said = said(&stage);
  let [(_, message, _)] = &said[..] else {
    panic!("it was sent {} times", said.len());
  };
  assert_eq!(message.text, "What is wrong here?");
  let sent: Vec<_> = message.images.iter().map(|image| image.bytes.to_vec()).collect();
  let pasted = [large, pixels()].map(|picture| picture.to_png().unwrap());
  assert!(sent == pasted, "both, in the order in which they were pasted");
  screen.settle();
  assert_eq!(names(&shown(&screen)), []);
}

#[test]
fn message_box_sends_nothing_until_what_was_attached_is_read() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let [page, printed] = both();
  has(&shown(&screen), LOST, [page.clone()]);
  let read = Read {
    pictures: vec![printed.clone()],
    ..Read::default()
  };
  let reads = reads_slowly(&screen, 1, read);
  screen.paste(ClipboardContent::image(pixels()));
  screen.settle();
  let awaited = screen.ids("message-awaited-");
  assert_eq!(
    awaited,
    ["message-awaited-0", "message-awaited-1"],
    "each waits for the one before it"
  );
  assert_eq!(screen.label("message-awaited-0"), "2 of 3");
  assert!(screen.shows("Preparing 2 pictures"));
  screen.picture("pictures-being-read");

  screen.key("Enter");
  screen.settle();
  assert!(screen.is_dimmed(SEND));
  drop(reads);
  screen.until("all are read", |screen| names(&shown(screen)).len() == 3);
  screen.wait(DOUBLE);
  assert_eq!(said(&stage), [], "it does not go by itself");
  screen.key("Enter");
  screen.awaits_id(STOP);
  let said = said(&stage);
  let [(_, message, _)] = &said[..] else {
    panic!("it was sent {} times", said.len());
  };
  assert_eq!(message.text, LOST);
  let [first, second, third] = &message.images[..] else {
    panic!("{} pictures were sent", message.images.len());
  };
  assert!([first, second] == [&page.image, &printed.image]);
  assert_eq!(third.bytes.to_vec(), pixels().to_png().unwrap());
}

#[test]
fn message_box_gives_back_a_message_in_which_nothing_is_left() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let read = Read {
    others: vec!["map.png".to_owned()],
    ..Read::default()
  };
  attaching(&screen).looks_up_first(1, async { read });
  screen.key("Enter");
  screen.awaits("map.png was left out.");
  screen.awaits_id(SEND);
  assert_eq!(said(&stage), []);
  screen.write("Then without it.");
  screen.key("Enter");
  screen.awaits_id(STOP);
  assert_eq!(said(&stage).len(), 1);
}

#[test]
fn message_box_keeps_the_recipient_at_send_while_it_waits() {
  for removed in [false, true] {
    let stage = Stage::drawn();
    let first = With {
      account: CLAUDE.into(),
      model: Some("claude-opus-5-6".into()),
      effort: Some("low".into()),
    };
    stage.change(|world| {
      world.settings.general.start_with_last = true;
      world.settings.general.last = Some(first.clone());
    });
    let mut screen = new_chat(&stage);
    screen.write(LOST);
    let picture = scene::attached();
    let read = Read {
      pictures: vec![picture.clone()],
      ..Read::default()
    };
    let reads = looks_up_slowly(&screen, 1, read);
    screen.settle();
    screen.key("Enter");
    screen.awaits_id(TAKE_BACK);
    stage.change(|world| {
      world.settings.general.last = Some(With {
        account: CODEX.into(),
        model: Some("gpt-6.3-astra".into()),
        effort: Some("medium".into()),
      });
      if removed {
        world.settings.accounts.retain(|account| account.id != CLAUDE);
      }
    });
    screen.until("the other window has sent", |screen| {
      let settings = screen.desk.known.settings().get();
      settings.general.last.as_ref().unwrap().account == CODEX
    });
    assert!(said(&stage).is_empty());
    drop(reads);
    if removed {
      screen.awaits("This account is no longer there. Take another one.");
      assert!(said(&stage).is_empty());
      assert_eq!(screen.value(TEXT), LOST);
      assert_eq!(shown(&screen).draft.pictures.get_untracked()[0].image, picture.image);
      assert!(matches!(page(&screen), Place::NewChat { .. }));
    } else {
      screen.awaits_id(STOP);
      let sent = said(&stage);
      assert_eq!(sent.len(), 1);
      assert_eq!(sent[0].2, first);
      assert_eq!(sent[0].1.text, LOST);
      assert_eq!(sent[0].1.images, [picture.image]);
    }
  }
}

#[test]
fn message_box_sends_to_the_project_in_which_enter_was_pressed() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  screen.write("Read the winter timetable");
  let read = Read {
    pictures: vec![scene::attached()],
    ..Read::default()
  };
  let reads = looks_up_slowly(&screen, 1, read);
  screen.settle();
  screen.key("Enter");
  let project = Some(PHOTO_SORTER.to_owned());
  screen.desk.places.go(Place::NewChat { project });
  screen.settle();
  drop(reads);
  screen.until("it is sent", |_| !said(&stage).is_empty());
  let begun = stage.asked(|ask| match ask {
    Ask::Begin { project, .. } => Some(project.clone()),
    _ => None,
  });
  assert_eq!(begun, [FERRY_TIMES]);
  assert_eq!(said(&stage)[0].1.images.len(), 1);
}

fn opens_another_page_while_it_waits<'s>(
  stage: &'s Stage,
  read: Read,
  opens: impl FnOnce(&mut Screen<'s>),
) -> (Screen<'s>, oneshot::Sender<()>) {
  let mut screen = new_chat(stage);
  let project = Some(FERRY_TIMES.to_owned());
  screen.desk.places.go(Place::NewChat { project });
  screen.settle();
  let reads = looks_up_slowly(&screen, 1, read);
  screen.write("Read the winter timetable");
  screen.key("Enter");
  screen.awaits_id(TAKE_BACK);
  opens(&mut screen);
  screen.settle();
  (screen, reads)
}

fn page(screen: &Screen<'_>) -> Place {
  screen.desk.places.now().get_untracked()
}

#[test]
fn message_box_leads_back_to_the_chat_whose_message_waited() {
  let stage = Stage::drawn();
  let read = Read {
    pictures: vec![scene::attached()],
    ..Read::default()
  };
  let (mut screen, reads) =
    opens_another_page_while_it_waits(&stage, read, |screen| screen.click(&format!("chat-{CSV}")));
  drop(reads);
  screen.until("it is sent", |_| !said(&stage).is_empty());
  screen.settle();
  assert_eq!(page(&screen), Place::Chat(CSV));
  screen.desk.places.back();
  assert_eq!(page(&screen), Place::Chat(said(&stage)[0].0));
  screen.awaits("Read the winter timetable");
}

#[test]
fn message_box_leaves_the_page_its_project_when_the_message_that_waited_is_not_sent() {
  let of = |project: &str| Place::NewChat {
    project: Some(project.to_owned()),
  };
  for is_taken_back in [true, false] {
    let stage = Stage::drawn();
    let read = Read {
      others: vec!["map.png".to_owned()],
      ..Read::default()
    };
    let (mut screen, reads) = opens_another_page_while_it_waits(&stage, read, |screen| {
      screen.click(&format!("project-{PHOTO_SORTER}-new-chat"));
    });
    match is_taken_back {
      true => screen.click(TAKE_BACK),
      false => {
        // Then nothing is left of the message.
        shown(&screen).draft.text.set(String::new());
        drop(reads);
      }
    }
    screen.awaits_id(SEND);
    screen.awaits("What should we work on in photo-sorter?");
    assert_eq!(shown(&screen).project.get_untracked().as_deref(), Some(PHOTO_SORTER));
    screen.click("under-box-project");
    screen.awaits_id("project-menu");
    screen.click(&format!("choose-project-{NOTES_SITE}"));
    screen.awaits("What should we work on in notes-site?");
    assert_eq!(page(&screen), of(NOTES_SITE));
  }
}

#[test]
fn message_box_keeps_a_picture_that_is_read_while_ten_other_chats_are_opened() {
  let stage = Stage::drawn();
  for number in 0..11 {
    let chat = Conversation::new(100 + number, FERRY_TIMES, "Another", now());
    stage.change(|world| world.chats.push(chat));
  }
  let mut screen = opened(&stage, CSV);
  let read = Read {
    pictures: vec![scene::attached()],
    ..Read::default()
  };
  let reads = reads_slowly(&screen, 1, read);
  for number in 0..11 {
    screen.open(100 + number);
  }
  drop(reads);
  screen.open(CSV);
  screen.until("the picture is there", |screen| pictures(screen).len() == 1);
}

fn is_open(ask: &Ask) -> bool {
  matches!(ask, Ask::Open { .. })
}

#[test]
fn message_box_sends_nothing_before_it_is_known_who_answered_last() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  let tries = |screen: &mut Screen<'_>| {
    screen.settle();
    screen.click(TEXT);
    screen.key("Enter");
    screen.click(SEND);
    screen.settle();
    said(&stage)
  };
  let held = stage.holds(is_open);
  screen.desk.places.go(Place::Chat(CSV));
  screen.settle();
  let chat = shown(&screen);
  has(&chat, "Go on", []);
  assert_eq!(chat.opening.get_untracked(), Opening::Reading);
  assert_eq!(tries(&mut screen), []);
  held.go();
  screen.until("the chat is there", |_| chat.opening.get_untracked() == Opening::There);
  screen.settle();
  screen.key("Enter");
  screen.awaits_id(STOP);
  assert_eq!(
    said(&stage)[0].2.account,
    CODEX,
    "and not the one that the project begins with"
  );

  stage.forget_asked();
  stage.refuses(is_open, "The file of this chat is broken.");
  screen.desk.places.go(Place::Chat(ROUTES));
  screen.awaits("The file of this chat is broken.");
  has(&shown(&screen), "Go on", []);
  assert_eq!(tries(&mut screen), []);
  shown(&screen).chosen.set(Some(With {
    account: DEEPSEEK.to_owned(),
    model: None,
    effort: None,
  }));
  screen.settle();
  screen.key("Enter");
  screen.until("it is sent", |_| !said(&stage).is_empty());
  assert_eq!(said(&stage)[0].2.account, DEEPSEEK, "that is what the person wants");
}

#[test]
fn message_box_keeps_the_pictures_that_come_too_late_for_a_message() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let chat = shown(&screen);
  let held = stage.holds(is_say);
  screen.write("Look");
  screen.key("Enter");
  attaching(&screen).files(vec![drawn("timetable-printed.jpg")]);
  screen.wait(Duration::from_secs(1));
  assert_eq!(names(&chat), [], "it would be lost with the taken message");
  held.go();
  screen.until("the picture is there", |screen| pictures(screen).len() == 1);
  let (_, message, _) = said(&stage).remove(0);
  assert_eq!((&*message.text, message.images.len()), ("Look", 0));
}

fn lists(world: &mut World, account: &str, all: &[(&str, bool)]) {
  let models = world.models.get_mut(account).unwrap().as_mut().unwrap();
  for (id, sees_pictures) in all {
    let own = models.iter_mut().find(|model| model.id == *id).unwrap();
    own.sees_pictures = Some(*sees_pictures);
  }
}

fn its_models_can_see(world: &mut World, api: &str, can: bool) {
  let account = world.settings.accounts.iter_mut().find(|account| account.id == api);
  match &mut account.unwrap().agent {
    AgentKind::Api { images, .. } => *images = can,
    other => panic!("{other:?} is no API"),
  }
}

#[test]
fn message_box_says_that_a_model_sees_no_pictures_only_where_that_is_known() {
  let mut world = scene::world();
  lists(&mut world, CODEX, &[("gpt-6.3-astra", true), ("gpt-5.6-codex", false)]);
  lists(&mut world, OPENROUTER, &[("qwen/qwen3-coder", false)]);
  its_models_can_see(&mut world, OPENROUTER, true);
  let stage = Stage::with(world);
  let mut screen = opened(&stage, CSV);
  let chat = shown(&screen);
  let sees_none = "This model can’t see pictures";
  let of = [
    (CODEX, None, false),
    (CODEX, Some("gpt-5.6-codex"), true),
    (CODEX, Some("gpt-6-luna"), false),
    (CLAUDE, None, false),
    (OLLAMA, None, true),
    (OLLAMA, Some("of/another-list"), true),
    (OPENROUTER, None, false),
    (OPENROUTER, Some("qwen/qwen3-coder"), true),
    (OPENROUTER, Some("of/another-list"), false),
    (DEEPSEEK, None, false),
    (DEEPSEEK, Some("deepseek-v4-pro"), true),
    (DEEPSEEK, Some("deepseek-flash"), false),
  ];
  for (account, model, is_known) in of {
    has(&chat, "What is wrong on this page?", [scene::attached()]);
    chat.chosen.set(Some(With {
      account: account.to_owned(),
      model: model.map(str::to_owned),
      effort: None,
    }));
    screen.settle();
    assert_eq!(screen.is_there(NOTE), is_known, "{account} {model:?}");
    assert_eq!(screen.shows(sees_none), is_known, "{account} {model:?}");
    has(&chat, "", []);
    screen.settle();
    assert!(!screen.is_there(NOTE), "there is none to see");
  }
}

#[test]
fn message_box_knows_at_once_that_the_models_of_an_api_can_see_or_no_longer() {
  let (sees, blind) = ("google/gemini-4-pro", "qwen/qwen3-coder");
  for is_listed in [true, false] {
    let mut world = scene::world();
    lists(&mut world, OPENROUTER, &[(sees, true), (blind, false)]);
    let stage = Stage::with(world);
    let mut screen = opened(&stage, CSV);
    let chat = shown(&screen);
    let models = screen.desk.known.models(OPENROUTER);
    let notes = |screen: &mut Screen<'_>| {
      [sees, blind].map(|model| {
        has(&chat, "What is wrong on this page?", [scene::attached()]);
        chat.chosen.set(Some(With {
          account: OPENROUTER.to_owned(),
          model: Some(model.to_owned()),
          effort: None,
        }));
        screen.settle();
        screen.is_there(NOTE)
      })
    };
    screen.until("the models are listed", |_| {
      matches!(models.get_untracked(), Said::Is(_))
    });
    assert_eq!(notes(&mut screen), [true, true]);
    if !is_listed {
      stage.refuses(|ask| matches!(ask, Ask::Models(_)), "It cannot be reached.");
    }
    for can in [true, false, true] {
      stage.change(|world| its_models_can_see(world, OPENROUTER, can));
      screen.settle();
      screen.until("it is answered", |_| models.get_untracked() != Said::Asking);
      assert_eq!(matches!(models.get_untracked(), Said::Is(_)), is_listed);
      assert_eq!(notes(&mut screen), [!can, !can || is_listed]);
    }
  }
}

#[test]
fn message_box_keeps_what_was_not_sent() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  screen.write("Later: the night bus");
  has(&shown(&screen), "Later: the night bus", [scene::attached()]);
  screen.open(ROUTES);
  screen.settle();
  assert_eq!((screen.value(TEXT), pictures(&screen).len()), (String::new(), 0));
  screen.click(TEXT);
  screen.write("Is it faster now?");
  screen.open(CSV);
  screen.settle();
  assert_eq!(
    (screen.value(TEXT), pictures(&screen).len()),
    ("Later: the night bus".to_owned(), 1)
  );
  screen.wait(Duration::from_secs(1));
  drop(screen);

  let mut screen = opened(&stage, ROUTES);
  assert_eq!(screen.value(TEXT), "Is it faster now?");
  screen.open(CSV);
  screen.settle();
  assert_eq!(screen.value(TEXT), "Later: the night bus");
}

#[test]
fn message_box_has_the_line_of_the_changes_while_nothing_else_shows_them() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let side = screen.desk.side.clone();
  assert!(!screen.is_there(CHANGES), "the details say it");
  side.details().set(false);
  screen.settle();
  let files = shown(&screen).files.get_untracked();
  let lines = files.iter().filter_map(|file| file.lines);
  let (added, removed) = lines.fold(
    (0, 0),
    |(added, removed),
     Lines {
       added: more,
       removed: less,
     }| { (added + more, removed + less) },
  );
  assert_eq!((files.len(), added, removed), (2, 23, 1));
  let says = screen.text(CHANGES);
  assert!(
    ["2 files changed", "+23", "−1"].iter().all(|part| says.contains(part)),
    "{says}"
  );
  let (line, message) = (screen.bounds(CHANGES), screen.bounds("message"));
  assert_eq!((line.height, line.y + line.height + 8.0), (20.0, message.y));

  let proposed = Pane::Proposed { question: 7 };
  side.open(proposed.clone());
  screen.settle();
  assert!(!screen.is_there(CHANGES), "that is the same pane");
  side.close(&proposed);
  screen.settle();
  assert!(screen.is_there(CHANGES));

  side.details().set(true);
  screen.settle();
  assert!(!screen.is_there(CHANGES));
  screen.resize(900, SIZE.1);
  screen.settle();
  assert!(screen.is_there(CHANGES), "there is no room for the details");
  screen.resize(1340, SIZE.1);
  let file = Pane::File {
    path: "src/import/csv.rs".to_owned(),
  };
  side.open(file);
  screen.settle();
  assert!(screen.is_there(CHANGES), "a pane has their place");

  screen.click(CHANGES);
  screen.settle();
  assert!(side.shows(&Pane::Changes { file: None }));
  assert!(!screen.is_there(CHANGES));
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
}

#[test]
fn message_box_of_a_new_chat_stands_in_the_middle() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  let (page, message) = (screen.bounds("page"), screen.bounds("message"));
  assert_eq!(message.width, 760.0);
  let middle = |x: f32, width: f32| x + width / 2.0;
  assert_eq!(middle(message.x, message.width), middle(page.x, page.width));
  assert!(screen.shows("What should we work on in ferry-times?"));
  assert!(!screen.is_there(CHANGES));

  stage.reach(Reach::Waits);
  stage.crash();
  screen.until("the runner has gone", |screen| !screen.desk.known.is_there());
  screen.wait(Duration::from_secs(1));
  assert!(screen.shows("Starting it again"));
  screen.click(TEXT);
  screen.write("Read the winter timetable");
  screen.key("Enter");
  screen.click(SEND);
  screen.settle();
  assert_eq!(
    (screen.value(TEXT), said(&stage)),
    ("Read the winter timetable".to_owned(), vec![])
  );
  stage.reach(Reach::Works);
  screen.until("the runner is there", |screen| screen.desk.known.is_there());
  screen.settle();
  screen.key("Enter");
  screen.awaits_id(STOP);
}

#[test]
fn message_box_of_a_new_chat_gives_way_in_the_least_window() {
  let stage = Stage::drawn();
  let mut screen = new_chat(&stage);
  let many = (0..30).map(|_| scene::attached());
  has(&shown(&screen), &"One more line\n".repeat(30), many);
  shown(&screen).refused.set(Some(refusal(GONE).into()));
  screen.resize(720, 480);
  screen.settle();
  let (page, send) = (screen.bounds("page"), screen.bounds(SEND));
  assert!(send.y + send.height < page.y + page.height, "{send:?} in {page:?}");
  assert!(screen.bounds("refused-close").y > page.y);
}

#[test]
fn message_box_gives_way_in_a_low_window() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let many = (0..30).map(|_| scene::attached());
  has(&shown(&screen), &"One more line\n".repeat(30), many);
  shown(&screen).refused.set(Some(refusal(GONE).into()));
  for (wide, high) in [(720, 480), (720, 560)] {
    screen.resize(wide, high);
    screen.settle();
    let (page, send) = (screen.bounds("page"), screen.bounds(SEND));
    assert!(send.y + send.height < page.y + page.height, "{send:?} in {page:?}");
    assert!(screen.is_there(CHANGES) && screen.bounds("refused-close").y > page.y);
    screen.picture(&format!("message-box-low-{high}"));
  }
}

#[test]
fn message_box_has_a_gap_above_it_only_with_something_there() {
  const GAP: f32 = 8.0;
  const NOTICE: f32 = 44.0;
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  let above = |screen: &mut Screen<'_>| {
    let (lines, message) = (screen.bounds("lines-in-sight"), screen.bounds("message"));
    message.y - lines.y - lines.height
  };
  assert_eq!(above(&mut screen), 0.0);
  let refused = shown(&screen).refused.clone();
  refused.set(Some(refusal("The disk is full.").into()));
  screen.settle();
  assert_eq!(above(&mut screen), NOTICE + GAP);
  let close = screen.bounds("refused-close");
  assert_eq!(screen.bounds("message").y - close.y - close.height, GAP + 8.0);
  stage.reach(Reach::Waits);
  stage.crash();
  screen.until("the runner has gone", |screen| !screen.desk.known.is_there());
  screen.wait(Duration::from_secs(1));
  assert!(screen.shows("Starting it again"));
  assert_eq!(above(&mut screen), 2.0 * (NOTICE + GAP));
  refused.set(None);
  stage.reach(Reach::Works);
  screen.until("the runner is there", |screen| screen.desk.known.is_there());
  screen.settle();
  assert_eq!(above(&mut screen), 0.0);
}

#[test]
fn message_box_cannot_send_while_the_runner_starts_again() {
  let stage = Stage::with(scene::world_with(csv(Far::Runs)));
  let mut screen = opened(&stage, CSV);
  assert_eq!(hint(&mut screen), "Codex is working");
  stage.reach(Reach::Waits);
  stage.crash();
  screen.until("the runner has gone", |screen| !screen.desk.known.is_there());
  screen.wait(Duration::from_secs(1));
  assert_eq!(hint(&mut screen), "Ask for a follow-up");
  assert!(!screen.is_there(STOP), "nobody works any more");
  screen.leave();
  screen.picture("message-box-runner-starting-again");

  screen.click(TEXT);
  screen.write("Go on");
  screen.key("Enter");
  screen.click(SEND);
  screen.settle();
  assert_eq!((screen.value(TEXT), said(&stage)), ("Go on".to_owned(), vec![]));
}

#[test]
fn message_box_leads_to_the_settings_without_any_account() {
  let mut world = scene::world();
  world.settings.accounts.clear();
  world.settings.general.start_with = None;
  let stage = Stage::with(world);
  let mut screen = opened(&stage, CSV);
  assert_eq!(screen.text("message-add-account"), "Add an account");
  screen.click(TEXT);
  screen.write("Anybody there?");
  screen.hold("Enter", 5);
  assert_eq!(screen.focus().as_deref(), Some("message-add-account"));
  assert_eq!(page(&screen), Place::Chat(CSV), "a held one opens nothing");
  screen.leave();
  screen.picture("message-box-needs-an-account");
  screen.click(SEND);
  screen.settle();
  assert_eq!(
    (screen.value(TEXT), said(&stage)),
    ("Anybody there?".to_owned(), vec![])
  );
  screen.key("Enter");
  screen.key("Enter");
  screen.settle();
  assert_eq!(page(&screen), Place::Settings(Page::Agents));
}

#[test]
fn message_box_can_stop_an_agent_whose_account_is_gone() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, PARSER);
  stage.change(|world: &mut World| world.settings.accounts.clear());
  screen.awaits_id("message-add-account");
  screen.click(STOP);
  screen.awaits_id(SEND);
  assert_eq!(stops(&stage), [PARSER]);
}

#[test]
fn message_box_renders_alone_while_one_writes() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, CSV);
  screen.write("a");
  screen.settle();
  let renders = screen.renders(|screen| screen.write("b"));
  assert_eq!(renders, [].into(), "{renders:?}");
}

#[test]
fn message_box_stands_still_while_an_agent_writes() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, PARSER);
  let renders = screen.renders(|screen| {
    screen
      .stage
      .chat(PARSER, |chat| chat.text("The summer timetable is a table."))
  });
  assert!(!renders.contains_key("MessageBox"), "{renders:?}");
}

#[test]
fn message_box_asks_for_a_follow_up_once_the_turn_is_over() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage, PARSER);
  stage.chat(PARSER, |chat| chat.ends(Ended::Done));
  screen.awaits_id(SEND);
  assert_eq!(hint(&mut screen), "Ask for a follow-up");
  assert_eq!(shown(&screen).project.get_untracked().as_deref(), Some(FERRY_TIMES));
}
