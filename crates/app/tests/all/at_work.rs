use std::collections::BTreeSet;
use std::time::Duration;

use lurq::core::ElementRect;
use lurq::layout::render_list::{GlyphCmd, RectCmd};
use serde_json::json;
use simpleharness::chat::transcript::{TranscriptProps, reading_of};
use simpleharness::known::OpenChat;
use simpleharness_link::approval::{Approval, Decision};
use simpleharness_link::chat::{Begun, Question, Reply};
use simpleharness_link::question::{Choice, ChoiceOption, ProposedPlan};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, Step, SumsUp, ToolCall};
use simpleharness_ui::motion::PASSES_OVER;

use crate::support::conversation::{Conversation, who};
use crate::support::scene::{self, CSV, FERRY_TIMES};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const TICK: u64 = 100;
const LINE: f32 = 12.0;
const A_ROW: f32 = 32.0;
const DOT: f32 = 3.0;
const HALF_THE_LINE: f32 = 10.0;
const AROUND_THE_PLAN: f32 = 16.0;
const BETWEEN_PARTS: f32 = 12.0;
const BELOW_THE_PLAN: f32 = AROUND_THE_PLAN + HALF_THE_LINE;
const A_TEXT: f32 = 33.0;
/// With its headline and four steps.
const A_PLAN: f32 = 156.0;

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

#[derive(Clone, Copy, PartialEq)]
enum Moves {
  Nothing,
  Thoughts,
  Plan,
  Text,
}

struct Beat {
  at: u64,
  moves: Moves,
  plays: Box<dyn Fn(&mut Conversation)>,
}

#[derive(Default)]
struct Score {
  at: u64,
  steps: usize,
  beats: Vec<Beat>,
}

impl Score {
  fn beat(&mut self, at: u64, moves: Moves, plays: impl Fn(&mut Conversation) + 'static) {
    let plays = Box::new(plays);
    self.beats.push(Beat { at, moves, plays });
  }

