use std::collections::BTreeSet;
use std::time::Duration;

use lurq::layout::render_list::GlyphCmd;
use serde_json::json;
use simpleharness::known::OpenChat;
use simpleharness_link::chat::Begun;
use simpleharness_link::turn::{Ended, Step};

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const TICK: u64 = 100;
const LINE: f32 = 12.0;

fn long_before() -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  for turn in 1..=20 {
    chat.said(&format!("Question {turn}"));
    chat.begins(&scene::codex());
    chat.text(&format!("Answer {turn}, which is said in one line."));
    chat.ends(Ended::Done);
  }
  chat
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

struct Beat {
  at: u64,
  /// A text, a step of the plan or something that needs the person.
  moves: bool,
  plays: Box<dyn Fn(&mut Conversation)>,
}

#[derive(Default)]
struct Score {
  at: u64,
  steps: usize,
  beats: Vec<Beat>,
}

impl Score {
  fn beat(&mut self, at: u64, moves: bool, plays: impl Fn(&mut Conversation) + 'static) {
    let plays = Box::new(plays);
    self.beats.push(Beat { at, moves, plays });
  }

  fn thinks(&mut self, pieces: u64) {
    for piece in 0..pieces {
      let words = format!("Clue {piece} of {} says that a row is lost.\n", self.steps);
      self.beat(self.at + 300 * piece, false, move |chat| {
        chat.step(Step::Thought(words.clone()));
      });
    }
    self.at += 300 * pieces;
  }

  fn runs_at_once(&mut self, times: &[u64]) {
    for time in times {
      self.steps += 1;
      let id = format!("step {}", self.steps);
      let kind = if *time <= 500 { "short" } else { "long" };
      let path = format!("{kind}-{}.rs", self.steps);
      let begun = id.clone();
      self.beat(self.at, false, move |chat| {
        chat.calls(&begun, "read_file", json!({ "path": path }));
      });
      self.beat(self.at + time, false, move |chat| chat.gives(&id, "1"));
    }
    self.at += times.iter().max().unwrap() + TICK;
  }

  fn plans(&mut self, done: usize) {
    let (at, id) = (self.at, format!("plan {}", self.at));
    let steps = (0..4).map(|step| {
      let state = match step.cmp(&done) {
        std::cmp::Ordering::Less => "completed",
        std::cmp::Ordering::Equal => "in_progress",
        std::cmp::Ordering::Greater => "pending",
      };
      json!({ "step": format!("Part {step}"), "status": state })
    });
    let steps = steps.collect::<Vec<_>>();
    self.beat(at, true, move |chat| {
      chat.uses(&id, "update_plan", json!({ "plan": steps }), "Done.")
    });
    self.at += 200;
  }

  fn writes(&mut self) {
    let words = format!("After {} steps this is known.", self.steps);
    self.beat(self.at, true, move |chat| chat.text(&words));
    self.at += 700;
  }
}

fn thirty_steps() -> Score {
  let mut score = Score {
    at: 600,
    ..Score::default()
  };
  for round in 0..5 {
    if round % 2 == 0 {
      score.thinks(3);
    }
    score.runs_at_once(&[200]);
    score.runs_at_once(&[1500]);
    if round == 1 || round == 3 {
      score.plans(round);
    }
    score.runs_at_once(&[100, 800, 2300]);
    if round % 2 == 1 {
      score.thinks(4);
    }
    score.runs_at_once(&[300]);
    if round > 1 {
      score.writes();
    }
  }
  score.beats.sort_by_key(|beat| beat.at);
  score
}

/// As it is painted, for an element can say where it stood one layout ago.
#[derive(Debug)]
struct Painted {
  work: f32,
  below: Vec<f32>,
  rows: usize,
}

impl Painted {
  fn stands_as(&self, other: &Self) -> bool {
    let is_same = |one: &f32, other: &f32| (one - other).abs() < 0.75;
    is_same(&self.work, &other.work)
      && self.below.len() == other.below.len()
      && self
        .below
        .iter()
        .zip(&other.below)
        .all(|(one, other)| is_same(one, other))
  }
}

