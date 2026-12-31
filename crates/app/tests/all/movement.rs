use std::time::Duration;

use lurq::core::ElementRect;
use lurq::layout::render_list::GlyphCmd;
use serde_json::json;
use simpleharness::place::Place;
use simpleharness_link::messages::Ask;
use simpleharness_link::turn::Ended;
use simpleharness_ui::motion::{GOES, LINE_GROWS, OPENS, PASSES_OVER, STANDARD, TAKES_A_PLACE};

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, PARSER, ROUTES};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const SECOND: Duration = Duration::from_secs(1);
const A_LINE: f32 = 21.0;
const BETWEEN_PARTS: f32 = 12.0;
const A_ROW: f32 = 20.0 + BETWEEN_PARTS;
const PARAGRAPH: &str = "\n\nOne more line is said.";
const MARK: &str = "Now all of it.";

fn filled() -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  for turn in 1..=20 {
    chat.said(&format!("Question {turn}"));
    chat.begins(&scene::codex());
    chat.text(&format!("Answer {turn}, which is said in one line."));
    chat.ends(Ended::Done);
  }
  chat
}

fn at_work(mut chat: Conversation, does: impl FnOnce(&mut Conversation)) -> Stage {
  chat.said(MARK);
  chat.begins(&scene::codex());
  does(&mut chat);
  chat.ends_at(scene::now());
  let mut world = scene::world_with(chat);
  // In others an agent works, and its ring turns.
  world.chats.truncate(1);
  Stage::with(world)
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  screen.settle();
  screen.hold_still();
  screen
}

fn goes_on(screen: &mut Screen<'_>, does: impl FnOnce(&mut Conversation)) {
  let stage = screen.stage;
  stage.chat(CSV, does);
  stage.backstage.settle();
  screen.turn();
  screen.after(Duration::ZERO);
}

fn asked(screen: &mut Screen<'_>) -> ElementRect {
  let id = screen
    .ids("message-")
    .into_iter()
    .rfind(|id| screen.text(id).contains(MARK));
  screen.bounds(&id.expect("the message is there"))
}

fn room(screen: &mut Screen<'_>) -> f32 {
  let asked = asked(screen);
  screen.bounds("at-work").y - asked.y - asked.height
}

struct Still {
  work: f32,
  message_box: ElementRect,
}

impl Still {
  fn of(screen: &mut Screen<'_>) -> Self {
    Self {
      work: screen.bounds("at-work").y,
      message_box: screen.bounds("message-text"),
    }
  }

  #[track_caller]
  fn holds(&self, screen: &mut Screen<'_>) {
    assert_eq!(screen.bounds("at-work").y, self.work, "the line at work");
    assert_eq!(screen.bounds("message-text"), self.message_box, "the message box");
  }
}

fn is_between(now: f32, one: f32, other: f32) -> bool {
  now > one.min(other) + 1.0 && now < one.max(other) - 1.0
}

#[track_caller]
fn draws_nothing_more(screen: &mut Screen<'_>) {
  screen.draws_in(SECOND);
  assert_eq!(screen.draws_in(SECOND), 0);
}

fn plans(chat: &mut Conversation, id: &str, done: usize) {
  let steps = (0..5).map(|step| {
    let status = match step.cmp(&done) {
      std::cmp::Ordering::Less => "completed",
      std::cmp::Ordering::Equal => "in_progress",
      std::cmp::Ordering::Greater => "pending",
    };
    json!({ "step": format!("Part {step}"), "status": status })
  });
  let steps = steps.collect::<Vec<_>>();
  chat.uses(id, "update_plan", json!({ "plan": steps }), "Done.");
}

fn is_done(chat: &mut Conversation) {
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
}