  fn thinks(&mut self, pieces: u64) {
    for piece in 0..pieces {
      let words = format!("Clue {piece} of {} says that a row is lost.\n", self.steps);
      self.beat(self.at + 300 * piece, Moves::Thoughts, move |chat| {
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
      self.beat(self.at, Moves::Nothing, move |chat| {
        chat.calls(&begun, "read_file", json!({ "path": path }));
      });
      self.beat(self.at + time, Moves::Nothing, move |chat| chat.gives(&id, "1"));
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
    self.beat(at, Moves::Plan, move |chat| {
      chat.uses(&id, "update_plan", json!({ "plan": steps }), "Done.")
    });
    self.at += 200;
  }

  fn writes(&mut self) {
    let words = format!("After {} steps this is known.", self.steps);
    self.beat(self.at, Moves::Text, move |chat| chat.text(&words));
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
  plan: Option<Frame>,
  rows: usize,
}

#[derive(Clone, Copy, Debug)]
struct Frame {
  top: f32,
  height: f32,
}

impl Painted {
  fn stands_as(&self, other: &Self) -> bool {
    let is_same = |one: &f32, other: &f32| (one - other).abs() < 0.75;
    is_same(&self.work, &other.work)
      && match (self.plan, other.plan) {
        (Some(one), Some(other)) => is_same(&one.top, &other.top) && is_same(&one.height, &other.height),
        (one, other) => one.is_none() && other.is_none(),
      }
      && self.below.len() == other.below.len()
      && self
        .below
        .iter()
        .zip(&other.below)
        .all(|(one, other)| is_same(one, other))
  }

  fn is_lower_than(&self, other: &Self) -> f32 {
    self.work - other.work
  }

  /// The line at work, the plan above it and all that is below it, by the same.
  fn moved_as_one(&self, other: &Self) -> bool {
    let lower = self.is_lower_than(other);
    let back = Self {
      work: self.work - lower,
      below: self.below.iter().map(|y| y - lower).collect(),
      plan: self.plan.map(|plan| Frame {
        top: plan.top - lower,
        ..plan
      }),
      rows: self.rows,
    };
    back.stands_as(other)
  }
}

/// A plan or a text on its way to its height.
struct Coming {
  until: u64,
  ends_at: f32,
}

impl Coming {
  fn is_on_its_way(&self, before: &Painted, now: &Painted) -> bool {
    (before.work - 0.75..self.ends_at + 0.75).contains(&now.work)
  }
}

/// Of the line at work, which are the only ones of their size in the chat.
fn dots(screen: &mut Screen<'_>) -> Vec<RectCmd> {
  let view = screen.bounds("lines-in-sight");
  let is_dot = |rect: &&RectCmd| {
    let is_of_its_size = (rect.width - DOT).abs() < 0.01 && (rect.height - DOT).abs() < 0.01;
    is_of_its_size && (view.x..view.x + view.width).contains(&rect.x)
  };
  let mut dots: Vec<_> = screen.drawn().rects.iter().filter(is_dot).cloned().collect();
  dots.sort_by(|one, other| one.x.total_cmp(&other.x));
  dots
}

fn has_its_plan(stands: &Painted, is_there: bool) -> bool {
  let Some(plan) = stands.plan else { return !is_there };
  let top = stands.work - BELOW_THE_PLAN - A_PLAN;
  is_there && (plan.height - A_PLAN).abs() < 0.75 && (plan.top - top).abs() < 0.75
}

fn painted(screen: &mut Screen<'_>) -> Painted {
  let view = screen.bounds("lines-in-sight");
  let chat = shown(screen);
  let list = screen.drawn();
  let is_in_view =
    |x: f32, y: f32| (view.x..view.x + view.width).contains(&x) && (view.y..view.y + view.height).contains(&y);
  let middle = |glyph: &GlyphCmd| glyph.y + glyph.height / 2.0;
  let last = dots(screen).pop().expect("the line at work is always there");
  let first_letter = list
    .glyphs
    .iter()
    .filter(|glyph| is_in_view(glyph.x, glyph.y) && glyph.x > last.x && (middle(glyph) - last.y).abs() < LINE);
  let first_letter = first_letter.min_by(|one, other| one.x.total_cmp(&other.x));
  let work = middle(first_letter.expect("it says something"));
  let in_view = list.glyphs.iter().filter(|glyph| is_in_view(glyph.x, glyph.y));
  let mut below: Vec<_> = in_view.map(middle).filter(|y| *y > work + LINE).collect();
  below.sort_by(f32::total_cmp);
  below.dedup_by_key(|y| y.round());
  let is_a_frame =
    |rect: &&RectCmd| rect.stroke[0] > 0.0 && rect.width > 300.0 && is_in_view(rect.x, rect.y) && rect.y < work;
  let mut frames = list.rects.iter().filter(is_a_frame).map(|rect| Frame {
    top: rect.y,
    height: rect.height,
  });
  let plan = frames.next();
  assert!(frames.next().is_none(), "above the line only the plan has a frame");
  Painted {
    work,
    below,
    plan,
    rows: chat.lines.with_untracked(|lines| lines.len()) + usize::from(chat.thinking.with_untracked(Option::is_some)),
  }
}

fn begun_by(by: &Begun, mut chat: Conversation) -> Stage {
  chat.said("Now all of it.");
  chat.begins(by);
  chat.ends_at(scene::now());
  Stage::with(scene::world_with(chat))
}

fn plays_at_the_end(by: &Begun) {
  plays(by, long_before(), false);
}

fn plays_in_a_short_chat(by: &Begun) {
  let chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  plays(by, chat, true);
}

fn plays(by: &Begun, chat: Conversation, is_short: bool) {
  let score = thirty_steps();
  let stage = begun_by(by, chat);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  screen.settle();
  screen.hold_still();
  assert_eq!(score.steps, 30);
  let asked = screen
    .ids("message-")
    .into_iter()
    .rfind(|id| screen.text(id).contains("Now all of it."));
  let asked = asked.expect("the message is there");
  let stood_at_first = screen.bounds(&asked);
  let mut beats = score.beats.iter().peekable();
  let mut stood = painted(&mut screen);
  let mut told = BTreeSet::new();
  let (mut has_a_plan, mut coming) = (false, None::<Coming>);
  // Folding takes 160 ms.
  let (mut thinks, mut folds_until, mut pushed) = (false, 0, false);
  for now in (0..score.at).step_by(TICK as usize) {
    stage.chat(CSV, |chat| chat.at = scene::now() + now);
    let mut comes = None;
    while let Some(beat) = beats.next_if(|beat| beat.at <= now) {
      stage.chat(CSV, |chat| (beat.plays)(chat));
      comes = Some(beat.moves)
        .filter(|moves| matches!(moves, Moves::Plan | Moves::Text))
        .or(comes);
      has_a_plan |= beat.moves == Moves::Plan;
      if thinks && beat.moves != Moves::Thoughts {
        folds_until = now + 3 * TICK;
      }
      thinks = beat.moves == Moves::Thoughts;
    }
    let folds = now < folds_until;
    let stands_well = |stands: &Painted, stood: &Painted| {
      let lower = stands.is_lower_than(stood);
      let by_thoughts = is_short && (thinks && lower > 0.0 || folds && lower < 0.0);
      let by_a_step = is_short && stands.rows > stood.rows && (lower - A_ROW).abs() < 0.5;
      stands.stands_as(stood) || (by_thoughts || by_a_step) && stands.moved_as_one(stood)
    };
    for _ in 0..3 {
      stage.backstage.settle();
      screen.turn();
      let stands = painted(&mut screen);
      let on_its_way = match comes.take() {
        Some(Moves::Plan) if stood.plan.is_none() => Some(A_PLAN + 2.0 * AROUND_THE_PLAN - BETWEEN_PARTS),
        // The line of the last thought was there before, and has the steps in it now.
        Some(Moves::Text) => Some(A_TEXT),
        _ => None,
      };
      if let Some(room) = on_its_way {
        coming = Some(Coming {
          until: now + TICK,
          ends_at: stood.work + if is_short { room } else { 0.0 },
        });
      }
      assert!(
        coming.is_some() || has_its_plan(&stands, has_a_plan),
        "after {now} ms: {stands:?}"
      );
      match &coming {
        Some(coming) => assert!(
          coming.is_on_its_way(&stood, &stands),
          "after {now} ms: {stands:?}, before {stood:?}"
        ),
        None => {
          pushed |= !stands.stands_as(&stood);
          assert!(
            stands_well(&stands, &stood),
            "after {now} ms: {stands:?}, before {stood:?}"
          );
          assert!(
            stands.rows >= stood.rows,
            "after {now} ms: {stands:?}, before {stood:?}"
          );
        }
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
      ["Thinking", "Writing", " steps"]
        .iter()
        .filter(|word| says.contains(**word))
        .map(|word| (*word).to_owned()),
    );
    screen.wait(Duration::from_millis(TICK));
    let stands = painted(&mut screen);
    if let Some(on_its_way) = &coming {
      assert!(
        on_its_way.is_on_its_way(&stood, &stands),
        "after {now} ms: {stands:?}, before {stood:?}"
      );
      if now >= on_its_way.until {
        assert!(
          (stands.work - on_its_way.ends_at).abs() < 0.75,
          "after {now} ms: {stands:?}"
        );
        coming = None;
      }
    } else {
      assert!(
        stands_well(&stands, &stood),
        "after {now} ms: {stands:?}, before {stood:?}"
      );
    }
    assert!(
      coming.is_some() || has_its_plan(&stands, has_a_plan),
      "after {now} ms: {stands:?}"
    );
    stood = stands;
  }
  assert!(beats.next().is_none());
  assert!(told.len() > 10, "{told:?}");
  assert_eq!(pushed, is_short, "only there thoughts and steps push the line down");
  if is_short {
    assert_eq!(screen.bounds(&asked), stood_at_first, "it still fits");
  }
}

fn plays_for_who_has_scrolled_up(by: &Begun) {
  let stage = begun_by(by, long_before());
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
fn at_work_nothing_jumps_in_a_short_chat_with_claude_code() {
  plays_in_a_short_chat(&scene::claude());
}

#[test]
fn at_work_nothing_jumps_in_a_short_chat_with_codex() {
  plays_in_a_short_chat(&scene::codex());
}

#[test]
fn at_work_nothing_jumps_in_a_short_chat_with_a_chat_api() {
  plays_in_a_short_chat(&scene::deepseek_flash());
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
  begun_after(long_before(), words)
}

fn begun_after(mut chat: Conversation, words: &str) -> Stage {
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
fn at_work_what_is_open_stays_open_while_more_steps_come_and_until_a_text_folds_them() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    chat.text("I look.");
    searches(chat, "first");
    chat.gives("first", "a.rs:1: first");
  });
  screen.awaits("I look.");
  tabs_to(&mut screen, "at-work");
  assert_eq!(screen.said("at-work", "a11y_expanded").as_deref(), Some("false"));
  screen.key("Enter");
  screen.awaits("a.rs:1: first");
  screen.settle();
  let high = screen.bounds("at-work").height;
  for (at, step) in [(100, "second"), (200, "third")] {
    goes_to(&stage, at, |chat| {
      searches(chat, step);
      chat.gives(step, "b.rs:2: more");
    });
    let line = done_line(&mut screen, step);
    screen.settle();
    assert!(screen.bounds(&line).y > screen.bounds("at-work").y);
    assert_eq!(screen.focus().as_deref(), Some("at-work"));
    assert!(screen.has_ring());
    assert!(screen.shows("a.rs:1: first") && !screen.shows("b.rs:2: more"));
    assert_eq!(screen.bounds("at-work").height, high);
  }
  assert!(screen.text("at-work").contains("3 steps"), "{}", screen.text("at-work"));

  goes_to(&stage, 300, |chat| chat.text("There it is."));
  let folded = done_line(&mut screen, "Explored");
  screen.settle();
  assert!(screen.bounds(&folded).y < screen.bounds("at-work").y);
  assert!(!screen.text("at-work").contains("step"), "the count begins anew");
  assert_ne!(screen.said("at-work", "a11y_expanded").as_deref(), Some("true"));
  assert!(!screen.shows("a.rs:1: first"), "it has left the line at work");
  assert_eq!(screen.focus().as_deref(), Some("at-work"));
}

#[test]
fn at_work_a_list_that_was_only_looked_at_folds_at_a_text() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    for id in ["first", "second"] {
      searches(chat, id);
      chat.gives(id, "a.rs:1: a row");
    }
  });
  screen.awaits("2 steps");
  screen.click("at-work");
  done_line(&mut screen, "second");
  goes_to(&stage, 300, |chat| chat.text("There it is."));
  screen.awaits("There it is.");
  screen.settle();
  let folded = done_line(&mut screen, "Explored");
  assert_eq!(screen.said(&folded, "a11y_expanded").as_deref(), Some("false"));
}

fn folds_at_a_text(stage: &Stage, screen: &mut Screen<'_>) {
  goes_to(stage, 9000, |chat| chat.text("There it is."));
  screen.awaits("There it is.");
  screen.settle();
  let folded = screen
    .ids("step-")
    .into_iter()
    .find(|id| screen.said(id, "a11y_expanded").is_some());
  let folded = folded.expect("the steps have a line");
  assert_eq!(screen.said(&folded, "a11y_expanded").as_deref(), Some("false"));
}

#[test]
fn at_work_a_list_opened_after_one_read_folds_at_a_text() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    reads(chat, "first");
    chat.gives("first", "1");
  });
  screen.until("the read can be opened", |screen| {
    screen.said("at-work", "a11y_expanded").is_some()
  });
  screen.click("at-work");
  done_line(&mut screen, "first.rs");
  goes_to(&stage, 100, |chat| {
    reads(chat, "second");
    chat.gives("second", "1");
  });
  done_line(&mut screen, "second.rs");
  folds_at_a_text(&stage, &mut screen);
}

