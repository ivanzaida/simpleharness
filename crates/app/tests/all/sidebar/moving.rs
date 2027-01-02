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
  let new = 1;
  stage.change(|world| world.chats.push(done(new, FERRY_TIMES, "A new one", 0)));
  screen.settle();
  screen.rest();
  assert_eq!(places(&mut screen, ALL), [0.0, 1.0, 2.0, 3.0]);
  assert!(!screen.is_there(&chat(new)));
  screen.leave();
  begins(&mut screen);
  assert_eq!(places(&mut screen, ALL), [0.0, 1.0, 2.0, 3.0], "it only begins");
  screen.after(TAKES_A_PLACE);
  assert_eq!(places(&mut screen, ALL), [3.0, 4.0, 0.0, 1.0]);
  assert_eq!(place(&mut screen, new), 2.0);
  rests(&mut screen);
}

#[test]
fn sidebar_moves_nothing_under_the_pointer_by_what_happens_in_a_project_above() {
  let mut world = scene::world();
  world.chats = many(FERRY_TIMES, 12).collect();
  world.chats.push(done(HEIC, PHOTO_SORTER, "Below", DAY));
  let stage = Stage::with(world);
  let mut screen = held(&stage);
  screen.open(FIRST + 9);
  screen.settle();
  screen.rest();
  screen.hover(&chat(HEIC));
  let before = screen.bounds(&chat(HEIC));
  writes(&stage, &mut screen, FIRST + 11);
  stage.change(|world| world.chats.push(done(1, FERRY_TIMES, "A new one", 0)));
  screen.settle();
  screen.rest();
  assert_eq!(screen.bounds(&chat(HEIC)), before);
  screen.open(1);
  screen.settle();
  screen.rest();
  assert_eq!(place(&mut screen, 1), 0.0, "the person has asked for it");
}

fn half_scrolled(stage: &Stage, down: f32) -> Screen<'_> {
  let mut screen = held(stage);
  screen.click(&format!("{}-show-more", project(PHOTO_SORTER)));
  screen.settle();
  screen.rest();
  screen.scroll("sidebar", -10_000.0);
  screen.scroll("sidebar", down);
  screen.leave();
  screen.rest();
  screen
}

fn ferry_times_above_many() -> World {
  let mut world = scene::world();
  world.chats = many(FERRY_TIMES, 12).collect();
  let below = |number| done(2000 + number, PHOTO_SORTER, "Below", DAY + number * MINUTE);
  world.chats.extend((0..60).map(below));
  world.seen.as_mut().unwrap().all_before = now();
  world
}

#[test]
fn sidebar_glides_in_sight_as_a_chat_comes_above_the_view() {
  let stage = Stage::with(ferry_times_above_many());
  let mut screen = half_scrolled(&stage, 6.0 * LINE);
  let seen = [6, 7, 8].map(|place| chat(FIRST + place));
  let places = |screen: &mut Screen| {
    let rows = seen.each_ref().map(|id| screen.bounds(id).y);
    (rows, screen.bounds(&project(PHOTO_SORTER)).y)
  };
  let (rows, below) = places(&mut screen);
  assert!(screen.bounds(&chat(FIRST)).y < screen.bounds("sidebar-add").y);
  writes(&stage, &mut screen, FIRST + 11);
  assert_eq!(places(&mut screen), (rows, below), "it only begins");
  screen.after(OPENS / 2);
  let (half, _) = places(&mut screen);
  is_between(half[0], rows[0], rows[0] + LINE);
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != FIRST + 11));
  begins(&mut screen);
  assert_eq!(places(&mut screen).0, half, "from where they are");
  screen.rest();
  assert_eq!(places(&mut screen), (rows, below));
  rests(&mut screen);
}

#[test]
fn sidebar_glides_in_sight_as_a_chat_far_above_the_view_goes_or_comes() {
  let stage = Stage::with(ferry_times_above_many());
  let mut screen = half_scrolled(&stage, 45.0 * LINE);
  assert!(!screen.is_there(&chat(2003)) && !screen.is_there(&chat(2010)));
  let seen = chat(2045);
  let before = screen.bounds(&seen).y;
  stage.change(|world| world.chats.retain(|chat| chat.listed.id != 2010));
  begins(&mut screen);
  assert_eq!(screen.bounds(&seen).y, before, "it only begins");
  screen.after(FOLDS / 2);
  is_between(screen.bounds(&seen).y, before, before - LINE);
  screen.rest();
  assert_eq!(screen.bounds(&seen).y, before - LINE);
  let new = done(1, PHOTO_SORTER, "A new one", DAY + 3 * MINUTE + 1);
  stage.change(|world| world.chats.push(new));
  begins(&mut screen);
  assert_eq!(screen.bounds(&seen).y, before - LINE, "it only begins");
  screen.after(OPENS / 2);
  is_between(screen.bounds(&seen).y, before - LINE, before);
  screen.rest();
  assert_eq!(screen.bounds(&seen).y, before);
}

#[test]
fn sidebar_moves_a_chat_over_a_new_one_from_where_it_is() {
  let stage = few(4);
  let mut screen = held(&stage);
  stage.wait(SECOND);
  stage.change(|world| world.chats.push(done(1, FERRY_TIMES, "A new one", 0)));
  begins(&mut screen);
  screen.after(OPENS / 2);
  let half = places(&mut screen, ALL);
  writes(&stage, &mut screen, FOURTH);
  let now = places(&mut screen, ALL);
  assert!((now[3] - half[3]).abs() < 0.05, "{half:?} and then {now:?}");
  screen.rest();
  assert_eq!(places(&mut screen, ALL), [2.0, 3.0, 4.0, 0.0]);
}

