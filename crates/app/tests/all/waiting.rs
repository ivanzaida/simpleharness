use std::future::pending;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use lurq::app::events::{ClipboardContent, MouseButton};
use lurq::core::Effect;
use simpleharness::chat::attached::{Attaching, Read};
use simpleharness::known::{OpenChat, Said};
use simpleharness_link::chat::{Begun, Compacted, Entry, Message, Question, What};
use simpleharness_link::commands::{Offered, Whose};
use simpleharness_link::messages::{Ask, TakenOut, With};
use simpleharness_link::question::ProposedPlan;
use simpleharness_link::settings::Theme;
use simpleharness_link::turn::{Ended, Failure, FailureKind};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::screen::{self, STEERS};
use tokio::sync::oneshot;

use crate::known::remembered::behind_commands;
use crate::message_box::{both, drawn, pixels};
use crate::support::conversation::{Conversation, who};
use crate::support::scene::{self, CLAUDE, CODEX, CSV, Far, NOTES_SITE, ROUTES};
use crate::support::screen::{Screen, light};
use crate::support::stage::{Held, Reach, Stage};
use crate::support::world::refusal;

const TEXT: &str = "message-text";
const SEND: &str = "message-send";
const STOP: &str = "message-stop";
const BANNER: &str = "message-editing";
const CROSS: &str = "message-stop-editing";
const KEEP: &str = "Keep the old test as well.";
const REVIEW: &str = "Review the change when it is done.";
const DRAFT: &str = "Also the night bus";
const UNREAD: &str = "Claude Code hasn’t read this yet";
const AFTER_CLAUDE: &str = "when Claude Code is done";
const NOT_SENT: &str = "not sent";
const ASKING: &str = "asking if Claude Code has it";
const PATIENCE: Duration = Duration::from_millis(300);
const SECOND: Duration = Duration::from_secs(1);
const COPY: &str = "Sent before. Enter sends it again as a new message.";
const SAYS: &str = "Changing a message that waits. It isn’t sent until you are done.";

fn working() -> Stage {
  Stage::with(scene::world_with(scene::csv(Far::Delegated)))
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn with(account: &str) -> With {
  With {
    account: account.to_owned(),
    model: None,
    effort: None,
  }
}

/// As the agent of the scene works: only what goes with the same model reaches it in its turn.
fn with_the_same() -> With {
  let by = scene::claude();
  With {
    account: by.account,
    model: by.model,
    effort: by.effort,
  }
}

fn rows(screen: &mut Screen<'_>) -> Vec<(String, String)> {
  screen.settle();
  let numbers = screen.ids("waiting-").into_iter().filter(|id| {
    let number = id.trim_start_matches("waiting-");
    number.bytes().all(|byte| byte.is_ascii_digit())
  });
  let all: Vec<String> = numbers.collect();
  all
    .into_iter()
    .map(|id| {
      let says = screen.text(&id);
      (id, says)
    })
    .collect()
}

#[track_caller]
fn waits(screen: &mut Screen<'_>, expected: &[(&str, &str)]) {
  let mut now = Vec::new();
  let what = format!("{expected:?}");
  screen.until(&what, |screen| {
    now = rows(screen);
    now.len() == expected.len()
      && now
        .iter()
        .zip(expected)
        .all(|((_, says), (words, goes))| says.contains(words) && says.contains(goes))
  });
}

fn row(screen: &mut Screen<'_>, words: &str) -> String {
  let mut rows = rows(screen).into_iter();
  let own = rows.find(|(_, says)| says.contains(words));
  own.unwrap_or_else(|| panic!("“{words}” does not wait")).0
}

fn has_arrow(screen: &mut Screen<'_>, words: &str) -> bool {
  let row = row(screen, words);
  screen.is_there(&format!("{row}-send"))
}

#[track_caller]
fn sends(screen: &mut Screen<'_>, text: &str, with: With) {
  shown(screen).chosen.set(Some(with));
  screen.write(text);
  screen.key("Enter");
  screen.until("it waits", |screen| {
    screen.value(TEXT).is_empty() && rows(screen).iter().any(|(_, says)| says.contains(text))
  });
}

fn steer(screen: &mut Screen<'_>, words: &str) {
  shown(screen).chosen.set(Some(with_the_same()));
  screen.write(words);
  screen.awaits(screen::STEERS);
  screen.key("Ctrl+Enter");
  screen.awaits(UNREAD);
  screen.until("unread in the chat", |screen| screen.text("lines").contains(words));
}

fn two_wait(screen: &mut Screen<'_>) {
  sends(screen, KEEP, with_the_same());
  sends(screen, REVIEW, with(CODEX));
}

fn presses(screen: &mut Screen<'_>, words: &str, button: &str) {
  let row = row(screen, words);
  screen.wait(DOUBLE);
  screen.click(&format!("{row}-{button}"));
}

fn changes(screen: &mut Screen<'_>, words: &str) {
  presses(screen, words, "change");
  screen.awaits_id(BANNER);
  screen.settle();
  screen.wait(DOUBLE);
}

fn entries(stage: &Stage) -> Vec<Entry> {
  stage.world(|world| world.chat(CSV).unwrap().entries.clone())
}

fn got(stage: &Stage) -> Vec<String> {
  let said = entries(stage).into_iter().filter_map(|entry| match entry.what {
    What::Said(text) | What::SaidMeanwhile(text) => Some(text),
    _ => None,
  });
  // The first one is of the scene.
  said.skip(1).collect()
}

fn asked(stage: &Stage) -> Vec<&'static str> {
  stage.asked(|ask| match ask {
    Ask::Say { place: None, .. } => Some("say"),
    Ask::Say { place: Some(_), .. } => Some("say in its place"),
    Ask::TakeOut { .. } => Some("take out"),
    Ask::PutBack { .. } => Some("put back"),
    Ask::PutBackChanged { .. } => Some("put back changed"),
    Ask::SendNow { .. } => Some("send now"),
    Ask::Stop(_) => Some("stop"),
    _ => None,
  })
}

fn is_take_out(ask: &Ask) -> bool {
  matches!(ask, Ask::TakeOut { .. })
}

#[test]
fn waiting_rows_stand_above_the_box_and_say_when_they_go() {
  let stage = working();
  let mut screen = opened(&stage);
  assert_eq!(screen.bounds("waiting").height, 0.0);
  let before = screen.bounds("message");
  two_wait(&mut screen);
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
  let (card, message) = (screen.bounds("waiting"), screen.bounds("message"));
  assert_eq!(message, before, "the box stays where it is");
  assert_eq!((card.x, card.width, card.height), (message.x, message.width, 80.0));
  assert_eq!(message.y - card.y - card.height, 8.0);
  assert!(!screen.is_there(SEND), "nothing is in the box");
  assert_eq!(screen.text(TEXT).trim(), "Claude Code is working");
  assert!(has_arrow(&mut screen, KEEP));
  screen.leave();
  screen.picture("messages-waiting");

  sends(&mut screen, "And the ferry at 19:05?", with_the_same());
  let last = ("And the ferry at 19:05?", "when Codex is done");
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE), last]);
  assert!(!has_arrow(&mut screen, REVIEW));
  presses(&mut screen, last.0, "send");
  screen.awaits(UNREAD);
  assert!(screen.text("lines").contains(last.0));
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
}

#[test]
fn waiting_rows_stand_above_an_approval_and_a_question_that_come_while_one_types() {
  let stage = Stage::with(scene::world_with(scene::csv(Far::Asked)));
  let mut screen = opened(&stage);
  sends(&mut screen, "Then write it down.", with(CODEX));
  let (card, approval, message) = (
    screen.bounds("waiting"),
    screen.bounds("approval"),
    screen.bounds("message"),
  );
  assert_eq!(approval.y - card.y - card.height, 8.0);
  assert_eq!(message.y - approval.y - approval.height, 8.0);
  screen.leave();
  screen.picture("messages-waiting-and-approval");

  let stage = Stage::with(scene::world_with(scene::csv(Far::Delegated)));
  let mut screen = opened(&stage);
  sends(&mut screen, KEEP, with_the_same());
  screen.write(DRAFT);
  let asked = scene::csv(Far::Asked);
  let question = asked.entries.iter().find_map(|entry| match &entry.what {
    What::Asked { who, question } => Some((who.clone(), question.clone())),
    _ => None,
  });
  let (asks, question) = question.unwrap();
  stage.chat(CSV, |chat| _ = chat.asks(asks, question));
  screen.awaits_id("approval");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  screen.write(", too");
  screen.key("Enter");
  waits(&mut screen, &[(KEEP, ""), ("Also the night bus, too", "")]);
  assert!(screen.is_there("approval"), "it is not answered by that");
  assert!(screen.bounds("waiting").y < screen.bounds("approval").y);

  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, KEEP, with_the_same());
  let plan = ProposedPlan {
    title: "Skip blank lines".to_owned(),
    plan: "Move the reader first.".to_owned(),
  };
  stage.chat(CSV, |chat| _ = chat.asks(who("Claude Code"), Question::Plan(plan)));
  screen.awaits_id("proposed-plan");
  screen.settle();
  let (card, plan) = (screen.bounds("waiting"), screen.bounds("proposed-plan"));
  assert_eq!(plan.y - card.y - card.height, 8.0);
}

#[test]
fn waiting_messages_are_sent_while_an_agent_works_and_stop_stays_beside_send() {
  let stage = working();
  let mut screen = opened(&stage);
  assert!(screen.is_there(STOP) && !screen.is_there(SEND));
  screen.write("The page is wrong");
  assert!(screen.is_there(STOP) && screen.is_there(SEND));
  let (stop, send) = (screen.bounds(STOP), screen.bounds(SEND));
  assert_eq!((send.x - stop.x - stop.width, stop.y), (8.0, send.y));
  shown(&screen).chosen.set(Some(with_the_same()));
  shown(&screen).draft.pictures.set(both().into());
  screen.settle();
  screen.click(SEND);
  waits(&mut screen, &[("2 pictures", AFTER_CLAUDE)]);
  assert!(screen.is_there(STOP) && !screen.is_there(SEND));
  assert_eq!(asked(&stage), ["say"]);

  shown(&screen).draft.pictures.set(both().into_iter().take(1).collect());
  screen.settle();
  screen.wait(DOUBLE);
  screen.click(TEXT);
  screen.key("Enter");
  waits(
    &mut screen,
    &[("The page is wrong", "2 pictures"), ("1 picture", AFTER_CLAUDE)],
  );
}

#[test]
fn waiting_message_is_changed_in_the_box_and_what_stood_there_comes_back() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  shown(&screen).draft.pictures.set(both().into());
  sends(&mut screen, "And these.", with_the_same());
  shown(&screen).chosen.set(Some(with_the_same()));
  screen.write(DRAFT);

  changes(&mut screen, REVIEW);
  assert!(screen.shows(SAYS));
  assert_eq!(screen.value(TEXT), REVIEW);
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  assert_eq!(shown(&screen).goes_with().unwrap().account, CODEX);
  waits(&mut screen, &[(KEEP, ""), ("And these.", "")]);
  screen.leave();
  screen.picture("messages-changing");
  screen.write(" All of it.");
  screen.key("Enter");
  waits(
    &mut screen,
    &[(KEEP, AFTER_CLAUDE), ("All of it.", AFTER_CLAUDE), ("And these.", "")],
  );
  assert!(!screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), DRAFT);
  assert_eq!(shown(&screen).goes_with(), Some(with_the_same()));
  assert_eq!(asked(&stage), ["say", "say", "say", "take out", "say in its place"]);

  changes(&mut screen, "And these.");
  let pictures = |screen: &Screen<'_>| shown(screen).in_box_untracked().pictures.get_untracked();
  let sent = pictures(&screen);
  assert_eq!(sent.len(), 2);
  assert!(sent.iter().zip(both()).all(|(now, before)| now.image == before.image));
  screen.key("Escape");
  screen.settle();
  assert_eq!((pictures(&screen).len(), screen.value(TEXT)), (0, DRAFT.to_owned()));
}

