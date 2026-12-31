use simpleharness_ui::motion::{FOLDS, OPENS, TAKES_A_PLACE};

use super::*;

const SECOND: Duration = Duration::from_secs(1);
const LINE: f32 = 32.0;
const FIRST: ChatId = 1000;
const SECOND_ONE: ChatId = 1001;
const THIRD: ChatId = 1002;
const FOURTH: ChatId = 1003;

fn few(chats: ChatId) -> Stage {
  let mut world = scene::world();
  world.chats = many(FERRY_TIMES, chats).collect();
  world.settings.projects.retain(|own| own.folder != NOTES_SITE);
  world.seen.as_mut().unwrap().all_before = now();
  Stage::with(world)
}

fn held(stage: &Stage) -> Screen<'_> {
  let mut screen = alone(stage);
  screen.hold_still();
  screen
}

fn begins(screen: &mut Screen) {
  screen.settle();
  screen.after(Duration::ZERO);
}

fn writes(stage: &Stage, screen: &mut Screen, id: ChatId) {
  stage.wait(SECOND);
  stage.chat(id, |chat| chat.said("Go on."));
  begins(screen);
}

fn place(screen: &mut Screen, id: ChatId) -> f32 {
  let heading = screen.bounds(&project(FERRY_TIMES));
  (screen.bounds(&chat(id)).y - heading.y - heading.height) / LINE
}

fn places(screen: &mut Screen, ids: [ChatId; 4]) -> [f32; 4] {
  ids.map(|id| place(screen, id))
}

fn below(screen: &mut Screen) -> f32 {
  let heading = screen.bounds(&project(FERRY_TIMES));
  screen.bounds(&project(PHOTO_SORTER)).y - heading.y - heading.height
}

#[track_caller]
fn is_between(now: f32, from: f32, to: f32) {
  let (least, most) = (from.min(to), from.max(to));
  assert!(now > least && now < most, "{now} is not between {from} and {to}");
}

#[track_caller]
fn rests(screen: &mut Screen) {
  screen.draws_in(SECOND);
  assert_eq!(screen.draws_in(SECOND), 0);
}

const ALL: [ChatId; 4] = [FIRST, SECOND_ONE, THIRD, FOURTH];

#[test]
fn sidebar_keeps_its_order_whatever_agents_do_and_changes_it_for_the_person() {
  let stage = few(4);
  let mut screen = alone(&stage);
  assert_eq!(places(&mut screen, ALL), [0.0, 1.0, 2.0, 3.0]);
  assert!(says(&screen, &chat(THIRD)).ends_with("1d"));
  stage.wait(SECOND);
  stage.chat(THIRD, |chat| {
    chat.begins(&codex());
    chat.text("It is done.");
    chat.ends(Ended::Done);
  });
  screen.settle();
  assert_eq!(places(&mut screen, ALL), [0.0, 1.0, 2.0, 3.0]);
  stage.wait(SECOND);
  stage.chat(THIRD, |chat| {
    chat.said("Go on.");
    chat.ends(Ended::Stopped);
  });
  screen.settle();
  assert_eq!(places(&mut screen, ALL), [1.0, 2.0, 0.0, 3.0]);
}

#[test]
fn sidebar_says_how_long_ago_an_agent_was_at_work_in_a_chat_that_keeps_its_place() {
  let stage = few(4);
  let mut screen = alone(&stage);
  stage.chat(FOURTH, |chat| {
    chat.begins(&codex());
    chat.ends(Ended::Stopped);
  });
  screen.settle();
  assert!(says(&screen, &chat(FOURTH)).ends_with("now"));
  assert_eq!(places(&mut screen, ALL), [0.0, 1.0, 2.0, 3.0]);
}

#[test]
fn sidebar_moves_a_chat_to_its_place_and_turns_it_round_where_it_is() {
  let stage = few(4);
  let mut screen = held(&stage);
  writes(&stage, &mut screen, FOURTH);
  assert_eq!(places(&mut screen, ALL), [0.0, 1.0, 2.0, 3.0], "it only begins");
  screen.after(TAKES_A_PLACE / 2);
  let half = places(&mut screen, ALL);
  is_between(half[3], 3.0, 0.0);
  is_between(half[0], 0.0, 1.0);

  writes(&stage, &mut screen, THIRD);
  assert_eq!(places(&mut screen, ALL), half, "from where they are");
  screen.after(TAKES_A_PLACE / 2);
  is_between(place(&mut screen, THIRD), half[2], 0.0);
  screen.after(TAKES_A_PLACE / 2);
  assert_eq!(places(&mut screen, ALL), [2.0, 3.0, 0.0, 1.0]);
  rests(&mut screen);
}

#[test]
fn sidebar_changes_no_place_under_the_pointer() {
  let stage = few(4);
  let mut screen = held(&stage);
  screen.hover(&chat(SECOND_ONE));
  for id in [FOURTH, THIRD] {
    writes(&stage, &mut screen, id);
    screen.rest();
    assert_eq!(places(&mut screen, ALL), [0.0, 1.0, 2.0, 3.0]);
  }
  stage.change(|world| world.chats.push(done(1, FERRY_TIMES, "A new one", 0)));
  screen.settle();
  screen.rest();
  let with_a_new_one = places(&mut screen, ALL);
  assert!(with_a_new_one.is_sorted(), "{with_a_new_one:?}");
  screen.leave();
  begins(&mut screen);
  assert_eq!(places(&mut screen, ALL), with_a_new_one, "it only begins");
  screen.after(TAKES_A_PLACE);
  let [first, second, third, fourth] = places(&mut screen, ALL);
  assert!(third < fourth && fourth < first && first < second);
  rests(&mut screen);
}

