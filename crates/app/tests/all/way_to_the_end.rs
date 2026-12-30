use std::cell::Cell;
use std::collections::BTreeMap;
use std::time::Duration;

use lurq::core::ElementRect;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::layout::render_list::RectCmd;
use serde_json::json;
use simpleharness::known::{Fold, OpenChat};
use simpleharness::place::Pane;
use simpleharness::story::{Key, Says};
use simpleharness_link::chat::{Question, What};
use simpleharness_link::goal::{Check, Goal, State, Why};
use simpleharness_link::messages::With;
use simpleharness_link::settings::Theme;
use simpleharness_link::turn::{Ended, HelperNews, Step, ToolCall};
use simpleharness_ui::theme::Shade;

use crate::support::conversation::{Conversation, who};
use crate::support::helping::{Order, asks_to_run, delegates};
use crate::support::scene::{self, CSV, FERRY_TIMES, ROUTES};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const AT_REST: f32 = 40.0;
/// The row under a reply comes where the line at work was, is 4 pixels higher and leaves as much less below it.
const BELOW_ITS_ROW: f32 = 36.0;
const WITH_ITS_ROW: f32 = 12.0 + 24.0 + BELOW_ITS_ROW;
const BETWEEN_STEPS: f32 = 12.0;
const BELOW_THE_WORK: f32 = 40.0;
const AROUND_A_PLAN: f32 = 16.0;
const TEXT: &str = "message-text";
const LINES: &str = "lines";
const END: &str = "lines-end";
const SECOND: Duration = Duration::from_secs(1);

fn long(turns: usize) -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  for turn in 1..=turns {
    chat.said(&format!("Question {turn}"));
    chat.begins(&scene::codex());
    chat.text(&format!("Answer {turn}, which is said in one line."));
    chat.ends(Ended::Done);
  }
  chat.ends_at(scene::now());
  chat
}

fn with(chat: Conversation) -> Stage {
  Stage::with(scene::world_with(chat))
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen
}

fn shown(screen: &Screen<'_>) -> OpenChat {
  screen.desk.known.shown().get_untracked()
}

fn bottom(of: ElementRect) -> f32 {
  of.y + of.height
}

fn edge(screen: &mut Screen<'_>) -> f32 {
  bottom(screen.bounds("lines-in-sight"))
}

fn is_whole(id: &str, begin: &str) -> bool {
  id[begin.len()..].parse::<u64>().is_ok()
}

fn all(screen: &Screen<'_>, begin: &str) -> Vec<String> {
  let ids = screen.ids(begin).into_iter();
  ids.filter(|id| is_whole(id, begin)).collect()
}

#[track_caller]
fn block(screen: &mut Screen<'_>, begin: &str, says: &str) -> String {
  let mut found = None;
  screen.until(&format!("“{says}” is there"), |screen| {
    let blocks = all(screen, begin);
    found = blocks.into_iter().find(|id| screen.text(id).contains(says));
    found.is_some()
  });
  found.unwrap()
}

#[track_caller]
fn is_the_last_block_at_rest(screen: &mut Screen<'_>, id: &str) {
  screen.settle();
  let (is, edge) = (bottom(screen.bounds(id)), edge(screen));
  assert_eq!(edge - is, WITH_ITS_ROW, "`{id}` ends at {is} above {edge}");
  assert!(!screen.is_there(END));
}

#[track_caller]
fn scrolls_up(screen: &mut Screen<'_>, by: f32) {
  screen.scroll(LINES, -by);
  screen.awaits_id(END);
  screen.settle();
}

fn answer_in_the_lower_half(screen: &mut Screen<'_>) -> String {
  let middle = edge(screen) / 2.0;
  let answers = all(screen, "reply-");
  let below = answers.into_iter().find(|id| screen.bounds(id).y > middle);
  below.expect("answers are in view")
}

fn plan(chat: &mut Conversation) {
  let steps = [
    json!({"step": "Skip blank lines", "status": "in_progress"}),
    json!({"step": "Add tests", "status": "pending"}),
  ];
  chat.uses("p1", "update_plan", json!({"plan": steps}), "The user sees the plan.");
}