#[test]
fn waiting_message_that_is_given_up_goes_back_as_it_was() {
  for how in ["Escape", CROSS] {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    screen.write(DRAFT);
    changes(&mut screen, KEEP);
    screen.write(" Or not.");
    shown(&screen).chosen.set(Some(with(CODEX)));
    match how {
      "Escape" => screen.key("Escape"),
      cross => screen.click(cross),
    }
    waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
    assert!(!screen.shows("Or not."), "after {how}");
    assert!(!screen.is_there(BANNER));
    assert_eq!(screen.value(TEXT), DRAFT);
    assert_eq!(
      shown(&screen).goes_with().unwrap().account,
      CODEX,
      "as it was chosen last"
    );
    assert_eq!(screen.focus().as_deref(), Some(TEXT));
    assert_eq!(asked(&stage), ["say", "say", "take out", "put back"]);
  }
}

fn first_said(stage: &Stage) -> String {
  let said = entries(stage).into_iter().find_map(|entry| match entry.what {
    What::Said(text) => Some(text),
    _ => None,
  });
  said.unwrap()
}

#[track_caller]
fn has_in_the_box(screen: &mut Screen<'_>, text: &str) {
  screen.until(text, |screen| screen.value(TEXT) == text);
  screen.settle();
}

#[test]
fn waiting_and_sent_messages_come_with_the_up_key_and_go_with_down() {
  let stage = working();
  let said = first_said(&stage);
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  shown(&screen).chosen.set(Some(with_the_same()));
  shown(&screen).draft.pictures.set(both().into());
  screen.write(DRAFT);
  for _ in 0..3 {
    screen.key("Left");
  }
  screen.key("Up");
  has_in_the_box(&mut screen, REVIEW);
  assert!(screen.shows(SAYS));
  screen.key("Up");
  has_in_the_box(&mut screen, KEEP);
  waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
  screen.key("Up");
  has_in_the_box(&mut screen, &said);
  assert!(screen.shows(COPY));
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
  screen.leave();
  screen.picture("message-sent-before");
  screen.key("Up");
  screen.settle();
  assert_eq!(screen.value(TEXT), said, "it is the oldest one");
  for text in [KEEP, REVIEW, DRAFT] {
    while screen.value(TEXT) == said {
      screen.key("Down");
      screen.settle();
    }
    has_in_the_box(&mut screen, text);
    if text != DRAFT {
      screen.key("Down");
    }
  }
  assert!(!screen.is_there(BANNER));
  assert_eq!(shown(&screen).draft.pictures.get_untracked().len(), 2);
  assert_eq!(shown(&screen).goes_with(), Some(with_the_same()));
  screen.write("!");
  assert_eq!(screen.value(TEXT), "Also the night !bus", "the caret is where it was");
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
  assert!(!asked(&stage).contains(&"put back changed"));
}

#[test]
fn waiting_message_that_is_changed_on_the_way_keeps_its_place() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  screen.key("Up");
  has_in_the_box(&mut screen, REVIEW);
  screen.write("Then ");
  shown(&screen).chosen.set(Some(with_the_same()));
  screen.key("Up");
  has_in_the_box(&mut screen, KEEP);
  screen.write("Please. ");
  screen.key("Down");
  screen.settle();
  let changed = format!("Then {REVIEW}");
  has_in_the_box(&mut screen, &changed);
  screen.key("Escape");
  let kept = format!("Please. {KEEP}");
  waits(&mut screen, &[(&kept, AFTER_CLAUDE), (&changed, AFTER_CLAUDE)]);
  assert_eq!(screen.value(TEXT), "");
  assert_eq!(
    asked(&stage),
    [
      "say",
      "say",
      "take out",
      "take out",
      "put back changed",
      "take out",
      "put back changed",
      "put back"
    ]
  );
  let accounts = stage.asked(|ask| match ask {
    Ask::PutBackChanged { with, .. } => Some(with.account.clone()),
    _ => None,
  });
  assert_eq!(accounts, [CLAUDE, CLAUDE]);
}

#[test]
fn waiting_messages_come_one_for_each_press_however_fast_they_are() {
  let stage = working();
  let said = first_said(&stage);
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  let held = stage.holds(is_take_out);
  for _ in 0..3 {
    screen.key("Up");
  }
  assert_eq!(screen.value(TEXT), "");
  held.go();
  has_in_the_box(&mut screen, &said);
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
}

#[test]
fn sent_message_goes_again_as_a_new_one_and_what_was_changed_stays_until_then() {
  let stage = working();
  let said = first_said(&stage);
  let mut screen = opened(&stage);
  shown(&screen).chosen.set(Some(with_the_same()));
  screen.write(DRAFT);
  screen.key("Up");
  has_in_the_box(&mut screen, &said);
  screen.write("Again: ");
  let again = format!("Again: {said}");
  screen.key("Escape");
  has_in_the_box(&mut screen, DRAFT);
  screen.key("Up");
  has_in_the_box(&mut screen, &again);
  assert!(!screen.is_there("message-does-not-send"));
  screen.key("Enter");
  let begins: String = again.chars().take(20).collect();
  waits(&mut screen, &[(&begins, AFTER_CLAUDE)]);
  assert_eq!(asked(&stage), ["say"]);
  assert_eq!(first_said(&stage), said, "the one in the chat stays");
  has_in_the_box(&mut screen, DRAFT);
  screen.key("Up");
  has_in_the_box(&mut screen, &again);
  screen.key("Up");
  has_in_the_box(&mut screen, &said);
}

#[test]
fn sent_messages_are_there_once_and_those_of_others_are_not() {
  let stage = working();
  let said = first_said(&stage);
  stage.chat(CSV, |chat| {
    chat.ends(Ended::Done);
    for text in ["Twice", "Twice", "/plan the night bus"] {
      chat.add(What::Said(text.to_owned()));
    }
    chat.has_planned_by_itself(What::Said("By an agent".to_owned()), "Codex", None);
  });
  let mut screen = opened(&stage);
  for text in ["/plan the night bus", "Twice", &said] {
    screen.key("Up");
    has_in_the_box(&mut screen, text);
  }
}

#[test]
fn up_key_brings_nothing_any_more_once_the_message_was_left_for_the_draft() {
  for (key, stays) in [("Escape", REVIEW), ("message-does-not-send", "")] {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    screen.write(DRAFT);
    screen.key("Up");
    has_in_the_box(&mut screen, REVIEW);
    screen.write("Changed. ");
    let held = stage.holds(is_take_out);
    screen.key("Up");
    screen.key("Up");
    match key {
      "Escape" => screen.key(key),
      button => screen.click(button),
    }
    screen.settle();
    assert_eq!(screen.value(TEXT), DRAFT);
    held.go();
    stage.rests();
    screen.settle();
    assert_eq!(screen.value(TEXT), DRAFT, "{key}");
    assert!(!screen.is_there(BANNER));
    let review = (stays, AFTER_CLAUDE);
    match stays {
      "" => waits(&mut screen, &[(KEEP, AFTER_CLAUDE)]),
      _ => waits(&mut screen, &[(KEEP, AFTER_CLAUDE), review]),
    }
    screen.key("Up");
    has_in_the_box(&mut screen, if stays.is_empty() { KEEP } else { REVIEW });
  }
}

#[test]
fn down_key_finds_a_message_that_went_back_before_the_chat_has_told_of_it() {
  for is_read in [false, true] {
    let stage = working();
    let said = first_said(&stage);
    let mut screen = opened(&stage);
    sends(&mut screen, REVIEW, with_the_same());
    screen.write(DRAFT);
    screen.key("Up");
    has_in_the_box(&mut screen, REVIEW);
    waits(&mut screen, &[]);
    let silent = stage.holds_news();
    screen.key("Up");
    has_in_the_box(&mut screen, &said);
    stage.rests();
    screen.wait(5 * SECOND);
    if is_read {
      stage.chat(CSV, |chat| chat.ends(Ended::Done));
    }
    screen.key("Down");
    has_in_the_box(&mut screen, if is_read { DRAFT } else { REVIEW });
    silent.go();
    screen.key("Escape");
    has_in_the_box(&mut screen, DRAFT);
  }
}

#[test]
fn sent_message_that_was_changed_outlives_a_look_at_many_other_chats() {
  let stage = working();
  let said = first_said(&stage);
  let mut screen = opened(&stage);
  screen.key("Up");
  has_in_the_box(&mut screen, &said);
  screen.write("Again: ");
  screen.key("Escape");
  has_in_the_box(&mut screen, "");
  for number in 200..212 {
    let chat = Conversation::new(number, NOTES_SITE, "Another", scene::now());
    stage.change(|world| world.chats.push(chat));
    screen.open(number);
  }
  screen.open(CSV);
  screen.settle();
  screen.click(TEXT);
  screen.key("Up");
  has_in_the_box(&mut screen, &format!("Again: {said}"));
}

#[test]
fn up_key_passes_over_what_was_planned_also_once_it_was_sent_or_taken_back() {
  let stage = working();
  let said = first_said(&stage);
  let missed = stage.chat(CSV, |chat| {
    let taken = |text: &str| TakenOut {
      message: Message {
        text: text.to_owned(),
        images: Vec::new(),
        command: None,
      },
      with: with_the_same(),
      times: None,
    };
    chat.waits_as_planned(4000, taken("Planned and sent"), scene::claude(), false);
    chat.ends(Ended::Done);
    chat.waits_as_planned(4001, taken("Planned and missed"), scene::claude(), true);
    4001
  });
  let mut screen = opened(&stage);
  assert!(screen.text("lines").contains("Planned and sent"));
  screen.click(&format!("waiting-{missed}-change"));
  has_in_the_box(&mut screen, "Planned and missed");
  screen.wait(DOUBLE);
  screen.click("message-does-not-send");
  has_in_the_box(&mut screen, "");
  screen.key("Up");
  has_in_the_box(&mut screen, &said);
}

#[test]
fn up_key_finds_a_compact_of_the_person_and_none_that_the_app_began() {
  let stage = working();
  stage.chat(CSV, |chat| {
    chat.ends(Ended::Done);
    for is_by_the_app in [false, true] {
      match is_by_the_app {
        true => chat.autocompacts(&scene::claude()),
        false => chat.compacts(&scene::claude(), "the numbers"),
      }
      chat.has_compacted(Compacted::Memory(Box::default()));
    }
  });
  let mut screen = opened(&stage);
  screen.key("Up");
  has_in_the_box(&mut screen, "/compact the numbers");
}

#[test]
fn sent_message_says_which_of_its_pictures_is_missing_whenever_it_is_in_the_box() {
  const MISSING: &str = "Picture 2 of this message was left out, because it is no longer kept.";
  let stage = working();
  stage.chat(CSV, |chat| {
    chat.ends(Ended::Done);
    chat.said_with("Look at both.", &[scene::picture(), scene::photo()]);
    let photo = chat.pictures.iter().find(|(_, image)| **image == scene::photo());
    let photo = photo.unwrap().0.clone();
    chat.pictures.remove(&photo);
  });
  let mut screen = opened(&stage);
  let held = stage.holds(|ask| matches!(ask, Ask::Picture { .. }));
  screen.key("Up");
  has_in_the_box(&mut screen, "Look at both.");
  screen.key("Down");
  has_in_the_box(&mut screen, "");
  screen.open(ROUTES);
  held.go();
  stage.rests();
  screen.settle();
  assert!(!screen.shows(MISSING));
  screen.open(CSV);
  screen.settle();
  screen.click(TEXT);
  for _ in 0..2 {
    assert!(!screen.shows(MISSING));
    screen.key("Up");
    has_in_the_box(&mut screen, "Look at both.");
    screen.awaits(MISSING);
    assert_eq!(shown(&screen).in_box_untracked().pictures.get_untracked().len(), 1);
    screen.key("Down");
    has_in_the_box(&mut screen, "");
  }
  screen.key("Up");
  has_in_the_box(&mut screen, "Look at both.");
  screen.click("missing-pictures-close");
  screen.settle();
  assert!(!screen.shows(MISSING) && screen.is_there(BANNER));
}

