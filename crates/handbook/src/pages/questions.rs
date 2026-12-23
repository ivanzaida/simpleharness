use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::notice::{failed, refused, stopped, working};
use simpleharness_ui::plan::{self, Fold, PlanState, PlanStep, fold};
use simpleharness_ui::question::{Answer, Choice, Press, Question, answers, choice};
use simpleharness_ui::step::unanswered;

use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("questions", "Questions", draw);

const COLUMN: f32 = 760.0;

fn draw(ctx: &mut Ctx) -> Element {
  all([
    cards(),
    choices(),
    component("question::answers").within(COLUMN, "Answered and left out", answers(&answered())),
    plan_steps(),
    folds(),
    no_answers(ctx),
    failures(),
    component("notice::working").within(
      COLUMN,
      "At work",
      working("The runner, which does the work, has stopped. Starting it again…"),
    ),
    component("notice::stopped").state(
      "Stopped by you",
      stopped(
        "You stopped Codex here.",
        [quiet("Try again").id("again-stopped").on_click(|_| {})],
      ),
    ),
    refusals(ctx),
  ])
}

fn choice_of(name: &str, note: Option<&str>) -> Choice {
  Choice {
    name: name.to_owned(),
    note: note.map(str::to_owned),
  }
}

fn cards() -> Shown {
  let only = Asks {
    id: "only",
    agent: "Codex",
    asked_by: None,
    asks: "Where should the fix be mentioned?".to_owned(),
    choices: Arc::new([
      choice_of("CHANGELOG.md", Some("Every fix since 1.4 is listed there.")),
      choice_of("The release page on GitHub", Some("The draft for 1.5 has no text yet.")),
      choice_of("Both", Some("The same two sentences in each.")),
    ]),
    takes_several: false,
    chosen: &[],
    words: "",
    place: None,
    refused: None,
  };
  let several = Asks {
    id: "several",
    asks: "Which cases should the tests cover?".to_owned(),
    choices: Arc::new([
      choice_of("One blank line between two rows", None),
      choice_of("Several blank lines at the end", None),
      choice_of("A line with only spaces", None),
      choice_of("A file with nothing but blank lines", None),
    ]),
    takes_several: true,
    chosen: &[0, 1],
    words: "And a line with only commas: the harbour office sends one when a ferry is cancelled and nobody has filled in the row.",
    place: Some((2, 3)),
    ..only.clone()
  };
  let helper = Asks {
    id: "helper",
    agent: "DeepSeek",
    asked_by: Some("DeepSeek, for Claude Code"),
    asks: "What should the log file be called?".to_owned(),
    choices: Arc::new([]),
    place: Some((3, 3)),
    ..only.clone()
  };
  let unheard = Asks {
    id: "unheard",
    words: "Only in the log",
    choices: Arc::new([]),
    refused: Some("The runner, which does the work, has stopped."),
    ..only.clone()
  };
  let long = Asks {
    id: "long",
    asks: LONG.repeat(4),
    choices: (0..5).map(|_| choice_of(&LONG[..90], Some(&LONG.repeat(2)))).collect(),
    place: Some((1, 3)),
    ..only.clone()
  };
  component("question::Question")
    .within(COLUMN, "The only one", card(only))
    .within(COLUMN, "One of several, with own words", card(several))
    .within(COLUMN, "Of a helper, without answers to choose", card(helper))
    .within(COLUMN, "The answer did not reach the runner", card(unheard))
    .within(COLUMN, "Higher than half the window", card(long))
}

const LONG: &str = "The import finds rows of two years in one file, and the header names only the later one. Rows of the \
                    earlier year have five columns, those of the later one six, for there is a ferry more on Sundays. ";

fn card(asks: Asks) -> Element {
  Element::component_keyed::<Asked>(asks.id, asks)
}

#[derive(Clone, PartialEq)]
struct Asks {
  id: &'static str,
  agent: &'static str,
  asked_by: Option<&'static str>,
  asks: String,
  choices: Arc<[Choice]>,
  takes_several: bool,
  chosen: &'static [usize],
  words: &'static str,
  place: Option<(usize, usize)>,
  refused: Option<&'static str>,
}