fn asked_to_run() -> Question {
  let call = ToolCall {
    id: "ask".to_owned(),
    tool: "run_command".to_owned(),
    arguments: json!({"command": "cargo test"}),
  };
  scene::runs(call, "cargo test", false)
}

#[test]
fn way_to_the_end_as_much_is_free_below_the_last_block_whatever_it_is() {
  let stage = with(long(12));
  let mut screen = opened(&stage);
  let last = block(&mut screen, "reply-", "Answer 12,");
  is_the_last_block_at_rest(&mut screen, &last);

  stage.chat(CSV, |chat| chat.said("Go on."));
  let asked = block(&mut screen, "message-", "Go on.");
  is_the_last_block_at_rest(&mut screen, &asked);
  stage.chat(CSV, |chat| {
    chat.begins(&scene::claude());
    chat.text("I read it.");
    chat.uses("r1", "read_file", json!({"path": "a.rs"}), "contents");
  });
  let read = block(&mut screen, "reply-", "I read it.");
  is_the_last_block_at_rest(&mut screen, &read);
  screen.wait(SECOND);
  screen.awaits("Thinking");
  screen.settle();
  let (work, read) = (screen.bounds("at-work"), screen.bounds(&read));
  assert_eq!(
    work.y,
    bottom(read) + BETWEEN_STEPS,
    "it is where the row under a reply comes"
  );
  assert_eq!(edge(&mut screen) - bottom(work), BELOW_THE_WORK);
  stage.chat(CSV, |chat| chat.step(Step::Thought("Which file is it?".into())));
  screen.awaits("Which file is it?");
  let words = screen.ids("step-").into_iter().find(|id| id.ends_with("-words-0"));
  is_the_last_block_at_rest(&mut screen, &words.expect("the thought is told"));
  stage.chat(CSV, plan);
  screen.awaits("Skip blank lines");
  let framed = screen.ids("plan-").into_iter().find(|id| id.ends_with("-block"));
  let framed = screen.bounds(&framed.expect("the plan stands in a frame"));
  let work = screen.bounds("at-work");
  assert_eq!(work.y, bottom(framed) + AROUND_A_PLAN);
  assert_eq!(edge(&mut screen) - bottom(work), BELOW_THE_WORK);

  stage.chat(CSV, |chat| {
    chat.ends(Ended::Done);
    chat.said("And then?");
    chat.begins(&scene::codex());
    chat.text("It is done.");
  });
  let answer = block(&mut screen, "reply-", "It is done.");
  is_the_last_block_at_rest(&mut screen, &answer);
  let stood = screen.bounds(&answer);
  stage.chat(CSV, |chat| chat.ends(Ended::Done));
  screen.settle();
  assert_eq!(screen.bounds(&answer), stood, "nothing jumps as the turn ends");
  let rows = screen
    .ids("under-")
    .into_iter()
    .filter(|id| id["under-".len()..].parse::<u64>().is_ok());
  let rows: Vec<_> = rows.map(|id| bottom(screen.bounds(&id))).collect();
  let last = rows.into_iter().fold(0.0, f32::max);
  assert_eq!(edge(&mut screen) - last, BELOW_ITS_ROW);
}

#[test]
fn way_to_the_end_as_much_is_free_below_a_message_that_is_not_read_yet() {
  let mut chat = long(20);
  chat.said("Go on.");
  chat.begins(&scene::claude());
  chat.text("I look at it.");
  let stage = with(chat);
  let mut screen = opened(&stage);
  let by = scene::claude();
  shown(&screen).chosen.set(Some(With {
    account: by.account,
    model: by.model,
    effort: by.effort,
  }));
  screen.click(TEXT);
  screen.write("Keep the old test as well.");
  screen.settle();
  screen.key("Ctrl+Enter");
  screen.awaits_id("unread-1-change");
  screen.settle();
  assert_eq!(edge(&mut screen) - bottom(screen.bounds("unread-1-change")), AT_REST);
}