#[test]
fn waiting_message_says_who_has_it_however_late_the_chat_tells_of_it() {
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, KEEP, with_the_same());
  screen.write(DRAFT);
  let _silent = stage.holds_news();
  stage.chat(CSV, |chat| chat.ends(Ended::Done));
  screen.key("Up");
  screen.awaits("Claude Code has read it already");
  assert_eq!(screen.value(TEXT), DRAFT);
  assert!(!screen.is_there(BANNER));
}

#[test]
fn message_that_was_asked_for_goes_back_once_the_person_is_elsewhere_or_writes_on() {
  for asks in ["Up", "change"] {
    for then in ["leaves", "leaves and is back", "writes"] {
      let stage = working();
      let mut screen = opened(&stage);
      two_wait(&mut screen);
      screen.write(DRAFT);
      let held = stage.holds(is_take_out);
      match asks {
        "Up" => (0..2).for_each(|_| screen.key("Up")),
        button => presses(&mut screen, REVIEW, button),
      }
      match then {
        "writes" => screen.write("!"),
        _ => screen.open(ROUTES),
      }
      if then == "leaves and is back" {
        screen.open(CSV);
      }
      held.go();
      stage.rests();
      screen.settle();
      let last = asked(&stage).pop();
      assert_eq!(last, Some("put back"), "{asks}, {then}");
      if then == "leaves" {
        screen.open(CSV);
      }
      waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
      assert!(!screen.is_there(BANNER), "{asks}, {then}");
      let draft = shown(&screen).draft.text.get_untracked();
      assert_eq!(draft.replace('!', ""), DRAFT);
      assert_eq!(draft.contains('!'), then == "writes");
    }
  }
}

fn attaches_a_picture(screen: &Screen<'_>) -> oneshot::Sender<()> {
  let attaching = Attaching {
    desk: screen.desk.clone(),
    chat: shown(screen),
  };
  let (read, is_read) = oneshot::channel();
  attaching.reads(1, async {
    let _ = is_read.await;
    Read {
      pictures: both().into_iter().take(1).collect(),
      ..Read::default()
    }
  });
  read
}

/// Pictures come in the order in which they were attached. This one is of no person and does not keep the box by itself.
fn holds_the_next_pictures(screen: &Screen<'_>) -> oneshot::Sender<()> {
  let attaching = Attaching {
    desk: screen.desk.clone(),
    chat: shown(screen),
  };
  let (goes, wait) = oneshot::channel();
  attaching.looks_up_first(0, async {
    let _ = wait.await;
    Read::default()
  });
  goes
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
  Attach,
  Paste,
  Drop,
}

/// What this gives lets the picture come.
fn brings_a_picture(stage: &Stage, screen: &mut Screen<'_>, way: Way) -> Box<dyn FnOnce()> {
  let file = drawn("timetable-page-after.png");
  if way == Way::Attach {
    let picker = stage.picks_pictures_later();
    screen.click("message-attach");
    return Box::new(move || picker.send(vec![file]).unwrap());
  }
  let held = holds_the_next_pictures(screen);
  match way {
    Way::Paste => screen.paste(ClipboardContent::image(pixels())),
    _ => assert!(screen.drop_files("message", [file])),
  }
  Box::new(move || held.send(()).unwrap())
}

#[test]
fn box_stays_with_its_message_while_a_picture_is_on_its_way() {
  for way in [Way::Attach, Way::Paste, Way::Drop] {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    screen.write(DRAFT);
    changes(&mut screen, REVIEW);
    screen.wait(DOUBLE);
    let before = asked(&stage);
    let comes = brings_a_picture(&stage, &mut screen, way);
    screen.key("Enter");
    screen.settle();
    let note = if way == Way::Attach {
      "Choosing pictures"
    } else {
      "Preparing 1 picture"
    };
    assert!(screen.shows(note), "{way:?}");
    assert!(screen.is_dimmed(SEND), "{way:?}");
    let keep = row(&mut screen, KEEP);
    let pencil = format!("{keep}-change");
    let keys = ["Enter", STEERS, "Up", "Down", "Escape"].map(|key| (true, key));
    let buttons = [SEND, CROSS, "message-does-not-send", &pencil].map(|button| (false, button));
    for (is_key, press) in keys.into_iter().chain(buttons) {
      screen.wait(DOUBLE);
      screen.click(TEXT);
      match is_key {
        true => screen.key(press),
        false => screen.click(press),
      }
      stage.rests();
      let case = format!("{way:?}, {press}");
      assert_eq!(asked(&stage), before, "{case}");
      waits(&mut screen, &[(KEEP, AFTER_CLAUDE)]);
      assert_eq!(screen.value(TEXT), REVIEW, "{case}");
      assert!(screen.is_there(BANNER), "{case}");
      assert_eq!(shown(&screen).draft.text.get_untracked(), DRAFT, "{case}");
    }
    screen.click(TEXT);
    screen.key("End");
    screen.write(" All.");
    let changed = format!("{REVIEW} All.");
    assert_eq!(screen.value(TEXT), changed, "one can go on writing");

    comes();
    let draft = shown(&screen).in_box_untracked();
    screen.until("it is there", |_| draft.pictures.with_untracked(|all| all.len() == 1));
    screen.wait(DOUBLE);
    assert_eq!(asked(&stage), before, "{way:?}: nothing is done later by itself");
    assert_eq!(screen.value(TEXT), changed);
    assert!(!screen.is_dimmed(SEND));
    screen.key("Enter");
    waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (&changed, AFTER_CLAUDE)]);
    has_in_the_box(&mut screen, DRAFT);
    let rows = shown(&screen).waiting.get_untracked();
    let pictures: Vec<_> = rows.iter().map(|row| row.pictures.len()).collect();
    assert_eq!(pictures, [0, 1], "{way:?}");
    assert!(shown(&screen).draft.pictures.get_untracked().is_empty());
  }
}

#[test]
fn box_goes_on_once_the_choice_is_called_off_or_nothing_of_it_is_a_picture() {
  for chosen in [Vec::new(), vec![PathBuf::from("notes.txt")]] {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    changes(&mut screen, REVIEW);
    screen.wait(DOUBLE);
    let picker = stage.picks_pictures_later();
    screen.click("message-attach");
    screen.key("Escape");
    screen.settle();
    assert!(screen.is_there(BANNER) && screen.is_dimmed(SEND));
    let is_refused = !chosen.is_empty();
    picker.send(chosen).unwrap();
    screen.until("the box is free", |screen| !screen.is_dimmed(SEND));
    assert_eq!(screen.shows("notes.txt was left out."), is_refused);
    assert!(screen.is_there(BANNER), "Esc is not done later");
    screen.key("Escape");
    waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
  }
}

#[test]
fn picture_comes_to_its_message_also_when_the_chat_was_left() {
  for way in [Way::Attach, Way::Paste, Way::Drop] {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    screen.write(DRAFT);
    changes(&mut screen, REVIEW);
    screen.wait(DOUBLE);
    let comes = brings_a_picture(&stage, &mut screen, way);
    let changed = shown(&screen).in_box_untracked();
    screen.open(ROUTES);
    comes();
    screen.until("it is there", |_| changed.pictures.with_untracked(|all| all.len() == 1));
    assert!(shown(&screen).in_box_untracked().pictures.get_untracked().is_empty());
    screen.open(CSV);
    screen.settle();
    assert_eq!(screen.value(TEXT), REVIEW, "{way:?}");
    assert!(shown(&screen).in_box_untracked() == changed, "{way:?}");
    assert!(shown(&screen).draft.pictures.get_untracked().is_empty(), "{way:?}");
  }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
  Pastes,
  DropsAFile,
  AttachesSlowly,
  ChoosesAFile,
  ChoosesAFileLate,
  ChoosesNoFile,
  Types,
  ChoosesAnAgent,
  Leaves,
  PressesEsc,
  PressesEnter,
}

impl Does {
  fn attaches(self) -> bool {
    use Does::*;
    matches!(
      self,
      Pastes | DropsAFile | AttachesSlowly | ChoosesAFile | ChoosesAFileLate
    )
  }
}

#[test]
fn message_that_is_changed_loses_nothing_while_the_next_one_is_on_its_way() {
  use Does::*;
  let all = [
    Pastes,
    DropsAFile,
    AttachesSlowly,
    ChoosesAFile,
    ChoosesAFileLate,
    ChoosesNoFile,
    Types,
    ChoosesAnAgent,
    Leaves,
    PressesEsc,
    PressesEnter,
  ];
  for does in all {
    for is_answered_first in [false, true] {
      let case = format!("{does:?}, {is_answered_first}");
      loses_nothing(does, is_answered_first, &case);
    }
  }
}

fn loses_nothing(does: Does, is_answered_first: bool, case: &str) {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  screen.write(DRAFT);
  changes(&mut screen, REVIEW);
  screen.wait(DOUBLE);
  let (middle, attach) = (
    screen.bounds("message").center(),
    screen.bounds("message-attach").center(),
  );
  let mut held = Some(stage.holds(is_take_out));
  for _ in 0..2 {
    screen.key("Up");
  }
  if is_answered_first {
    // The answer is in the window, which has not had a turn since.
    held.take().unwrap().go();
    stage.rests();
  }
  let (mut slow, mut picker) = (None, None);
  if matches!(does, Does::Pastes | Does::DropsAFile | Does::ChoosesAFile) {
    slow = Some(holds_the_next_pictures(&screen));
  }
  let file = drawn("timetable-page-after.png");
  match does {
    Does::ChoosesAFile => {
      stage.picks_pictures([file.clone()]);
      screen.click_at(attach.0, attach.1, MouseButton::Left, 1);
    }
    Does::ChoosesAFileLate | Does::ChoosesNoFile => {
      picker = Some(stage.picks_pictures_later());
      screen.click_at(attach.0, attach.1, MouseButton::Left, 1);
    }
    Does::Pastes => screen.paste(ClipboardContent::image(pixels())),
    Does::DropsAFile => assert!(screen.drop_files_at(middle, [file.clone()])),
    Does::AttachesSlowly => slow = Some(attaches_a_picture(&screen)),
    Does::Types => screen.write("!"),
    Does::ChoosesAnAgent => shown(&screen).chosen.set(Some(with_the_same())),
    Does::Leaves => screen.open(ROUTES),
    Does::PressesEsc => screen.key("Escape"),
    Does::PressesEnter => screen.key("Enter"),
  }
  if let Some(held) = held {
    held.go();
  }
  stage.rests();
  screen.settle();
  if does == Does::Leaves {
    screen.open(CSV);
  }
  let stays_open = !matches!(does, Does::PressesEsc | Does::PressesEnter);
  if stays_open {
    waits(&mut screen, &[(KEEP, AFTER_CLAUDE)]);
    let text = screen.value(TEXT);
    assert_eq!(text.replace('!', ""), REVIEW, "{case}");
    assert_eq!(text.contains('!'), does == Does::Types, "{case}");
    if let Some(slow) = slow {
      let _ = slow.send(());
    }
    if let Some(picker) = picker {
      let picked = does.attaches().then_some(file);
      picker.send(picked.into_iter().collect()).unwrap();
    }
    let pictures = usize::from(does.attaches());
    let draft = shown(&screen).in_box_untracked();
    screen.until("it is read", |_| {
      draft.pictures.with_untracked(|all| all.len() == pictures)
    });
    screen.settle();
    assert!(screen.value(TEXT).contains(REVIEW), "{case}: no press is left over");
    screen.wait(DOUBLE);
    screen.click(TEXT);
    screen.key("Enter");
  }
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
  assert_eq!(screen.value(TEXT), DRAFT, "{case}");
  let own = shown(&screen).in_box_untracked().pictures.get_untracked();
  assert!(own.is_empty(), "{case}");
  assert!(!screen.is_there(BANNER), "{case}");

  let rows = shown(&screen).waiting.get_untracked();
  let accounts: Vec<_> = rows.iter().map(|row| row.by.account.clone()).collect();
  let same = with_the_same().account;
  let agent = match does {
    Does::ChoosesAnAgent => same.clone(),
    _ => CODEX.to_owned(),
  };
  assert_eq!(accounts, [same, agent], "{case}");
  let pictures: Vec<_> = rows.iter().map(|row| row.pictures.len()).collect();
  assert_eq!(pictures, [0, usize::from(does.attaches())], "{case}");
}