#[test]
fn movement_of_a_text_that_grows_leaves_the_line_at_work_where_it_is() {
  let stage = at_work(filled(), |chat| chat.text("I look."));
  let mut screen = opened(&stage);
  let (still, before) = (Still::of(&mut screen), room(&mut screen));
  goes_on(&mut screen, |chat| chat.text(PARAGRAPH));
  assert_eq!(room(&mut screen), before, "it only begins");
  let mut last = before;
  for _ in 0..6 {
    screen.after(LINE_GROWS / 12);
    let now = room(&mut screen);
    assert!(now >= last, "{last}, then {now}");
    last = now;
    still.holds(&mut screen);
  }
  assert!(is_between(last, before, before + A_LINE + 8.0), "{last} from {before}");
  screen.after(LINE_GROWS / 2);
  let after = room(&mut screen);
  assert_eq!(after, before + A_LINE + 8.0);
  still.holds(&mut screen);

  goes_on(&mut screen, |chat| chat.text(PARAGRAPH));
  screen.after(LINE_GROWS / 4);
  let on_its_way = room(&mut screen);
  goes_on(&mut screen, |chat| chat.text(" It is no longer."));
  assert_eq!(room(&mut screen), on_its_way, "what adds no line changes nothing");
  goes_on(&mut screen, |chat| chat.text(PARAGRAPH));
  let turned = room(&mut screen);
  let end = after + 2.0 * (A_LINE + 8.0);
  assert!(
    turned >= on_its_way && turned >= end - A_LINE - 8.0,
    "{on_its_way}, then {turned} of {end}"
  );
  screen.after(LINE_GROWS);
  assert_eq!(room(&mut screen), end);
  still.holds(&mut screen);
}

#[test]
fn movement_of_a_text_ends_and_is_none_with_less_of_it() {
  let stage = at_work(filled(), |chat| chat.text("I look."));
  let mut screen = opened(&stage);
  let before = room(&mut screen);
  screen.reduce_motion();
  goes_on(&mut screen, |chat| chat.text(PARAGRAPH));
  assert_eq!(room(&mut screen), before + A_LINE + 8.0);
}

#[test]
fn movement_of_a_text_that_comes_begins_from_nothing() {
  for chat in [filled(), Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0)] {
    let is_short = chat.entries.is_empty();
    let stage = at_work(chat, |_| {});
    let mut screen = opened(&stage);
    let (still, before) = (Still::of(&mut screen), room(&mut screen));
    goes_on(&mut screen, |chat| chat.text("I look."));
    let begins = room(&mut screen);
    assert!((begins - before).abs() <= 1.0, "{before}, then {begins}");
    screen.after(LINE_GROWS / 2);
    let half = room(&mut screen);
    assert!(
      is_between(half, before, before + A_LINE + BETWEEN_PARTS),
      "{half} from {before}"
    );
    screen.after(LINE_GROWS / 2);
    assert_eq!(room(&mut screen), before + A_LINE + BETWEEN_PARTS);
    screen.after(SECOND);
    assert_eq!(room(&mut screen), before + A_LINE + BETWEEN_PARTS);
    if !is_short {
      still.holds(&mut screen);
    }
  }
}

/// From the first line of the text, for your message is far above the view by then.
fn uncovered(screen: &mut Screen<'_>) -> f32 {
  let text = reply(screen, "I look.");
  screen.bounds("at-work").y - text.y
}

#[test]
fn movement_of_a_text_is_never_more_than_a_line_behind_one_who_writes_fast() {
  let stage = at_work(filled(), |chat| chat.text("I look."));
  let mut screen = opened(&stage);
  let (still, mut whole) = (Still::of(&mut screen), uncovered(&mut screen));
  for _ in 0..20 {
    goes_on(&mut screen, |chat| chat.text(&PARAGRAPH.repeat(2)));
    whole += 2.0 * (A_LINE + 8.0);
    let behind = whole - uncovered(&mut screen);
    assert!((0.0..=A_LINE + 0.5).contains(&behind), "{behind} behind");
    still.holds(&mut screen);
    screen.after(Duration::from_millis(16));
  }
  screen.after(LINE_GROWS);
  assert_eq!(uncovered(&mut screen), whole);
}

#[test]
fn movement_is_none_for_whoever_reads_further_up() {
  let stage = at_work(filled(), |chat| chat.text("I look."));
  let mut screen = opened(&stage);
  screen.scroll("lines", -40.0);
  screen.rest();
  assert!(screen.is_there("lines-end"));
  let (stood, before) = (asked(&mut screen), room(&mut screen));
  goes_on(&mut screen, |chat| chat.text(PARAGRAPH));
  assert_eq!(room(&mut screen), before + A_LINE + 8.0);
  assert_eq!(asked(&mut screen), stood);
  goes_on(&mut screen, |chat| plans(chat, "p", 1));
  let with_plan = room(&mut screen);
  assert!(with_plan > before + 150.0);
  screen.rest();
  assert_eq!(room(&mut screen), with_plan);
  assert_eq!(asked(&mut screen), stood);
}

