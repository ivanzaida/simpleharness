use std::time::Duration;

use simpleharness_link::turn::Ended;
use simpleharness_ui::motion::{GOES, LINE_GROWS, TO_THE_END};
use simpleharness_ui::screen::Cost;

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, ROUTES};
use crate::support::screen::Screen;
use crate::support::stage::Stage;

const LINES: &str = "lines";
const END: &str = "lines-end";
const FRAME: Duration = Duration::from_millis(16);
const SECOND: Duration = Duration::from_secs(1);
const TURNS: usize = 40;

fn long(turns: usize) -> Stage {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  for turn in 1..=turns {
    chat.said(&format!("Question {turn}"));
    chat.begins(&scene::codex());
    chat.text(&format!("Answer {turn}, which is said in one line."));
    chat.ends(Ended::Done);
  }
  chat.ends_at(scene::now());
  let mut world = scene::world_with(chat);
  // In others an agent works, and its ring turns.
  world.chats.retain(|chat| [CSV, ROUTES].contains(&chat.listed.id));
  Stage::with(world)
}

struct Lines {
  answer: String,
  at_the_end: f32,
}

impl Lines {
  fn at(&self, screen: &mut Screen<'_>) -> f32 {
    screen.bounds(&self.answer).y - self.at_the_end
  }
}

fn answer(screen: &Screen<'_>, turn: usize) -> String {
  let says = format!("Answer {turn},");
  let mut all = screen.ids("reply-").into_iter();
  let own = all.find(|id| id["reply-".len()..].parse::<u64>().is_ok() && screen.text(id).contains(&says));
  own.unwrap_or_else(|| panic!("“{says}” is not built"))
}

fn scrolled_up(stage: &Stage, by: f32) -> (Screen<'_>, Lines) {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen.settle();
  screen.hold_still();
  let answer = answer(&screen, TURNS - 4);
  let at_the_end = screen.bounds(&answer).y;
  let lines = Lines { answer, at_the_end };
  // Until they are measured the lines are only about as high as they turn out to be.
  (0..10).for_each(|_| screen.scroll(LINES, -200.0));
  (0..10).for_each(|_| screen.scroll(LINES, 200.0));
  screen.rest();
  screen.scroll(LINES, -by);
  screen.rest();
  assert_eq!(lines.at(&mut screen), by);
  assert!(screen.is_there(END));
  (screen, lines)
}

#[test]
fn gliding_to_the_end_is_fast_at_first_and_gentle_at_last() {
  let stage = long(TURNS);
  for by in ["the button", "the key"] {
    let (mut screen, lines) = scrolled_up(&stage, 400.0);
    match by {
      "the button" => screen.click(END),
      _ => {
        screen.click(LINES);
        screen.key("End");
      }
    }
    screen.after(Duration::ZERO);
    assert_eq!(lines.at(&mut screen), 400.0, "{by}: it only begins");
    let mut left = vec![400.0];
    for _ in 0..10 {
      screen.after(TO_THE_END / 10);
      left.push(lines.at(&mut screen));
    }
    assert!(left.is_sorted_by(|one, next| one >= next), "{by}: {left:?}");
    assert!(left[5] < 100.0 && left[5] > 0.0, "{by}: {left:?}");
    assert!(left[8] < 20.0, "{by}: {left:?}");
    screen.after(Duration::ZERO);
    assert_eq!(lines.at(&mut screen), 0.0, "{by}: {left:?}");
    assert_eq!(screen.focus().as_deref(), Some(LINES));
    screen.rest();
    assert!(!screen.is_there(END) && lines.at(&mut screen) == 0.0);
    assert_eq!(screen.draws_in(SECOND), 0, "{by}: it draws on");
  }
}

#[test]
fn gliding_to_the_end_begins_near_it_from_far_up() {
  let stage = long(300);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  screen.hold_still();
  let mut turns = 1..=300;
  let topmost = turns.find(|turn| {
    let says = format!("Answer {turn},");
    let ids = screen.ids("reply-");
    ids
      .iter()
      .any(|id| screen.text(id).contains(&says) && screen.in_view(id))
  });
  let topmost = answer(&screen, topmost.expect("answers are in view"));
  let at_the_end = screen.bounds(&topmost).y;
  screen.scroll(LINES, -1_000_000.0);
  screen.rest();
  assert!(screen.shows("Answer 1,"));
  screen.click(END);
  screen.after(Duration::ZERO);
  let view = screen.bounds(LINES).height;
  screen.after(FRAME);
  let left = screen.bounds(&topmost).y - at_the_end;
  assert!(left > view / 2.0 && left <= view, "{left} of {view}");
  screen.after(TO_THE_END);
  screen.after(Duration::ZERO);
  assert_eq!(screen.bounds(&topmost).y, at_the_end);
}