#[test]
fn way_to_the_end_the_lines_go_on_behind_the_message_box_and_are_seen_nowhere_else() {
  let mut chat = long(30);
  chat.said("And now?");
  chat.begins(&scene::codex());
  chat.uses("r1", "read_file", json!({"path": "a.rs"}), "contents");
  chat.text(&"A long answer, with `code` and more. ".repeat(120));
  plan(&mut chat);
  chat.text(&"| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nlet a = 1;\n```\n\n".repeat(12));
  let stage = with(chat);
  for (width, height) in [(1536, 900), (720, 600)] {
    let mut screen = opened(&stage);
    screen.resize(width, height);
    screen.settle();
    let (lines, page) = (screen.bounds(LINES), screen.bounds("page"));
    assert!(bottom(lines) >= bottom(page) - 1.0, "{lines:?} in {page:?}");
    let mut were_behind = false;
    for _ in 0..12 {
      screen.scroll(LINES, -90.0);
      screen.settle();
      were_behind |= goes_on_behind(&mut screen);
    }
    assert!(were_behind);
    screen.picture(&format!("lines-behind-the-box-{width}"));
  }
}

fn at(quad: &Quad) -> [f32; 4] {
  [quad.x, quad.y, quad.width, quad.height]
}

#[track_caller]
fn goes_on_behind(screen: &mut Screen<'_>) -> bool {
  let (edge, lines) = (edge(screen), screen.bounds(LINES));
  let painted = screen.painted();
  let panel = Shade::Panel.value(Theme::Dark);
  let is_cover = |quad: &Quad| {
    let is_panel = matches!(quad.content, QuadContent::Rect { color, .. } if color == panel);
    is_panel && (quad.y - edge).abs() < 1.0 && quad.y + quad.height >= bottom(lines) - 1.0
  };
  let covers = painted.iter().rposition(is_cover).expect("something covers the lines");
  let cover = &painted[covers];
  let mut any = false;
  for quad in &painted[..covers] {
    let is_seen_there = quad.y + quad.height > edge + 0.5 && quad.y < bottom(lines) && quad.width < lines.width * 0.97;
    let is_of_the_lines = quad.x >= lines.x && quad.x + quad.width <= lines.x + lines.width;
    if !is_seen_there || !is_of_the_lines || quad.width == 4.0 {
      continue;
    }
    any = true;
    let is_within = quad.x >= cover.x - 0.5 && quad.x + quad.width <= cover.x + cover.width + 0.5;
    assert!(is_within, "{:?} is seen beside the box {:?}", at(quad), at(cover));
  }
  any
}

fn bar(screen: &mut Screen<'_>) -> Quad {
  screen.hover("lines-in-sight");
  screen.settle();
  let of = screen.bounds(LINES);
  let is_bar = |quad: &Quad| {
    quad.width == 4.0 && quad.height > 20.0 && quad.x > of.x + of.width - 20.0 && quad.x < of.x + of.width
  };
  let mut bars: Vec<_> = screen.painted().into_iter().filter(is_bar).collect();
  assert_eq!(bars.len(), 1);
  bars.remove(0)
}

fn clues(from: usize, to: usize) -> String {
  let clues = (from..to).map(|clue| format!("Clue {clue} says that the reader drops the last row of a file.\n"));
  clues.collect()
}

#[test]
fn way_to_the_end_a_long_thought_rests_above_the_box_while_it_comes_and_goes_on_behind_it() {
  let mut chat = long(12);
  chat.said("And now?");
  chat.begins(&scene::claude());
  chat.step(Step::Thought(clues(0, 400)));
  let stage = with(chat);
  let mut screen = opened(&stage);
  let rests_after = |screen: &mut Screen<'_>, clue: usize| {
    screen.awaits(&format!("Clue {clue} "));
    screen.settle();
    let parts = screen.ids("step-").into_iter().filter(|id| id.contains("-words-"));
    let last = parts.max_by_key(|id| id.rsplit('-').next().unwrap().parse::<usize>().unwrap());
    let last = bottom(screen.bounds(&last.expect("the thought has a part")));
    assert_eq!(edge(screen) - last, WITH_ITS_ROW);
    assert!(!screen.is_there(END));
  };
  rests_after(&mut screen, 399);
  for from in [400, 440, 480] {
    stage.chat(CSV, |chat| chat.step(Step::Thought(clues(from, from + 40))));
    rests_after(&mut screen, from + 39);
  }
  let mut were_behind = false;
  for _ in 0..6 {
    screen.scroll(LINES, -90.0);
    screen.settle();
    were_behind |= goes_on_behind(&mut screen);
  }
  assert!(were_behind);
}