struct Asked {
  chosen: Signal<Vec<usize>>,
  own_words: Signal<String>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for Asked {
  type Props = Asks;

  fn create(ctx: &mut Ctx) -> Self {
    let asks = ctx.props::<Asks>().clone();
    let chosen = ctx.signal(asks.chosen.to_vec());
    let on_press = {
      let chosen = chosen.clone();
      Arc::new(move |press| {
        let Press::Choice(at) = press else { return };
        chosen.update(|chosen| match chosen.iter().position(|chosen| *chosen == at) {
          Some(place) => drop(chosen.remove(place)),
          None if asks.takes_several => chosen.push(at),
          None => *chosen = vec![at],
        });
      })
    };
    Self {
      chosen,
      own_words: Signal::new(asks.words.to_owned()),
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let asks = ctx.props::<Asks>().clone();
    Question {
      id: asks.id.into(),
      agent: asks.agent.to_owned(),
      asked_by: asks.asked_by.map(str::to_owned),
      asks: asks.asks,
      choices: asks.choices,
      takes_several: asks.takes_several,
      chosen: self.chosen.get(),
      own_words: self.own_words.clone(),
      place: asks.place,
      is_busy: false,
      refused: asks.refused.map(str::to_owned),
      on_press: self.on_press.clone(),
    }
  }
}

fn choices() -> Shown {
  let of = |id: &str, name: &str, is_one_of_several, is_chosen| {
    choice(id, &choice_of(name, None), is_one_of_several, is_chosen, || {})
  };
  component("question::choice")
    .within(
      COLUMN,
      "One answer",
      of("choice-one", "The release page on GitHub", false, false),
    )
    .within(COLUMN, "Chosen", of("choice-one-chosen", "CHANGELOG.md", false, true))
    .within(
      COLUMN,
      "Several answers",
      of("choice-several", "A line with only spaces", true, false),
    )
    .within(
      COLUMN,
      "Chosen",
      of("choice-several-chosen", "One blank line between two rows", true, true),
    )
}

fn answered() -> [Answer; 3] {
  let answer = |question: &str, said: Option<&str>| Answer {
    question: question.to_owned(),
    said: said.map(str::to_owned),
  };
  [
    answer(
      "What should the import do with a blank line inside a file?",
      Some("Skip it and write it to the log"),
    ),
    answer(
      "Which cases should the tests cover?",
      Some("One blank line between two rows, several blank lines at the end"),
    ),
    answer("What should the log file be called?", None),
  ]
}

fn plan_steps() -> Shown {
  let of = |words: &str, state| {
    plan::step(&PlanStep {
      words: words.to_owned(),
      state,
    })
  };
  component("plan::step")
    .within(
      COLUMN,
      "Done",
      of("Find where a blank line is rejected", PlanState::Done),
    )
    .within(
      COLUMN,
      "At work",
      of("Skip blank lines and write them to the log", PlanState::AtWork),
    )
    .within(
      COLUMN,
      "Still to come",
      of("Add tests for blank lines and for a line of commas", PlanState::ToCome),
    )
    .within(
      COLUMN,
      "Where the agent stopped",
      of("Run all tests", PlanState::StoppedHere),
    )
}

fn folds() -> Shown {
  component("plan::fold")
    .state(
      "Those before",
      fold("fold-earlier", Fold::Earlier { hidden: 10 }, || {}),
    )
    .state("Those after", fold("fold-more", Fold::More { hidden: 9 }, || {}))
    .state("All are there", fold("fold-less", Fold::Less, || {}))
}

fn no_answers(ctx: &mut Ctx) -> Shown {
  let again = Clock::of(ctx).now() + 8000;
  component("step::unanswered")
    .within(
      COLUMN,
      "The agent says when it asks again",
      unanswered(Some(again), Some((3, Some(10)))),
    )
    .within(COLUMN, "It does not", unanswered(None, None))
}

fn failures() -> Shown {
  let help = |id: &str, label: &str| quiet(label).id(id.to_owned()).on_click(|_| {});
  let again = |id: &str| help(id, "Try again");
  component("notice::failed")
    .within(
      COLUMN,
      "With what mends it",
      failed(
        "DeepSeek does not accept the key.",
        [help("replace", "Replace key"), again("again-key")],
      ),
    )
    .within(
      COLUMN,
      "Another account is free",
      failed(
        "The Claude Code account Personal is at its limit until 16:00.",
        [help("again-work", "Try again with Work")],
      ),
    )
    .within(
      COLUMN,
      "In several lines",
      failed(
        "The runner, which does the work, can’t be started:\nC:\\Users\\Kim\\AppData\\Local\\Programs\\simpleharness\\simpleharness-runner.exe: The system cannot find the file specified. (os error 2)",
        [again("again-runner")],
      ),
    )
}

fn refusals(ctx: &mut Ctx) -> Shown {
  component("notice::refused")
    .within(
      COLUMN,
      "One line",
      refused(
        ctx,
        "refused-close",
        "timetable.pdf was left out. Only pictures can be sent: PNG, JPEG, GIF and WebP.",
        || {},
      ),
    )
    .within(
      COLUMN,
      "Two lines",
      refused(
        ctx,
        "gone-close",
        r"The folder of this project is no longer there: E:\code\ferry-times. Put it back, or go on in a chat of another project.",
        || {},
      ),
    )
}