#[test]
fn at_work_a_list_in_which_calls_of_one_tool_come_together_folds_at_a_text() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  let uses = |chat: &mut Conversation, id: &str| {
    chat.calls(id, "mcp__github__get_issue", json!({ "number": 1 }));
    chat.gives(id, "An issue");
  };
  goes_to(&stage, 0, |chat| {
    reads(chat, "first");
    chat.gives("first", "1");
    uses(chat, "a");
  });
  screen.awaits("2 steps");
  screen.click("at-work");
  done_line(&mut screen, "first.rs");
  for (at, id) in [(100, "b"), (200, "c")] {
    goes_to(&stage, at, |chat| uses(chat, id));
    screen.settle();
  }
  screen.awaits("4 steps");
  screen.awaits("3 times");
  folds_at_a_text(&stage, &mut screen);
}

fn with_open_output() -> Stage {
  let stage = begun("Look.");
  goes_to(&stage, 0, |chat| {
    chat.text("I look.");
    searches(chat, "first");
    chat.gives("first", "a.rs:1: first");
  });
  stage
}

#[test]
fn at_work_no_answer_leaves_the_steps_where_they_are_and_open() {
  let stage = with_open_output();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  screen.awaits("I look.");
  tabs_to(&mut screen, "at-work");
  screen.key("Enter");
  screen.awaits("a.rs:1: first");
  screen.settle();
  screen.wait(Duration::from_secs(1));
  screen.hold_still();
  let stood = (screen.bounds("at-work"), painted(&mut screen).work);
  let is_as_before = |screen: &mut Screen<'_>, says: &str| {
    for _ in 0..12 {
      stage.backstage.settle();
      screen.turn();
      assert!(screen.shows("a.rs:1: first"), "{says}: {}", screen.texts());
      let at_work = screen.bounds("at-work");
      assert_eq!((at_work.y, at_work.height), (stood.0.y, stood.0.height), "{says}");
      assert!((painted(screen).work - stood.1).abs() < 0.75, "{says}");
      screen.wait(Duration::from_millis(TICK));
    }
    assert!(screen.text("at-work").contains(says), "{}", screen.text("at-work"));
    assert_eq!(screen.said("at-work", "a11y_expanded").as_deref(), Some("true"));
    assert_eq!(screen.focus().as_deref(), Some("at-work"));
    assert!(screen.ids("unanswered-").is_empty(), "it is said once");
  };
  for attempt in [2, 3] {
    goes_to(&stage, 1000, |chat| {
      let at = chat.at + 60_000;
      chat.step(Step::Retry {
        attempt,
        of: Some(4),
        at,
      });
    });
    is_as_before(&mut screen, &format!("attempt {attempt} of 4"));
  }
  goes_to(&stage, 3000, |chat| {
    chat.step(Step::SumsUp(SumsUp::Begun));
  });
  is_as_before(&mut screen, "Summing up");
  goes_to(&stage, 4000, |chat| {
    chat.step(Step::SumsUp(SumsUp::CameToNothing));
  });
  is_as_before(&mut screen, "Thinking");

  goes_to(&stage, 5000, |chat| {
    chat.step(Step::SumsUp(SumsUp::Begun));
    chat.step(Step::SumsUp(SumsUp::Done));
  });
  screen.awaits("has summed up");
  screen.settle();
  screen.rest();
  assert!(!screen.shows("a.rs:1: first"), "it has left the line at work");
}

fn asks_to_run(chat: &mut Conversation, command: &str) -> u64 {
  let call = ToolCall {
    id: command.to_owned(),
    tool: "run_command".to_owned(),
    arguments: json!({ "command": command }),
  };
  chat.step(Step::ToolCall(call.clone()));
  let approval = Approval {
    call,
    needs: Vec::new(),
    changes: Vec::new(),
    offers: Vec::new(),
  };
  chat.asks(who("Codex"), Question::Approval(approval))
}

fn searches_through_all(chat: &mut Conversation, round: &str) {
  for step in 0..12 {
    let id = format!("{round} {step}");
    searches(chat, &id);
    chat.gives(&id, &format!("a.rs:1: row of {id}"));
  }
}

fn with_a_plan_and_steps() -> Stage {
  let stage = begun("Look.");
  goes_to(&stage, 0, |chat| {
    chat.text("I look.");
    let steps = json!([
      { "step": "Find it", "status": "in_progress" },
      { "step": "Mend it", "status": "pending" },
      { "step": "Test it", "status": "pending" },
    ]);
    chat.uses("plan", "update_plan", json!({ "plan": steps }), "Done.");
    searches_through_all(chat, "first");
  });
  stage
}

fn stays_at_the_end(stage: &Stage, screen: &mut Screen<'_>, after: &str) {
  for _ in 0..12 {
    stage.backstage.settle();
    screen.turn();
    screen.wait(Duration::from_millis(TICK));
    assert!(!screen.is_there("lines-end"), "after {after}: {}", screen.texts());
  }
}

fn asks_which_rows(chat: &mut Conversation) {
  let labels = ["All", "None"].map(|label| ChoiceOption {
    label: label.to_owned(),
    description: String::new(),
  });
  let choice = Choice {
    question: "Which rows?".to_owned(),
    options: labels.into(),
    several: false,
  };
  chat.asks(who("Codex"), Question::Choices(vec![choice]));
}

fn shows_a_plan(chat: &mut Conversation) {
  let plan = ProposedPlan {
    title: "Skip blank lines".to_owned(),
    plan: "Both imports use one reader.".to_owned(),
  };
  chat.calls("present", "present_plan", json!(plan));
  chat.asks(who("Codex"), Question::Plan(plan));
}