fn painted(screen: &mut Screen<'_>) -> Painted {
  let view = screen.bounds("lines-in-sight");
  let chat = shown(screen);
  let list = screen.drawn();
  let of_chat = |glyph: &&GlyphCmd| glyph.x >= view.x && (view.y..view.y + view.height).contains(&glyph.y);
  let turning = list.glyphs.iter().filter(of_chat);
  let turning = turning.filter(|glyph| glyph.transform != [1.0, 0.0, 0.0, 1.0]);
  // It turns around its first corner and is put where its middle stays.
  let middle = |glyph: &GlyphCmd| {
    let [_, across, _, down] = glyph.transform;
    glyph.y + (across * glyph.width + down * glyph.height) / 2.0
  };
  let symbol = turning.map(middle).min_by(f32::total_cmp);
  let symbol = symbol.expect("the line at work is always there");
  let below = list.glyphs.iter().filter(of_chat);
  let mut below: Vec<_> = below.map(middle).filter(|y| *y > symbol + LINE).collect();
  below.sort_by(f32::total_cmp);
  below.dedup_by_key(|y| y.round());
  Painted {
    work: symbol,
    below,
    rows: chat.lines.with_untracked(|lines| lines.len()) + usize::from(chat.thinking.with_untracked(Option::is_some)),
  }
}

fn begun_by(by: &Begun) -> Stage {
  let mut chat = long_before();
  chat.said("Now all of it.");
  chat.begins(by);
  chat.ends_at(scene::now());
  Stage::with(scene::world_with(chat))
}

fn plays_at_the_end(by: &Begun) {
  let stage = begun_by(by);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  screen.settle();
  screen.hold_still();
  let score = thirty_steps();
  assert_eq!(score.steps, 30);
  let mut beats = score.beats.iter().peekable();
  let mut stood = painted(&mut screen);
  let mut told = BTreeSet::new();
  for now in (0..score.at).step_by(TICK as usize) {
    stage.chat(CSV, |chat| chat.at = scene::now() + now);
    let mut may_move = false;
    while let Some(beat) = beats.next_if(|beat| beat.at <= now) {
      stage.chat(CSV, |chat| (beat.plays)(chat));
      may_move |= beat.moves;
    }
    for _ in 0..3 {
      stage.backstage.settle();
      screen.turn();
      let stands = painted(&mut screen);
      if !may_move {
        assert!(stands.stands_as(&stood), "after {now} ms: {stands:?}, before {stood:?}");
        assert!(
          stands.rows >= stood.rows,
          "after {now} ms: {stands:?}, before {stood:?}"
        );
      }
      stood = stands;
    }
    let says = screen.text("at-work");
    assert!(!says.contains("short"), "after {now} ms it says {says}");
    told.extend(
      says
        .split(' ')
        .filter(|word| word.starts_with("long"))
        .map(str::to_owned),
    );
    told.extend(
      ["Thinking", "Writing", "2 more"]
        .iter()
        .filter(|word| says.contains(**word))
        .map(|word| (*word).to_owned()),
    );
    screen.wait(Duration::from_millis(TICK));
    let stands = painted(&mut screen);
    assert!(
      may_move || stands.stands_as(&stood),
      "after {now} ms: {stands:?}, before {stood:?}"
    );
    stood = stands;
  }
  assert!(beats.next().is_none());
  assert!(told.len() > 10, "{told:?}");
}

fn plays_for_who_has_scrolled_up(by: &Begun) {
  let stage = begun_by(by);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  screen.settle();
  screen.scroll("lines", -400.0);
  screen.awaits_id("lines-end");
  screen.settle();
  let view = screen.bounds("lines-in-sight");
  let seen: Vec<_> = screen
    .ids("reply-")
    .into_iter()
    .map(|id| (screen.bounds(&id), id))
    .filter(|(at, _)| at.y >= view.y && at.y + at.height <= view.y + view.height)
    .collect();
  assert!(seen.len() > 2);
  let score = thirty_steps();
  let mut beats = score.beats.iter().peekable();
  for now in (0..score.at).step_by(TICK as usize) {
    stage.chat(CSV, |chat| chat.at = scene::now() + now);
    while let Some(beat) = beats.next_if(|beat| beat.at <= now) {
      stage.chat(CSV, |chat| (beat.plays)(chat));
    }
    for _ in 0..3 {
      stage.backstage.settle();
      screen.turn();
      for (stood, id) in &seen {
        assert_eq!(screen.bounds(id), *stood, "{id} after {now} ms");
      }
    }
    screen.wait(Duration::from_millis(TICK));
  }
}