#[test]
fn movement_of_a_plan_opens_its_frame_above_the_line_at_work() {
  let stage = at_work(filled(), |chat| chat.text("I look."));
  let mut screen = opened(&stage);
  let (still, before) = (Still::of(&mut screen), room(&mut screen));
  goes_on(&mut screen, |chat| plans(chat, "p", 1));
  let begins = room(&mut screen);
  assert!((begins - before).abs() <= 1.0, "{before}, then {begins}");
  let mut last = begins;
  for _ in 0..5 {
    screen.after(TAKES_A_PLACE / 10);
    let now = room(&mut screen);
    assert!(now >= last, "{last}, then {now}");
    last = now;
    still.holds(&mut screen);
  }
  screen.after(TAKES_A_PLACE / 2);
  let open = room(&mut screen);
  assert!(is_between(last, before, open), "{before}, {last}, {open}");
  assert!(open > before + 150.0);
  still.holds(&mut screen);
  let block = block(&screen);
  assert_eq!(screen.seen(&block), 1.0);
  let stood = screen.bounds(&block);

  goes_on(&mut screen, |chat| plans(chat, "p2", 2));
  assert_eq!(screen.bounds(&block), stood, "a step that is done moves nothing");
  screen.after(TAKES_A_PLACE);
  assert_eq!(screen.bounds(&block), stood);
}

#[test]
fn movement_of_a_plan_shows_what_is_in_it_only_once_there_is_room() {
  let stage = at_work(filled(), |chat| chat.text("I look."));
  let mut screen = opened(&stage);
  goes_on(&mut screen, |chat| plans(chat, "p", 1));
  let head = block(&screen).replace("-block", "");
  screen.after(TAKES_A_PLACE / 5);
  assert_eq!(screen.seen(&head), 0.0);
  screen.after(TAKES_A_PLACE * 3 / 10);
  let half = screen.seen(&head);
  assert!(half > 0.0 && half < 1.0, "{half}");
  screen.after(TAKES_A_PLACE / 2);
  assert_eq!(screen.seen(&head), 1.0);
}

#[test]
fn movement_of_a_plan_is_none_with_less_of_it() {
  let stage = at_work(filled(), |chat| chat.text("I look."));
  let mut screen = opened(&stage);
  screen.reduce_motion();
  goes_on(&mut screen, |chat| plans(chat, "p", 1));
  let (stands, block) = (room(&mut screen), block(&screen));
  assert_eq!(screen.seen(&block), 1.0);
  screen.after(SECOND);
  assert_eq!(room(&mut screen), stands);
}

fn block(screen: &Screen<'_>) -> String {
  let blocks = screen.ids("plan-").into_iter();
  let blocks: Vec<_> = blocks.filter(|id| id.ends_with("-block")).collect();
  assert_eq!(blocks.len(), 1, "{blocks:?}");
  blocks[0].clone()
}

fn frame(screen: &mut Screen<'_>) -> ElementRect {
  let block = block(screen);
  screen.bounds(&block)
}

fn reply(screen: &mut Screen<'_>, says: &str) -> ElementRect {
  let id = screen
    .ids("reply-")
    .into_iter()
    .rfind(|id| screen.text(id).contains(says));
  screen.bounds(&id.expect("the reply is there"))
}

fn last_letter_of(screen: &Screen<'_>, below: f32) -> Option<f32> {
  let list = screen.drawn();
  let is_there = |glyph: &&GlyphCmd| glyph.y > below && glyph.y < below + 30.0 && (300.0..700.0).contains(&glyph.x);
  let seen = list.glyphs.iter().filter(is_there).map(|glyph| {
    let around = list.layers.iter();
    let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&glyph.order));
    glyph.color[3] * around.map(|layer| layer.opacity).product::<f32>()
  });
  seen.max_by(f32::total_cmp)
}

fn with_plan_and_text() -> Stage {
  at_work(filled(), |chat| {
    chat.uses("r", "read_file", json!({ "path": "a.rs" }), "1");
    plans(chat, "p", 5);
    chat.text("All is done.");
  })
}

