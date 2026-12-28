use std::sync::{Arc, Mutex};

use lurq::node::Element;
use simpleharness_link::goal::{Check, Run};
use simpleharness_ui::goal::{GoalLine, Judged, OnPress, Press, Stands, Worked};
use simpleharness_ui::presses::DOUBLE;

use lurq::core::Signal;

use crate::support::Screen;

const WIDTH: u32 = 736;
const MINUTE: u64 = 60_000;

#[derive(Clone)]
struct Shown {
  goal: Signal<GoalLine>,
  pressed: Arc<Mutex<Vec<Press>>>,
}

impl Shown {
  fn new(stands: Stands) -> Self {
    let pressed = Arc::<Mutex<Vec<Press>>>::default();
    let on_press: OnPress = {
      let pressed = pressed.clone();
      Arc::new(move |press| pressed.lock().unwrap().push(press))
    };
    let goal = GoalLine {
      id: "goal".into(),
      condition: "All tests pass".into(),
      stands,
      check: Check::ByModel,
      commands: ["cargo test", "cargo clippy"].map(Run::in_folder_of_chat).into(),
      can_change: true,
      on_press,
    };
    Self {
      goal: Signal::new(goal),
      pressed,
    }
  }

  fn change(&self, change: impl FnOnce(&mut GoalLine)) {
    self.goal.update(change);
  }

  fn screen(&self, width: u32) -> Screen {
    let goal = self.goal.clone();
    let mut screen = Screen::of((width, 400), move |_| {
      lurq::components::Column::new()
        .padding_top(300.0)
        .child(Element::from(goal.get()))
        .into()
    });
    screen.settle();
    screen
  }

  fn taken(&self) -> Vec<Press> {
    std::mem::take(&mut self.pressed.lock().unwrap())
  }
}

fn at_work(said: Option<&str>) -> Stands {
  Stands::AtWork {
    time: Worked {
      before: 18 * MINUTE,
      since: None,
    },
    said: said.map(Into::into),
  }
}

fn says(screen: &Screen) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let says = screen.text("goal").replace(is_symbol, " ");
  says.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn stands_still(why: &str, can_go_on: bool) -> Stands {
  Stands::StandsStill {
    why: why.into(),
    can_go_on,
  }
}

#[test]
fn goal_line_says_how_it_stands() {
  let reached = |judged| Stands::Reached {
    after: 34 * MINUTE,
    judged,
  };
  let haiku = Judged {
    model: "Haiku 5.5".into(),
    tokens: 0,
  };
  let of = |time| Stands::WaitsForOthers {
    time: Worked {
      before: time,
      since: None,
    },
  };
  for (stands, words, ids) in [
    (
      at_work(Some("3 tests fail")),
      "18 min · 3 tests fail cargo test",
      vec!["check", "pause", "more"],
    ),
    (at_work(None), "18 min cargo test", vec!["check", "pause", "more"]),
    (
      of(MINUTE / 2),
      "less than a minute · waits for what works in the background cargo test",
      vec!["check", "pause", "more"],
    ),
    (
      Stands::WaitsForYou,
      "waits for your answer cargo test",
      vec!["check", "pause", "more"],
    ),
    (Stands::Checking, "checking with cargo test", vec!["pause", "more"]),
    (
      Stands::Paused,
      "paused cargo test Go on",
      vec!["check", "go-on", "more"],
    ),
    (reached(None), "reached in 34 min", vec!["end"]),
    (reached(Some(haiku)), "reached, as Haiku 5.5 judges", vec!["end"]),
    (
      stands_still("no progress any more", true),
      "no progress any more cargo test Go on",
      vec!["check", "go-on", "end"],
    ),
    (
      stands_still("at its limit", false),
      "at its limit cargo test",
      vec!["check", "end"],
    ),
  ] {
    let shown = Shown::new(stands);
    shown.change(|goal| goal.check = Check::Command(Run::in_folder_of_chat("cargo test")));
    let mut screen = shown.screen(WIDTH);
    assert_eq!(says(&screen), format!("All tests pass {words}"));
    assert_eq!(screen.bounds("goal").height, 44.0);
    for id in ["check", "pause", "go-on", "more", "end"] {
      assert_eq!(
        screen.is_there(&format!("goal-{id}")),
        ids.contains(&id),
        "{id}: {words}"
      );
    }
  }
}