#[test]
fn message_that_has_come_back_without_a_turn_of_the_window_waits_on_when_the_window_closes() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  screen.write(DRAFT);
  let held = stage.holds(is_take_out);
  screen.key("Up");
  held.go();
  stage.rests();
  assert_eq!(asked(&stage).pop(), Some("take out"));
  stage.block_on(screen.desk.known.leave());
  drop(screen);
  let mut screen = opened(&stage);
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
  assert_eq!(screen.value(TEXT), DRAFT);
}

#[test]
fn messages_that_were_taken_back_keep_their_order_when_somebody_goes_back_in_between() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  screen.click(STOP);
  waits(&mut screen, &[(KEEP, NOT_SENT), (REVIEW, NOT_SENT)]);
  changes(&mut screen, KEEP);
  screen.wait(DOUBLE);
  screen.click("message-does-not-send");
  has_in_the_box(&mut screen, "");
  let first = entries(&stage)[0].number;
  stage.chat(CSV, |chat| chat.goes_back(first));
  stage.rests();
  screen.settle();
  screen.wait(DOUBLE);
  changes(&mut screen, REVIEW);
  screen.wait(DOUBLE);
  screen.click("message-does-not-send");
  has_in_the_box(&mut screen, "");
  for (key, text) in [("Up", REVIEW), ("Up", KEEP), ("Down", REVIEW), ("Down", "")] {
    screen.key(key);
    has_in_the_box(&mut screen, text);
  }
}

#[test]
fn waiting_message_that_went_back_is_forgotten_once_an_agent_has_read_it() {
  for is_read_first in [false, true] {
    let stage = working();
    let said = first_said(&stage);
    let mut screen = opened(&stage);
    sends(&mut screen, REVIEW, with_the_same());
    screen.key("Up");
    has_in_the_box(&mut screen, REVIEW);
    let held = stage.holds_replies(|ask| matches!(ask, Ask::PutBack { .. }));
    if is_read_first {
      stage.chat(CSV, |chat| chat.ends(Ended::Done));
    }
    screen.key("Up");
    has_in_the_box(&mut screen, &said);
    if is_read_first {
      screen.until("read", |screen| screen.text("lines").contains(REVIEW));
    }
    held.go();
    stage.rests();
    screen.settle();
    let given_back = shown(&screen).given_back.get_untracked().len();
    assert_eq!(given_back, usize::from(!is_read_first));
    if !is_read_first {
      stage.chat(CSV, |chat| chat.ends(Ended::Done));
      screen.until("read", |screen| screen.text("lines").contains(REVIEW));
    }
    assert!(shown(&screen).given_back.get_untracked().is_empty());
  }
}

#[test]
fn up_key_does_nothing_in_a_new_chat() {
  let stage = working();
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.click(TEXT);
  screen.write(DRAFT);
  screen.key("Up");
  screen.key("Down");
  screen.settle();
  assert!(!screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), DRAFT);
}

#[test]
fn waiting_message_is_taken_back_and_the_up_key_still_finds_it() {
  for how in ["message-does-not-send", "nothing"] {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    screen.write(DRAFT);
    changes(&mut screen, KEEP);
    match how {
      "nothing" => {
        screen.key("Ctrl+A");
        screen.key("Delete");
        screen.key("Enter");
      }
      button => {
        assert_eq!(screen.label(button), "Don’t send");
        screen.click(button);
      }
    }
    has_in_the_box(&mut screen, DRAFT);
    assert!(!screen.is_there(BANNER));
    assert_eq!(screen.focus().as_deref(), Some(TEXT));
    waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
    assert_eq!(asked(&stage), ["say", "say", "take out"], "{how}");
    screen.key("Up");
    has_in_the_box(&mut screen, REVIEW);
    screen.key("Up");
    has_in_the_box(&mut screen, KEEP);
    assert!(screen.shows(COPY));
    screen.key("Escape");
    has_in_the_box(&mut screen, DRAFT);
    stage.chat(CSV, |chat| chat.ends(Ended::Done));
    waits(&mut screen, &[]);
    assert_eq!(got(&stage), [REVIEW], "what stood behind it goes on");
  }
}

#[test]
fn unread_message_is_taken_back_out_of_the_chat() {
  let stage = working();
  let mut screen = opened(&stage);
  steer(&mut screen, KEEP);
  screen.key("Up");
  has_in_the_box(&mut screen, KEEP);
  screen.until("it left the chat", |screen| !screen.text("lines").contains(KEEP));
  screen.click("message-does-not-send");
  has_in_the_box(&mut screen, "");
  stage.chat(CSV, |chat| chat.ends(Ended::Done));
  stage.rests();
  screen.settle();
  assert!(got(&stage).is_empty());
  assert!(!screen.text("lines").contains(KEEP));
}

#[test]
fn waiting_messages_can_be_changed_one_over_the_other() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  screen.write(DRAFT);
  changes(&mut screen, REVIEW);
  screen.write(" All.");
  changes(&mut screen, KEEP);
  assert_eq!(screen.value(TEXT), KEEP);
  waits(&mut screen, &[]);
  screen.key("Enter");
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE)]);
  assert_eq!(screen.value(TEXT), format!("{REVIEW} All."), "it stood there before");
  assert!(screen.is_there(BANNER));
  screen.wait(DOUBLE);
  screen.key("Enter");
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), ("done. All.", AFTER_CLAUDE)]);
  assert_eq!(screen.value(TEXT), DRAFT);
}

#[test]
fn waiting_message_that_was_changed_is_all_that_two_presses_send() {
  for how in ["Enter", SEND] {
    let stage = working();
    let mut screen = opened(&stage);
    sends(&mut screen, KEEP, with_the_same());
    screen.write(DRAFT);
    changes(&mut screen, KEEP);
    screen.write(" Please.");
    let press = |screen: &mut Screen<'_>| match how {
      "Enter" => screen.key("Enter"),
      send => screen.click(send),
    };
    press(&mut screen);
    screen.until("what stood there before is back", |screen| screen.value(TEXT) == DRAFT);
    screen.settle();
    press(&mut screen);
    stage.rests();
    screen.settle();
    assert_eq!(screen.value(TEXT), DRAFT, "a second {how} was not meant for it");
    assert_eq!(asked(&stage), ["say", "take out", "say in its place"]);
    screen.wait(DOUBLE);
    press(&mut screen);
    waits(&mut screen, &[("Please.", AFTER_CLAUDE), (DRAFT, AFTER_CLAUDE)]);
  }
}

#[test]
fn waiting_messages_that_lie_over_each_other_are_given_up_one_by_one() {
  for how in ["Escape", CROSS] {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    screen.write(DRAFT);
    changes(&mut screen, REVIEW);
    screen.write(" All.");
    changes(&mut screen, KEEP);
    let press = |screen: &mut Screen<'_>| match how {
      "Escape" => screen.key("Escape"),
      cross => screen.click(cross),
    };
    press(&mut screen);
    screen.settle();
    press(&mut screen);
    waits(&mut screen, &[(KEEP, AFTER_CLAUDE)]);
    assert!(screen.is_there(BANNER), "a second {how} was not meant for it");
    assert_eq!(screen.value(TEXT), format!("{REVIEW} All."));
    screen.wait(DOUBLE);
    press(&mut screen);
    waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
    assert_eq!(screen.value(TEXT), DRAFT);
  }
}

#[test]
fn waiting_message_that_the_agent_has_got_first_leaves_the_box_alone() {
  for button in ["change", "remove"] {
    let stage = working();
    let mut screen = opened(&stage);
    sends(&mut screen, KEEP, with_the_same());
    screen.write(DRAFT);
    let held = stage.holds(is_take_out);
    presses(&mut screen, KEEP, button);
    screen.settle();
    assert_eq!(screen.value(TEXT), DRAFT, "nobody knows yet whether it still waits");
    stage.chat(CSV, |chat| chat.ends(Ended::Done));
    waits(&mut screen, &[]);
    held.go();
    stage.rests();
    screen.settle();
    assert!(!screen.is_there(BANNER) && !screen.is_there("refused-close"));
    assert_eq!(screen.value(TEXT), DRAFT);
    screen.awaits("Claude Code has read it already");
    screen.click("read-already-close");
    assert!(!screen.shows("Claude Code has read it already"));
    assert_eq!(got(&stage), [KEEP]);
    let messages = screen.ids("message-").into_iter();
    let own = messages.filter(|id| id.trim_start_matches("message-").parse::<u64>().is_ok());
    assert_eq!(own.count(), 2, "{button}: it stands in the chat");
  }
}

#[test]
fn waiting_message_says_that_nobody_knows_yet_who_has_it() {
  for button in ["change", "remove"] {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    let held = stage.holds(is_take_out);
    presses(&mut screen, KEEP, button);
    screen.settle();
    waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
    screen.wait(PATIENCE);
    waits(&mut screen, &[(KEEP, ASKING), (REVIEW, AFTER_CLAUDE)]);
    screen.leave();
    screen.picture(&format!("messages-asked-back-{button}"));
    presses(&mut screen, KEEP, button);
    assert_eq!(asked(&stage), ["say", "say", "take out"]);
    held.go();
    match button {
      "change" => {
        screen.awaits_id(BANNER);
        assert_eq!(screen.value(TEXT), KEEP);
      }
      _ => waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]),
    }
    waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
    assert_eq!(screen.is_there(BANNER), button == "change");
  }
}

#[test]
fn waiting_message_that_comes_late_does_not_take_the_box_from_somebody_who_writes() {
  type Meanwhile = fn(&mut Screen<'_>);
  let all: [(&str, Meanwhile); 4] = [
    ("Also the night bus, too", |screen| screen.write(", too")),
    ("", |screen| {
      screen.key("Ctrl+A");
      screen.key("Delete");
    }),
    (DRAFT, |screen| shown(screen).draft.pictures.set(both().into())),
    (DRAFT, |screen| screen.open(ROUTES)),
  ];
  for (expected, meanwhile) in all {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    screen.write(DRAFT);
    let held = stage.holds(is_take_out);
    presses(&mut screen, KEEP, "change");
    screen.settle();
    screen.wait(PATIENCE);
    waits(&mut screen, &[(KEEP, ASKING), (REVIEW, AFTER_CLAUDE)]);
    meanwhile(&mut screen);
    stage.chat(CSV, |chat| chat.ends(Ended::Stopped));
    held.go();
    stage.rests();
    screen.settle();
    screen.open(CSV);
    waits(&mut screen, &[(KEEP, NOT_SENT), (REVIEW, NOT_SENT)]);
    assert!(!screen.is_there(BANNER));
    assert_eq!(screen.value(TEXT), expected);
    assert_eq!(asked(&stage), ["say", "say", "take out", "put back"]);
  }
}

#[test]
fn waiting_message_that_nobody_is_sure_of_does_not_hold_up_what_else_is_done() {
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, REVIEW, with(CODEX));
  sends(&mut screen, KEEP, with_the_same());
  let held = stage.holds(|ask| matches!(ask, Ask::TakeOut { waiting: 2, .. }));
  screen.key("Up");
  screen.settle();
  screen.wait(PATIENCE);
  waits(&mut screen, &[(REVIEW, AFTER_CLAUDE), (KEEP, ASKING)]);
  screen.wait(DOUBLE);
  screen.key("Up");
  has_in_the_box(&mut screen, REVIEW);
  screen.key("Escape");
  screen.settle();
  assert_eq!(asked(&stage), ["say", "say", "take out", "take out", "put back"]);
  screen.wait(DOUBLE);
  screen.write(DRAFT);
  screen.key("Enter");
  waits(&mut screen, &[(REVIEW, ""), (KEEP, ASKING), (DRAFT, "")]);
  stage.reach(Reach::Fails("access is denied".to_owned()));
  stage.crash();
  waits(&mut screen, &[(REVIEW, NOT_SENT), (KEEP, NOT_SENT), (DRAFT, NOT_SENT)]);
  assert!(!screen.is_there("refused-close") && !screen.is_there(BANNER));
  held.go();
}