#[test]
fn at_work_nothing_jumps_for_claude_code() {
  plays_at_the_end(&scene::claude());
}

#[test]
fn at_work_nothing_jumps_for_codex() {
  plays_at_the_end(&scene::codex());
}

#[test]
fn at_work_nothing_jumps_for_a_chat_api() {
  plays_at_the_end(&scene::deepseek_flash());
}

#[test]
fn at_work_nothing_jumps_for_who_reads_further_up_with_claude_code() {
  plays_for_who_has_scrolled_up(&scene::claude());
}

#[test]
fn at_work_nothing_jumps_for_who_reads_further_up_with_codex() {
  plays_for_who_has_scrolled_up(&scene::codex());
}

#[test]
fn at_work_nothing_jumps_for_who_reads_further_up_with_a_chat_api() {
  plays_for_who_has_scrolled_up(&scene::deepseek_flash());
}

fn begun(words: &str) -> Stage {
  let mut chat = long_before();
  chat.said(words);
  chat.begins(&scene::codex());
  chat.ends_at(scene::now());
  Stage::with(scene::world_with(chat))
}

fn goes_to(stage: &Stage, after: u64, plays: impl FnOnce(&mut Conversation)) {
  stage.chat(CSV, |chat| {
    chat.at = scene::now() + after;
    plays(chat);
  });
}

fn reads(chat: &mut Conversation, id: &str) {
  chat.calls(id, "read_file", json!({ "path": format!("{id}.rs") }));
}

fn searches(chat: &mut Conversation, id: &str) {
  chat.calls(id, "search", json!({ "pattern": id }));
}

fn tabs_to(screen: &mut Screen<'_>, id: &str) {
  screen.until(&format!("Tab comes to `{id}`"), |screen| {
    let is_there = screen.focus().as_deref() == Some(id);
    if !is_there {
      screen.key("Tab");
    }
    is_there
  });
}

fn done_line(screen: &mut Screen<'_>, says: &str) -> String {
  let mut found = None;
  screen.until(&format!("a line says “{says}”"), |screen| {
    let mut lines = screen.ids("step-").into_iter();
    found = lines.find(|id| screen.text(id).contains(says));
    found.is_some()
  });
  found.unwrap()
}

#[test]
fn at_work_a_line_keeps_the_focus_and_stays_open_when_a_step_joins_it() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    searches(chat, "first");
    chat.gives("first", "a.rs:1: first");
  });
  let one = done_line(&mut screen, "first");
  screen.settle();
  tabs_to(&mut screen, &one);
  screen.key("Enter");
  screen.awaits("a.rs:1: first");
  screen.settle();
  let stood = screen.bounds(&one);
  goes_to(&stage, 100, |chat| {
    searches(chat, "second");
    chat.gives("second", "b.rs:2: second");
  });
  screen.awaits_id(&format!("{one}-more"));
  screen.settle();
  assert_eq!(screen.focus(), Some(format!("{one}-more")));
  assert!(screen.has_ring());
  assert!(screen.shows("a.rs:1: first"), "{}", screen.texts());
  assert_eq!(screen.bounds(&format!("{one}-more")).height, stood.height);
}