type Leaves = (&'static str, fn(&mut Conversation));

fn all_reasons_to_leave_the_line() -> [Leaves; 7] {
  [
    ("a text", |chat| chat.text("There it is.")),
    ("an approval", |chat| _ = asks_to_run(chat, "build")),
    ("a question", asks_which_rows),
    ("a plan to accept", shows_a_plan),
    ("a summary", |chat| {
      chat.step(Step::SumsUp(SumsUp::Begun));
      chat.step(Step::SumsUp(SumsUp::Done));
    }),
    ("the end of the turn", |chat| chat.ends(Ended::Done)),
    ("Stop", |chat| chat.ends(Ended::Stopped)),
  ]
}

#[test]
fn at_work_open_steps_fold_whatever_they_leave_the_line_for_and_the_chat_stays_at_its_end() {
  for height in [600, 900] {
    for (reason, leaves) in all_reasons_to_leave_the_line() {
      let stage = with_a_plan_and_steps();
      let mut screen = Screen::on(&stage);
      screen.resize(1536, height);
      screen.open(CSV);
      screen.awaits("12 steps");
      screen.click("at-work");
      let last = done_line(&mut screen, "first 11");
      screen.settle();
      screen.wait(Duration::from_secs(1));
      screen.click(&last);
      screen.awaits("row of first 11");
      screen.settle();
      screen.scroll("lines", 2000.0);
      stays_at_the_end(&stage, &mut screen, "opening a step");

      goes_to(&stage, 1000, leaves);
      stays_at_the_end(&stage, &mut screen, reason);
      let grey = done_line(&mut screen, "Explored");
      assert_eq!(
        screen.said(&grey, "a11y_expanded").as_deref(),
        Some("false"),
        "{reason} at {height}"
      );
      assert!(!screen.shows("row of first 11"), "{reason} at {height}");
      let is_over = reason == "the end of the turn" || reason == "Stop";
      assert_eq!(screen.shows("Mend it"), !is_over, "{reason} at {height}");
      assert!(screen.shows("0 of 3 done"), "{reason} at {height}");

      screen.wait(Duration::from_secs(1));
      screen.click(&grey);
      done_line(&mut screen, "first 11");
      screen.settle();
      assert!(
        !screen.shows("row of first 11"),
        "it is folded as well, after {reason} at {height}"
      );
    }
  }
}

#[test]
fn at_work_steps_come_back_as_the_person_has_left_the_grey_line() {
  for opens in [false, true] {
    let stage = with_a_plan_and_steps();
    let mut screen = Screen::on(&stage);
    screen.resize(1536, 600);
    screen.open(CSV);
    screen.awaits("12 steps");
    screen.click("at-work");
    done_line(&mut screen, "first 11");
    screen.settle();
    screen.scroll("lines", 2000.0);
    let mut question = 0;
    goes_to(&stage, 1000, |chat| question = asks_to_run(chat, "build"));
    let grey = done_line(&mut screen, "Explored");
    screen.settle();
    screen.wait(Duration::from_secs(1));
    if opens {
      screen.click(&grey);
      done_line(&mut screen, "first 11");
      screen.settle();
      screen.scroll("lines", 2000.0);
    }
    stays_at_the_end(&stage, &mut screen, "an approval");
    goes_to(&stage, 5000, |chat| {
      chat.answered(question, Reply::Decision(Decision::Allow { offer: None }));
      chat.gives("build", "Exit code 0 after 1.0 s.");
    });
    screen.awaits_id("at-work");
    stays_at_the_end(&stage, &mut screen, "a yes");
    let is_open = if opens { "true" } else { "false" };
    assert_eq!(screen.said("at-work", "a11y_expanded").as_deref(), Some(is_open));
    assert_eq!(screen.shows("first 5"), opens, "{}", screen.texts());
  }
}

#[test]
fn at_work_steps_that_fold_move_nothing_for_who_reads_further_up() {
  for height in [600, 900] {
    for (reason, leaves) in all_reasons_to_leave_the_line() {
      let stage = with_a_plan_and_steps();
      let mut screen = Screen::on(&stage);
      screen.resize(1536, height);
      screen.open(CSV);
      screen.awaits("12 steps");
      screen.click("at-work");
      done_line(&mut screen, "first 11");
      screen.settle();
      screen.scroll("lines", 2000.0);
      screen.settle();
      screen.scroll("lines", -900.0);
      screen.awaits_id("lines-end");
      screen.settle();
      let view = screen.bounds("lines-in-sight");
      let replies = screen.ids("reply-").into_iter();
      let seen: Vec<_> = replies
        .map(|id| (screen.bounds(&id), id))
        .filter(|(at, _)| at.y >= view.y && at.y + at.height <= view.y + view.height)
        .collect();
      assert!(!seen.is_empty(), "{reason} at {height}");
      goes_to(&stage, 1000, leaves);
      for _ in 0..12 {
        stage.backstage.settle();
        screen.turn();
        for (stood, id) in &seen {
          assert_eq!(screen.bounds(id), *stood, "{id} after {reason} at {height}");
        }
        screen.wait(Duration::from_millis(TICK));
      }
    }
  }
}

/// By their place, without those that stand within another row.
fn rows(screen: &mut Screen<'_>) -> Vec<(String, ElementRect)> {
  let left = screen.bounds("message").x + 20.0;
  let ids = ["message-", "reply-", "step-", "plan"]
    .iter()
    .flat_map(|begin| screen.ids(begin));
  let is_a_row = |id: &String| {
    let mut parts = id.split('-').skip(1);
    parts.next().is_none_or(|number| number.parse::<u64>().is_ok())
  };
  let ids: Vec<_> = ids.filter(is_a_row).collect();
  let rows = ids
    .into_iter()
    .filter_map(|id| Some((id.clone(), screen.laid_out(&id)?)));
  let mut rows: Vec<_> = rows
    .filter(|(id, at)| !id.starts_with("step-") || at.x == left)
    .collect();
  rows.extend(screen.laid_out("at-work").map(|at| ("at-work".to_owned(), at)));
  rows.sort_by(|(_, one), (_, other)| one.y.total_cmp(&other.y));
  rows
}

/// First to the top, for below the last line there can be room.
fn scrolls_to_the_end(screen: &mut Screen<'_>) {
  for by in [-1_000_000.0, 1_000_000.0] {
    screen.scroll("lines", by);
    screen.settle();
  }
}

fn moves_nothing(stage: &Stage, screen: &mut Screen<'_>, when: &str, plays: impl FnOnce(&mut Conversation)) {
  let view = screen.bounds("lines");
  let mut stood = rows(screen);
  stood.retain(|(_, at)| at.y < view.y + view.height && at.y + at.height > view.y);
  goes_to(stage, 1000, plays);
  let mut frames = Vec::new();
  for _ in 0..12 {
    stage.backstage.settle();
    screen.turn();
    frames.push(rows(screen));
    screen.wait(Duration::from_millis(TICK));
  }
  let place = |frame: &[(String, ElementRect)], row: &str| {
    let mut rows = frame.iter();
    rows.find_map(|(id, at)| (id == row).then_some(*at))
  };
  let last = frames.last().unwrap();
  let left = stood.iter().find(|(row, _)| place(last, row).is_some());
  let (row, stood) = left.unwrap_or_else(|| panic!("{when}: nothing is left of {stood:?} in {last:?}"));
  if row == "at-work" && place(last, row).is_some_and(|at| stood.y + at.height <= view.y) {
    assert!(
      !screen.is_there("lines-end"),
      "{when}: only its open steps were in view, and it is folded"
    );
    return;
  }
  let stands: Vec<_> = frames.iter().map(|frame| place(frame, row).map(|at| at.y)).collect();
  assert_eq!(stands, vec![Some(stood.y); stands.len()], "{when}: {row}");
}

fn plays_with_open_steps(above_the_end: f32) {
  for (height, thinks) in [(600, false), (600, true), (900, false), (900, true)] {
    let stage = begun("Look.");
    let mut screen = Screen::on(&stage);
    screen.resize(1536, height);
    screen.open(CSV);
    goes_to(&stage, 0, |chat| {
      chat.text("I look.");
      let steps = json!([{ "step": "Find it", "status": "in_progress" }, { "step": "Mend it", "status": "pending" }]);
      chat.uses("plan", "update_plan", json!({ "plan": steps }), "Done.");
      if thinks {
        chat.step(Step::Thought("A clue says that a row is lost.\n".repeat(6)));
      }
      searches_through_all(chat, "first");
    });
    screen.awaits("12 steps");
    if thinks {
      let thought = done_line(&mut screen, "Thought");
      screen.click(&thought);
      screen.awaits("A clue says");
    }
    screen.click("at-work");
    done_line(&mut screen, "first 11");
    let plays = |screen: &mut Screen<'_>, when: &str, plays: &mut dyn FnMut(&mut Conversation)| {
      scrolls_to_the_end(screen);
      screen.scroll("lines", -above_the_end);
      screen.settle();
      let when = format!("{when}, {above_the_end} above the end at {height}, with a thought: {thinks}");
      if above_the_end == 0.0 {
        goes_to(&stage, 1000, plays);
        stays_at_the_end(&stage, screen, &when);
      } else {
        assert!(screen.is_there("lines-end"), "{when}");
        moves_nothing(&stage, screen, &when, plays);
      }
    };
    let opens_the_grey_line = |screen: &mut Screen<'_>| {
      scrolls_to_the_end(screen);
      let grey = done_line(screen, "12 searches");
      screen.wait(Duration::from_secs(1));
      screen.click(&grey);
      screen.settle();
      assert_eq!(screen.said(&grey, "a11y_expanded").as_deref(), Some("true"));
    };

    let mut question = 0;
    plays(&mut screen, "an approval", &mut |chat| {
      question = asks_to_run(chat, "build")
    });
    opens_the_grey_line(&mut screen);
    plays(&mut screen, "the yes", &mut |chat| {
      chat.answered(question, Reply::Decision(Decision::Allow { offer: None }));
      chat.gives("build", "Exit code 0 after 1.0 s.");
    });
    scrolls_to_the_end(&mut screen);
    assert_eq!(screen.said("at-work", "a11y_expanded").as_deref(), Some("true"));
    plays(&mut screen, "a text", &mut |chat| chat.text("There it is."));
    opens_the_grey_line(&mut screen);
    plays(&mut screen, "the end of the turn", &mut |chat| chat.ends(Ended::Done));
  }
}