#[test]
fn waiting_message_that_nobody_is_sure_of_stays_when_the_window_closes() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  let held = stage.holds(is_take_out);
  presses(&mut screen, KEEP, "change");
  screen.wait(PATIENCE);
  waits(&mut screen, &[(KEEP, ASKING), (REVIEW, AFTER_CLAUDE)]);
  stage.block_on(screen.desk.known.leave());
  drop(screen);
  let mut screen = opened(&stage);
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
  held.go();
}

#[test]
fn waiting_message_is_waited_for_from_the_press_on() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  let row = row(&mut screen, KEEP);
  screen.wait(DOUBLE);
  let held = stage.holds(is_take_out);
  let (goes_on, is_busy) = mpsc::channel::<()>();
  stage.runtime().spawn(async move { is_busy.recv() });
  screen.click(&format!("{row}-change"));
  stage.wait(PATIENCE);
  drop(goes_on);
  waits(&mut screen, &[(KEEP, ASKING), (REVIEW, AFTER_CLAUDE)]);
  held.go();
}

#[test]
fn waiting_message_that_goes_before_its_press_is_drawn_leaves_the_focus_to_the_box() {
  for button in ["change", "remove"] {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    let row = row(&mut screen, KEEP);
    screen.wait(DOUBLE);
    let (chat, asks) = (shown(&screen), screen.desk.places.message_box().clone());
    let before = asks.get_untracked();
    // It is made after the box was drawn, so the box has been asked by the time that this holds up the thread of the window.
    let _holds_up = Effect::new(move || {
      let began = Instant::now();
      while asks.get() != before && chat.waiting.with_untracked(|waiting| waiting.len() > 1) {
        assert!(began.elapsed() < screen::PATIENCE, "the row does not go");
        thread::sleep(Duration::from_millis(1));
      }
    });
    screen.click(&format!("{row}-{button}"));
    screen.settle();
    waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
    assert_eq!(screen.focus().as_deref(), Some(TEXT), "{button}");
  }
}

fn is_say(ask: &Ask) -> bool {
  matches!(ask, Ask::Say { .. })
}

/// The runner tells of the row before it has answered the message.
fn on_its_way<'s>(stage: &'s Stage, words: &str) -> (Screen<'s>, Held) {
  let mut screen = opened(stage);
  sends(&mut screen, REVIEW, with_the_same());
  let reply = stage.holds_replies(is_say);
  shown(&screen).chosen.set(Some(with_the_same()));
  screen.write(words);
  screen.key("Enter");
  screen.until("the runner has it", |screen| rows(screen).len() == 2);
  assert_eq!(screen.value(TEXT), words, "it is not answered yet");
  (screen, reply)
}

#[test]
fn waiting_message_comes_into_the_box_once_the_runner_has_answered_it() {
  for times in [1, 2] {
    let stage = working();
    let (mut screen, reply) = on_its_way(&stage, KEEP);
    for _ in 0..times {
      presses(&mut screen, KEEP, "change");
    }
    screen.settle();
    assert!(!screen.is_there(BANNER));
    reply.go();
    screen.awaits_id(BANNER);
    screen.settle();
    assert_eq!(screen.value(TEXT), KEEP);
    assert_eq!(screen.focus().as_deref(), Some(TEXT));
    assert_eq!(asked(&stage), ["say", "say", "take out"]);
    screen.wait(DOUBLE);
    screen.key("Escape");
    waits(&mut screen, &[(REVIEW, AFTER_CLAUDE), (KEEP, AFTER_CLAUDE)]);
    assert_eq!(screen.value(TEXT), "");
  }
}

#[test]
fn waiting_messages_whose_pencils_were_pressed_too_early_come_one_over_the_other() {
  let stage = working();
  let (mut screen, reply) = on_its_way(&stage, KEEP);
  presses(&mut screen, KEEP, "change");
  presses(&mut screen, REVIEW, "change");
  reply.go();
  waits(&mut screen, &[]);
  assert_eq!(screen.value(TEXT), REVIEW);
  screen.wait(DOUBLE);
  screen.key("Escape");
  screen.until("the first one is below it", |screen| screen.value(TEXT) == KEEP);
}

#[test]
fn waiting_message_that_nobody_wants_any_more_does_not_come() {
  for is_elsewhere in [true, false] {
    let stage = working();
    let (mut screen, reply) = on_its_way(&stage, KEEP);
    presses(&mut screen, KEEP, "change");
    match is_elsewhere {
      true => screen.open(ROUTES),
      false => stage.chat(CSV, |chat| {
        chat.ends(Ended::Done);
        chat.ends(Ended::Done);
      }),
    }
    screen.settle();
    reply.go();
    stage.rests();
    screen.settle();
    assert_eq!(asked(&stage), ["say", "say"]);
    screen.open(CSV);
    match is_elsewhere {
      true => waits(&mut screen, &[(REVIEW, AFTER_CLAUDE), (KEEP, AFTER_CLAUDE)]),
      false => waits(&mut screen, &[]),
    }
    assert!(!screen.is_there(BANNER));
    assert_eq!(screen.value(TEXT), "");
  }
}

#[test]
fn waiting_message_whose_pencil_was_pressed_too_early_outlives_the_window() {
  let stage = working();
  let (mut screen, reply) = on_its_way(&stage, KEEP);
  presses(&mut screen, KEEP, "change");
  let known = screen.desk.known.clone();
  let leaves = stage.runtime().spawn(async move { known.leave().await });
  stage.rests();
  reply.go();
  stage.block_on(leaves).unwrap();
  drop(screen);
  let mut screen = opened(&stage);
  waits(&mut screen, &[(REVIEW, AFTER_CLAUDE), (KEEP, AFTER_CLAUDE)]);
  assert_eq!(screen.value(TEXT), "");
}

#[test]
fn waiting_message_leaves_the_box_to_one_that_was_refused() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  stage.refuses(is_say, "The disk is full.");
  let reply = stage.holds_replies(is_say);
  screen.write(DRAFT);
  screen.key("Enter");
  presses(&mut screen, KEEP, "change");
  reply.go();
  screen.awaits("The disk is full.");
  screen.settle();
  assert!(screen.shows("The disk is full.") && !screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), DRAFT);
}

#[test]
fn waiting_message_is_never_in_both_places_and_never_in_none() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  let shows = |screen: &mut Screen<'_>, words: &str| {
    let waits = rows(screen).iter().any(|(_, says)| says.contains(words));
    let is_in_chat = screen.text("lines").contains(words);
    (waits, is_in_chat)
  };
  for words in [KEEP, REVIEW] {
    assert_eq!(shows(&mut screen, words), (true, false));
    stage.chat(CSV, |chat| chat.ends(Ended::Done));
    screen.until("it stands in the chat", |screen| {
      let (waits, is_in_chat) = shows(screen, words);
      assert_ne!(waits, is_in_chat);
      is_in_chat
    });
  }
  assert_eq!(got(&stage), [KEEP, REVIEW]);
  screen.leave();
  screen.settle();
  screen.picture("message-taken");
}

#[test]
fn waiting_messages_are_the_same_in_two_windows_and_after_a_new_runner() {
  let stage = working();
  let (mut one, mut two) = (opened(&stage), opened(&stage));
  two_wait(&mut one);
  let both = [(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)];
  waits(&mut two, &both);
  changes(&mut one, KEEP);
  waits(&mut two, &[(REVIEW, AFTER_CLAUDE)]);
  one.key("Escape");
  waits(&mut one, &both);
  waits(&mut two, &both);
  presses(&mut two, REVIEW, "remove");
  waits(&mut one, &[(KEEP, AFTER_CLAUDE)]);

  one.open(ROUTES);
  one.settle();
  assert_eq!(one.ids("waiting-").len(), 0);
  two.wait(DOUBLE);
  sends(&mut two, REVIEW, with(CODEX));
  one.open(CSV);
  waits(&mut one, &both);

  stage.crash();
  waits(&mut one, &[(KEEP, NOT_SENT), (REVIEW, NOT_SENT)]);
  waits(&mut two, &[(KEEP, NOT_SENT), (REVIEW, NOT_SENT)]);
}

#[test]
fn waiting_message_that_is_changed_here_can_not_be_removed_there() {
  let stage = working();
  let (mut one, mut two) = (opened(&stage), opened(&stage));
  sends(&mut one, KEEP, with_the_same());
  waits(&mut two, &[(KEEP, AFTER_CLAUDE)]);
  let news = stage.holds_news();
  changes(&mut one, KEEP);
  presses(&mut two, KEEP, "remove");
  presses(&mut two, KEEP, "change");
  news.go();
  waits(&mut two, &[]);
  stage.rests();
  two.settle();
  assert!(!two.is_there(BANNER) && !two.is_there("refused-close"));
  assert_eq!(one.value(TEXT), KEEP);
  one.key("Enter");
  waits(&mut two, &[(KEEP, AFTER_CLAUDE)]);
}

#[test]
fn waiting_messages_stay_after_a_stop_and_are_sent_with_the_arrow() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  changes(&mut screen, KEEP);
  screen.write(" Please.");
  screen.click(STOP);
  waits(&mut screen, &[(REVIEW, NOT_SENT)]);
  assert_eq!(screen.value(TEXT), format!("{KEEP} Please."));
  screen.key("Escape");
  waits(&mut screen, &[(KEEP, NOT_SENT), (REVIEW, NOT_SENT)]);
  assert_eq!(got(&stage), [""; 0]);
  screen.leave();
  screen.settle();
  screen.picture("messages-not-sent");

  presses(&mut screen, REVIEW, "send");
  waits(&mut screen, &[(KEEP, NOT_SENT)]);
  screen.until("Codex works", |screen| screen.is_there(STOP));
  assert_eq!(got(&stage), [REVIEW]);
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  stage.chat(CSV, |chat| chat.ends(Ended::Done));
  screen.until("nobody works", |screen| !screen.is_there(STOP));
  waits(&mut screen, &[(KEEP, NOT_SENT)]);

  changes(&mut screen, KEEP);
  screen.key("Enter");
  screen.until("Claude Code works", |screen| screen.is_there(STOP));
  waits(&mut screen, &[]);
  assert_eq!(got(&stage), [REVIEW, KEEP]);
}

#[test]
fn waiting_message_says_why_it_could_not_go_and_a_refused_arrow_says_it_too() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  let limit = "The limit of this account is used up.";
  stage.chat(CSV, |chat| {
    chat.ends(Ended::Failed(Failure {
      kind: FailureKind::Other,
      told: refusal(limit).told,
    }));
    let number = chat.waiting()[1].number;
    chat.could_not_go(number, refusal(limit));
  });
  waits(&mut screen, &[(KEEP, NOT_SENT), (REVIEW, NOT_SENT)]);
  let row = row(&mut screen, REVIEW);
  let (arrow, own) = (screen.bounds(&format!("{row}-send")), screen.bounds(&row));
  screen.hover_at(arrow.x - 12.0, own.center().1);
  screen.wait(SECOND);
  assert!(screen.shows(limit));

  stage.refuses(|ask| matches!(ask, Ask::SendNow { .. }), "The disk is full.");
  presses(&mut screen, REVIEW, "send");
  screen.awaits("The disk is full.");
  waits(&mut screen, &[(KEEP, NOT_SENT), (REVIEW, NOT_SENT)]);
}

#[test]
fn waiting_message_is_changed_on_when_its_chat_is_opened_again() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  screen.write(DRAFT);
  changes(&mut screen, KEEP);
  screen.write(" Please.");
  screen.open(ROUTES);
  screen.settle();
  for number in 0..12 {
    let chat = Conversation::new(200 + number, NOTES_SITE, &format!("Chat {number}"), scene::now());
    stage.change(|world| world.chats.push(chat));
    screen.open(200 + number);
  }
  assert!(!screen.is_there(BANNER));
  screen.open(CSV);
  screen.awaits_id(BANNER);
  screen.settle();
  assert_eq!(screen.value(TEXT), format!("{KEEP} Please."));
  waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
  screen.key("Enter");
  waits(&mut screen, &[(&format!("{KEEP} Please."), AFTER_CLAUDE), (REVIEW, "")]);
  assert_eq!(screen.value(TEXT), DRAFT);
}