#[test]
fn sidebar_draws_no_frame_for_what_moves_out_of_sight() {
  let mut world = scene::world();
  world.chats = many(PHOTO_SORTER, 60).collect();
  world.chats.push(done(1, FERRY_TIMES, "Above", 0));
  let below = (0..5).map(|number| done(10 + number, NOTES_SITE, "Below", DAY + number * MINUTE));
  world.chats.extend(below);
  world.seen.as_mut().unwrap().all_before = now();
  let stage = Stage::with(world);
  let mut screen = held(&stage);
  screen.click(&format!("{}-show-more", project(PHOTO_SORTER)));
  screen.settle();
  screen.leave();
  screen.rest();
  screen.scroll("sidebar", -10_000.0);
  screen.leave();
  rests(&mut screen);
  assert!(screen.bounds(&chat(10)).y > screen.bounds("sidebar").height);
  stage.wait(SECOND);
  stage.chat(14, |chat| chat.said("Go on."));
  screen.settle();
  let heading = screen.bounds(&project(NOTES_SITE));
  assert_eq!(
    screen.bounds(&chat(14)).y,
    heading.y + heading.height,
    "it is there at once"
  );
  assert!(screen.draws_in(SECOND) <= 1);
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
  let (stays, changes) = (chat(FIRST + 9), chat(FIRST + 10));
  let seen = screen.seen(&changes);
  is_between(seen, 0.0, screen.seen(&stays));
  screen.click(&less);
  begins(&mut screen);
  assert!((screen.seen(&changes) - seen).abs() < 0.05, "from as bright as it is");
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
  assert_eq!(screen.seen(&changes), screen.seen(&stays));

  let begun = page(&screen);
  screen.click(&less);
  begins(&mut screen);
  screen.after(FOLDS / 4);
  is_between(screen.seen(&changes), 0.0, screen.seen(&stays));
  screen.click(&changes);
  assert_eq!(page(&screen), begun, "what goes takes no press");
}

#[test]
fn sidebar_moves_what_is_below_a_project_with_both_links_from_where_it_is() {
  let stage = few(111);
  let mut screen = held(&stage);
  let link = |name: &str| format!("{}-show-{name}", project(FERRY_TIMES));
  for (press, whole) in [("more", 112.0), ("less", 11.0), ("more", 112.0), ("more", 112.0)] {
    screen.scroll("sidebar", 10_000.0);
    let before = below(&mut screen);
    screen.click(&link(press));
    begins(&mut screen);
    let from = below(&mut screen);
    let is_out_of_view = screen.bounds(&project(PHOTO_SORTER)).y > 900.0;
    assert!(from == before || is_out_of_view, "{press}: {before}, {from}");
    screen.rest();
    assert_eq!(below(&mut screen), whole * LINE, "{press}");
  }
}

#[test]
fn sidebar_folds_another_project_quietly_while_the_open_chat_is_folded_away() {
  let stage = few(4);
  let mut screen = Screen::on(&stage);
  screen.settle();
  stage.change(|world| world.chats.push(done(HEIC, PHOTO_SORTER, "Below", DAY)));
  screen.settle();
  screen.open(HEIC);
  screen.settle();
  screen.click(&project(PHOTO_SORTER));
  screen.settle();
  stage.block_on(screen.desk.known.leave());
  drop(screen);

  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.hold_still();
  assert_eq!(page(&screen), Place::Chat(HEIC));
  assert!(!screen.is_there(&chat(HEIC)));
  screen.click(&project(FERRY_TIMES));
  begins(&mut screen);
  screen.after(FOLDS / 2);
  is_between(below(&mut screen), 0.0, 4.0 * LINE);
  screen.rest();
  screen.click(&project(PHOTO_SORTER));
  begins(&mut screen);
  screen.after(OPENS / 2);
  let half = screen.seen(&chat(HEIC));
  screen.rest();
  is_between(half, 0.0, screen.seen(&chat(HEIC)));
}

#[test]
fn sidebar_opens_and_folds_a_project() {
  let stage = few(4);
  let mut screen = held(&stage);
  let heading = project(FERRY_TIMES);
  let whole = 4.0 * LINE;
  assert_eq!(screen.turned(&heading), 90.0);
  screen.click(&heading);
  begins(&mut screen);
  assert_eq!(below(&mut screen), whole, "it only begins");
  screen.after(FOLDS / 2);
  let half = below(&mut screen);
  is_between(half, 0.0, whole);
  let angle = screen.turned(&heading);
  is_between(angle, 0.0, 90.0);
  screen.press_without_a_pointer(&heading);
  begins(&mut screen);
  assert_eq!(below(&mut screen), half, "from where it is");
  assert!((screen.turned(&heading) - angle).abs() < 1.0);
  screen.after(OPENS);
  assert_eq!((below(&mut screen), screen.turned(&heading)), (whole, 90.0));
  screen.press_without_a_pointer(&heading);
  begins(&mut screen);
  screen.after(FOLDS);
  assert_eq!(below(&mut screen), 0.0);
  rests(&mut screen);
  assert_eq!(screen.turned(&heading), 0.0);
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
  rests(&mut screen);
  screen.click(&format!("{folder}-show-more"));
  begins(&mut screen);
  assert_eq!(below(&mut screen), 14.0 * LINE);
  assert!(screen.draws_in(SECOND) <= 1);
  screen.click(&format!("{folder}-show-less"));
  begins(&mut screen);
  assert_eq!(below(&mut screen), 11.0 * LINE);
  assert!(screen.draws_in(SECOND) <= 1);
  screen.press_without_a_pointer(&folder);
  begins(&mut screen);
  assert_eq!((below(&mut screen), screen.turned(&folder)), (0.0, 0.0));
  rests(&mut screen);
}