#[test]
fn goal_line_says_what_was_pressed() {
  let shown = Shown::new(at_work(None));
  let mut screen = shown.screen(WIDTH);
  screen.click("goal-pause");
  assert_eq!(shown.taken(), [Press::Pause]);
  shown.change(|goal| goal.stands = Stands::Paused);
  screen.settle();
  screen.wait(DOUBLE);
  screen.click("goal-go-on");
  assert_eq!(shown.taken(), [Press::GoOn]);
  for (id, press) in [("goal-change", Press::Change), ("goal-end", Press::End)] {
    screen.wait(DOUBLE);
    screen.click("goal-more");
    screen.settle();
    screen.click(id);
    screen.settle();
    assert_eq!(shown.taken(), [Press::LooksForCommands, press]);
  }
  shown.change(|goal| goal.can_change = false);
  screen.wait(DOUBLE);
  screen.click("goal-more");
  screen.settle();
  screen.click("goal-change");
  assert_eq!(shown.taken(), [Press::LooksForCommands], "something else is in the box");
}

#[test]
fn goal_line_has_its_check_chosen_from_what_ran_or_typed() {
  let shown = Shown::new(at_work(None));
  let mut screen = shown.screen(WIDTH);
  let opens = |screen: &mut Screen| {
    screen.settle();
    screen.wait(DOUBLE);
    screen.click("goal-check");
    screen.settle();
  };
  opens(&mut screen);
  assert_eq!(shown.taken(), [Press::LooksForCommands]);
  assert!(
    screen
      .text("goal-check-by-model")
      .contains("A model judges, it can be wrong")
  );
  assert!(screen.text("goal-check-0").contains("cargo test"));
  screen.click("goal-check-1");
  let with = |command: &str| Press::CheckWith(Check::Command(Run::in_folder_of_chat(command)));
  assert_eq!(shown.taken(), [with("cargo clippy")]);

  shown.change(|goal| goal.check = Check::Command(Run::in_folder_of_chat("make")));
  opens(&mut screen);
  assert!(
    screen.text("goal-check-0").contains("make"),
    "what is chosen is there though it never ran"
  );
  shown.taken();
  screen.click("goal-check-another");
  screen.settle();
  assert!(!screen.is_there("goal-check-typed"));
  screen.write("  cargo test -q ");
  screen.settle();
  assert!(screen.text("goal-check-typed").contains("Check with cargo test -q"));
  screen.key("Enter");
  screen.settle();
  assert_eq!(shown.taken(), [with("cargo test -q")]);

  shown.change(|goal| goal.stands = Stands::Checking);
  screen.settle();
  screen.wait(DOUBLE);
  screen.click("goal-more");
  screen.settle();
  assert!(screen.is_there("goal-check-otherwise"));
}

#[test]
fn goal_line_says_in_which_folder_a_command_checks_that_is_not_that_of_the_chat() {
  let below = Run {
    folder: Some("packages/empty".into()),
    shell: Some("bash".into()),
    ..Run::in_folder_of_chat("npm test")
  };
  let shown = Shown::new(at_work(None));
  shown.change(|goal| {
    goal.commands = [Run::in_folder_of_chat("npm test"), below.clone()].into();
    goal.check = Check::Command(Run {
      shell: None,
      ..below.clone()
    });
  });
  let mut screen = shown.screen(WIDTH);
  assert_eq!(says(&screen), "All tests pass 18 min npm test in packages/empty");
  screen.click("goal-check");
  screen.settle();
  shown.taken();
  assert!(!screen.text("goal-check-0").contains("packages/empty"));
  assert!(screen.text("goal-check-1").contains("packages/empty"));
  assert!(
    !screen.is_there("goal-check-2"),
    "what looks the same stands there once"
  );
  screen.click("goal-check-1");
  assert_eq!(shown.taken(), [Press::CheckWith(Check::Command(below))]);
  shown.change(|goal| goal.stands = Stands::Checking);
  screen.settle();
  assert_eq!(says(&screen), "All tests pass checking with npm test in packages/empty");
}

#[test]
fn goal_line_keeps_its_buttons_where_there_is_little_room() {
  let shown = Shown::new(at_work(Some("3 tests fail")));
  shown.change(|goal| {
    goal.condition = "Every page of the timetable says when the last boat goes.\nAlso in winter.".into();
    goal.check = Check::Command(Run {
      folder: Some("packages/timetable".into()),
      ..Run::in_folder_of_chat("cargo test --workspace --all-features -- --nocapture")
    });
  });
  for width in [400, 520, WIDTH] {
    let mut screen = shown.screen(width);
    let line = screen.bounds("goal");
    assert_eq!((line.width, line.height), (width as f32, 44.0));
    let more = screen.bounds("goal-more");
    assert!(more.x + more.width <= width as f32, "{more:?} at {width}");
    let (check, pause) = (screen.bounds("goal-check"), screen.bounds("goal-pause"));
    assert!(check.x + check.width <= pause.x, "{check:?}, {pause:?} at {width}");
  }
}