#[test]
fn waiting_message_that_comes_while_another_chat_is_open_waits_on_and_takes_no_focus() {
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, KEEP, with_the_same());
  let held = stage.holds_replies(is_take_out);
  presses(&mut screen, KEEP, "change");
  screen.open(ROUTES);
  screen.settle();
  screen.click("lines");
  let before = screen.focus();
  held.go();
  stage.rests();
  screen.settle();
  assert_eq!(screen.focus(), before);
  screen.open(CSV);
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE)]);
  assert!(!screen.is_there(BANNER));
  assert_eq!(screen.value(TEXT), "");
}

#[test]
fn waiting_message_that_is_changed_goes_back_when_the_window_closes() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  screen.write(DRAFT);
  changes(&mut screen, REVIEW);
  screen.write(" All.");
  changes(&mut screen, KEEP);
  stage.block_on(screen.desk.known.leave());
  drop(screen);
  let mut screen = opened(&stage);
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
  assert_eq!(screen.value(TEXT), DRAFT);
}

#[test]
fn waiting_message_that_waits_for_its_picture_goes_back_when_the_window_closes() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  shown(&screen).chosen.set(Some(with_the_same()));
  screen.write(DRAFT);
  changes(&mut screen, REVIEW);
  screen.write(" All.");
  let read = attaches_a_picture(&screen);
  screen.key("Enter");
  screen.settle();
  assert_eq!(asked(&stage), ["say", "say", "take out"]);
  stage.block_on(screen.desk.known.leave());
  let _ = read.send(());
  stage.rests();
  screen.settle();
  assert_eq!(asked(&stage), ["say", "say", "take out", "put back"]);
  assert_eq!(shown(&screen).goes_with(), Some(with_the_same()));
  drop(screen);
  let mut screen = opened(&stage);
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE), (REVIEW, AFTER_CLAUDE)]);
  assert_eq!(screen.value(TEXT), DRAFT);
}

#[test]
fn waiting_message_that_is_changed_in_a_chat_that_was_left_is_remembered() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  changes(&mut screen, KEEP);
  screen.open(ROUTES);
  screen.until("the message is remembered", |screen| {
    screen.wait(SECOND);
    let kept = stage.world(|world| world.remembered.clone()).unwrap_or_default();
    kept["unsent"][CSV.to_string()] == *KEEP
  });
  drop(screen);
  let mut screen = opened(&stage);
  assert_eq!(screen.value(TEXT), KEEP);
  waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
}

#[test]
fn waiting_message_is_in_the_draft_after_a_window_that_broke_off_while_it_was_changed() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  screen.write(DRAFT);
  changes(&mut screen, KEEP);
  screen.write(" Please.");
  let expected = format!("{KEEP} Please.\n\n{DRAFT}");
  let is_kept = {
    let expected = expected.clone();
    move |stage: &Stage| {
      let kept = stage.world(|world| world.remembered.clone()).unwrap_or_default();
      kept["unsent"][CSV.to_string()] == *expected
    }
  };
  screen.until("it is remembered", |screen| {
    screen.wait(SECOND);
    is_kept(&stage)
  });
  drop(screen);
  let mut screen = opened(&stage);
  assert_eq!(screen.value(TEXT), expected);
  waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
}

#[test]
fn waiting_message_outlives_the_runner_while_it_is_changed() {
  for (reach, goes) in [
    (Reach::Waits, AFTER_CLAUDE),
    (Reach::Fails("access is denied".to_owned()), NOT_SENT),
  ] {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    changes(&mut screen, KEEP);
    let is_away = reach != Reach::Waits;
    stage.reach(reach);
    stage.crash();
    screen.until("the runner is gone", |screen| {
      !screen.desk.known.is_there() && screen.desk.known.is_away() == is_away
    });
    waits(&mut screen, &[(REVIEW, goes)]);
    assert!(screen.is_there(BANNER));
    screen.key("Escape");
    waits(&mut screen, &[(KEEP, NOT_SENT), (REVIEW, goes)]);
    assert!(!screen.is_there(BANNER));
    stage.reach(Reach::Works);
    screen.desk.known.try_again();
    screen.until("the next runner has it", |screen| {
      assert!(screen.text("waiting").contains(KEEP), "it is never in neither");
      stage.world(|world| world.chat(CSV).unwrap().waiting().len()) == 2
    });
    waits(&mut screen, &[(KEEP, NOT_SENT), (REVIEW, NOT_SENT)]);
    presses(&mut screen, KEEP, "remove");
    waits(&mut screen, &[(REVIEW, NOT_SENT)]);
  }
}

#[test]
fn waiting_message_that_cannot_go_back_stays_in_the_box() {
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, KEEP, with_the_same());
  screen.write(DRAFT);
  changes(&mut screen, KEEP);
  stage.refuses(|ask| matches!(ask, Ask::PutBack { .. }), "The disk is full.");
  screen.key("Escape");
  screen.awaits("The disk is full.");
  screen.settle();
  assert_eq!(screen.value(TEXT), format!("{KEEP}\n\n{DRAFT}"));
  waits(&mut screen, &[]);

  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, KEEP, with_the_same());
  changes(&mut screen, KEEP);
  stage.refuses(|ask| matches!(ask, Ask::PutBack { .. }), "The disk is full.");
  stage.block_on(screen.desk.known.leave());
  drop(screen);
  let mut screen = opened(&stage);
  assert_eq!(screen.value(TEXT), KEEP, "the next window has it");
}

#[test]
fn waiting_message_is_changed_while_a_picture_of_the_box_is_still_read() {
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, KEEP, with_the_same());
  let attaching = Attaching {
    desk: screen.desk.clone(),
    chat: shown(&screen),
  };
  attaching.looks_up_first(1, pending());
  screen.settle();
  let awaited = |screen: &Screen<'_>| screen.ids("message-awaited-").len();
  assert_eq!(awaited(&screen), 1);
  changes(&mut screen, KEEP);
  assert_eq!(awaited(&screen), 0, "it belongs to what stood there before");
  screen.key("Enter");
  waits(&mut screen, &[(KEEP, AFTER_CLAUDE)]);
  assert_eq!(awaited(&screen), 1);

  screen.wait(DOUBLE);
  screen.write(DRAFT);
  screen.key("Enter");
  screen.settle();
  presses(&mut screen, KEEP, "change");
  stage.rests();
  screen.settle();
  assert!(!screen.is_there(BANNER), "a message is on its way out of the box");
  screen.click(STOP);
  screen.settle();
  assert_eq!(screen.value(TEXT), DRAFT);
  assert!(!screen.is_there(BANNER), "it was taken back");
}

#[test]
fn waiting_messages_are_not_lost_to_a_second_press() {
  let stage = working();
  let mut screen = opened(&stage);
  for number in 1..=3 {
    sends(&mut screen, &format!("The message {number}."), with_the_same());
  }
  screen.wait(DOUBLE);
  let second = row(&mut screen, "The message 2.");
  let (x, y) = screen.bounds(&format!("{second}-remove")).center();
  screen.double_click(&format!("{second}-remove"));
  waits_beside_an_empty_place(&mut screen);
  screen.wait(DOUBLE);
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.settle();
  waits(&mut screen, &[("The message 1.", ""), ("The message 3.", "")]);

  screen.click(TEXT);
  screen.write(DRAFT);
  let first = row(&mut screen, "The message 1.");
  screen.wait(DOUBLE);
  for _ in 0..40 {
    if screen.focus().as_deref() == Some(&format!("{first}-remove")) {
      break;
    }
    screen.key("Shift+Tab");
  }
  screen.key("Enter");
  screen.settle();
  screen.key("Enter");
  waits(&mut screen, &[("The message 3.", "")]);
  assert_eq!(screen.value(TEXT), DRAFT, "the second Enter was not meant for the box");
}

#[track_caller]
fn waits_beside_an_empty_place(screen: &mut Screen<'_>) {
  waits(screen, &[("The message 1.", ""), ("The message 3.", "")]);
  assert_eq!(screen.bounds("waiting").height, 116.0);
}

#[test]
fn waiting_messages_are_at_most_fifty_and_a_long_one_stays_one_row() {
  let stage = working();
  let mut screen = opened(&stage);
  let hundred = "One line of a hundred.\n".repeat(100);
  shown(&screen).chosen.set(Some(with_the_same()));
  shown(&screen).draft.text.set(hundred.clone());
  screen.settle();
  screen.key("Enter");
  waits(&mut screen, &[("One line of a hundred.", AFTER_CLAUDE)]);
  assert_eq!(screen.bounds("waiting").height, 44.0);
  changes(&mut screen, "One line of a hundred.");
  assert_eq!(screen.value(TEXT), hundred);
  screen.key("Escape");
  waits(&mut screen, &[("One line of a hundred.", AFTER_CLAUDE)]);

  let own = stage.world(|world| world.chat(CSV).unwrap().waiting().len());
  for _ in own..50 {
    let message = Message {
      text: "One more.".to_owned(),
      images: Vec::new(),
      command: None,
    };
    let taken = TakenOut {
      message,
      with: with_the_same(),
      times: None,
    };
    stage.chat(CSV, |chat| chat.waits(taken, scene::claude(), None, false));
  }
  screen.until("they are all told", |screen| rows(screen).len() == 50);
  assert_eq!(screen.bounds("waiting").height, 126.0);
  screen.wait(DOUBLE);
  screen.click(TEXT);
  screen.write(DRAFT);
  screen.key("Enter");
  screen.awaits("50 messages wait here already.");
  assert_eq!(screen.value(TEXT), DRAFT);
}

#[test]
fn waiting_messages_fit_a_narrow_window_and_the_light_theme() {
  let stage = working();
  light(&stage);
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  sends(
    &mut screen,
    "Also look at the night timetable, where the last ferry of the day is lost in the same way.",
    with_the_same(),
  );
  screen.leave();
  screen.settle();
  assert_eq!(screen.desk.known.settings().get_untracked().general.theme, Theme::Light);
  screen.picture("messages-waiting-light");
  changes(&mut screen, KEEP);
  screen.leave();
  screen.picture("messages-changing-light");
  screen.key("Escape");
  screen.resize(720, 560);
  let all = rows(&mut screen);
  assert_eq!(all.len(), 3);
  for (id, _) in all {
    assert!(screen.sticks_out_of(&id).is_empty(), "{id}");
  }
  screen.picture("messages-waiting-narrow");
}

#[test]
fn waiting_messages_render_nothing_but_themselves() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  screen.leave();
  screen.settle();
  let renders = screen.renders(|screen| {
    stage.chat(CSV, |chat| {
      let number = chat.waiting()[1].number;
      chat.take_out(number);
    });
    waits(screen, &[(KEEP, AFTER_CLAUDE)]);
  });
  for name in ["MessageBox", "Transcript", "Chat", "Asking"] {
    assert_eq!(renders.get(name), None, "{renders:?}");
  }
  let comes_into_view = renders.get("LineRow").copied().unwrap_or_default();
  assert!(comes_into_view <= 4, "{renders:?}");
}

#[test]
fn waiting_message_that_the_agent_has_got_can_only_be_copied() {
  let stage = working();
  let mut screen = opened(&stage);
  steer(&mut screen, KEEP);
  stage.chat(CSV, |chat| {
    chat.takes_what_is_for_it();
    chat.text("I keep it.");
    chat.ends(Ended::Done);
  });
  screen.awaits("I keep it.");
  screen.settle();
  let number = entries(&stage)
    .iter()
    .find_map(|entry| matches!(entry.what, What::SaidMeanwhile(_)).then_some(entry.number))
    .unwrap();
  let under = |of: String| {
    let acts = ["copy", "fork", "edit", "back"].into_iter();
    let there = acts.filter(|act| screen.is_there(&format!("under-{of}-{act}")));
    there.collect::<Vec<_>>()
  };
  assert_eq!(under(number.to_string()), ["copy"]);
  assert_eq!(under(format!("{number}-goes-on")), ["copy", "fork"]);
  let byline = screen.text("lines");
  assert_eq!(byline.matches("Opus").count(), 2, "{byline}");
  screen.click(&format!("under-{number}-goes-on-fork"));
  screen.until("the new chat is there", |screen| {
    shown(screen).number.get_untracked() != Some(CSV)
  });
  screen.awaits("I keep it.");
}