#[test]
fn way_to_the_end_the_bar_goes_past_the_box_and_can_be_dragged_there() {
  let stage = with(long(40));
  let mut screen = opened(&stage);
  let (thumb, lines, edge) = (bar(&mut screen), screen.bounds(LINES), edge(&mut screen));
  assert!(thumb.y + thumb.height > edge + 40.0, "it goes past {edge}");
  assert!(thumb.y + thumb.height > bottom(lines) - 10.0);
  let (x, y) = (thumb.x + 2.0, thumb.y + thumb.height - 8.0);
  assert!(y > edge);
  let last = block(&mut screen, "reply-", "Answer 40,");
  let stood = screen.bounds(&last).y;
  screen.drag((x, y), (x, y - 30.0));
  screen.settle();
  assert!(screen.is_there(END));
  assert!(!screen.is_there(&last) || screen.bounds(&last).y > stood + 30.0);
  let thumb = bar(&mut screen);
  let y = thumb.y + thumb.height - 4.0;
  screen.drag((x, y), (x, y + 200.0));
  screen.settle();
  assert!(!screen.is_there(END));
  assert_eq!(screen.bounds(&last).y, stood);
}

#[test]
fn way_to_the_end_the_wheel_over_the_box_scrolls_the_lines() {
  let stage = with(long(40));
  let mut screen = opened(&stage);
  screen.hold_still();
  let id = answer_in_the_lower_half(&mut screen);
  let mut was_at = screen.bounds(&id).y;
  for down in [-60.0, -40.0, 50.0] {
    screen.scroll(TEXT, down);
    let is_at = screen.bounds(&id).y;
    assert_eq!(is_at, was_at - down);
    was_at = is_at;
  }
  for down in [-60.0, -60.0, 40.0] {
    screen.turn_wheel(TEXT, down);
  }
  assert!((screen.bounds(&id).y - (was_at + 80.0)).abs() > 1.0, "a notch glides");
  screen.after(SECOND);
  assert!((screen.bounds(&id).y - (was_at + 80.0)).abs() < 1.0);

  screen.click(TEXT);
  screen.write("Only a few words.");
  screen.settle();
  let was_at = screen.bounds(&id).y;
  screen.scroll(TEXT, -30.0);
  assert_eq!(
    screen.bounds(&id).y,
    was_at + 30.0,
    "a text that fits has nowhere to go"
  );
}

#[test]
fn way_to_the_end_a_long_text_in_the_box_has_the_wheel_first() {
  let stage = with(long(40));
  let mut screen = opened(&stage);
  let text: String = (1..=40).map(|line| format!("line {line}\n")).collect();
  shown(&screen).draft.text.set(text);
  screen.settle();
  let last = block(&mut screen, "reply-", "Answer 40,");
  is_the_last_block_at_rest(&mut screen, &last);
  let stood = screen.bounds(&last);
  screen.click(TEXT);
  screen.key("Ctrl+End");
  screen.settle();
  screen.scroll(TEXT, -100.0);
  screen.settle();
  assert_eq!(screen.bounds(&last), stood, "the text scrolls");
  assert!(!screen.is_there(END));
  screen.scroll(TEXT, -10_000.0);
  screen.settle();
  assert_eq!(screen.bounds(&last), stood, "and still does, up to its first line");
  screen.scroll(TEXT, -60.0);
  screen.settle();
  assert_eq!(screen.bounds(&last).y, stood.y + 60.0, "then the lines do");
  screen.scroll(TEXT, 30.0);
  screen.settle();
  assert_eq!(screen.bounds(&last).y, stood.y + 60.0, "down, the text can go again");
}

