use std::time::Duration;

use simpleharness::chats::fork;
use simpleharness::known::OpenChat;
use simpleharness::place::Place;
use simpleharness_link::chat::{ChatId, What};
use simpleharness_link::messages::{Ask, Until};
use simpleharness_link::turn::Ended;
use simpleharness_ui::presses::DOUBLE;

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, ROUTES};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const TEXT: &str = "message-text";
const FIRST: &str = "The timetable import loses the last row of some CSV files. Find out why, fix it and add tests.";
const SECOND: &str = "Run the tests and review the change.";
const DRAFT: &str = "Also the night bus";
const NAME: &str = "Last CSV row missing";
const REST: Duration = Duration::from_secs(1);

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn number(stage: &Stage, is_it: impl Fn(&What) -> bool) -> u64 {
  stage.world(|world| {
    let entries = &world.chat(CSV).unwrap().entries;
    entries.iter().rfind(|entry| is_it(&entry.what)).unwrap().number
  })
}

fn under_message(stage: &Stage, text: &str) -> String {
  let number = number(stage, |what| matches!(what, What::Said(said) if said == text));
  format!("under-{number}-fork")
}

fn under_the_last_reply(stage: &Stage) -> String {
  let number = number(stage, |what| matches!(what, What::Begun(_)));
  format!("under-{number}-fork")
}

fn begun(stage: &Stage) -> Vec<(ChatId, Until)> {
  stage.asked(|ask| match ask {
    Ask::BeginFrom { chat, until } => Some((*chat, *until)),
    _ => None,
  })
}

fn is_begin(ask: &Ask) -> bool {
  matches!(ask, Ask::BeginFrom { .. })
}

#[track_caller]
fn awaits_another(screen: &mut Screen<'_>) -> ChatId {
  screen.until("another chat is shown", |screen| {
    let shown = shown(screen).number.get_untracked();
    shown.is_some_and(|shown| shown != CSV) && !screen.shows("The chat is being opened")
  });
  screen.settle();
  let number = shown(screen).number.get_untracked().unwrap();
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Chat(number));
  number
}

#[track_caller]
fn tabs_to(screen: &mut Screen<'_>, id: &str) {
  screen.click("lines");
  for _ in 0..200 {
    if screen.focus().as_deref() == Some(id) {
      return;
    }
    screen.key("Tab");
  }
  panic!("Tab does not reach `{id}`");
}

fn said(stage: &Stage, chat: ChatId) -> Vec<String> {
  stage.world(|world| {
    let entries = world.chat(chat).unwrap().entries.iter();
    let said = entries.filter_map(|entry| match &entry.what {
      What::Said(text) => Some(text.clone()),
      _ => None,
    });
    said.collect()
  })
}

#[test]
fn forks_under_a_reply_hold_all_up_to_there_with_an_empty_box() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.write(DRAFT);
  screen.click(&under_the_last_reply(&stage));
  let new = awaits_another(&mut screen);
  assert_eq!(begun(&stage).len(), 1);
  assert!(screen.shows("All three tests pass"));
  assert_eq!(screen.value(TEXT), "");
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  assert!(screen.label("title-bar-name").contains("Last CSV row missing 2"));
  let line = screen.ids("goes-on-").remove(0);
  assert_eq!(screen.label(&line), format!("Goes on from {NAME}"));

  screen.wait(DOUBLE);
  screen.write("Go on.");
  screen.key("Enter");
  screen.awaits_id("message-stop");
  assert_eq!(said(&stage, new), [FIRST, SECOND, "Go on."]);
  assert_eq!(said(&stage, CSV), [FIRST, SECOND]);

  screen.click(&format!("{line}-chat"));
  screen.settle();
  assert_eq!(shown(&screen).number.get_untracked(), Some(CSV));
  assert_eq!(screen.value(TEXT), DRAFT);
}

#[test]
fn forks_under_a_message_hold_all_before_it_and_have_it_in_the_box() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.write(DRAFT);
  screen.click(&under_message(&stage, SECOND));
  let new = awaits_another(&mut screen);
  assert_eq!(said(&stage, new), [FIRST]);
  assert!(!screen.shows("All three tests pass"));
  assert!(!screen.ids("goes-on-").is_empty());
  assert_eq!(screen.value(TEXT), SECOND);
  assert_eq!(screen.focus().as_deref(), Some(TEXT));
  assert!(!screen.is_there("message-editing"));
  screen.wait(DOUBLE);
  screen.write(" All.");
  screen.key("Enter");
  screen.awaits_id("message-stop");
  assert_eq!(said(&stage, new), [FIRST, &format!("{SECOND} All.")]);
  assert_eq!(said(&stage, CSV), [FIRST, SECOND]);
}