#[test]
fn waiting_messages_are_named_for_a_screen_reader() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  let row = row(&mut screen, KEEP);
  let labels = ["change", "remove"].map(|button| screen.label(&format!("{row}-{button}")));
  assert_eq!(
    labels,
    [
      format!("Change the message that waits: {KEEP}"),
      format!("Remove the message that waits: {KEEP}")
    ]
  );
}

#[test]
fn waiting_steering_says_what_it_waits_for_as_long_as_that_is_so() {
  let stage = working();
  let mut screen = opened(&stage);
  steer(&mut screen, KEEP);
  let held = "Claude Code reads this when the script in the page is over";
  stage.chat(CSV, |chat| {
    chat.calls("page", "browser", serde_json::json!({"code": "await page.go();"}))
  });
  screen.awaits(held);
  screen.leave();
  screen.picture("message-held-by-a-page");
  stage.chat(CSV, |chat| chat.gives("page", "Done."));
  screen.awaits(UNREAD);
  assert!(!screen.text("lines").contains(held));
}

#[test]
fn waiting_messages_from_scripts_name_the_command_and_its_origin() {
  use simpleharness_link::commands::Whose;
  use simpleharness_link::scripts::Script;
  use std::sync::Arc;
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  for (whose, name) in [
    (Whose::Project, "/tidy from ferry-times"),
    (Whose::Person, "Your own /tidy"),
  ] {
    shown(&screen).waiting.update(|queue| {
      let message = &mut Arc::make_mut(queue)[1];
      Arc::make_mut(message).script = Some(Script {
        run: 10,
        name: "tidy".into(),
        whose,
      });
    });
    let rows = rows(&mut screen);
    assert!(rows[0].1.contains(KEEP) && !rows[0].1.contains("/tidy"));
    assert!(rows[1].1.contains(name) && rows[1].1.contains(REVIEW), "{rows:?}");
  }
}

#[test]
fn waiting_steering_stands_under_the_work_until_read_in_both_windows() {
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, REVIEW, with_the_same());
  steer(&mut screen, KEEP);
  waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
  assert!(got(&stage).is_empty());
  stage.chat(CSV, |chat| chat.text("Still working."));
  let mut reopened = opened(&stage);
  for window in [&mut screen, &mut reopened] {
    window.awaits(UNREAD);
    let lines = window.text("lines");
    assert!(lines.find("Still working.").unwrap() < lines.find(KEEP).unwrap());
  }
  stage.chat(CSV, |chat| {
    chat.takes_what_is_for_it();
    chat.text("Understood.");
  });
  for window in [&mut screen, &mut reopened] {
    window.awaits("Understood.");
    let lines = window.text("lines");
    assert_eq!(lines.matches(KEEP).count(), 1);
    assert!(!lines.contains(UNREAD));
    assert!(lines.find(KEEP).unwrap() < lines.find("Understood.").unwrap());
    waits(window, &[(REVIEW, AFTER_CLAUDE)]);
  }
}

#[test]
fn waiting_steering_stays_expanded_when_read_or_taken_as_the_next_turn() {
  for next_turn in [false, true] {
    let stage = working();
    let mut screen = opened(&stage);
    let text = (1..=30).map(|i| format!("Line {i}")).collect::<Vec<_>>().join("\n");
    shown(&screen).chosen.set(Some(with_the_same()));
    screen.paste(ClipboardContent::text(text.clone()));
    assert_eq!(screen.value(TEXT), text);
    screen.awaits(screen::STEERS);
    screen.key("Ctrl+Enter");
    screen.awaits(UNREAD);
    let more = "message-1-unread-more";
    screen.settle();
    assert!(screen.is_there(more), "{:?}", screen.ids("message-"));
    screen.click(more);
    screen.settle();
    let height = screen.bounds("message-1-unread").height;
    assert!(height > 30.0 * 18.0);
    stage.chat(CSV, |chat| {
      if next_turn {
        chat.ends(Ended::Done);
      } else {
        chat.takes_what_is_for_it();
      }
    });
    screen.until("read", |s| !s.shows(UNREAD));
    screen.settle();
    let more = screen
      .ids("message-")
      .into_iter()
      .find(|id| id.ends_with("-more"))
      .unwrap();
    assert_eq!(screen.bounds(more.trim_end_matches("-more")).height, height);
  }
}

#[test]
fn waiting_steering_can_be_changed_cancelled_and_taken_back() {
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, REVIEW, with_the_same());
  steer(&mut screen, KEEP);
  screen.wait(DOUBLE);
  screen.key("Up");
  has_in_the_box(&mut screen, REVIEW);
  screen.key("Up");
  has_in_the_box(&mut screen, KEEP);
  assert!(!screen.text("lines").contains(KEEP));
  screen.key("Esc");
  screen.awaits(UNREAD);
  screen.wait(DOUBLE);
  screen.click("unread-2-change");
  screen.awaits_id(BANNER);
  screen.wait(DOUBLE);
  screen.write(" More.");
  screen.key("Enter");
  screen.awaits(UNREAD);
  screen.awaits("More.");
  let held = stage.holds(is_take_out);
  screen.wait(DOUBLE);
  screen.click("unread-3-remove");
  screen.wait(PATIENCE);
  screen.awaits(ASKING);
  held.go();
  screen.until("removed", |screen| !screen.text("lines").contains(KEEP));
  waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
  changes(&mut screen, REVIEW);
  screen.key("Ctrl+Enter");
  screen.awaits(UNREAD);
  waits(&mut screen, &[]);
  screen.click(STOP);
  waits(&mut screen, &[(REVIEW, NOT_SENT)]);
  assert!(!screen.text("lines").contains(REVIEW));
}

#[test]
fn waiting_ctrl_enter_queues_for_another_agent_or_model() {
  let sonnet = With {
    model: Some("claude-sonnet-5-6".into()),
    ..with_the_same()
  };
  for recipient in [with(CODEX), sonnet] {
    let stage = working();
    let mut screen = opened(&stage);
    shown(&screen).chosen.set(Some(recipient));
    screen.write(REVIEW);
    screen.settle();
    assert!(!screen.shows(screen::STEERS));
    screen.key("Ctrl+Enter");
    waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
    assert!(!has_arrow(&mut screen, REVIEW));
  }
}

#[test]
fn waiting_ctrl_enter_steers_a_turn_that_began_without_a_model() {
  let by = Begun {
    model: None,
    effort: None,
    ..scene::claude()
  };
  let mut chat = scene::csv(Far::Delegated);
  chat.begins(&by);
  let stage = Stage::with(scene::world_with(chat));
  let lists = stage.holds_replies(|ask| matches!(ask, Ask::Models(_)));
  let mut screen = opened(&stage);
  let listed = screen.desk.known.models(CLAUDE);
  assert!(!matches!(listed.get_untracked(), Said::Is(_)));
  lists.go();
  screen.until("its models are known", |_| {
    matches!(listed.get_untracked(), Said::Is(_))
  });
  let shows = shown(&screen).goes_with().unwrap();
  assert_eq!(shows.model.as_deref(), Some("claude-opus-5-6"));
  // An account that begins with another model from now on changes nothing for this turn.
  stage.change(|world| {
    let mut accounts = world.settings.accounts.iter_mut();
    let own = accounts.find(|own| own.id == CLAUDE).unwrap();
    own.model = Some("claude-sonnet-5-6".into());
  });
  screen.until("the account has another model", |screen| {
    let settings = screen.desk.known.settings().get();
    settings.account(CLAUDE).unwrap().model.as_deref() == Some("claude-sonnet-5-6")
  });
  screen.write(KEEP);
  screen.awaits(screen::STEERS);
  screen.key("Ctrl+Enter");
  screen.awaits(UNREAD);
  let sent = stage.asked(|ask| match ask {
    Ask::Steer { with, .. } => Some(with.clone()),
    _ => None,
  });
  assert_eq!(sent, [with(CLAUDE).fixed()]);

  // What was taken out to be changed goes back into the same turn.
  screen.write(REVIEW);
  screen.key("Enter");
  waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
  assert!(has_arrow(&mut screen, REVIEW));
  let queued = row(&mut screen, REVIEW);
  screen.click(&format!("{queued}-change"));
  screen.awaits_id(BANNER);
  screen.awaits(screen::STEERS);
}

#[test]
fn waiting_steering_tips_explain_both_keys() {
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, REVIEW, with_the_same());
  steer(&mut screen, KEEP);
  screen.write(DRAFT);
  screen.awaits(screen::STEERS);
  screen.leave();
  screen.picture("queue-and-steer");
  screen.hover(SEND);
  screen.wait(SECOND);
  assert!(screen.shows("Enter: send when Claude Code is done"));
  let queued = row(&mut screen, REVIEW);
  screen.hover(&format!("{queued}-send"));
  screen.wait(SECOND);
  assert!(screen.shows("Steer: Claude Code gets it after this step"));
}

#[test]
fn waiting_steering_that_was_read_first_leaves_the_draft_alone() {
  for action in ["change", "remove"] {
    let stage = working();
    let mut screen = opened(&stage);
    steer(&mut screen, KEEP);
    screen.write(DRAFT);
    screen.wait(DOUBLE);
    let held = stage.holds(is_take_out);
    screen.click(&format!("unread-1-{action}"));
    screen.wait(PATIENCE);
    screen.awaits(ASKING);
    stage.chat(CSV, |chat| chat.takes_what_is_for_it());
    screen.until("read", |screen| !screen.shows(ASKING));
    held.go();
    stage.rests();
    screen.settle();
    assert_eq!(screen.value(TEXT), DRAFT);
    assert!(!screen.is_there(BANNER));
    assert_eq!(screen.text("lines").matches(KEEP).count(), 1);
    assert_eq!(got(&stage), [KEEP]);
  }
}

#[test]
fn waiting_ctrl_enter_belongs_to_the_card_even_with_a_draft() {
  for card in ["approval", "question", "proposed-plan"] {
    let stage = match card {
      "approval" => Stage::with(scene::world_with(scene::csv(Far::Asked))),
      _ => working(),
    };
    let mut screen = opened(&stage);
    screen.write(DRAFT);
    if card != "approval" {
      let question = match card {
        "question" => Question::Choices(vec![crate::questions::where_to()]),
        _ => Question::Plan(ProposedPlan {
          title: "Skip blank lines".into(),
          plan: "Move the reader first.".into(),
        }),
      };
      stage.chat(CSV, |chat| _ = chat.asks(who("Claude Code"), question));
    }
    screen.awaits_id(card);
    screen.settle();
    screen.wait(Duration::from_millis(500));
    if card == "question" {
      screen.click("question-choice-0");
      screen.click(TEXT);
    }
    assert_eq!(screen.focus().as_deref(), Some(TEXT));
    assert!(!screen.shows(screen::STEERS));
    screen.key("Ctrl+Enter");
    screen.until_gone(card);
    assert_eq!(screen.value(TEXT), DRAFT);
    waits(&mut screen, &[]);
    assert!(!screen.shows(UNREAD));
  }
}

const PUSH: &str = "Then push it.";