#[test]
fn movement_at_the_end_of_a_turn_closes_the_frame_while_its_line_opens() {
  let stage = with_plan_and_text();
  let mut screen = opened(&stage);
  let (stood, text, before) = (
    Still::of(&mut screen),
    reply(&mut screen, "All is done."),
    asked(&mut screen),
  );
  let framed = frame(&mut screen).height;
  goes_on(&mut screen, is_done);
  assert!(!screen.is_there("at-work"));
  assert_eq!(
    screen
      .ids("leaving-plan-")
      .iter()
      .filter(|id| id.ends_with("-block"))
      .count(),
    1
  );
  let begins = (reply(&mut screen, "All is done."), asked(&mut screen));
  assert!((begins.0.y - text.y).abs() <= 1.0, "{text:?}, then {:?}", begins.0);
  assert!((begins.1.y - before.y).abs() <= 1.0, "{before:?}, then {:?}", begins.1);
  let faint = last_letter_of(&screen, stood.work);
  assert!(
    faint.is_some_and(|seen| seen > 0.9),
    "the line at work is still there: {faint:?}"
  );

  screen.after(PASSES_OVER / 2);
  let faint = last_letter_of(&screen, stood.work);
  assert!(faint.is_some_and(|seen| seen > 0.0 && seen < 0.95), "{faint:?}");
  screen.after(TAKES_A_PLACE / 2 - PASSES_OVER / 2);
  let half = asked(&mut screen).y;
  screen.after(TAKES_A_PLACE / 2);
  let end = asked(&mut screen).y;
  assert!(is_between(half, before.y, end), "{}, {half}, {end}", before.y);
  assert!(end > before.y + framed - 2.0 * A_ROW, "{} to {end}", before.y);
  assert_eq!(frame(&mut screen).height, 20.0);
  screen.after(SECOND);
  assert_eq!(asked(&mut screen).y, end);
  assert!(screen.ids("leaving-plan-").is_empty() && screen.ids("at-work").is_empty());
  assert_eq!(screen.bounds("message-text"), stood.message_box);
  draws_nothing_more(&mut screen);
}

fn letters_from(screen: &Screen<'_>, top: f32) -> Vec<(i32, i32, f32)> {
  let list = screen.drawn();
  let is_there = |glyph: &&GlyphCmd| glyph.y >= top - 2.0 && glyph.y < top + 20.0 && (300.0..1000.0).contains(&glyph.x);
  let seen = list.glyphs.iter().filter(is_there).map(|glyph| {
    let around = list.layers.iter();
    let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&glyph.order));
    let seen = glyph.color[3] * around.map(|layer| layer.opacity).product::<f32>();
    (glyph.x.round() as i32, glyph.y.round() as i32, seen)
  });
  seen.filter(|(_, _, seen)| *seen > 0.01).collect()
}

#[test]
fn movement_of_the_line_at_work_fades_over_the_reason_why_a_turn_broke_off() {
  for how in [Ended::Stopped, Ended::Interrupted] {
    let stage = at_work(filled(), |chat| chat.text("I look."));
    let mut screen = opened(&stage);
    let stood = Still::of(&mut screen);
    let before = letters_from(&screen, stood.work);
    let ends = |chat: &mut Conversation| {
      chat.ends(how.clone());
      chat.ends_at(scene::now());
    };
    goes_on(&mut screen, ends);
    assert!(!screen.is_there("at-work"));
    let begins = letters_from(&screen, stood.work);
    let stays = |letter: &(i32, i32, f32)| begins.iter().any(|now| (now.0, now.1) == (letter.0, letter.1));
    assert!(
      !before.is_empty() && before.iter().all(stays),
      "{before:?}, then {begins:?}"
    );
    screen.after(PASSES_OVER / 2);
    let half = letters_from(&screen, stood.work);
    assert!(half.iter().any(|(_, _, seen)| *seen < 0.95), "{how:?}: {half:?}");
    screen.after(PASSES_OVER / 2);
    let end = letters_from(&screen, stood.work);
    assert!(end.len() < begins.len(), "{how:?}: {end:?}");
    assert!(end.iter().all(|(_, _, seen)| *seen > 0.95), "{how:?}: {end:?}");
    assert_eq!(screen.bounds("message-text"), stood.message_box);
    draws_nothing_more(&mut screen);
    assert_eq!(letters_from(&screen, stood.work), end);
  }
}

#[test]
fn movement_at_the_end_of_a_turn_is_over_once_the_window_has_another_size() {
  for (wide, high) in [(1280, 700), (1100, 800)] {
    let stage = with_plan_and_text();
    let mut screen = opened(&stage);
    goes_on(&mut screen, is_done);
    screen.after(TAKES_A_PLACE / 8);
    assert!(!screen.ids("leaving-plan-").is_empty());
    screen.resize(wide, high);
    screen.after(Duration::from_millis(1));
    screen.after(Duration::from_millis(1));
    screen.after(Duration::from_millis(1));
    assert!(screen.ids("leaving-plan-").is_empty(), "{wide} x {high}");
    let stands = asked(&mut screen);
    screen.after(SECOND);
    assert_eq!(asked(&mut screen), stands, "{wide} x {high}");
  }
}