#[test]
fn gliding_begins_one_view_before_an_end_that_was_never_seen() {
  let code = format!("```\n{}```", format!("{}\n", "x".repeat(60)).repeat(100));
  let words = "A line.\n\n".repeat(60);
  for (what, reply) in [("higher than it is", &code), ("lower than it is", &words)] {
    for by in ["the button", "the key"] {
      let stage = long(TURNS);
      let mut screen = Screen::on(&stage);
      screen.resize(1536, 900);
      screen.open(CSV);
      screen.settle();
      screen.hold_still();
      screen.scroll(LINES, -1_000_000.0);
      screen.rest();
      stage.chat(CSV, |chat| {
        chat.said("Show all of it.");
        chat.begins(&scene::codex());
        chat.text(reply);
        chat.ends(Ended::Done);
      });
      screen.settle();
      screen.rest();
      assert!(screen.shows("Answer 1,"));
      match by {
        "the button" => screen.click(END),
        _ => {
          screen.click(LINES);
          screen.key("End");
        }
      }
      screen.after(Duration::ZERO);
      let ids = screen.ids("reply-").into_iter();
      let last = ids.rev().find(|id| id["reply-".len()..].parse::<u64>().is_ok());
      let last = last.expect("the reply is built");
      let bottom = |screen: &mut Screen<'_>| {
        let of = screen.bounds(&last);
        of.y + of.height
      };
      let begins = bottom(&mut screen);
      assert!(screen.is_there(END), "{what}, {by}");
      screen.after(TO_THE_END / 5);
      // Rows that this frame has the list build have no places of their own before the next one.
      screen.after(Duration::ZERO);
      let on_its_way = bottom(&mut screen);
      screen.after(TO_THE_END);
      screen.after(Duration::ZERO);
      screen.rest();
      let ends = bottom(&mut screen);
      let view = screen.bounds(LINES).height;
      assert!(
        (begins - ends - view).abs() < 3.0,
        "{what}, {by}: {begins} to {ends} in {view}"
      );
      let left = (on_its_way - ends) / view;
      assert!(left > 0.1 && left < 0.95, "{what}, {by}: {left}");
      assert!(!screen.is_there(END));
    }
  }
}

#[test]
fn gliding_goes_to_where_the_end_is_by_then() {
  let stage = long(TURNS);
  let (mut screen, _) = scrolled_up(&stage, 400.0);
  let says = |screen: &mut Screen<'_>, does: &dyn Fn(&mut Conversation)| {
    stage.chat(CSV, does);
    stage.backstage.settle();
    screen.turn();
  };
  screen.click(END);
  screen.after(TO_THE_END / 4);
  says(&mut screen, &|chat| {
    chat.said("And now?");
    chat.begins(&scene::codex());
    chat.text("I look.");
  });
  for _ in 0..3 {
    says(&mut screen, &|chat| chat.text("\n\nOne more line is said."));
    screen.after(TO_THE_END / 4);
  }
  screen.after(Duration::ZERO);
  screen.rest();
  let work = screen.bounds("at-work").y;
  assert!(screen.in_view("at-work") && !screen.is_there(END));
  says(&mut screen, &|chat| chat.text("\n\nAnd another one."));
  screen.rest();
  assert_eq!(screen.bounds("at-work").y, work, "it stays at the end");
}