#[test]
fn at_work_open_steps_move_nothing_for_who_reads_at_the_top() {
  plays_with_open_steps(1_000_000.0);
}

#[test]
fn at_work_open_steps_move_nothing_for_who_reads_in_the_middle() {
  for above_the_end in [200.0, 60.0] {
    plays_with_open_steps(above_the_end);
  }
}

#[test]
fn at_work_room_below_a_chat_that_got_shorter_goes_as_one_scrolls_or_writes() {
  for writes in [false, true] {
    let stage = with_a_plan_and_steps();
    let mut screen = Screen::on(&stage);
    screen.resize(1536, 600);
    screen.open(CSV);
    screen.awaits("12 steps");
    screen.click("at-work");
    done_line(&mut screen, "first 11");
    scrolls_to_the_end(&mut screen);
    screen.scroll("lines", -200.0);
    screen.settle();
    moves_nothing(&stage, &mut screen, "a text", |chat| chat.text("There it is."));
    let stood = screen.bounds("at-work").y;
    if writes {
      stage.chat(CSV, |chat| chat.said("Go on."));
    } else {
      scrolls_to_the_end(&mut screen);
    }
    screen.settle();
    assert!(!screen.is_there("lines-end"));
    if !writes {
      let (last, view) = (screen.bounds("at-work"), screen.bounds("lines-in-sight"));
      let below = view.y + view.height - last.y - last.height;
      assert!(last.y > stood, "{last:?}, before {stood}");
      assert!((0.0..60.0).contains(&below), "{last:?} in {view:?}");
    }
  }
}

#[test]
fn at_work_the_scrollbar_only_gets_shorter_while_a_text_is_written() {
  const MOST_AT_ONCE: f32 = 60.0;
  for above_the_end in [60.0, 1500.0] {
    let stage = begun("Tell me.");
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    goes_to(&stage, 0, |chat| chat.text("It begins here."));
    screen.awaits("It begins here.");
    scrolls_to_the_end(&mut screen);
    screen.scroll("lines", -above_the_end);
    screen.settle();
    assert!(screen.is_there("lines-end"));
    let of = TranscriptProps {
      chat: shown(&screen),
      helper: None,
    };
    let scroll = reading_of(&of).scrolled().scroll.clone();
    let (mut high, stood) = (scroll.content_height(), scroll.scroll_y());
    let began = high;
    for piece in 1..=30 {
      let words = match piece % 6 {
        0 => format!("\n\nPart {piece} begins."),
        _ => format!(" And there is more to say about piece {piece} of the timetable, which goes on."),
      };
      goes_to(&stage, piece * TICK, |chat| chat.text(&words));
      for _ in 0..4 {
        stage.backstage.settle();
        screen.turn();
        let now = scroll.content_height();
        assert!(
          (high..=high + MOST_AT_ONCE).contains(&now),
          "piece {piece}, {above_the_end} above the end: {now} after {high}"
        );
        assert_eq!(scroll.scroll_y(), stood, "piece {piece}, {above_the_end} above the end");
        high = now;
      }
      screen.wait(Duration::from_millis(TICK));
    }
    // Further up the line of the text is not built, and is as high as it was.
    if above_the_end < 100.0 {
      assert!(high > began + 100.0, "{high} after {began}");
    }
  }
}

fn top_of_the_plan(screen: &mut Screen<'_>) -> Option<f32> {
  let mut ids = screen.ids("plan-").into_iter();
  let id = ids.rfind(|id| id.ends_with("-block"));
  id.and_then(|id| screen.laid_out(&id)).map(|at| at.y)
}

fn begun_as_the_first_turn() -> Stage {
  begun_after(Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0), "Look.")
}

/// The searches have been above the plan, which has less above it than there was in view once they are below it.
fn says_yes_in_the_first_turn(
  stage: &Stage,
  screen: &mut Screen<'_>,
  searched: usize,
  above_the_plan: f32,
  when: &str,
) {
  screen.open(CSV);
  let mut question = 0;
  goes_to(stage, 0, |chat| {
    let steps = json!([{ "step": "Find it", "status": "in_progress" }, { "step": "Mend it", "status": "pending" }]);
    chat.uses("plan", "update_plan", json!({ "plan": steps }), "Done.");
    for step in 1..=searched {
      let id = format!("search {step}");
      searches(chat, &id);
      chat.gives(&id, "a.rs:1: a row");
    }
    question = asks_to_run(chat, "build");
  });
  let grey = done_line(screen, &format!("{searched} searches"));
  screen.settle();
  screen.click(&grey);
  done_line(screen, &format!("search {searched}"));
  scrolls_to_the_end(screen);
  let to = top_of_the_plan(screen).unwrap() - screen.bounds("lines").y - above_the_plan;
  screen.scroll("lines", to);
  screen.settle();
  let stood = top_of_the_plan(screen);
  assert_eq!(stood, Some(screen.bounds("lines").y + above_the_plan), "{when}");
  assert!(screen.is_there("lines-end"), "{when}: it is not at the end");
  moves_nothing(stage, screen, when, |chat| {
    chat.answered(question, Reply::Decision(Decision::Allow { offer: None }));
    chat.gives("build", "Exit code 0 after 1.0 s.");
  });
  assert_eq!(top_of_the_plan(screen), stood, "{when}");
}

fn above_the_first_message(screen: &mut Screen<'_>) -> f32 {
  let first = screen
    .ids("message-")
    .into_iter()
    .find(|id| screen.text(id).contains("Look."));
  screen.bounds(&first.unwrap()).y - screen.bounds("lines").y
}

#[test]
fn at_work_the_end_is_reached_past_the_room_above_the_first_line() {
  for searched in [8, 9, 11, 14] {
    for by in ["the button", "a key", "a message"] {
      let stage = begun_as_the_first_turn();
      let mut screen = Screen::on(&stage);
      screen.resize(1536, 600);
      let when = format!("{by} after {searched} searches");
      says_yes_in_the_first_turn(&stage, &mut screen, searched, 250.0, &when);
      assert!(above_the_first_message(&mut screen) > 100.0, "{when}: there is room");
      assert!(screen.is_there("lines-end"), "{when}");
      match by {
        "the button" => screen.click("lines-end"),
        "a key" => {
          screen.click("lines");
          screen.key("End");
        }
        _ => {
          screen.click("message-text");
          screen.write("Go on.");
          screen.key("Enter");
        }
      }
      screen.settle();
      screen.wait(Duration::from_secs(1));
      stays_at_the_end(&stage, &mut screen, &when);
      let last = done_line(&mut screen, "build");
      assert!(screen.in_view(&last), "{when}: {}", screen.texts());
      screen.scroll("lines", -1_000_000.0);
      screen.settle();
      assert!(above_the_first_message(&mut screen) < 60.0, "{when}: the room is gone");
    }
  }
}