#[test]
fn movement_at_the_end_of_a_turn_goes_on_from_where_the_plan_was() {
  let stage = at_work(filled(), |chat| chat.text("I look."));
  let mut screen = opened(&stage);
  goes_on(&mut screen, |chat| plans(chat, "p", 5));
  screen.after(TAKES_A_PLACE / 4);
  let on_its_way = asked(&mut screen).y;
  goes_on(&mut screen, is_done);
  let turned = asked(&mut screen).y;
  assert!((turned - on_its_way).abs() <= 1.0, "{on_its_way}, then {turned}");
  screen.after(TAKES_A_PLACE);
  let end = asked(&mut screen).y;
  screen.after(SECOND);
  assert_eq!(asked(&mut screen).y, end);
  assert!(screen.ids("leaving-plan-").is_empty());
}

#[test]
fn movement_at_the_end_of_a_turn_is_none_with_less_of_it() {
  let stage = with_plan_and_text();
  let mut screen = opened(&stage);
  screen.reduce_motion();
  goes_on(&mut screen, is_done);
  assert!(screen.ids("leaving-plan-").is_empty() && screen.ids("at-work").is_empty());
  assert_eq!(frame(&mut screen).height, 20.0);
  let stands = asked(&mut screen);
  screen.after(SECOND);
  assert_eq!(asked(&mut screen), stands);
}

fn with_open_steps() -> Stage {
  at_work(filled(), |chat| {
    chat.text("I look.");
    for step in 0..4 {
      chat.uses(
        &format!("s{step}"),
        "search",
        json!({ "pattern": format!("row {step}") }),
        "a.rs:1: a row",
      );
    }
  })
}

fn opens_the_steps(screen: &mut Screen<'_>) -> f32 {
  let folded = screen.bounds("at-work").y;
  screen.press_without_a_pointer("at-work");
  screen.rest();
  let open = screen.bounds("at-work").y;
  assert!(open < folded - 50.0, "{folded}, then {open}");
  folded - open
}

#[test]
fn movement_of_opened_steps_folds_them_when_a_text_comes() {
  let stage = with_open_steps();
  let mut screen = opened(&stage);
  let high = opens_the_steps(&mut screen);
  let open = screen.bounds("at-work").y;
  goes_on(&mut screen, |chat| chat.text("There it is."));
  let begins = screen.bounds("at-work").y;
  screen.after(OPENS / 2);
  let half = screen.bounds("at-work").y;
  screen.after(OPENS / 2);
  let end = screen.bounds("at-work").y;
  let expected = begins + (end - begins) * STANDARD.evaluate(0.5) as f32;
  assert!((half - expected).abs() <= 1.5, "{begins}, {half}, {end}: {expected}");
  assert!((end - open - high).abs() <= 1.0, "{open} to {end}, by {high}");
  screen.after(SECOND);
  assert_eq!(screen.bounds("at-work").y, end);
}

#[test]
fn movement_of_opened_steps_goes_on_when_the_turn_ends_on_the_way() {
  let stage = with_open_steps();
  let mut screen = opened(&stage);
  opens_the_steps(&mut screen);
  goes_on(&mut screen, |chat| chat.text("There it is."));
  let on_its_way = Duration::from_millis(40);
  screen.after(on_its_way);
  let below = screen.bounds("at-work").y + 22.0;
  let (stood, seen) = (asked(&mut screen).y, last_letter_of(&screen, below));
  assert!(seen.is_some_and(|seen| seen > 0.0 && seen < 1.0), "{seen:?}");
  goes_on(&mut screen, is_done);
  let (begins, still_seen) = (asked(&mut screen).y, last_letter_of(&screen, below));
  assert!((begins - stood).abs() <= 1.0, "{stood}, then {begins}");
  let (seen, still_seen) = (seen.unwrap_or_default(), still_seen.unwrap_or_default());
  assert!((seen - still_seen).abs() < 0.06, "{seen}, then {still_seen}");
  let left = OPENS - on_its_way;
  screen.after(left / 3);
  let half = asked(&mut screen).y;
  screen.after(GOES);
  let end = asked(&mut screen).y;
  assert!(is_between(half, begins, end), "{begins}, {half}, {end}");
  screen.after(SECOND);
  assert_eq!(asked(&mut screen).y, end);
  draws_nothing_more(&mut screen);
}