#[test]
fn way_to_the_end_the_wheel_over_a_card_scrolls_the_lines() {
  let mut chat = long(40);
  chat.said("Run the tests.");
  chat.begins(&scene::codex());
  chat.asks(who("Codex"), asked_to_run());
  chat.goal = Some(goal(State::AtWork));
  let stage = with(chat);
  let mut screen = opened(&stage);
  let id = answer_in_the_lower_half(&mut screen);
  for over in ["approval", "goal"] {
    let was_at = screen.bounds(&id).y;
    screen.scroll(over, -45.0);
    assert_eq!(screen.bounds(&id).y, was_at + 45.0, "over {over}");
  }
  screen.settle();
  assert!(goes_on_behind(&mut screen));
  screen.picture("lines-behind-a-card");
}

#[test]
fn way_to_the_end_is_the_same_place_however_high_the_box_is() {
  let stage = with(long(40));
  let mut screen = opened(&stage);
  let last = block(&mut screen, "reply-", "Answer 40,");
  let few = edge(&mut screen);
  let text = shown(&screen).draft.text.clone();
  text.set("line\n".repeat(6));
  is_the_last_block_at_rest(&mut screen, &last);
  assert!(edge(&mut screen) < few - 60.0);
  text.set(String::new());
  is_the_last_block_at_rest(&mut screen, &last);
  assert_eq!(edge(&mut screen), few);

  scrolls_up(&mut screen, 400.0);
  let id = answer_in_the_lower_half(&mut screen);
  let stood = screen.bounds(&id);
  text.set("line\n".repeat(6));
  screen.settle();
  assert_eq!(screen.bounds(&id), stood, "whoever has scrolled up reads on");
  let button = screen.bounds(END);
  assert_eq!(bottom(button), edge(&mut screen) - 12.0);
  screen.click(END);
  is_the_last_block_at_rest(&mut screen, &last);
  text.set(String::new());

  scrolls_up(&mut screen, 400.0);
  let question = stage.chat(CSV, |chat| {
    chat.said("Run the tests.");
    chat.begins(&scene::codex());
    chat.text("I run them.");
    chat.asks(who("Codex"), asked_to_run())
  });
  screen.awaits_id("approval");
  screen.click(END);
  let last = block(&mut screen, "reply-", "I run them.");
  screen.settle();
  let last = bottom(screen.bounds(&last));
  assert_eq!(
    edge(&mut screen) - last,
    AT_REST,
    "no line is below it while the agent waits"
  );
  stage.chat(CSV, |chat| {
    chat.add(What::Withdrawn { question });
  });
  screen.until("the card is gone", |screen| !screen.is_there("approval"));
  assert!(edge(&mut screen) > few - 60.0);
}

fn answers(screen: &mut Screen<'_>) -> BTreeMap<usize, ElementRect> {
  let mut answers = BTreeMap::new();
  for id in all(screen, "reply-") {
    let text = screen.text(&id);
    let number = text.trim_start_matches("Answer ").split(',').next().unwrap();
    answers.insert(number.parse().unwrap(), screen.bounds(&id));
  }
  answers
}

#[test]
fn way_to_the_end_a_page_is_what_is_seen_of_the_lines() {
  let stage = with(long(60));
  let mut screen = opened(&stage);
  screen.click(LINES);
  screen.key("Home");
  screen.settle();
  for _ in 0..4 {
    let edge = edge(&mut screen);
    let top = screen.bounds(LINES).y;
    let seen = answers(&mut screen)
      .into_iter()
      .filter(|(_, at)| at.y >= top && bottom(*at) <= edge);
    let last = seen.map(|(number, _)| number).max().unwrap();
    screen.key("PageDown");
    screen.settle();
    let next = answers(&mut screen)[&(last + 1)];
    assert!(
      bottom(next) > top && bottom(next) <= edge,
      "answer {} is left out: {next:?}",
      last + 1
    );
  }
}

