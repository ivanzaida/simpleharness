use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::goal::{Check, Run};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::goal::{GoalLine, Judged, OnPress, Press, Stands, Worked};

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("goal", "Goal", draw);

const COLUMN: f32 = 736.0;
const NARROWEST: f32 = 420.0;
const MINUTE: u64 = 60_000;

const TESTS: &str = "All tests pass";
const LONG: &str = "Every page of the timetable reads the winter months right, also past midnight, and no test is \
  switched off or made to expect less for it";

fn below() -> Run {
  Run {
    folder: Some("packages/empty".into()),
    ..Run::in_folder_of_chat("npm test")
  }
}

fn draw(ctx: &mut Ctx) -> Element {
  let time = Worked {
    before: 0,
    since: Some(Clock::of(ctx).now() - 18 * MINUTE),
  };
  let by_command = || Check::Command(Run::in_folder_of_chat("cargo test"));
  let still = |why: &str, can_go_on| Stands::StandsStill {
    why: why.into(),
    can_go_on,
  };
  let at_work = |said: &str| Stands::AtWork {
    time,
    said: Some(said.into()),
  };
  let states = [
    ("At work", "at-work", TESTS, at_work("3 tests fail"), by_command()),
    (
      "At work, and a model judges",
      "judged",
      TESTS,
      at_work("it does not hold yet"),
      Check::ByModel,
    ),
    (
      "Nothing is checked while something works in the background",
      "others",
      TESTS,
      Stands::WaitsForOthers { time },
      by_command(),
    ),
    (
      "Checking in a folder below that of the chat",
      "below",
      TESTS,
      at_work("3 tests fail"),
      Check::Command(below()),
    ),
    ("Checking", "checking", TESTS, Stands::Checking, by_command()),
    ("Paused", "paused", TESTS, Stands::Paused, by_command()),
    ("It needs the person", "asks", TESTS, Stands::WaitsForYou, by_command()),
    (
      "Reached",
      "reached",
      TESTS,
      Stands::Reached {
        after: 34 * MINUTE,
        judged: None,
      },
      by_command(),
    ),
    (
      "Reached, but only judged",
      "reached-as-judged",
      "The readme explains the import",
      Stands::Reached {
        after: 34 * MINUTE,
        judged: Some(Judged {
          model: "Haiku 5.5".into(),
          tokens: 1840,
        }),
      },
      Check::ByModel,
    ),
    (
      "Why it stands still",
      "no-progress",
      TESTS,
      still("no progress any more", true),
      by_command(),
    ),
    (
      "At a limit there is nothing to go on with",
      "at-limit",
      TESTS,
      still("Claude Code, Work is at its limit until 16:00", false),
      by_command(),
    ),
  ];
  let shown = states.into_iter().fold(
    component("goal::GoalLine"),
    |shown, (word, id, condition, stands, check)| {
      let goal = Tries {
        id,
        condition,
        stands,
        check,
      };
      shown.within(COLUMN, word, Element::component_keyed::<Tried>(id, goal))
    },
  );
  let narrow = Tries {
    id: "narrow",
    condition: LONG,
    stands: at_work("3 tests fail"),
    check: Check::Command(Run::in_folder_of_chat(
      "cargo test --workspace --no-fail-fast -- --skip live_",
    )),
  };
  all([shown.within(
    NARROWEST,
    "With little room",
    Element::component_keyed::<Tried>("narrow", narrow),
  )])
}

#[derive(Clone, PartialEq)]
struct Tries {
  id: &'static str,
  condition: &'static str,
  stands: Stands,
  check: Check,
}

struct Tried {
  now: Signal<Option<Tries>>,
  on_press: OnPress,
}

impl Component for Tried {
  type Props = Tries;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = ctx.props::<Tries>().clone();
    let now = ctx.signal(Some(begins));
    let on_press = {
      let now = now.clone();
      let time = Worked { before: 0, since: None };
      Arc::new(move |press| {
        now.update(|now| match (press, now.as_mut()) {
          (Press::End, _) => *now = None,
          (Press::Pause, Some(goal)) => goal.stands = Stands::Paused,
          (Press::GoOn, Some(goal)) => goal.stands = Stands::AtWork { time, said: None },
          (Press::CheckWith(check), Some(goal)) => goal.check = check,
          (Press::Change | Press::LooksForCommands, _) | (_, None) => {}
        });
      })
    };
    Self { now, on_press }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let line = self.now.get().map(|goal| GoalLine {
      id: format!("goal-{}", goal.id).into(),
      condition: goal.condition.to_owned(),
      stands: goal.stands,
      check: goal.check,
      commands: Arc::new([Run::in_folder_of_chat("cargo test"), below()]),
      can_change: true,
      on_press: self.on_press.clone(),
    });
    Column::new().with_children(line)
  }
}