#[test]
fn movement_of_opened_steps_is_none_with_less_of_it() {
  let stage = with_open_steps();
  let mut screen = opened(&stage);
  let high = opens_the_steps(&mut screen);
  let open = screen.bounds("at-work").y;
  screen.reduce_motion();
  goes_on(&mut screen, |chat| chat.text("There it is."));
  assert!((screen.bounds("at-work").y - open - high).abs() <= 1.0);
}

#[test]
fn movement_of_opened_steps_folds_them_at_the_end_of_a_turn() {
  let stage = with_open_steps();
  let mut screen = opened(&stage);
  opens_the_steps(&mut screen);
  let stood = asked(&mut screen).y;
  goes_on(&mut screen, is_done);
  let begins = asked(&mut screen).y;
  assert!(
    (stood - begins - A_ROW).abs() <= 1.0,
    "only the line of the steps comes: {stood}, then {begins}"
  );
  screen.after(OPENS / 2);
  let half = asked(&mut screen).y;
  screen.after(OPENS / 2);
  let end = asked(&mut screen).y;
  assert!(is_between(half, begins, end), "{begins}, {half}, {end}");
  screen.after(SECOND);
  assert_eq!(asked(&mut screen).y, end);
  draws_nothing_more(&mut screen);
}

#[test]
fn movement_of_a_text_and_a_plan_that_a_turn_ends_with_is_over_a_second_later() {
  let stage = at_work(filled(), |chat| chat.text("I look."));
  let mut screen = opened(&stage);
  goes_on(&mut screen, |chat| {
    chat.text(PARAGRAPH);
    plans(chat, "p", 1);
  });
  screen.after(LINE_GROWS / 2);
  goes_on(&mut screen, |chat| {
    chat.text(PARAGRAPH);
    is_done(chat);
  });
  assert!(screen.draws_in(SECOND) > 4);
  assert_eq!(screen.draws_in(SECOND), 0);
}

#[test]
fn movement_to_another_chat_keeps_the_one_before_until_it_is_read_or_for_a_moment() {
  let stage = Stage::with(scene::world_with(filled()));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  let held = stage.holds(|ask| matches!(ask, Ask::Open { chat: ROUTES, .. }));
  screen.desk.places.go(Place::Chat(ROUTES));
  screen.settle();
  assert!(screen.shows("Answer 20,"), "nothing else is there yet");
  screen.wait(Duration::from_millis(100));
  assert!(screen.shows("Answer 20,"));
  screen.wait(Duration::from_millis(60));
  assert!(!screen.is_there("lines") && !screen.is_there("chat-waits"));
  screen.wait(SECOND);
  screen.awaits_id("chat-waits");
  held.go();
  screen.awaits_id("lines");
  screen.settle();
  assert!(!screen.shows("Answer 20,") && !screen.is_there("chat-waits"));
}

#[test]
fn movement_through_chats_that_are_not_read_yet_keeps_the_first_one_no_longer() {
  let stage = Stage::with(scene::world_with(filled()));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  let _held = stage.holds(|ask| {
    matches!(
      ask,
      Ask::Open {
        chat: ROUTES | PARSER,
        ..
      }
    )
  });
  screen.desk.places.go(Place::Chat(ROUTES));
  screen.settle();
  screen.wait(Duration::from_millis(100));
  screen.desk.places.go(Place::Chat(PARSER));
  screen.settle();
  assert!(screen.shows("Answer 20,"), "it is not over yet");
  screen.wait(Duration::from_millis(60));
  assert!(!screen.shows("Answer 20,"), "that is 160 ms after it was left");

  screen.open(CSV);
  screen.settle();
  screen.desk.places.go(Place::Chat(ROUTES));
  screen.settle();
  screen.wait(Duration::from_millis(200));
  screen.desk.places.go(Place::Chat(PARSER));
  screen.settle();
  assert!(!screen.shows("Answer 20,"), "it was gone already");
}

#[test]
fn movement_from_a_chat_that_cannot_be_read_does_not_bring_back_the_one_before() {
  let stage = Stage::with(scene::world_with(filled()));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  stage.refuses(
    |ask| matches!(ask, Ask::Open { chat: ROUTES, .. }),
    "The file is broken.",
  );
  let _held = stage.holds(|ask| matches!(ask, Ask::Open { chat: PARSER, .. }));
  screen.desk.places.go(Place::Chat(ROUTES));
  screen.awaits("The file is broken.");
  screen.desk.places.go(Place::Chat(PARSER));
  screen.settle();
  assert!(!screen.shows("Answer 20,") && !screen.shows("The file is broken."));
}