#[test]
fn way_to_the_end_what_takes_the_focus_is_not_behind_the_box() {
  let mut chat = long(1);
  for number in 1..=30 {
    chat.said(&format!("Look at {number}"));
    chat.begins(&scene::codex());
    chat.text(&format!("See [the notes](notes/{number}.md) and a word more."));
    chat.uses(&format!("r{number}"), "read_file", json!({"path": "a.rs"}), "contents");
    chat.ends(Ended::Done);
  }
  chat.ends_at(scene::now());
  let stage = with(chat);
  let mut screen = opened(&stage);
  screen.click(LINES);
  screen.key("Home");
  screen.settle();
  let (top, edge) = (screen.bounds(LINES).y, edge(&mut screen));
  let mut were = 0;
  for _ in 0..90 {
    screen.key("Tab");
    screen.settle();
    let Some(id) = screen.focus().filter(|id| id.starts_with("step-")) else {
      continue;
    };
    let at = screen.bounds(&id);
    assert!(at.y >= top && bottom(at) <= edge, "`{id}` is at {at:?}, above {edge}");
    were += 1;
  }
  assert!(were > 8, "only {were} steps had the focus");
}

#[test]
fn way_to_the_end_what_takes_the_focus_among_thoughts_is_not_behind_the_box() {
  let mut chat = long(1);
  for number in 1..=12 {
    chat.said(&format!("Look at {number}"));
    chat.begins(&scene::codex());
    chat.step(Step::Thought(clues(0, 10)));
    chat.text("I look.");
    chat.uses(&format!("r{number}"), "read_file", json!({"path": "a.rs"}), "contents");
    chat.ends(Ended::Done);
  }
  chat.ends_at(scene::now());
  let stage = with(chat);
  let mut screen = opened(&stage);
  let of = shown(&screen);
  let thoughts = of.lines.with_untracked(|lines| {
    let thoughts = lines.iter().filter_map(|line| match &line.says {
      Says::Thought(thought) => Some(thought.first),
      _ => None,
    });
    thoughts.collect::<Vec<_>>()
  });
  assert_eq!(thoughts.len(), 12);
  for thought in thoughts {
    of.fold(Key::Entry(thought)).set(Fold::Open);
  }
  stage.chat(CSV, |chat| chat.said("Thanks."));
  block(&mut screen, "message-", "Thanks.");
  screen.click(LINES);
  screen.key("Home");
  screen.awaits("Clue 0 ");
  screen.settle();
  let (top, edge) = (screen.bounds(LINES).y, edge(&mut screen));
  let mut were = 0;
  for _ in 0..60 {
    screen.key("Tab");
    screen.settle();
    let Some(id) = screen.focus().filter(|id| id.starts_with("step-")) else {
      continue;
    };
    let at = screen.bounds(&id);
    assert!(at.y >= top && bottom(at) <= edge, "`{id}` is at {at:?}, above {edge}");
    were += 1;
  }
  assert!(were > 8, "only {were} steps had the focus");
}

fn goal(state: State) -> Goal {
  Goal {
    condition: "All tests pass".into(),
    check: Check::ByModel,
    state,
    worked: 0,
    since: Some(scene::now()),
    last: None,
  }
}

fn says(screen: &mut Screen<'_>) -> String {
  screen.settle();
  screen.label(END)
}

fn works(agent: &str) -> String {
  format!("To the end, where {agent} is working")
}

const REST: &str = "To the end";
const ANSWERED: &str = "To the end, where a new answer has come";

