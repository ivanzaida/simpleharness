use std::time::Duration;

use simpleharness::place::{Page, Place};
use simpleharness_link::chat::{ChatId, Suggestion, SuggestionStage as Is};
use simpleharness_link::messages::Ask;
use simpleharness_link::settings::Change;

use crate::support::scene::{CSV, HEIC};
use crate::support::screen::{Screen, light};
use crate::support::stage::Stage;

const TEXT: &str = "message-text";
const TAKES: &str = "message-takes-suggestion";
const WORDS: &str = "Commit this and push";
const REPLY: u64 = 7;

fn is(stage: &Stage, chat: ChatId, is: Is) {
  let suggestion = Suggestion {
    reply: REPLY,
    stage: is,
  };
  stage.chat(chat, |chat| chat.suggestion = Some(suggestion));
}

fn asked(stage: &Stage) -> Vec<(ChatId, u64)> {
  stage.asked(|ask| match ask {
    Ask::Suggest { chat, reply } => Some((*chat, *reply)),
    _ => None,
  })
}

fn stopped(stage: &Stage) -> usize {
  stage
    .asked(|ask| matches!(ask, Ask::StopSuggesting(_)).then_some(()))
    .len()
}

fn passes(stage: &Stage, screen: &mut Screen, half_seconds: u32) {
  for _ in 0..half_seconds {
    stage.wait(Duration::from_millis(500));
    screen.settle();
  }
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen
}

#[test]
fn suggestion_is_asked_for_once_after_five_seconds_without_a_letter() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  is(&stage, CSV, Is::Wanted);
  screen.settle();
  passes(&stage, &mut screen, 8);
  assert_eq!(asked(&stage), []);
  screen.click(TEXT);
  screen.write("N");
  screen.settle();
  passes(&stage, &mut screen, 14);
  assert_eq!(asked(&stage), [], "something is written");
  screen.key("Backspace");
  screen.settle();
  passes(&stage, &mut screen, 8);
  assert_eq!(asked(&stage), [], "it begins anew");
  passes(&stage, &mut screen, 4);
  assert_eq!(asked(&stage), [(CSV, REPLY)]);
  passes(&stage, &mut screen, 20);
  assert_eq!(asked(&stage), [(CSV, REPLY)]);
}

#[test]
fn suggestion_waits_until_the_person_is_back_at_the_chat() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  is(&stage, CSV, Is::Wanted);
  screen.settle();
  passes(&stage, &mut screen, 6);
  screen.open(HEIC);
  screen.settle();
  passes(&stage, &mut screen, 14);
  assert_eq!(asked(&stage), []);
  screen.open(CSV);
  screen.settle();
  passes(&stage, &mut screen, 6);
  stage.is_in_front(false);
  passes(&stage, &mut screen, 14);
  assert_eq!(asked(&stage), [], "another program is in front");
  stage.is_in_front(true);
  passes(&stage, &mut screen, 8);
  assert_eq!(asked(&stage), []);
  passes(&stage, &mut screen, 6);
  assert_eq!(asked(&stage), [(CSV, REPLY)]);
}

#[test]
fn suggestion_on_its_way_is_stopped_by_the_first_letter() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  is(&stage, CSV, Is::OnItsWay);
  screen.settle();
  assert_eq!(stopped(&stage), 0);
  screen.click(TEXT);
  screen.write("No");
  screen.until("it is stopped", |_| stopped(&stage) > 0);
  assert_eq!(stopped(&stage), 1);
}

#[test]
fn suggestion_of_another_window_is_not_stopped_by_a_draft_that_lay_there() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.click(TEXT);
  screen.write("Half of it");
  screen.settle();
  is(&stage, CSV, Is::Wanted);
  screen.settle();
  is(&stage, CSV, Is::OnItsWay);
  passes(&stage, &mut screen, 4);
  assert_eq!(stopped(&stage), 0);
}

#[test]
fn suggestion_is_taken_with_tab_and_shown_again_in_an_emptied_box() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  is(&stage, CSV, Is::Words(WORDS.to_owned()));
  screen.awaits(WORDS);
  assert!(screen.is_there(TAKES) && !screen.shows("Ask for a follow-up"));
  screen.picture("message-suggested-in-a-chat");
  screen.open(HEIC);
  screen.settle();
  assert!(!screen.shows(WORDS));
  screen.open(CSV);
  screen.awaits(WORDS);
  screen.click(TEXT);
  screen.key("Tab");
  screen.settle();
  assert_eq!(screen.value(TEXT), WORDS);
  assert!(!screen.is_there(TAKES));
  screen.key("Ctrl+Z");
  screen.settle();
  assert_eq!(screen.value(TEXT), "");
  assert!(screen.is_there(TAKES));
  let said = |stage: &Stage| stage.asked(|ask| matches!(ask, Ask::Say { .. }).then_some(())).len();
  screen.key("Enter");
  screen.settle();
  assert_eq!(said(&stage), 0);
}

#[test]
fn suggestion_is_shown_in_light_too() {
  let stage = Stage::drawn();
  let mut screen = opened(light(&stage));
  is(&stage, CSV, Is::Words(WORDS.to_owned()));
  screen.awaits(WORDS);
  assert!(screen.is_light());
  screen.picture("message-suggested-in-a-chat-light");
}

fn is_on(screen: &mut Screen) -> bool {
  screen.said("suggest-next", "a11y_checked").as_deref() == Some("true")
}

#[test]
fn suggestions_end_with_the_switch() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  is(&stage, CSV, Is::Words(WORDS.to_owned()));
  screen.awaits(WORDS);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.awaits("Suggest my next message");
  assert!(is_on(&mut screen));
  screen.picture("settings-general-suggests");
  screen.click("suggest-next");
  screen.settle();
  assert!(!is_on(&mut screen));
  assert!(!stage.world(|world| world.settings.general.suggest_next));
  screen.open(CSV);
  screen.settle();
  assert!(!screen.shows(WORDS) && !screen.is_there(TAKES));
  is(&stage, CSV, Is::Wanted);
  screen.settle();
  passes(&stage, &mut screen, 14);
  assert_eq!(asked(&stage), []);

  let why = "The settings cannot be saved: the disk is full.";
  stage.refuses(|ask| matches!(ask, Ask::Change(Change::SuggestNext(_))), why);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.awaits_id("suggest-next");
  screen.click("suggest-next");
  screen.awaits(why);
  assert!(!is_on(&mut screen));
}
