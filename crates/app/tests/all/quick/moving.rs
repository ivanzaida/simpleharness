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
    screen.click(line);
    screen.after(Duration::ZERO);
  };
  screen.draws_in(SECOND);
  assert_eq!(screen.draws_in(SECOND), 0, "nothing was pressed");
  for line in lowest_that_open(&mut screen) {
    let folded = room_to_the_reply(&mut screen, &line);
    press(&mut screen, &line);
    let begins = room_to_the_reply(&mut screen, &line);
    assert!(
      (begins - folded).abs() <= 1.0,
      "{line} begins at {begins}, and was {folded}"
    );
    screen.after(OPENS / 2);
    let half = room_to_the_reply(&mut screen, &line);
    screen.after(OPENS / 2);
    let open = room_to_the_reply(&mut screen, &line);
    assert!(
      folded + 1.0 < half && half < open - 1.0,
      "{line}: {folded}, {half}, {open}"
    );
    screen.rest();
    assert_eq!(room_to_the_reply(&mut screen, &line), open, "{line}");
    screen.draws_in(SECOND);
    assert_eq!(screen.draws_in(SECOND), 0, "{line} is open");

    press(&mut screen, &line);
    let begins = room_to_the_reply(&mut screen, &line);
    assert!(
      (begins - open).abs() < 1.0,
      "{line} folds from {begins}, and was {open}"
    );
    screen.after(FOLDS / 2);
    let folding = room_to_the_reply(&mut screen, &line);
    assert!(
      folded + 1.0 < folding && folding < open - 1.0,
      "{line}: {open}, {folding}, {folded}"
    );
    screen.wait(DOUBLE);
    press(&mut screen, &line);
    screen.rest();
    assert_eq!(room_to_the_reply(&mut screen, &line), open, "{line} was turned round");
    press(&mut screen, &line);
    screen.after(FOLDS);
    screen.rest();
    assert_eq!(room_to_the_reply(&mut screen, &line), folded, "{line}");
    screen.draws_in(SECOND);
    assert_eq!(screen.draws_in(SECOND), 0, "{line} is folded");
  }
  screen.reduce_motion();
  for line in lowest_that_open(&mut screen) {
    let folded = room_to_the_reply(&mut screen, &line);
    screen.click(&line);
    let open = room_to_the_reply(&mut screen, &line);
    assert!(open > folded, "{line}");
    screen.rest();
    assert_eq!(room_to_the_reply(&mut screen, &line), open, "{line}");
    screen.click(&line);
    assert_eq!(room_to_the_reply(&mut screen, &line), folded, "{line}");
  }
}

fn took(does: impl FnOnce()) -> Duration {
  let began = Instant::now();
  does();
  began.elapsed()
}

/// Without a graphics card: a frame is all that is done until it could be handed to one. Each frame of a movement is taken
/// as long as in the quickest of its repeats, for in the others the computer did something else as well.
#[test]
#[ignore = "measures the frames as the tests are built, and wants a computer that does nothing else"]
fn measures_of_the_frames_of_what_opens_in_a_long_chat() {
  let stage = Stage::with(scene::world_with(with_code_and_pictures(
    std::env::var("MANY").map_or(ENTRIES, |many| many.parse().unwrap()),
  )));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.hold_still();
  let of_its_own = |frames: &[Vec<Duration>]| {
    let quickest = (0..frames[0].len()).map(|at| frames.iter().map(|all| all[at]).min().unwrap());
    let mut quickest: Vec<_> = quickest.collect();
    quickest.sort_unstable();
    (quickest[quickest.len() / 2], quickest[quickest.len() - 1])
  };
  let still: Vec<_> = (0..TIMES).map(|_| vec![took(|| screen.after(FRAME))]).collect();
  println!("nothing moves: {:?}", of_its_own(&still).0);
  for (what, line) in ["a thought", "a step", "a plan"]
    .into_iter()
    .zip(lowest_that_open(&mut screen))
  {
    let (mut opens, mut folds) = (Vec::new(), Vec::new());
    for time in 0..2 * TIMES {
      screen.click(&line);
      let frames = (0..FRAMES).map(|_| took(|| screen.after(FRAME))).collect();
      if time % 2 == 0 { &mut opens } else { &mut folds }.push(frames);
      screen.rest();
      screen.wait(Duration::from_secs(1));
    }
    for (how, frames) in [("opens", opens), ("folds", folds)] {
      let (half, longest) = of_its_own(&frames);
      println!("{what} {how}: half of the frames take {half:?}, the longest {longest:?}");
    }
  }
  let scrolls: Vec<_> = (0..TIMES)
    .map(|_| {
      let up = (0..FRAMES).map(|_| took(|| screen.scroll("lines", -40.0))).collect();
      screen.scroll("lines", 40.0 * FRAMES as f32);
      screen.rest();
      up
    })
    .collect();
  let (half, longest) = of_its_own(&scrolls);
  println!("one scrolls: half of the frames take {half:?}, the longest {longest:?}");
}