#[test]
fn at_work_the_line_keeps_the_focus_whatever_it_says_and_hands_it_to_the_message_box() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    chat.step(Step::Thought("A clue.".into()));
  });
  screen.awaits("A clue.");
  tabs_to(&mut screen, "at-work");
  goes_to(&stage, 0, |chat| searches(chat, "first"));
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("Searching");
  assert_eq!(screen.focus().as_deref(), Some("at-work"));
  goes_to(&stage, 500, |chat| chat.gives("first", "a.rs:1: first"));
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("Thinking");
  assert_eq!(screen.focus().as_deref(), Some("at-work"));
  goes_to(&stage, 1000, |chat| reads(chat, "second"));
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("Reading");
  assert_eq!(screen.focus().as_deref(), Some("at-work"));
  goes_to(&stage, 1500, |chat| chat.ends(Ended::Done));
  screen.until("the turn is over", |screen| !screen.is_there("at-work"));
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn at_work_several_at_once_open_together_and_stay_open_while_one_runs() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  let all = ["first", "second", "third"];
  goes_to(&stage, 0, |chat| all.iter().for_each(|id| searches(chat, id)));
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("2 more");
  assert!(screen.text("at-work").contains("first"));
  let high = screen.bounds("at-work").height;
  screen.click("at-work");
  screen.settle();
  let own = |screen: &Screen<'_>| {
    let steps = screen.ids("step-").into_iter();
    all.map(|says| steps.clone().any(|id| screen.text(&id).contains(says)))
  };
  assert_eq!(own(&screen), [true; 3], "{}", screen.texts());
  assert_eq!(screen.said("at-work", "a11y_expanded").as_deref(), Some("true"));
  goes_to(&stage, 600, |chat| chat.gives("first", "a.rs:1: first"));
  screen.settle();
  screen.awaits("1 more");
  assert!(screen.text("at-work").contains("second"));
  assert_eq!(screen.said("at-work", "a11y_expanded").as_deref(), Some("true"));
  assert_eq!(screen.bounds("at-work").height, high);
  goes_to(&stage, 700, |chat| {
    chat.gives("second", "b.rs:2: second");
    chat.gives("third", "c.rs:3: third");
  });
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("Thinking");
  assert_ne!(screen.said("at-work", "a11y_expanded").as_deref(), Some("true"));
}

#[test]
fn at_work_what_stands_under_the_reply_takes_the_place_of_the_line() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| chat.text("Here it is."));
  screen.awaits("Here it is.");
  screen.settle();
  let work = screen.bounds("at-work");
  let whole = |id: &String| id["under-".len()..].parse::<u64>().is_ok();
  let asked = screen
    .ids("under-")
    .into_iter()
    .rfind(whole)
    .expect("the question is there");
  let reply = screen.ids("reply-").pop().expect("there is a reply");
  let stood = screen.bounds(&reply);
  let under = |screen: &Screen<'_>| {
    let mut rows = screen.ids("under-");
    let number = |id: &str| id["under-".len()..].parse::<u64>().ok();
    rows.retain(|id| number(id) > number(&asked));
    rows.pop()
  };
  assert_eq!(under(&screen), None);
  goes_to(&stage, 1000, |chat| chat.ends(Ended::Done));
  screen.until("the turn is over", |screen| {
    let is_there = screen.is_there("at-work");
    assert_ne!(
      is_there,
      under(screen).is_some(),
      "one of the two is there in each frame"
    );
    !is_there
  });
  screen.settle();
  assert_eq!(screen.bounds(&reply), stood);
  let under = under(&screen).expect("something stands under the reply");
  assert_eq!(screen.bounds(&under).y, work.y);
}

#[test]
fn at_work_a_screen_reader_hears_of_it_every_five_seconds_at_most() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  screen.settle();
  let mut heard = vec![screen.said("at-work-told", "a11y_name")];
  let mut changed = Vec::new();
  for tick in 0..60 {
    let now = tick * 250;
    let (round, id) = (tick % 8, format!("file-{}", tick / 8));
    goes_to(&stage, now, |chat| match round {
      0 => reads(chat, &id),
      6 => chat.gives(&id, "1"),
      _ => {}
    });
    screen.settle();
    let says = screen.said("at-work-told", "a11y_name");
    if heard.last() != Some(&says) {
      heard.push(says);
      changed.push(now);
    }
    screen.wait(Duration::from_millis(250));
  }
  assert!(changed.len() > 1, "{heard:?}");
  let between = changed.windows(2).map(|at| at[1] - at[0]);
  assert!(between.min() >= Some(4750), "{heard:?} at {changed:?}");
}

