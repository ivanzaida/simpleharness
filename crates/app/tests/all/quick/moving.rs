use std::ops::Range;
use std::time::{Duration, Instant};

use serde_json::json;
use simpleharness_link::turn::{Ended, Step};
use simpleharness_ui::motion::{FOLDS, OPENS};

use super::{A_ROW, DOUBLE, SECOND, at_most};
use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const ENTRIES: usize = 20_000;
const FRAME: Duration = Duration::from_millis(16);
const FRAMES: usize = 12;
const TIMES: usize = 5;
const CHAT: Range<f32> = 300.0..700.0;
const BETWEEN_PARTS: f32 = 12.0;
const A_LINE: f32 = 18.0;

const CODE: &str = "It is this one:\n\n```rust\nfn rows(text: &str) -> impl Iterator<Item = Row> {\n  text\n    .lines()\n    \
                    .filter(|line| !line.is_empty())\n    .map(Row::read)\n}\n```\n\nThe last row is `None`.";

fn with_code_and_pictures(entries: usize) -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  let picture = scene::picture_of(320, 200, [248, 249, 252]);
  while chat.entries.len() < entries {
    let number = chat.entries.len();
    chat.said_with("What is on it?", std::slice::from_ref(&picture));
    chat.begins(&scene::codex());
    chat.step(Step::Thought("A clue says that a row is lost.\n".repeat(12)));
    // Two steps without a text between them would be folded into one line.
    chat.text("There is a clue.");
    let read = (1..=40)
      .map(|line| format!("line {line} of {number}\n"))
      .collect::<String>();
    chat.uses(
      &format!("server-{number}"),
      "server__tool",
      json!({ "path": "src/import/csv.rs" }),
      &read,
    );
    chat.text("I have read it.");
    let steps = ["Find it", "Mend it", "Try it"].map(|step| json!({ "step": step, "status": "completed" }));
    chat.uses(
      &format!("plan-{number}"),
      "update_plan",
      json!({ "plan": steps }),
      "Done.",
    );
    chat.text(CODE);
    chat.ends(Ended::Done);
  }
  chat.ends_at(scene::now());
  chat
}

fn lowest_that_open(screen: &mut Screen) -> [String; 3] {
  let last = |screen: &Screen, begins: &str, says: &str| {
    let lines = screen.ids(begins).into_iter();
    let line = lines.filter(|id| screen.text(id).contains(says)).last();
    line.unwrap_or_else(|| panic!("no line says {says}: {}", screen.text("lines")))
  };
  [
    last(screen, "step-", "Thought"),
    last(screen, "step-", "server tool"),
    last(screen, "plan-", "3 of 3"),
  ]
}

#[test]
fn quick_a_thought_or_step_that_is_pressed_moves_nothing_to_and_fro() {
  let stage = Stage::with(scene::world_with(with_code_and_pictures(100)));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.hold_still();
  let [thought, step, _] = lowest_that_open(&mut screen);
  for (line, opens) in [(&thought, true), (&thought, false), (&step, true), (&step, false)] {
    screen.click(line);
    let mut stood = Vec::new();
    for _ in 0..FRAMES {
      let at = screen.bounds(line).y;
      stood.push((at, at + room_to_the_reply(&mut screen, line)));
      screen.after(FRAME);
    }
    if line == &thought {
      assert!(stood.iter().all(|(at, _)| *at == stood[0].0), "{stood:?}");
    }
    let is_steady = |goes: &[f32]| goes.is_sorted() || goes.iter().rev().is_sorted();
    let (at, below): (Vec<_>, Vec<_>) = stood.into_iter().unzip();
    assert!(
      is_steady(&at) && is_steady(&below),
      "{line}, opens {opens}: {at:?}, {below:?}"
    );
    screen.rest();
    screen.wait(DOUBLE);
  }
}

#[test]
fn quick_what_opens_costs_no_more_on_its_way_in_a_long_chat() {
  let costs = [1_000, 5_000].map(|entries| {
    let stage = Stage::with(scene::world_with(with_code_and_pictures(entries)));
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    screen.hold_still();
    lowest_that_open(&mut screen).map(|line| {
      screen.click(&line);
      screen.after(Duration::ZERO);
      let cost = screen.cost(|screen| screen.after(FRAME));
      screen.rest();
      cost
    })
  });
  let [some, many] = &costs;
  for (some, many) in some.iter().zip(many) {
    at_most(many, 3, 60);
    assert!(
      many.nodes_laid_out.abs_diff(some.nodes_laid_out) < A_ROW as u32,
      "{some:?}, {many:?}"
    );
  }
}