#[test]
fn at_work_a_plan_in_the_first_turn_stays_where_it_was_when_the_steps_above_it_go() {
  for (height, above_the_plan) in [(600, 250.0), (900, 600.0), (900, 700.0)] {
    let stage = begun_as_the_first_turn();
    let mut screen = Screen::on(&stage);
    screen.resize(1536, height);
    let when = format!("the yes in the first turn, {above_the_plan} above the plan at {height}");
    says_yes_in_the_first_turn(&stage, &mut screen, 36, above_the_plan, &when);

    for by in [40.0; 20] {
      let before = top_of_the_plan(&mut screen).unwrap();
      screen.scroll("lines", by);
      for _ in 0..4 {
        screen.turn();
        assert_eq!(
          top_of_the_plan(&mut screen),
          Some(before - by),
          "{when}: it goes as far as one scrolls"
        );
      }
      if before < -200.0 {
        break;
      }
    }
    screen.scroll("lines", -1_000_000.0);
    screen.settle();
    assert!(
      above_the_first_message(&mut screen) < 60.0,
      "{when}: nothing is left above it"
    );
  }
}

#[test]
fn at_work_open_steps_leave_a_chat_at_its_end() {
  plays_with_open_steps(0.0);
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
fn at_work_several_at_once_open_together_and_stay_open() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  let all = ["first", "second", "third"];
  goes_to(&stage, 0, |chat| all.iter().for_each(|id| searches(chat, id)));
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("3 steps");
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
  goes_to(&stage, 500, |chat| chat.gives("first", "a.rs:1: first"));
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("3 steps");
  assert!(screen.text("at-work").contains("second"));
  assert_eq!(screen.said("at-work", "a11y_expanded").as_deref(), Some("true"));
  assert_eq!(screen.bounds("at-work").height, high);
  goes_to(&stage, 1000, |chat| {
    chat.gives("second", "b.rs:2: second");
    chat.gives("third", "c.rs:3: third");
  });
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("Thinking");
  assert!(screen.text("at-work").contains("3 steps"));
  assert_eq!(screen.said("at-work", "a11y_expanded").as_deref(), Some("true"));
  assert_eq!(own(&screen), [true; 3], "{}", screen.texts());
  goes_to(&stage, 1500, |chat| searches(chat, "fourth"));
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("4 steps");
  assert_eq!(screen.bounds("at-work").height, high);
}

#[test]
fn at_work_says_what_a_command_does_and_opens_the_command_first() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    says_and_runs(chat, 1, "cargo clippy", "Checks for\n warnings");
    chat.prints(1, "Checking\n");
  });
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("Checks for warnings");
  assert!(!screen.shows("cargo clippy") && !screen.shows("Running"));
  screen.click("at-work");
  screen.awaits("Checking");
  let opened = screen.texts();
  let (command, output) = (opened.find("cargo clippy"), opened.find("Checking"));
  assert!(command.unwrap() < output.unwrap(), "{opened}");
  let copy = screen.ids("step-").into_iter().find(|id| id.ends_with("-command-copy"));
  screen.click(&copy.expect("the command can be copied"));
  assert_eq!(screen.copied().as_deref(), Some("cargo clippy"));
  assert_eq!(opened.matches("Checks for warnings").count(), 1, "{opened}");
  let command = screen.ids("step-").into_iter().find(|id| id.ends_with("-command"));
  let command = screen.bounds(&command.expect("the command is there"));
  assert_eq!(command.x, screen.bounds("at-work").x);
  screen.picture("at-work-says");
  screen.click("at-work");
  screen.until("it is folded", |screen| !screen.shows("Checking"));
  screen.wait(Duration::from_secs(1));
  screen.click("at-work");
  screen.awaits("Checking");

  goes_to(&stage, 1000, |chat| {
    is_done(chat, 1);
    searches(chat, "second");
  });
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("2 steps");
  done_line(&mut screen, "Checks for warnings");
  assert!(screen.shows("Checking"), "what was open stays open");
}

/// The time behind the words is always as bright.
fn brightest_word(screen: &mut Screen<'_>) -> f32 {
  const BEGINS: f32 = 60.0;
  let (at, list) = (screen.bounds("at-work"), screen.drawn());
  let letters = list
    .glyphs
    .iter()
    .filter(|glyph| (at.x..at.x + BEGINS).contains(&glyph.x) && (at.y..at.y + at.height).contains(&glyph.y));
  let seen = letters.map(|glyph| {
    let around = list.layers.iter();
    let around = around.filter(|layer| (layer.start_order..layer.end_order).contains(&glyph.order));
    glyph.color[3] * around.map(|layer| layer.opacity).product::<f32>()
  });
  seen.fold(0.0, f32::max)
}

#[test]
fn at_work_words_of_the_agent_pass_over_after_a_yes_as_ours_do() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  let mut question = 0;
  goes_to(&stage, 0, |chat| {
    let arguments = json!({ "command": "cargo test", "description": "Runs the tests" });
    let call = ToolCall {
      id: "says-1".to_owned(),
      tool: "run_command".to_owned(),
      arguments,
    };
    chat.step(Step::ToolCall(call.clone()));
    let approval = Approval {
      call,
      needs: Vec::new(),
      changes: Vec::new(),
      offers: Vec::new(),
    };
    question = chat.asks(who("Codex"), Question::Approval(approval));
  });
  screen.settle();
  screen.wait(Duration::from_millis(500));
  goes_to(&stage, 500, |chat| {
    chat.answered(question, Reply::Decision(Decision::Allow { offer: None }));
  });
  screen.settle();
  screen.awaits("Thinking");
  screen.hold_still();
  screen.after(PASSES_OVER);
  let whole = brightest_word(&mut screen);
  let passes_over = |screen: &mut Screen, words: &str| {
    screen.settle();
    screen.wait(Duration::from_millis(500));
    screen.awaits(words);
    screen.after(PASSES_OVER / 4);
    let on_its_way = brightest_word(screen);
    assert!(on_its_way > 0.0 && on_its_way < whole - 0.05, "{words}: {on_its_way}");
    screen.after(PASSES_OVER);
    assert_eq!(brightest_word(screen), whole, "{words}");
  };
  passes_over(&mut screen, "Runs the tests");
  goes_to(&stage, 1500, |chat| chat.gives("says-1", "Exit code 0 after 1.0 s."));
  passes_over(&mut screen, "Thinking");
}

#[test]
fn at_work_has_the_words_of_the_command_that_has_run_longest() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    for (task, says) in [
      (1, "Checks for warnings"),
      (2, "Runs the tests"),
      (3, "Builds the pages"),
    ] {
      says_and_runs(chat, task, "cargo x", says);
      chat.at += 10;
    }
  });
  screen.settle();
  screen.wait(Duration::from_millis(600));
  screen.awaits("3 steps");
  assert!(screen.shows("Checks for warnings"));
  assert!(!screen.shows("Runs the tests") && !screen.shows("Builds the pages"));
}

