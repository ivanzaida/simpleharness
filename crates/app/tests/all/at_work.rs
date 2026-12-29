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
  let mut score = Score { at: 600, ..Score::default() };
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
      && self.below.iter().zip(&other.below).all(|(one, other)| is_same(one, other))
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
        assert!(stands.rows >= stood.rows, "after {now} ms: {stands:?}, before {stood:?}");
      }
      stood = stands;
    }
    let says = screen.text("at-work");
    assert!(!says.contains("short"), "after {now} ms it says {says}");
    told.extend(says.split(' ').filter(|word| word.starts_with("long")).map(str::to_owned));
    told.extend(["Thinking", "Writing", "2 more"].iter().filter(|word| says.contains(**word)).map(|word| (*word).to_owned()));
    screen.wait(Duration::from_millis(TICK));
    let stands = painted(&mut screen);
    assert!(may_move || stands.stands_as(&stood), "after {now} ms: {stands:?}, before {stood:?}");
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