fn room_to_the_reply(screen: &mut Screen, line: &str) -> f32 {
  let line = screen.bounds(line);
  let replies = screen
    .ids("reply-")
    .into_iter()
    .filter(|id| id.matches('-').count() == 1);
  let replies: Vec<_> = replies.filter_map(|reply| screen.laid_out(&reply)).collect();
  let below = replies.iter().map(|reply| reply.y).filter(|y| *y > line.y);
  below.fold(f32::MAX, f32::min) - line.y
}

#[test]
fn quick_what_opens_by_a_press_goes_there_and_back_and_stands_still() {
  let mut world = scene::world_with(with_code_and_pictures(100));
  // In others an agent works, and its ring turns.
  world.chats.truncate(1);
  let stage = Stage::with(world);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.hold_still();
  let press = |screen: &mut Screen, line: &str| {
    screen.key("Enter");
    screen.after(Duration::ZERO);
    assert_eq!(screen.focus().as_deref(), Some(line));
  };
  screen.draws_in(SECOND);
  assert_eq!(screen.draws_in(SECOND), 0, "nothing was pressed");
  for line in lowest_that_open(&mut screen) {
    let folded = room_to_the_reply(&mut screen, &line);
    screen.click(&line);
    screen.after(Duration::ZERO);
    let begins = room_to_the_reply(&mut screen, &line);
    assert!(
      (begins - folded).abs() <= 1.0,
      "{line} begins at {begins}, and was {folded}"
    );
    assert_eq!(screen.turned(&line), 0.0, "{line}");
    screen.after(OPENS / 2);
    let half = room_to_the_reply(&mut screen, &line);
    screen.after(OPENS / 2);
    let open = room_to_the_reply(&mut screen, &line);
    assert!(
      folded + 1.0 < half && half < open - 1.0,
      "{line}: {folded}, {half}, {open}"
    );
    assert_eq!(screen.turned(&line), 90.0, "{line}");
    screen.rest();
    assert_eq!(room_to_the_reply(&mut screen, &line), open, "{line}");
    screen.draws_in(SECOND);
    assert_eq!(screen.draws_in(SECOND), 0, "{line} is open");

    for passed in [OPENS / 4, OPENS / 2] {
      press(&mut screen, &line);
      screen.rest();
      press(&mut screen, &line);
      screen.after(passed);
      let opening = room_to_the_reply(&mut screen, &line);
      let below = screen.bounds(&line);
      let words = (below.y + below.height + 1.0, below.y + opening - BETWEEN_PARTS);
      let (before, angle) = (places_and_brightness_of_letters(&screen, words), screen.turned(&line));
      press(&mut screen, &line);
      let turns = room_to_the_reply(&mut screen, &line);
      assert!(
        (turns - opening).abs() <= 1.0,
        "{line} turns round at {turns}, and was at {opening}"
      );
      assert!((screen.turned(&line) - angle).abs() < 1.0, "{line}: its arrow jumps");
      assert_looks_the_same(&before, &places_and_brightness_of_letters(&screen, words), &line);
      screen.rest();
      assert_eq!(room_to_the_reply(&mut screen, &line), folded, "{line}");
      press(&mut screen, &line);
      screen.rest();
      assert_eq!(room_to_the_reply(&mut screen, &line), open, "{line}");
    }

    for passed in [FOLDS / 8, FOLDS / 2] {
      press(&mut screen, &line);
      let begins = room_to_the_reply(&mut screen, &line);
      assert!(
        (begins - open).abs() < 1.0,
        "{line} folds from {begins}, and was {open}"
      );
      screen.after(passed);
      let folding = room_to_the_reply(&mut screen, &line);
      assert!(
        folded + 1.0 < folding && folding < open - 1.0,
        "{line}: {open}, {folding}, {folded}"
      );
      let angle = screen.turned(&line);
      assert!(angle > 1.0 && angle < 89.0, "{line} points to {angle}");
      let below = screen.bounds(&line);
      let first_words = (below.y + below.height + 1.0, below.y + folding - BETWEEN_PARTS - A_LINE);
      let faded = brightest(&screen, first_words);
      if passed < FOLDS / 2 {
        assert!(faded > 0.0 && faded < 0.95, "{line}: {faded}");
      }

      press(&mut screen, &line);
      let turns = room_to_the_reply(&mut screen, &line);
      assert!(
        (turns - folding).abs() <= 1.0,
        "{line} turns round at {turns}, and was at {folding}"
      );
      assert!((screen.turned(&line) - angle).abs() < 1.0, "{line}: its arrow jumps");
      let now = brightest(&screen, first_words);
      assert!((now - faded).abs() < 0.05, "{line}: {faded}, then {now}");
      screen.after(OPENS);
      screen.after(Duration::ZERO);
      assert_eq!(
        (room_to_the_reply(&mut screen, &line), screen.turned(&line)),
        (open, 90.0),
        "{line}"
      );
      screen.rest();
    }

    press(&mut screen, &line);
    screen.after(FOLDS);
    screen.after(OPENS - FOLDS);
    assert_eq!(
      (room_to_the_reply(&mut screen, &line), screen.turned(&line)),
      (folded, 0.0),
      "{line}"
    );
    assert!(screen.ids("folds-away").is_empty(), "{line}");
    screen.draws_in(SECOND);
    assert_eq!(screen.draws_in(SECOND), 0, "{line} is folded");
  }
  screen.reduce_motion();
  for line in lowest_that_open(&mut screen) {
    let folded = room_to_the_reply(&mut screen, &line);
    screen.click(&line);
    let open = room_to_the_reply(&mut screen, &line);
    assert!(open > folded, "{line}");
    assert_eq!(screen.turned(&line), 90.0, "{line}");
    screen.rest();
    assert_eq!(room_to_the_reply(&mut screen, &line), open, "{line}");
    screen.click(&line);
    assert_eq!(room_to_the_reply(&mut screen, &line), folded, "{line}");
    assert_eq!(screen.turned(&line), 0.0, "{line}");
    assert!(screen.ids("folds-away").is_empty(), "{line}");
  }
}