#[test]
fn way_to_the_end_says_who_is_at_work() {
  let stage = with(long(40));
  let mut screen = opened(&stage);
  scrolls_up(&mut screen, 600.0);
  assert_eq!(says(&mut screen), REST);

  let mut goes = |change: &dyn Fn(&mut Conversation), expected: &str| {
    stage.chat(CSV, |chat| change(chat));
    assert_eq!(says(&mut screen), expected);
  };
  goes(
    &|chat| {
      chat.said("Go on.");
      chat.begins(&scene::claude());
    },
    &works("Claude Code"),
  );
  let question = Cell::new(0);
  goes(
    &|chat| question.set(chat.asks(who("Claude Code"), asked_to_run())),
    REST,
  );
  goes(
    &|chat| {
      let question = question.get();
      chat.add(What::Withdrawn { question });
    },
    &works("Claude Code"),
  );
  goes(
    &|chat| delegates(chat, 1, &Order::of("winter", scene::deepseek_flash())),
    &works("Claude Code"),
  );
  for has_second_helper in [false, true] {
    goes(
      &|chat| {
        if has_second_helper {
          delegates(chat, 2, &Order::of("routes", scene::codex()));
        }
        question.set(asks_to_run(chat, 1, "DeepSeek", FERRY_TIMES, "cargo test"));
      },
      &works("Claude Code"),
    );
    let of_helper = question.get();
    let working_helper = works("Codex");
    goes(
      &|chat| question.set(chat.asks(who("Claude Code"), asked_to_run())),
      if has_second_helper { &working_helper } else { REST },
    );
    goes(
      &|chat| {
        for question in [of_helper, question.get()] {
          chat.add(What::Withdrawn { question });
        }
      },
      &works("Claude Code"),
    );
  }
  goes(
    &|chat| chat.helps(2, HelperNews::Ended(Ended::Done)),
    &works("Claude Code"),
  );
  goes(&|chat| chat.ends(Ended::Done), &works("DeepSeek"));
  goes(
    &|chat| question.set(asks_to_run(chat, 1, "DeepSeek", FERRY_TIMES, "cargo test")),
    REST,
  );
  goes(
    &|chat| {
      let question = question.get();
      chat.add(What::Withdrawn { question });
    },
    &works("DeepSeek"),
  );
  goes(&|chat| chat.helps(1, HelperNews::Ended(Ended::Done)), REST);
  goes(&|chat| chat.goal = Some(goal(State::Checking)), &works("Claude Code"));
  goes(
    &|chat| chat.goal = Some(goal(State::StandsStill(Why::NoProgress))),
    REST,
  );
  goes(&|chat| chat.compacts(&scene::codex(), ""), &works("Codex"));
  goes(
    &|chat| {
      delegates(chat, 3, &Order::of("winter", scene::deepseek_flash()));
      asks_to_run(chat, 3, "DeepSeek", FERRY_TIMES, "cargo test");
    },
    &works("Codex"),
  );
}

#[test]
fn way_to_the_end_has_a_mark_once_an_answer_has_come() {
  let stage = with(long(40));
  let mut screen = opened(&stage);
  scrolls_up(&mut screen, 600.0);
  stage.chat(CSV, |chat| {
    chat.said("Go on.");
    chat.begins(&scene::codex());
    chat.text("I look at it.");
  });
  assert_eq!(says(&mut screen), works("Codex"), "it is no answer yet");
  stage.chat(CSV, |chat| chat.ends(Ended::Done));
  assert_eq!(says(&mut screen), ANSWERED);
  screen.scroll(LINES, -100.0);
  assert_eq!(says(&mut screen), ANSWERED, "until one is at the end");
  screen.open(ROUTES);
  screen.settle();
  screen.open(CSV);
  assert_eq!(says(&mut screen), ANSWERED);
  stage.chat(CSV, |chat| {
    chat.said("And this.");
    chat.begins(&scene::claude());
  });
  assert_eq!(
    says(&mut screen),
    "To the end, where a new answer has come and Claude Code is working"
  );
  screen.click(END);
  screen.settle();
  assert!(!screen.is_there(END));
  scrolls_up(&mut screen, 600.0);
  assert_eq!(says(&mut screen), works("Claude Code"));
}

#[test]
fn way_to_the_end_a_turn_without_words_brings_no_mark() {
  let stage = with(long(40));
  let mut screen = opened(&stage);
  scrolls_up(&mut screen, 600.0);
  stage.chat(CSV, |chat| {
    chat.said("Go on.");
    chat.begins(&scene::codex());
    chat.uses("r1", "read_file", json!({"path": "a.rs"}), "contents");
    chat.ends(Ended::Stopped);
  });
  assert_eq!(says(&mut screen), REST);
}