#[test]
fn gliding_ends_where_it_is_for_whoever_does_something_in_the_chat() {
  type Does = fn(&mut Screen<'_>, &Lines);
  let does: [(&str, Does, f32); 6] = [
    ("the wheel", |screen, _| screen.scroll(LINES, -30.0), 30.0),
    ("a notch", |screen, _| screen.turn_wheel(LINES, -40.0), 40.0),
    (
      "a notch over the button",
      |screen, _| screen.turn_wheel(END, -40.0),
      40.0,
    ),
    ("a key", |screen, _| screen.key("ArrowUp"), 40.0),
    ("a press", |screen, lines| screen.hold_down(&lines.answer), 0.0),
    (
      "the bar",
      |screen, _| {
        let of = screen.bounds(LINES);
        screen.hover("lines-in-sight");
        let bar = screen.painted().into_iter().find(|quad| {
          let is_beside = quad.x > of.x + of.width - 20.0 && quad.x < of.x + of.width;
          quad.width == 4.0 && quad.height > 20.0 && is_beside
        });
        let bar = bar.expect("the bar is seen");
        screen.click_at(
          bar.x + 2.0,
          bar.y + bar.height / 2.0,
          lurq::app::events::MouseButton::Left,
          1,
        );
      },
      0.0,
    ),
  ];
  let stage = long(TURNS);
  for (what, does, up) in does {
    let (mut screen, lines) = scrolled_up(&stage, 600.0);
    screen.click(END);
    screen.after(TO_THE_END / 5);
    let was = lines.at(&mut screen);
    assert!(was > 60.0 && was < 590.0, "{what}: {was}");
    does(&mut screen, &lines);
    screen.rest();
    let is = lines.at(&mut screen);
    assert!((is - was - up).abs() < 1.0, "{what}: from {was} to {is}");
    assert!(screen.is_there(END), "{what}");
  }
}

#[test]
fn gliding_that_is_over_before_the_next_frame_moves_nothing() {
  let stage = long(TURNS);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  screen.hold_still();
  for by in ["the button", "the key"] {
    screen.click(LINES);
    screen.scroll(LINES, -1_500.0);
    screen.rest();
    screen.before_the_next_frame(|screen| {
      match by {
        "the button" => screen.click(END),
        _ => screen.key("End"),
      }
      screen.key("Home");
    });
    screen.after(FRAME);
    screen.after(TO_THE_END);
    screen.rest();
    assert!(screen.shows("Answer 1,") && screen.is_there(END), "{by}");
    screen.key("End");
    screen.after(TO_THE_END);
    screen.rest();
    assert!(!screen.is_there(END), "{by}");
  }
}

#[test]
fn gliding_is_none_without_the_animations_of_windows() {
  let stage = long(TURNS);
  let (mut screen, lines) = scrolled_up(&stage, 400.0);
  screen.reduce_motion();
  screen.click(END);
  screen.after(Duration::ZERO);
  assert_eq!(lines.at(&mut screen), 0.0);
  assert!(!screen.is_there(END));
}

#[test]
fn gliding_in_a_chat_that_is_left_has_come_to_its_end() {
  let stage = long(TURNS);
  let (mut screen, lines) = scrolled_up(&stage, 400.0);
  screen.click(END);
  screen.after(TO_THE_END / 5);
  screen.open(ROUTES);
  screen.rest();
  screen.open(CSV);
  screen.rest();
  assert_eq!(lines.at(&mut screen), 0.0);
  assert!(!screen.is_there(END));
}

#[test]
fn gliding_the_button_fades_in_and_out_and_turns_round_on_its_way() {
  let stage = long(TURNS);
  let (mut screen, _) = scrolled_up(&stage, 400.0);
  screen.scroll(LINES, 1_000.0);
  screen.rest();
  assert!(!screen.is_there(END));
  screen.scroll(LINES, -400.0);
  screen.after(Duration::ZERO);
  assert!(screen.seen(END) < 0.1, "it only begins");
  screen.after(LINE_GROWS / 3);
  let half = screen.seen(END);
  assert!(half > 0.1 && half < 0.95, "{half}");
  screen.scroll(LINES, 1_000.0);
  screen.after(Duration::ZERO);
  assert!((screen.seen(END) - half).abs() < 0.05, "it goes on from {half}");
  screen.scroll(LINES, -400.0);
  screen.after(LINE_GROWS);
  screen.after(Duration::ZERO);
  assert_eq!(screen.seen(END), 1.0);
  screen.scroll(LINES, 1_000.0);
  screen.after(Duration::ZERO);
  screen.after(GOES / 3);
  let half = screen.seen(END);
  assert!(half > 0.05 && half < 0.95, "{half}");
  screen.after(GOES);
  screen.after(Duration::ZERO);
  assert!(!screen.is_there(END));
}

fn most(costs: &[Cost]) -> (usize, u32) {
  let rendered = costs.iter().map(|of| of.renders.values().sum()).max();
  let laid_out = costs.iter().map(|of| of.nodes_laid_out).max();
  (rendered.unwrap(), laid_out.unwrap())
}

#[test]
fn gliding_in_twenty_thousand_entries_costs_no_more_in_any_frame_than_to_scroll() {
  const FRAMES: usize = 20;
  let costs = [200, 6_700].map(|turns| {
    let stage = long(turns);
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    screen.settle();
    screen.hold_still();
    let scrolls: Vec<_> = (0..FRAMES)
      .map(|_| screen.cost(|screen| screen.scroll(LINES, -100.0)))
      .collect();
    // What one of them costs depends on the rows that its edges meet.
    let far = [-5_000.0, 4_900.0, -5_000.0].map(|by| screen.cost(|screen| screen.scroll(LINES, by)));
    screen.rest();
    let begins = screen.cost(|screen| screen.press_without_a_pointer(END));
    let glides: Vec<_> = (0..FRAMES).map(|_| screen.cost(|screen| screen.after(FRAME))).collect();
    [most(&scrolls), most(&far), most(&[begins]), most(&glides)]
  });
  let [few, many] = costs;
  assert_eq!(few, many);
  let [scrolls, far, begins, glides] = many;
  assert!(
    glides.0 <= scrolls.0 && glides.1 <= scrolls.1,
    "{glides:?} and {scrolls:?}"
  );
  // What a press renders is counted in another way than what a wheel does.
  assert!(begins.1 <= far.1, "{begins:?} and {far:?}");
}