fn brightest(screen: &Screen, (from, to): (f32, f32)) -> f32 {
  let list = screen.drawn();
  let letters = list
    .glyphs
    .iter()
    .filter(|glyph| (from..to).contains(&glyph.y) && CHAT.contains(&glyph.x));
  let seen = letters.map(|glyph| {
    let around = list.layers.iter();
    let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&glyph.order));
    glyph.color[3] * around.map(|layer| layer.opacity).product::<f32>()
  });
  seen.fold(0.0, f32::max)
}

fn places_and_brightness_of_letters(screen: &Screen, (from, to): (f32, f32)) -> Vec<(f32, f32, f32)> {
  let list = screen.drawn();
  let letters = list
    .glyphs
    .iter()
    .filter(|glyph| glyph.y >= from && glyph.y + glyph.height <= to && CHAT.contains(&glyph.x));
  let seen = letters.map(|glyph| {
    let around = list.layers.iter();
    let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&glyph.order));
    let seen = glyph.color[3] * around.map(|layer| layer.opacity).product::<f32>();
    (glyph.x, glyph.y, seen)
  });
  let mut seen: Vec<_> = seen.filter(|(_, _, seen)| *seen > 0.05).collect();
  seen.sort_by(|one, other| one.partial_cmp(other).unwrap());
  seen
}

#[track_caller]
fn assert_looks_the_same(before: &[(f32, f32, f32)], now: &[(f32, f32, f32)], when: &str) {
  let differs = |(one, other): &(&(f32, f32, f32), &(f32, f32, f32))| {
    (one.0 - other.0).abs() > 1.0 || (one.1 - other.1).abs() > 1.0 || (one.2 - other.2).abs() >= 0.06
  };
  let other = before.iter().zip(now).find(differs);
  assert_eq!(other, None, "{when}: a letter jumps");
  assert_eq!(before.len(), now.len(), "{when}: letters come or go");
}

fn live(lines: usize) -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  for turn in 1..=20 {
    chat.said(&format!("Question {turn}"));
    chat.begins(&scene::codex());
    chat.text(&format!("Answer {turn}."));
    chat.ends(Ended::Done);
  }
  chat.said("And now?");
  chat.begins(&scene::codex());
  let words = (1..=lines).map(|line| format!("A clue says that row {line} is lost{}\n", "!".repeat(line)));
  chat.step(Step::Thought(words.collect()));
  chat.wait(14);
  chat.ends_at(scene::now());
  chat
}