#[test]
fn forks_under_the_first_message_have_only_the_box_filled() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.click(&under_message(&stage, FIRST));
  let new = awaits_another(&mut screen);
  assert_eq!(said(&stage, new), [""; 0]);
  assert_eq!((screen.ids("goes-on-"), screen.ids("reply-")), (vec![], vec![]));
  assert_eq!(screen.value(TEXT), FIRST);
  screen.wait(DOUBLE);
  screen.key("Enter");
  screen.awaits_id("message-stop");
  assert_eq!(said(&stage, new), [FIRST]);
}

#[test]
fn forks_bring_the_pictures_of_the_message_and_count_those_that_are_gone() {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, NAME, 0);
  chat.said_with(SECOND, &[scene::picture(), scene::photo()]);
  chat.begins(&scene::codex());
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  let gone = chat.pictures.keys().next().unwrap().clone();
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = opened(&stage);
  let pictures = |screen: &Screen<'_>| shown(screen).draft.pictures.get_untracked().len();
  screen.click(&under_message(&stage, SECOND));
  awaits_another(&mut screen);
  assert_eq!(pictures(&screen), 2);
  assert!(!screen.shows("no longer kept"));

  stage.chat(CSV, |chat| _ = chat.pictures.remove(&gone));
  screen.open(CSV);
  screen.settle();
  screen.wait(DOUBLE);
  screen.click(&under_message(&stage, SECOND));
  awaits_another(&mut screen);
  assert_eq!(pictures(&screen), 1);
  screen.awaits("1 picture of this message was left out, because it is no longer kept.");
}

#[test]
fn forks_that_are_pressed_twice_make_one_chat() {
  for at_once in [false, true] {
    let stage = Stage::drawn();
    let mut screen = opened(&stage);
    let fork = under_the_last_reply(&stage);
    let held = at_once.then(|| stage.holds(is_begin));
    screen.click(&fork);
    if at_once {
      screen.click(&fork);
      screen.wait(DOUBLE);
      screen.click(&fork);
    }
    drop(held);
    awaits_another(&mut screen);
    if !at_once {
      assert!(screen.is_there(&fork), "the same button stands in the new chat");
      screen.click(&fork);
      screen.settle();
    }
    assert_eq!(begun(&stage).len(), 1);
    screen.wait(DOUBLE);
    let before = shown(&screen).number.get_untracked();
    screen.click(&fork);
    screen.until("a third one is shown", |screen| {
      shown(screen).number.get_untracked() != before
    });
    assert_eq!(begun(&stage).len(), 2, "it was meant so");
  }
}

#[test]
fn forks_that_are_pressed_again_while_the_new_chat_comes_make_one() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  let old = shown(&screen);
  let held = stage.holds(is_begin);
  screen.click(&under_the_last_reply(&stage));
  held.go();
  stage.settle();
  assert_ne!(screen.desk.places.now().get_untracked(), Place::Chat(CSV));
  // Before lurq hands on a press it builds what has changed, so only one that is on its way already finds the old button, and
  // no click of a test comes at that moment.
  let reply = number(&stage, |what| matches!(what, What::Begun(_)));
  fork::forks(&screen.desk, &old, Until::ThroughReply(reply));
  awaits_another(&mut screen);
  assert_eq!(begun(&stage).len(), 1);
}

#[test]
fn forks_by_keyboard_and_a_second_enter_sends_nothing() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  let fork = under_message(&stage, SECOND);
  tabs_to(&mut screen, &fork);
  screen.key("Enter");
  let new = awaits_another(&mut screen);
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.value(TEXT), SECOND);
  assert_eq!(said(&stage, new), [FIRST]);
  assert_eq!(begun(&stage).len(), 1);
}