fn says_and_runs(chat: &mut Conversation, task: u32, command: &str, says: &str) {
  let call = format!("says-{task}");
  chat.calls(&call, "run_command", json!({"command": command, "description": says}));
  chat.runs(Task {
    id: task,
    who: who("Codex"),
    call,
    command: command.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: Some(says.to_owned()),
    background: false,
    begun: chat.at,
    state: TaskState::Running,
  });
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
fn at_work_a_thought_that_is_over_folds_in_140_ms() {
  let stage = thinks_aloud();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits("Clue 7");
  screen.settle();
  screen.hold_still();
  is_over(&stage);
  screen.awaits_id("folds-away");
  screen.after(Duration::ZERO);
  let line = done_line(&mut screen, "Thought");
  let mut high = Vec::new();
  while screen.is_there("folds-away") {
    let (folds, line) = (screen.bounds("folds-away"), screen.bounds(&line));
    high.push(folds.y + folds.height - line.y - line.height);
    assert!(high.len() < 40, "{high:?}");
    screen.after(Duration::from_millis(16));
  }
  assert!(high.len() >= 8, "{high:?}");
  assert!(high.is_sorted_by(|one, next| one >= next), "{high:?}");
  assert!(high[high.len() / 2] < high[0], "{high:?}");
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
fn at_work_the_line_is_the_last_below_the_plan_in_every_window() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    chat.text("I look for it.");
    reads(chat, "before");
    chat.gives("before", "1");
    let plan = json!([
      { "step": "Find the row that is lost", "status": "completed" },
      { "step": "Keep the last row", "status": "in_progress" },
      { "step": "Add a test", "status": "pending" },
    ]);
    let plan = json!({ "headline": "Keep the last row of a CSV file", "plan": plan });
    chat.uses("plan", "update_plan", plan, "Done.");
    ["first", "second", "third"].iter().for_each(|id| searches(chat, id));
  });
  screen.settle();
  screen.wait(Duration::from_secs(4));
  screen.awaits("4 steps");
  let middle = |at: ElementRect| at.y + at.height / 2.0;
  for (name, size) in [("wide", (1440, 900)), ("narrow", (640, 600))] {
    screen.resize(size.0, size.1);
    screen.settle();
    screen.scroll("lines", 1_000_000.0);
    screen.settle();
    let reply = screen.ids("reply-").pop().expect("there is a text");
    let frame = |id: &String| id.starts_with("plan-") && id.ends_with("-block");
    let plan = screen.ids("plan-").into_iter().find(frame).expect("the plan is there");
    let [text, plan, work] = [&reply, &plan, "at-work"].map(|id| screen.bounds(id));
    assert_eq!(plan.y - (text.y + text.height), 16.0, "{name}: {text:?} {plan:?}");
    assert_eq!(work.y - (plan.y + plan.height), 16.0, "{name}: {plan:?} {work:?}");
    assert_eq!(screen.sticks_out_of("at-work"), Vec::<String>::new());
    screen.picture(&format!("at-work-{name}"));
    screen.click("at-work");
    let before = done_line(&mut screen, "before");
    assert!(middle(screen.bounds(&before)) > middle(screen.bounds("at-work")));
    screen.picture(&format!("at-work-open-{name}"));
    screen.click("at-work");
    screen.settle();
  }
}

#[test]
fn at_work_the_dots_move_in_the_colour_of_the_agent_and_stand_still_without_motion() {
  let mut colours = Vec::new();
  for by in [scene::claude(), scene::codex(), scene::deepseek_flash()] {
    let stage = begun_by(&by, long_before());
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    screen.awaits_id("at-work");
    screen.settle();
    screen.hold_still();
    let high = |screen: &mut Screen<'_>| dots(screen).iter().map(|dot| dot.y).collect::<Vec<_>>();
    let stood = high(&mut screen);
    assert_eq!(stood.len(), 3);
    let moved = (0..12).any(|_| {
      screen.after(Duration::from_millis(100));
      high(&mut screen) != stood
    });
    assert!(moved, "{}", by.agent);
    screen.reduce_motion();
    screen.rest();
    let still = dots(&mut screen);
    let work = screen.bounds("at-work");
    for dot in &still {
      assert_eq!(dot.y + dot.height / 2.0, work.y + work.height / 2.0);
      assert_eq!(dot.color, still[0].color);
    }
    screen.after(Duration::from_millis(400));
    assert_eq!(high(&mut screen), still.iter().map(|dot| dot.y).collect::<Vec<_>>());
    colours.push(still[0].color);
  }
  colours.dedup();
  assert_eq!(colours.len(), 3, "{colours:?}");
}

#[test]
fn at_work_at_the_end_the_sum_of_the_turn_stands_beside_the_buttons_and_the_failed_step_is_found() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    searches(chat, "first");
    chat.gives("first", "a.rs:1: first");
    chat.text("I look further.");
    searches(chat, "second");
  });
  goes_to(&stage, 65_000, |chat| {
    chat.fails("second", "It broke.");
    chat.text("It does not work.");
  });
  screen.awaits("It does not work.");
  assert!(!screen.ids("under-").iter().any(|id| id.ends_with("-sum")));
  goes_to(&stage, 65_000, |chat| chat.ends(Ended::Done));
  screen.until("the turn is over", |screen| !screen.is_there("at-work"));
  screen.settle();
  let sum = screen.ids("under-").into_iter().find(|id| id.ends_with("-sum"));
  let sum = screen.text(&sum.expect("the sum is there"));
  assert!(sum.contains("2 steps") && sum.contains("1 min 5 s"), "{sum}");
  let failed = done_line(&mut screen, "failed");
  screen.click(&failed);
  screen.awaits("It broke.");
}

fn task(chat: &Conversation, id: u32, call: String, command: &str) -> Task {
  Task {
    id,
    who: who("Codex"),
    call,
    command: command.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: None,
    background: false,
    begun: chat.at,
    state: TaskState::Running,
  }
}

fn prints(chat: &mut Conversation, task: u32, command: &str) {
  let call = format!("call-{task}");
  chat.calls(&call, "run_command", json!({ "command": command }));
  chat.runs(self::task(chat, task, call, command));
  chat.prints(task, &format!("{command} says this\n"));
}

fn is_done(chat: &mut Conversation, task: u32) {
  chat.is_over(task, 0);
  chat.gives(&format!("call-{task}"), "Exit code 0 after 1.0 s.");
}

#[test]
fn at_work_what_opened_steps_have_printed_stays_until_a_text_and_is_then_folded_in_the_grey_line() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    prints(chat, 1, "build");
    prints(chat, 2, "check");
    prints(chat, 3, "test");
  });
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("3 steps");
  screen.click("at-work");
  for command in ["build", "check", "test"] {
    // The lines come to stand where the one before was pressed, and two presses there are a double click.
    screen.wait(Duration::from_secs(1));
    let line = done_line(&mut screen, command);
    screen.click(&line);
    screen.awaits(&format!("{command} says this"));
  }
  for (task, at) in [(1, 500), (3, 1000)] {
    goes_to(&stage, at, |chat| is_done(chat, task));
    screen.settle();
    screen.wait(Duration::from_millis(500));
    screen.settle();
    for command in ["build", "check", "test"] {
      assert!(
        screen.shows(&format!("{command} says this")),
        "{task}: {}",
        screen.texts()
      );
    }
  }
  assert!(screen.text("at-work").contains("check"));
  goes_to(&stage, 1500, |chat| is_done(chat, 2));
  screen.settle();
  screen.wait(Duration::from_secs(1));
  screen.settle();
  assert!(!screen.shows("Ran 3 commands"));
  goes_to(&stage, 2500, |chat| chat.text("All is well."));
  let line = done_line(&mut screen, "Ran 3 commands");
  screen.settle();
  assert_eq!(screen.said(&line, "a11y_expanded").as_deref(), Some("false"));
  assert!(!screen.shows("says this"));
  screen.wait(Duration::from_secs(1));
  screen.click(&line);
  for command in ["build", "check", "test"] {
    let line = done_line(&mut screen, &format!("Ran {command}"));
    screen.click(&line);
    screen.awaits(&format!("{command} says this"));
  }
}

struct AtTheEnd {
  reply_stood_at: Vec<f32>,
  reason_is_lower_by: f32,
  reason_is_high: f32,
}