fn room_of_the_words(screen: &mut Screen) -> f32 {
  let line = screen.bounds("at-work").y;
  let asked = screen.ids("message-").into_iter();
  let asked: Vec<_> = asked.filter_map(|id| screen.laid_out(&id)).collect();
  let above = asked.iter().map(|asked| asked.y + asked.height).filter(|y| *y < line);
  line - above.fold(f32::MIN, f32::max)
}

#[test]
fn quick_a_live_thought_opens_and_folds_above_the_line_at_work_which_stands_still() {
  for (is_away, by_its_words) in [(false, false), (true, false), (false, true), (true, true)] {
    let when = format!("away: {is_away}, by its words: {by_its_words}");
    let stage = Stage::with(scene::world_with(live(6)));
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    screen.awaits("A clue says");
    screen.settle();
    if is_away {
      screen.scroll("lines", -60.0);
    }
    screen.hold_still();
    let stood = screen.bounds("at-work").y;
    let last_words = (stood - BETWEEN_PARTS - A_LINE, stood - BETWEEN_PARTS);
    let open = room_of_the_words(&mut screen);
    let folds = |screen: &mut Screen| {
      match by_its_words {
        true => {
          let words = screen.ids("step-").into_iter().find(|id| id.contains("-words-"));
          screen.click(&words.unwrap());
        }
        false => screen.press_without_a_pointer("at-work"),
      }
      screen.after(Duration::ZERO);
    };
    let steady = |screen: &mut Screen, time: Duration| {
      let frames = 0..time.as_millis() / 10;
      let at = frames.map(|_| {
        screen.after(Duration::from_millis(10));
        screen.bounds("at-work").y
      });
      let at: Vec<_> = at.collect();
      assert!(at.iter().all(|at| *at == stood), "{when}: {stood}, then {at:?}");
    };

    let words = (stood - BETWEEN_PARTS - 6.0 * A_LINE, stood);
    let seen = places_and_brightness_of_letters(&screen, words);
    folds(&mut screen);
    let begins = room_of_the_words(&mut screen);
    assert!((begins - open).abs() <= 1.0, "{when}: {open}, then {begins}");
    assert_looks_the_same(&seen, &places_and_brightness_of_letters(&screen, words), &when);
    steady(&mut screen, FOLDS / 2);
    let folding = room_of_the_words(&mut screen);
    let faded = brightest(&screen, last_words);
    assert!(
      folding < open - 1.0 && faded > 0.0 && faded < 0.9,
      "{when}: {folding}, {faded}"
    );
    steady(&mut screen, FOLDS / 2);
    steady(&mut screen, OPENS);
    let folded = room_of_the_words(&mut screen);
    assert!(folded < folding - 1.0, "{when}: {folding}, {folded}");
    assert!(screen.ids("folds-away").is_empty() && screen.ids("step-").iter().all(|id| !id.contains("-words-")));

    screen.press_without_a_pointer("at-work");
    screen.after(Duration::ZERO);
    let begins = room_of_the_words(&mut screen);
    assert!((begins - folded).abs() <= 1.0, "{when}: {folded}, then {begins}");
    for passed in [OPENS / 4, OPENS * 5 / 8] {
      steady(&mut screen, passed);
      let before = room_of_the_words(&mut screen);
      let words = (stood - (before - folded), stood);
      let seen = places_and_brightness_of_letters(&screen, words);
      assert_eq!(seen.is_empty(), passed == OPENS / 4, "{when}: {seen:?}");
      screen.press_without_a_pointer("at-work");
      screen.after(Duration::ZERO);
      let after = room_of_the_words(&mut screen);
      assert!((after - before).abs() <= 1.0, "{when}: {before}, then {after}");
      assert_looks_the_same(&seen, &places_and_brightness_of_letters(&screen, words), &when);
      steady(&mut screen, OPENS);
      steady(&mut screen, OPENS);
      assert_eq!(room_of_the_words(&mut screen), folded, "{when}");
      screen.press_without_a_pointer("at-work");
      screen.after(Duration::ZERO);
    }
    steady(&mut screen, OPENS / 2);
    let half = room_of_the_words(&mut screen);
    assert!(
      folded + 1.0 < half && half < open - 1.0,
      "{when}: {folded}, {half}, {open}"
    );
    screen.press_without_a_pointer("at-work");
    screen.after(Duration::ZERO);
    let turns = room_of_the_words(&mut screen);
    assert!((turns - half).abs() <= 1.0, "{when}: {half}, then {turns}");
    steady(&mut screen, FOLDS / 4);
    let before = room_of_the_words(&mut screen);
    let words = (stood - (before - folded), stood);
    let seen = places_and_brightness_of_letters(&screen, words);
    assert!(!seen.is_empty(), "{when}");
    screen.press_without_a_pointer("at-work");
    screen.after(Duration::ZERO);
    let after = room_of_the_words(&mut screen);
    assert!((after - before).abs() <= 1.0, "{when}: {before}, then {after}");
    assert_looks_the_same(&seen, &places_and_brightness_of_letters(&screen, words), &when);
    steady(&mut screen, OPENS);
    steady(&mut screen, OPENS);
    assert_eq!(room_of_the_words(&mut screen), open, "{when}");

    screen.reduce_motion();
    folds(&mut screen);
    assert_eq!(room_of_the_words(&mut screen), folded, "{when}: at once");
    assert_eq!(screen.bounds("at-work").y, stood, "{when}: at once");
    screen.press_without_a_pointer("at-work");
    assert_eq!(room_of_the_words(&mut screen), open, "{when}: at once");
    assert_eq!(screen.bounds("at-work").y, stood, "{when}: at once");
  }
}