#[test]
fn forks_that_are_refused_say_why_in_the_chat() {
  let stage = Stage::drawn();
  stage.refuses(is_begin, "The disk is full.");
  let mut screen = opened(&stage);
  screen.write(DRAFT);
  let fork = under_the_last_reply(&stage);
  screen.click(&fork);
  screen.awaits("The disk is full.");
  screen.settle();
  assert!(screen.is_there("refused-close"));
  assert_eq!(shown(&screen).number.get_untracked(), Some(CSV));
  assert_eq!(screen.value(TEXT), DRAFT);
  stage.obeys();
  screen.click(&fork);
  awaits_another(&mut screen);
  screen.open(CSV);
  screen.settle();
  assert!(!screen.is_there("refused-close"));
}

#[test]
fn forks_work_while_an_agent_works_for_all_before_its_turn() {
  let stage = Stage::with(scene::world_with(scene::csv(Far::Asked)));
  let mut screen = opened(&stage);
  assert!(screen.is_there("message-stop"));
  screen.click(&under_message(&stage, SECOND));
  let new = awaits_another(&mut screen);
  assert_eq!(said(&stage, new), [FIRST]);
  assert_eq!(screen.value(TEXT), SECOND);
  assert!(screen.is_there("message-send"), "nobody works in the new one");
}

#[test]
fn forks_lead_nobody_away_who_is_elsewhere_by_then() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  let held = stage.holds(is_begin);
  screen.click(&under_message(&stage, SECOND));
  screen.settle();
  screen.open(ROUTES);
  screen.write(DRAFT);
  let known = screen.desk.known.chats().clone();
  let many = known.get_untracked().len();
  held.go();
  screen.until("it is in the list", |_| known.get_untracked().len() > many);
  screen.settle();
  assert_eq!(shown(&screen).number.get_untracked(), Some(ROUTES));
  assert_eq!(screen.value(TEXT), DRAFT);

  let new = known.get_untracked()[0].chat.id;
  stage.block_on(screen.desk.known.leave());
  drop(screen);
  let mut screen = Screen::on(&stage);
  screen.open(new);
  screen.settle();
  assert_eq!(screen.value(TEXT), SECOND, "it outlives the window");
}

#[test]
fn forks_are_in_the_list_while_another_chat_still_begins() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.awaits_id(TEXT);
  let held = stage.holds_replies(|ask| matches!(ask, Ask::Begin { .. }));
  screen.write("Read the winter timetable");
  screen.key("Enter");
  screen.awaits_id("message-take-back");
  screen.open(CSV);
  screen.settle();
  screen.click(&under_the_last_reply(&stage));
  let new = awaits_another(&mut screen);
  assert!(screen.is_there(&format!("chat-{new}")));
  assert!(screen.label("title-bar-name").contains("Last CSV row missing 2"));
  held.go();
  screen.settle();
  assert!(screen.is_there(&format!("chat-{new}")));
}

#[test]
fn forks_name_the_chat_as_it_is_called_now_and_without_a_link_once_it_is_gone() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  screen.click(&under_the_last_reply(&stage));
  awaits_another(&mut screen);
  let line = screen.ids("goes-on-").remove(0);
  let link = format!("{line}-chat");
  stage.chat(CSV, |chat| "Rows at the end".clone_into(&mut chat.listed.title));
  screen.until("it has the new name", |screen| {
    screen.label(&line) == "Goes on from Rows at the end"
  });
  let rendered = screen.renders(|screen| {
    stage.chat(ROUTES, |chat| chat.said("Something else"));
    screen.settle();
  });
  assert_eq!(rendered.get("GoesOn"), None, "{rendered:?}");

  tabs_to(&mut screen, &link);
  screen.key("Enter");
  screen.settle();
  assert_eq!(shown(&screen).number.get_untracked(), Some(CSV));
  screen.desk.places.back();
  screen.settle();

  stage.change(|world| world.chats.retain(|chat| chat.listed.id != CSV));
  screen.until("it is no link", |screen| !screen.is_there(&link));
  assert_eq!(
    screen.label(&line),
    format!("Goes on from {NAME}"),
    "as it was called then"
  );
}

#[test]
fn forks_have_their_pictures() {
  let stage = Stage::drawn();
  let mut screen = opened(&stage);
  let first = number(
    &stage,
    |what| matches!(what, What::Begun(by) if by.agent == "Claude Code"),
  );
  screen.click(&format!("under-{first}-fork"));
  awaits_another(&mut screen);
  screen.leave();
  screen.wait(REST);
  screen.picture("forks");
}