#[test]
fn waiting_ctrl_enter_asks_for_the_first_message_only_in_the_empty_box() {
  let stage = working();
  let mut screen = opened(&stage);
  let presses = || {
    let first = |ask: &Ask| matches!(ask, Ask::SendFirst { chat } if *chat == CSV).then_some(());
    stage.asked(first).len()
  };
  screen.click(TEXT);
  screen.key("Ctrl+Enter");
  screen.until("the runner is asked, whatever the window knows", |_| presses() == 1);
  sends(&mut screen, REVIEW, with(CODEX));
  for words in [KEEP, PUSH] {
    sends(&mut screen, words, with_the_same());
  }
  screen.write("  ");
  screen.settle();
  // The second press comes before the runner has answered the first one.
  let held = stage.holds(|ask| matches!(ask, Ask::SendFirst { .. }));
  for asked in [2, 3] {
    screen.wait(SECOND);
    screen.key("Ctrl+Enter");
    screen.until("the runner is asked", |_| presses() == asked);
  }
  held.go();
  waits(&mut screen, &[(REVIEW, AFTER_CLAUDE)]);
  assert_eq!(screen.value(TEXT), "  ");
  assert_eq!(screen.focus().as_deref(), Some(TEXT));

  screen.write(DRAFT);
  screen.key("Ctrl+Enter");
  screen.until("the draft steers", |screen| screen.text("lines").contains(DRAFT));
  changes(&mut screen, REVIEW);
  shown(&screen).in_box_untracked().text.set(String::new());
  screen.settle();
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(presses(), 3);
}

#[test]
fn waiting_ctrl_enter_says_why_the_first_message_could_not_go() {
  let stage = working();
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  stage.chat(CSV, |chat| chat.ends(Ended::Stopped));
  waits(&mut screen, &[(KEEP, NOT_SENT), (REVIEW, NOT_SENT)]);
  stage.refuses(|ask| matches!(ask, Ask::SendFirst { .. }), "The disk is full.");
  screen.click(TEXT);
  screen.key("Ctrl+Enter");
  screen.awaits("The disk is full.");
  waits(&mut screen, &[(KEEP, NOT_SENT), (REVIEW, NOT_SENT)]);
  stage.obeys();
  screen.wait(SECOND);
  screen.key("Ctrl+Enter");
  waits(&mut screen, &[(REVIEW, NOT_SENT)]);
  screen.until("the error goes with it", |screen| !screen.shows("The disk is full."));
}

#[test]
fn waiting_ctrl_enter_belongs_to_the_card_also_while_the_box_is_empty() {
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, KEEP, with_the_same());
  let arrow = format!("{}-send", row(&mut screen, KEEP));
  assert!(screen.label(&arrow).starts_with("Steer with the message, "));
  let plan = ProposedPlan {
    title: "Skip blank lines".into(),
    plan: "Move the reader first.".into(),
  };
  stage.chat(CSV, |chat| _ = chat.asks(who("Claude Code"), Question::Plan(plan)));
  screen.awaits_id("proposed-plan");
  screen.settle();
  screen.wait(Duration::from_millis(500));
  assert!(!screen.label(&arrow).contains(", "), "the key is not for the arrow now");
  screen.click(TEXT);
  screen.key("Ctrl+Enter");
  screen.until_gone("proposed-plan");
  assert!(
    stage
      .asked(|ask| matches!(ask, Ask::SendFirst { .. }).then_some(()))
      .is_empty()
  );
  waits(&mut screen, &[(KEEP, "")]);
}

#[test]
fn waiting_arrow_names_ctrl_enter_only_at_the_first_row_and_while_the_box_is_empty() {
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, REVIEW, with(CODEX));
  sends(&mut screen, KEEP, with_the_same());
  sends(&mut screen, PUSH, with_the_same());
  let arrows = [KEEP, PUSH].map(|words| format!("{}-send", row(&mut screen, words)));
  let named = |screen: &mut Screen<'_>| {
    screen.settle();
    arrows
      .each_ref()
      .map(|arrow| screen.label(arrow).starts_with("Steer with the message, "))
  };
  assert_eq!(named(&mut screen), [true, false]);
  screen.write(DRAFT);
  assert_eq!(named(&mut screen), [false, false]);
  screen.wait(DOUBLE);
  shown(&screen).draft.text.set(String::new());
  screen.settle();
  screen.hover(&arrows[0]);
  screen.wait(SECOND);
  let keys = if cfg!(target_os = "macos") {
    "⌘↩"
  } else {
    "Ctrl+Enter"
  };
  assert!(screen.shows(&format!("Steer, {keys}")));
  screen.picture("steer-with-the-key");
}

#[test]
fn waiting_message_that_was_taken_back_or_put_back_holds_up_nothing_any_more() {
  for how in ["removed", "taken back", "given up"] {
    let stage = working();
    let mut screen = opened(&stage);
    two_wait(&mut screen);
    let is_let_go = || {
      !stage
        .asked(|ask| matches!(ask, Ask::LetGo { .. }).then_some(()))
        .is_empty()
    };
    match how {
      "removed" => presses(&mut screen, KEEP, "remove"),
      _ => {
        changes(&mut screen, KEEP);
        assert!(!is_let_go(), "it is still in the box");
        match how {
          "taken back" => screen.click("message-does-not-send"),
          _ => screen.key("Escape"),
        }
      }
    }
    screen.settle();
    let comes_back = asked(&stage).contains(&"put back");
    assert!(is_let_go() || comes_back, "{how}");
    assert_eq!(comes_back, how == "given up");
  }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum GotIt {
  No,
  AndHeard,
  AndNotHeard,
}

fn is_put_back_changed(ask: &Ask) -> bool {
  matches!(ask, Ask::PutBackChanged { .. })
}

fn is_only_in_one_place(screen: &mut Screen<'_>, case: &str) {
  let is_said = screen.text("lines").contains(KEEP);
  let waits = rows(screen).iter().any(|(_, says)| says.contains(KEEP));
  assert!(!(is_said && waits), "it is in the chat and waits: {case}");
}

#[test]
fn waiting_message_is_never_in_the_chat_and_not_sent_wherever_the_connection_breaks_off() {
  for is_refused in [true, false] {
    for got_it in [GotIt::AndNotHeard, GotIt::AndHeard, GotIt::No] {
      for crashes in [false, true] {
        breaks_off_before_the_answer(is_refused, got_it, crashes);
      }
    }
  }
}

fn breaks_off_before_the_answer(is_refused: bool, got_it: GotIt, crashes: bool) {
  let case = format!("{is_refused} {got_it:?} {crashes}");
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, KEEP, with_the_same());
  screen.key("Up");
  has_in_the_box(&mut screen, KEEP);
  screen.write("Please. ");
  shown(&screen).chosen.set(Some(with(CODEX)));
  let (ask, answer) = (
    stage.holds(is_put_back_changed),
    stage.holds_replies(is_put_back_changed),
  );
  screen.key("Down");
  screen.settle();
  if is_refused {
    stage.change(|world| world.settings.accounts.retain(|account| account.id != CODEX));
  }
  let news = (got_it != GotIt::AndHeard).then(|| stage.holds_news());
  ask.go();
  stage.rests();
  if got_it != GotIt::No {
    stage.chat(CSV, |chat| chat.ends(Ended::Done));
  }
  if got_it == GotIt::AndHeard {
    screen.until("it is in the chat", |screen| screen.text("lines").contains(KEEP));
  }
  is_only_in_one_place(&mut screen, &case);

  stage.reach(Reach::Waits);
  if crashes {
    stage.crash();
  } else {
    stage.cut();
  }
  drop((answer, news));
  screen.until("the runner is gone", |screen| !screen.desk.known.is_there());
  is_only_in_one_place(&mut screen, &case);
  stage.reach(Reach::Works);
  screen.until("the runner is there again", |screen| {
    is_only_in_one_place(screen, &case);
    screen.desk.known.is_there()
  });
  screen.until("it was asked again", |screen| {
    is_only_in_one_place(screen, &case);
    stage.asked(|ask| is_put_back_changed(ask).then_some(())).len() == 2
  });
  stage.rests();
  is_only_in_one_place(&mut screen, &case);
  screen.settle();

  let changed = format!("Please. {KEEP}");
  let words = if is_refused { KEEP } else { &changed };
  let is_it = |text: &String| text.contains(KEEP);
  let said: Vec<_> = got(&stage).into_iter().filter(is_it).collect();
  if got_it == GotIt::No {
    let goes = if crashes { NOT_SENT } else { AFTER_CLAUDE };
    waits(&mut screen, &[(words, goes)]);
    assert!(said.is_empty(), "{case}");
  } else {
    waits(&mut screen, &[]);
    assert_eq!(said, [words], "{case}");
    assert!(shown(&screen).given_back.get_untracked().is_empty(), "{case}");
  }
  let in_box = if is_refused { &*changed } else { "" };
  assert_eq!(screen.value(TEXT), in_box, "{case}");
}

#[test]
fn waiting_message_that_another_window_takes_meanwhile_is_nowhere_twice_and_no_words_are_lost() {
  for is_refused in [true, false] {
    for how in ["puts it back", "sends it", "it is read"] {
      for is_late in [false, true] {
        another_window_takes_it(is_refused, how, is_late);
      }
    }
  }
}

fn another_window_takes_it(is_refused: bool, how: &str, is_late: bool) {
  let case = format!("{is_refused} {how} {is_late}");
  let stage = working();
  let mut screen = opened(&stage);
  sends(&mut screen, KEEP, with_the_same());
  let number = row(&mut screen, KEEP).trim_start_matches("waiting-").parse().unwrap();
  screen.key("Up");
  has_in_the_box(&mut screen, KEEP);
  screen.write("Please. ");
  shown(&screen).chosen.set(Some(with(CODEX)));
  let (ask, answer) = (
    stage.holds(is_put_back_changed),
    stage.holds_replies(is_put_back_changed),
  );
  screen.key("Down");
  screen.settle();
  if is_refused {
    stage.change(|world| world.settings.accounts.retain(|account| account.id != CODEX));
  }
  ask.go();
  stage.rests();
  stage.reach(Reach::Waits);
  stage.cut();
  drop(answer);
  screen.until("the runner is gone", |screen| !screen.desk.known.is_there());

  stage.chat(CSV, |chat| {
    let taken = chat.take_out(number).expect("it is back");
    match how {
      "puts it back" => chat.put_back(number, taken, scene::claude()),
      _ => chat.waits(taken, scene::claude(), Some(number), false),
    }
    if how == "it is read" {
      chat.ends(Ended::Done);
    }
  });
  let again = is_late.then(|| stage.holds(is_put_back_changed));
  stage.reach(Reach::Works);
  screen.until("it was asked again", |screen| {
    screen.desk.known.is_there() && stage.asked(|ask| is_put_back_changed(ask).then_some(())).len() == 2
  });
  if how == "it is read" {
    screen.until("it is in the chat", |screen| screen.text("lines").contains(KEEP));
    stage.rests();
    is_only_in_one_place(&mut screen, &case);
  }
  drop(again);
  stage.rests();
  screen.settle();

  let changed = format!("Please. {KEEP}");
  let words = if is_refused { KEEP } else { &changed };
  match how {
    "it is read" => waits(&mut screen, &[]),
    _ => waits(&mut screen, &[(words, AFTER_CLAUDE)]),
  }
  assert!(!screen.text("lines").contains(NOT_SENT), "{case}");
  let in_box = if is_refused { &*changed } else { "" };
  assert_eq!(screen.value(TEXT), in_box, "{case}");
}

#[test]
fn waiting_message_that_is_changed_hides_no_command_from_the_runner_in_the_draft_below_it() {
  let stage = working();
  stage.change(|world| {
    world.offered = vec![Offered {
      is_script: true,
      ..scene::skill("deploy", "", Whose::Project)
    }];
  });
  let mut screen = opened(&stage);
  two_wait(&mut screen);
  screen.write("/deploy it now");
  screen.settle();
  changes(&mut screen, KEEP);
  let project = shown(&screen).project.get_untracked().unwrap();
  let expected = [(format!("/unsent/{CSV}"), project, " it now".to_owned())];
  screen.until("it is remembered", |screen| {
    screen.wait(Duration::from_secs(1));
    let remembered = stage.asked(|ask| match ask {
      Ask::Remember { value, .. } => value["unsent"][CSV.to_string()].as_str().map(str::to_owned),
      _ => None,
    });
    remembered.last().is_some_and(|text| text.starts_with(KEEP))
  });
  assert_eq!(stage.asked(behind_commands).pop().unwrap(), expected);
}