#[test]
fn sidebar_opens_room_for_a_new_chat_and_folds_that_of_one_that_is_gone() {
  let stage = few(4);
  let mut screen = held(&stage);
  let new = 1;
  stage.wait(SECOND);
  stage.change(|world| world.chats.push(done(new, FERRY_TIMES, "A new one", 0)));
  begins(&mut screen);
  assert_eq!(place(&mut screen, FIRST), 0.0, "it only begins");
  screen.after(OPENS / 2);
  let half = place(&mut screen, FIRST);
  is_between(half, 0.0, 1.0);
  is_between(below(&mut screen), 4.0 * LINE, 5.0 * LINE);

  let goes = |world: &mut World| world.chats.retain(|chat| chat.listed.id != new);
  stage.change(goes);
  begins(&mut screen);
  assert_eq!(place(&mut screen, FIRST), half, "from where it is");
  screen.after(FOLDS / 2);
  is_between(place(&mut screen, FIRST), 0.0, half);
  screen.after(FOLDS / 2);
  assert_eq!(places(&mut screen, ALL), [0.0, 1.0, 2.0, 3.0]);

  stage.change(|world| world.chats.retain(|chat| chat.listed.id != SECOND_ONE));
  begins(&mut screen);
  screen.after(FOLDS / 2);
  is_between(place(&mut screen, THIRD), 2.0, 1.0);
  screen.after(FOLDS / 2);
  assert_eq!([FIRST, THIRD, FOURTH].map(|id| place(&mut screen, id)), [0.0, 1.0, 2.0]);
  assert_eq!(below(&mut screen), 3.0 * LINE);
  rests(&mut screen);
}

#[test]
fn sidebar_opens_and_folds_what_a_project_shows() {
  let stage = few(14);
  let mut screen = held(&stage);
  let (more, less) = (
    format!("{}-show-more", project(FERRY_TIMES)),
    format!("{}-show-less", project(FERRY_TIMES)),
  );
  let (ten, all) = (11.0 * LINE, 15.0 * LINE);
  assert_eq!(below(&mut screen), ten);
  screen.click(&more);
  begins(&mut screen);
  screen.after(OPENS / 2);
  let half = below(&mut screen);
  is_between(half, ten, all);
  screen.click(&less);
  begins(&mut screen);
  assert_eq!(below(&mut screen), half, "from where it is");
  screen.after(FOLDS / 2);
  is_between(below(&mut screen), ten, half);
  screen.after(FOLDS / 2);
  screen.after(Duration::ZERO);
  assert_eq!(below(&mut screen), ten);
  assert!(!screen.is_there(&chat(FIRST + 13)));

  screen.click(&more);
  begins(&mut screen);
  screen.after(OPENS);
  screen.after(Duration::ZERO);
  assert_eq!(below(&mut screen), all);
  rests(&mut screen);
}

#[test]
fn sidebar_opens_and_folds_a_project() {
  let stage = few(4);
  let mut screen = held(&stage);
  let heading = project(FERRY_TIMES);
  let whole = 4.0 * LINE;
  screen.click(&heading);
  begins(&mut screen);
  assert_eq!(below(&mut screen), whole, "it only begins");
  screen.after(FOLDS / 2);
  let half = below(&mut screen);
  is_between(half, 0.0, whole);
  screen.press_without_a_pointer(&heading);
  begins(&mut screen);
  assert_eq!(below(&mut screen), half, "from where it is");
  screen.after(OPENS);
  assert_eq!(below(&mut screen), whole);
  screen.press_without_a_pointer(&heading);
  begins(&mut screen);
  screen.after(FOLDS);
  assert_eq!(below(&mut screen), 0.0);
  rests(&mut screen);
}

#[test]
fn sidebar_moves_nothing_with_less_motion() {
  let stage = few(14);
  let mut screen = held(&stage);
  screen.reduce_motion();
  writes(&stage, &mut screen, FOURTH);
  assert_eq!(places(&mut screen, ALL), [1.0, 2.0, 3.0, 0.0]);
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != FIRST));
  begins(&mut screen);
  assert_eq!([SECOND_ONE, THIRD].map(|id| place(&mut screen, id)), [1.0, 2.0]);
  let folder = project(FERRY_TIMES);
  screen.click(&format!("{folder}-show-more"));
  begins(&mut screen);
  assert_eq!(below(&mut screen), 14.0 * LINE);
  screen.click(&format!("{folder}-show-less"));
  begins(&mut screen);
  assert_eq!(below(&mut screen), 11.0 * LINE);
  screen.press_without_a_pointer(&folder);
  begins(&mut screen);
  assert_eq!(below(&mut screen), 0.0);
  rests(&mut screen);
}