#[test]
fn way_to_the_end_of_a_helper_is_its_own() {
  let mut chat = long(2);
  chat.said("Do it.");
  chat.begins(&scene::claude());
  delegates(&mut chat, 1, &Order::of("winter", scene::deepseek_flash()));
  chat.as_helper(1, |chat| {
    for number in 1..=60 {
      chat.uses(
        &format!("s{number}"),
        "search",
        json!({"pattern": "row"}),
        "src/error.rs",
      );
      chat.text(&format!("This is thought number {number}."));
    }
  });
  chat.ends_at(scene::now());
  let stage = with(chat);
  let mut screen = opened(&stage);
  screen.desk.side.open(Pane::Helpers { helper: Some(1) });
  screen.awaits("This is thought number 60.");
  screen.settle();
  let id = "lines-of-1";
  let last = block(&mut screen, "reply-", "This is thought number 60.");
  let below = bottom(screen.bounds(id)) - bottom(screen.bounds(&last));
  assert_eq!(below, AT_REST);
  screen.scroll(id, -400.0);
  let end = "lines-of-1-end";
  screen.awaits_id(end);
  screen.settle();
  assert_eq!(screen.label(end), works("DeepSeek"));
  stage.chat(CSV, |chat| chat.helps(1, HelperNews::Ended(Ended::Done)));
  screen.settle();
  assert_eq!(screen.label(end), ANSWERED);
  screen.click(end);
  screen.settle();
  assert!(!screen.is_there(end));
}

#[test]
fn way_to_the_end_of_twenty_thousand_entries_scrolls_as_fast_as_of_few() {
  let costs = [200, 6_700].map(|turns| {
    let stage = with(long(turns));
    let mut screen = opened(&stage);
    screen.cost(|screen| {
      for _ in 0..10 {
        screen.scroll(LINES, -300.0);
      }
    })
  });
  let [few, many] = &costs;
  assert_eq!(few.renders, many.renders);
  assert!(
    few.nodes_laid_out.abs_diff(many.nodes_laid_out) <= 1,
    "{few:?} and {many:?}"
  );
}

#[test]
fn way_to_the_end_a_pane_that_covers_all_lines_hides_their_bar() {
  let stage = with(long(40));
  let mut screen = opened(&stage);
  assert!(bar(&mut screen).height > 0.0);
  let side = screen.desk.side.clone();
  side.open(Pane::Changes { file: None });
  side.enlarge(true);
  screen.settle();
  screen.hold_still();
  screen.hover(TEXT);
  screen.rest();
  let (of, drawn) = (screen.bounds(LINES), screen.drawn());
  let is_seen = |rect: &&RectCmd| {
    let mut around = drawn.layers.iter();
    around.all(|layer| layer.opacity > 0.0 || !(layer.start_order..layer.end_order).contains(&rect.order))
  };
  let bars = drawn.rects.iter().filter(is_seen).filter(|rect| {
    let is_beside = rect.x > of.x + of.width - 20.0 && rect.x < of.x + of.width;
    rect.width == 4.0 && rect.height > 20.0 && is_beside
  });
  assert_eq!(bars.count(), 0);
}

#[test]
fn way_to_the_end_the_wheel_over_a_menu_leaves_the_lines_where_they_are() {
  let stage = with(long(40));
  let mut screen = opened(&stage);
  scrolls_up(&mut screen, 600.0);
  let id = answer_in_the_lower_half(&mut screen);
  let stood = screen.bounds(&id);
  for (button, menu) in [("agent", "agent-menu"), ("under-box-mode", "mode-menu")] {
    screen.click(button);
    screen.awaits_id(menu);
    screen.settle();
    for down in [-60.0, 5000.0, 60.0] {
      screen.scroll(menu, down);
      screen.settle();
      assert_eq!(screen.bounds(&id), stood, "over `{menu}`");
    }
    screen.key("Escape");
    screen.until("it is closed", |screen| !screen.is_there(menu));
  }
}