fn ends_after(begins: impl FnOnce(&mut Conversation), how: &Ended) -> AtTheEnd {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, begins);
  screen.awaits("Here it is, but");
  screen.settle();
  let work = screen.bounds("at-work");
  let reply = screen.ids("reply-").pop().expect("there is a reply");
  let mut stood = vec![screen.bounds(&reply).y];
  goes_to(&stage, 1000, |chat| chat.ends(how.clone()));
  let end = |screen: &Screen<'_>| {
    let whole = |id: &String| id["end-".len()..].parse::<u64>().is_ok();
    screen.ids("end-").into_iter().find(whole)
  };
  screen.until("the turn is over", |screen| {
    let is_there = screen.is_there("at-work");
    assert_ne!(is_there, end(screen).is_some(), "one of the two is there in each frame");
    stood.push(screen.bounds(&reply).y);
    !is_there
  });
  for _ in 0..5 {
    screen.settle();
    stood.push(screen.bounds(&reply).y);
    screen.wait(Duration::from_millis(100));
  }
  let end = end(&screen).unwrap();
  let end = screen.bounds(&end);
  let middle = |y: f32, height: f32| y + height / 2.0;
  let moved = middle(end.y, end.height) - middle(work.y, work.height);
  stood.dedup();
  for width in [1440, 640] {
    screen.resize(width, 600);
    screen.settle();
    screen.picture(&format!("at-work-ended-{width}"));
    assert_eq!(screen.sticks_out_of("lines"), Vec::<String>::new(), "{how:?}");
  }
  let copy = screen.ids("under-").into_iter().rfind(|id| id.ends_with("-copy"));
  screen.click(&copy.expect("the reply can be copied"));
  assert_eq!(screen.copied().as_deref(), Some("Here it is, but"));
  AtTheEnd {
    reply_stood_at: stood,
    reason_is_lower_by: moved,
    reason_is_high: end.height,
  }
}

#[test]
fn at_work_an_opened_step_that_is_over_is_opened_and_closed_only_in_the_list() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| {
    prints(chat, 1, "build");
    prints(chat, 2, "check");
    prints(chat, 3, "test");
  });
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("3 steps");
  screen.click("at-work");
  let build = done_line(&mut screen, "build");
  let times = |screen: &mut Screen<'_>| screen.texts().matches("build says this").count();
  for (task, at) in [(1, 500), (3, 1000), (2, 1500)] {
    goes_to(&stage, at, |chat| is_done(chat, task));
    screen.settle();
    screen.wait(Duration::from_millis(500));
    screen.settle();
    for count in [1, 0] {
      screen.click(&build);
      screen.settle();
      assert_eq!(times(&mut screen), count, "{task}: {}", screen.texts());
      assert!(!screen.shows("check says this"));
    }
    let mut ids = screen.ids("step-");
    let all = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), all);
  }
}

#[test]
fn at_work_what_is_open_stays_while_the_next_step_is_not_told_of_yet() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  goes_to(&stage, 0, |chat| prints(chat, 1, "build"));
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("build");
  screen.click("at-work");
  screen.awaits("build says this");
  goes_to(&stage, 900, |chat| prints(chat, 2, "check"));
  goes_to(&stage, 1000, |chat| is_done(chat, 1));
  for _ in 0..10 {
    screen.settle();
    assert_eq!(
      screen.texts().matches("build says this").count(),
      1,
      "{}",
      screen.texts()
    );
    screen.wait(Duration::from_millis(100));
  }
  let next = done_line(&mut screen, "check");
  assert!(!screen.shows("check says this"), "the next one waits to be opened");
  screen.click(&next);
  screen.awaits("check says this");
  assert!(screen.shows("build says this"));
}

#[test]
fn at_work_why_a_turn_has_ended_takes_the_place_of_the_line_whatever_the_reason() {
  let failed = |why: &str| {
    Ended::Failed(Failure {
      kind: FailureKind::Other,
      told: Told::said(why),
    })
  };
  let long = "The server closed the connection. ".repeat(20) + "\nThat is all it says.";
  for how in [Ended::Stopped, Ended::Interrupted, failed("It broke."), failed(&long)] {
    let after_a_text = ends_after(|chat| chat.text("Here it is, but"), &how);
    let after_a_step = ends_after(
      |chat| {
        chat.text("Here it is, but");
        searches(chat, "first");
        chat.gives("first", "a.rs:1: first");
      },
      &how,
    );
    for (end, rows) in [(after_a_text, 0.0), (after_a_step, A_ROW)] {
      let stood = end.reply_stood_at;
      let moved = stood[0] - stood[stood.len() - 1];
      assert_eq!(moved, rows, "only the line of the step pushes it up: {stood:?} {how:?}");
      assert!(stood.len() <= 2, "{stood:?} {how:?}");
      assert_eq!((end.reason_is_lower_by, end.reason_is_high), (0.0, 28.0), "{how:?}");
    }
  }
}

#[test]
fn at_work_the_line_stands_close_below_a_text_and_stays_there_when_a_step_is_over() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  screen.settle();
  goes_to(&stage, 0, |chat| chat.text("I look for it."));
  screen.awaits("I look for it.");
  screen.settle();
  let reply = screen.ids("reply-").pop().expect("there is a reply");
  let (text, work) = (screen.bounds(&reply), screen.bounds("at-work"));
  assert_eq!(text.y + text.height + 12.0, work.y, "nothing is left free between them");
  goes_to(&stage, 0, |chat| {
    searches(chat, "first");
    chat.gives("first", "a.rs:1: first");
  });
  screen.wait(Duration::from_millis(500));
  screen.settle();
  assert_eq!(screen.bounds("at-work").y, work.y);
  assert_eq!(screen.bounds(&reply), text);
  goes_to(&stage, 1000, |chat| chat.text("There it is."));
  let folded = done_line(&mut screen, "first");
  screen.settle();
  assert_eq!(screen.bounds("at-work").y, work.y);
  let next = screen.ids("reply-").pop().expect("there is a second text");
  let (next, folded) = (screen.bounds(&next), screen.bounds(&folded));
  assert_eq!(next.y + next.height + 12.0, work.y);
  assert_eq!(folded.y + A_ROW, next.y);
}

#[test]
fn at_work_commands_that_are_not_allowed_yet_wait_and_their_time_begins_with_the_yes() {
  let stage = begun("Look.");
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("at-work");
  let given = |id: &str| ToolCall {
    id: id.to_owned(),
    tool: "run_command".to_owned(),
    arguments: json!({ "command": id }),
  };
  let mut question = 0;
  goes_to(&stage, 0, |chat| {
    for id in ["build", "check", "test"] {
      chat.step(Step::ToolCall(given(id)));
    }
    let approval = Approval {
      call: given("build"),
      needs: Vec::new(),
      changes: Vec::new(),
      offers: Vec::new(),
    };
    question = chat.asks(who("Codex"), Question::Approval(approval));
  });
  for _ in 0..8 {
    screen.settle();
    screen.wait(Duration::from_millis(500));
  }
  assert!(!screen.is_there("at-work"), "{}", screen.texts());
  assert!(!screen.shows("Running"), "{}", screen.texts());
  goes_to(&stage, 4000, |chat| {
    chat.answered(question, Reply::Decision(Decision::Allow { offer: None }));
  });
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("Running");
  let says = screen.text("at-work");
  assert!(says.contains("build") && !says.contains("steps"), "{says}");
  assert!(!says.contains(" s"), "it has only begun: {says}");

  goes_to(&stage, 4500, |chat| chat.gives("build", "Exit code 0 after 1.0 s."));
  for _ in 0..8 {
    screen.settle();
    screen.wait(Duration::from_millis(500));
  }
  assert!(!screen.shows("Running"), "{}", screen.texts());
  goes_to(&stage, 8500, |chat| chat.runs(task(chat, 1, "test".to_owned(), "test")));
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("Running");
  let says = screen.text("at-work");
  assert!(says.contains("test") && says.contains("2 steps"), "{says}");
  assert!(says.contains(" 5 s"), "both of them took so long: {says}");
}