fn took(does: impl FnOnce()) -> Duration {
  let began = Instant::now();
  does();
  began.elapsed()
}

/// Without a graphics card: a frame is all that is done until it could be handed to one. The first one is that of the press.
#[test]
#[ignore = "measures the frames as the tests are built, and wants a computer that does nothing else"]
fn measures_of_the_frames_of_what_opens_in_a_long_chat() {
  let stage = Stage::with(scene::world_with(with_code_and_pictures(ENTRIES)));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.hold_still();
  let says = |what: &str, frames: Vec<Vec<Duration>>| {
    let press = frames.iter().map(|all| all[0]).max().unwrap();
    let mut on_the_way: Vec<_> = frames.iter().flat_map(|all| &all[1..]).copied().collect();
    on_the_way.sort_unstable();
    let (half, longest) = (on_the_way[on_the_way.len() / 2], on_the_way[on_the_way.len() - 1]);
    println!("{what}: half take {half:.1?}, the longest {longest:.1?}, that of the press at most {press:.1?}");
  };
  let still = (0..2 * TIMES).map(|_| vec![took(|| screen.after(FRAME)); 2]);
  let still = still.collect();
  says("nothing moves", still);
  for place in ["at the end", "at the beginning"] {
    if place == "at the beginning" {
      screen.scroll("lines", -100_000_000.0);
      screen.rest();
      assert!(screen.shows("What is on it?"));
    }
    for (what, line) in ["a thought", "a step", "a plan"]
      .into_iter()
      .zip(lowest_that_open(&mut screen))
    {
      let (mut opens, mut folds) = (Vec::new(), Vec::new());
      for time in 0..2 * TIMES {
        let mut frames = vec![took(|| screen.press_without_a_pointer(&line))];
        frames.extend((0..FRAMES).map(|_| took(|| screen.after(FRAME))));
        if time % 2 == 0 { &mut opens } else { &mut folds }.push(frames);
        screen.rest();
      }
      says(&format!("{what} opens {place}"), opens);
      says(&format!("{what} folds {place}"), folds);
    }
  }
  screen.scroll("lines", 100_000_000.0);
  screen.rest();
  let scrolls = (0..TIMES).map(|_| {
    let up = (0..FRAMES).map(|_| took(|| screen.scroll("lines", -40.0))).collect();
    screen.scroll("lines", 40.0 * FRAMES as f32);
    screen.rest();
    up
  });
  let scrolls = scrolls.collect();
  says("one scrolls", scrolls);
  let glides = (0..TIMES).map(|_| {
    screen.scroll("lines", -100_000_000.0);
    screen.rest();
    // It has its turn before the press is measured.
    screen.hover("lines-end");
    screen.rest();
    let mut frames = vec![took(|| screen.press_without_a_pointer("lines-end"))];
    frames.extend((0..2 * FRAMES).map(|_| took(|| screen.after(FRAME))));
    screen.rest();
    assert!(!screen.is_there("lines-end"));
    frames
  });
  let glides = glides.collect();
  says("it glides to the end", glides);
  let far = (0..TIMES).map(|_| {
    screen.scroll("lines", -100_000_000.0);
    screen.rest();
    let there = took(|| screen.scroll("lines", 20_000.0));
    let frames = vec![there, took(|| screen.after(FRAME))];
    screen.rest();
    frames
  });
  let far = far.collect();
  says("one scrolls far at once", far);
}