fn clues() -> String {
  (0..8)
    .map(|clue| format!("Clue {clue} says that a row is lost.\n"))
    .collect()
}

fn thinks_aloud() -> Stage {
  let stage = begun("Look.");
  goes_to(&stage, 0, |chat| {
    chat.step(Step::Thought(clues()));
  });
  stage
}

fn is_over(stage: &Stage) {
  goes_to(stage, 13_000, |chat| {
    chat.text("Here it is.");
  });
}

#[test]
fn at_work_a_thought_that_is_over_folds_in_160_ms() {
  let stage = thinks_aloud();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits("Clue 7");
  screen.settle();
  screen.hold_still();
  is_over(&stage);
  screen.awaits_id("folds-away");
  let mut high = Vec::new();
  while screen.is_there("folds-away") {
    let view = screen.bounds("folds-away").height;
    high.push(view);
    assert!(high.len() < 40, "{high:?}");
    screen.after(Duration::from_millis(16));
    screen.wait(Duration::from_millis(16));
  }
  assert!(high.len() >= 10, "{high:?}");
  assert!(screen.shows("Thought 13 s"), "{}", screen.texts());
  assert!(!screen.shows("Clue 7"));
}

#[test]
fn at_work_a_thought_folds_at_once_without_motion() {
  let stage = thinks_aloud();
  let mut screen = Screen::on(&stage);
  screen.reduce_motion();
  screen.open(CSV);
  screen.awaits("Clue 7");
  screen.settle();
  is_over(&stage);
  screen.until("the thought is over", |screen| {
    assert!(!screen.is_there("folds-away"));
    screen.shows("Thought 13 s")
  });
  assert!(!screen.shows("Clue 7"));
}

#[test]
fn at_work_a_thought_folds_only_once_nobody_reads_further_up() {
  let stage = thinks_aloud();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits("Clue 7");
  screen.settle();
  screen.scroll("lines", -120.0);
  screen.awaits_id("lines-end");
  screen.settle();
  let words = screen
    .ids("step-")
    .into_iter()
    .find(|id| id.contains("-words-"))
    .expect("the words are in view");
  let stood = screen.bounds(&words);
  is_over(&stage);
  for _ in 0..5 {
    screen.settle();
    assert_eq!(screen.bounds(&words), stood);
    screen.wait(Duration::from_millis(100));
  }
  screen.scroll("lines", 1_000_000.0);
  screen.hold_still();
  screen.until("the words are folded", |screen| {
    screen.after(Duration::from_millis(50));
    screen.wait(Duration::from_millis(50));
    !screen.is_there(&words) && !screen.is_there("folds-away")
  });
  assert!(screen.shows("Thought 13 s"));
}

#[test]
fn at_work_the_line_stands_between_the_steps_and_the_plan_in_every_window() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    reads(chat, "before");
    chat.gives("before", "1");
    let plan = json!([
      { "step": "Find the row that is lost", "status": "completed" },
      { "step": "Keep the last row", "status": "in_progress" },
    ]);
    chat.uses("plan", "update_plan", json!({ "plan": plan }), "Done.");
    ["first", "second", "third"].iter().for_each(|id| searches(chat, id));
  });
  screen.settle();
  screen.wait(Duration::from_secs(4));
  screen.awaits("2 more");
  screen.click("at-work");
  for (name, size) in [("wide", (1440, 900)), ("narrow", (640, 600))] {
    screen.resize(size.0, size.1);
    screen.settle();
    screen.scroll("lines", 1_000_000.0);
    screen.settle();
    let done = done_line(&mut screen, "before");
    let (done, work) = (screen.bounds(&done), screen.bounds("at-work"));
    let frame = |id: &String| id.starts_with("plan-") && id.ends_with("-block");
    let plan = screen.ids("plan-").into_iter().find(frame).expect("the plan is there");
    let plan = screen.bounds(&plan);
    assert!(done.y < work.y && work.y < plan.y, "{name}: {done:?} {work:?} {plan:?}");
    assert_eq!(work.height, done.height);
    assert_eq!(screen.sticks_out_of("at-work-told"), Vec::<String>::new());
    screen.picture(&format!("at-work-{name}"));
  }
}
