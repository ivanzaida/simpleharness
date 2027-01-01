mod to_try;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::question::{self, Picked};
use simpleharness_ui::answers::Answers;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::Stroke;
use simpleharness_ui::notice::{broke_off, failed, refused, stands, stopped, working};
use simpleharness_ui::plan::{self, Fold, Plan, PlanState, PlanStep, fold, plan};
use simpleharness_ui::question::{Answer, Choice, Press, Question, Round, answers, choice};
use simpleharness_ui::step::{sums_up, unanswered};

use self::to_try::{ToTry, asks, questions};
use crate::pages::Page;
use crate::show::{Shown, all, component};

pub const PAGE: Page = Page::of("questions", "Questions", draw);

const COLUMN: f32 = 760.0;

fn draw(ctx: &mut Ctx) -> Element {
  let words = Words::of(ctx);
  all([
    cards(),
    choices(),
    answer_cards(),
    component("question::answers").within(COLUMN, "Earlier layout", answers(&words, &answered())),
    plans(),
    plan_steps(&words),
    folds(&words),
    no_answers(ctx),
    component("step::sums_up").within(COLUMN, "It works", sums_up(&words, Clock::of(ctx).now() - 12_000)),
    failures(ctx),
    endings(ctx),
    component("notice::working").within(
      COLUMN,
      "At work",
      working("The runner, which does the work, has stopped. Starting it again…"),
    ),
    component("notice::stopped").state(
      "Stopped by you",
      stopped(
        ctx,
        "stopped",
        "You stopped Codex here.",
        [quiet("Try again").id("again-stopped").on_click(|_| {})],
      ),
    ),
    component("notice::stands").within(
      COLUMN,
      "Nothing has failed",
      stands(
        ctx,
        "Mini PC already has simpleharness 1.2.0, and this window is 1.1.0. Update this PC, and its chats open again.",
        [quiet("Update this PC").id("update-this").on_click(|_| {})],
      ),
    ),
    refusals(ctx),
  ])
}

fn cards() -> Shown {
  let where_to = [
    ("CHANGELOG.md", "Every fix since 1.4 is listed there."),
    ("The release page on GitHub", "The draft for 1.5 has no text yet."),
    ("Both", "The same two sentences in each."),
  ];
  let only = State {
    id: "only",
    agent: "Codex",
    asked_by: None,
    waiting_behind: 0,
    asks: asks("Where should the fix be mentioned?", &where_to, false),
    chosen: &[],
    words: "",
    place: None,
    refused: None,
  };
  let [_, cases, name] = questions();
  let several = State {
    id: "several",
    asks: cases,
    chosen: &[0, 1],
    words: "And a line with only commas: the harbour office sends one when a ferry is cancelled and nobody has filled in the row.",
    place: Some((2, 3)),
    ..only.clone()
  };
  let helper = State {
    id: "helper",
    agent: "DeepSeek",
    asked_by: Some("tests · DeepSeek"),
    waiting_behind: 2,
    asks: name,
    place: Some((3, 3)),
    ..only.clone()
  };
  let unheard = State {
    id: "unheard",
    asks: asks("Where should the fix be mentioned?", &[], false),
    words: "Only in the log",
    refused: Some("The runner, which does the work, has stopped."),
    ..only.clone()
  };
  let long = State {
    id: "long",
    asks: asks(&LONG.repeat(4), &[(&LONG[..90], &*LONG.repeat(2)); 5], false),
    place: Some((1, 3)),
    ..only.clone()
  };
  component("question::Question")
    .within(
      COLUMN,
      "Three questions, to be answered as in a chat",
      Element::component::<ToTry>(()),
    )
    .within(COLUMN, "The only one", card(only))
    .within(COLUMN, "One of several, with own words", card(several))
    .within(COLUMN, "Of a helper, without answers to choose", card(helper))
    .within(COLUMN, "The answer did not reach the runner", card(unheard))
    .within(COLUMN, "Higher than half the window", card(long))
}

const LONG: &str = "The import finds rows of two years in one file, and the header names only the later one. Rows of the \
                    earlier year have five columns, those of the later one six, for there is a ferry more on Sundays. ";

fn card(state: State) -> Element {
  Element::component_keyed::<Card>(state.id, state)
}

#[derive(Clone, PartialEq)]
struct State {
  id: &'static str,
  agent: &'static str,
  asked_by: Option<&'static str>,
  waiting_behind: usize,
  asks: question::Choice,
  chosen: &'static [usize],
  words: &'static str,
  place: Option<(usize, usize)>,
  refused: Option<&'static str>,
}

struct Card {
  round: Signal<Round>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for Card {
  type Props = State;

  fn create(ctx: &mut Ctx) -> Self {
    let state = ctx.props::<State>().clone();
    let mut round = Round::new(&[state.asks]);
    for &chosen in state.chosen {
      round.press(Press::Choice(chosen));
    }
    let round = ctx.signal(round);
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
      let round = round.clone();
      Arc::new(move |press| {
        round.update(|round| {
          round.press(press);
        });
      })
    };
    let shown = round.with_untracked(|round| round.question(state.id, state.agent, on_press.clone()));
    shown.own_words.set(state.words.to_owned());
    Self { round, on_press }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let state = ctx.props::<State>();
    let shown = Question {
      placeholder: None,
      asked_by: state.asked_by.map(str::to_owned),
      waiting_behind: state.waiting_behind,
      place: state.place,
      refused: state.refused.map(str::to_owned),
      ..self
        .round
        .with(|round| round.question(state.id, state.agent, self.on_press.clone()))
    };
    // Else the one to be tried, which listens on the whole page, would go on.
    Column::new().child(shown).on_key_down(|event: KeyboardEvent| {
      if event.focus_within && Stroke::from("Ctrl+Enter").is(&event) {
        event.stop_propagation();
        event.prevent_default();
      }
    })
  }
}

fn choices() -> Shown {
  let of = |id: &str, name: &str, is_one_of_several, is_chosen| {
    let name = Choice {
      name: name.to_owned(),
      note: None,
    };
    choice(id, &name, is_one_of_several, is_chosen, || {})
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

fn answer_cards() -> Shown {
  let long = Answer {
    question: "SH-10 and SH-5 are being worked on, SH-25 waits for Claude, and SH-11 and SH-12 wait for SH-10, \
      which you have to merge. DeepSeek is free, and only one of the remaining issues can start now. Should I start it?"
      .into(),
    said: Some("Yes, but with Codex, and all that is ready tonight".into()),
  };
  let closed = Answer {
    question: questions()[0].question.clone(),
    said: None,
  };
  component("answers::Answers")
    .within(
      COLUMN,
      "Answered and left out",
      Answers {
        id: "answered".into(),
        answers: answered().into(),
        closed: false,
      },
    )
    .within(
      COLUMN,
      "Closed without an answer",
      Answers {
        id: "closed".into(),
        answers: [closed].into(),
        closed: true,
      },
    )
    .within(
      500.0,
      "A long question",
      Answers {
        id: "long-answered".into(),
        answers: [long].into(),
        closed: false,
      },
    )
}

fn answered() -> [Answer; 3] {
  let picks = |asked: &question::Choice, many: usize, words: Option<&str>| {
    let labels = asked.options.iter().take(many).map(|option| option.label.clone());
    let picked = Picked {
      labels: labels.collect(),
      words: words.map(str::to_owned),
    };
    Answer::for_card(&asked.question, &picked)
  };
  let [blank, cases, name] = questions();
  [
    picks(&blank, 1, None),
    picks(&cases, 2, Some("And a line with only commas")),
    picks(&name, 0, None),
  ]
}

fn plans() -> Shown {
  let of = |id, begins_open, hidden, steps| {
    let drawn = DrawnPlan {
      id,
      has_headline: id != "plan-at-work",
      begins_open,
      hidden,
      steps,
    };
    Element::component_keyed::<PlanToTry>(id, drawn)
  };
  component("plan::plan")
    .within(
      COLUMN,
      "Without a headline, with a step that needs several lines",
      of("plan-at-work", true, (0, 0), &AT_WORK),
    )
    .within(
      COLUMN,
      "With a headline, a long one, with what is near",
      of("plan-long", true, (10, 9), &LONG_PLAN),
    )
    .within(
      COLUMN,
      "Folded after the turn",
      of("plan-folded", false, (0, 0), &ALL_DONE),
    )
    .within(
      COLUMN,
      "Opened after the turn",
      of("plan-opened", true, (0, 0), &ALL_DONE),
    )
    .within(COLUMN, "Broken off", of("plan-broken-off", true, (0, 0), &BROKEN_OFF))
}

const HEADLINE: &str = "Read the timetables of the harbour office from their PDFs";
const AT_WORK: [(&str, PlanState); 4] = [
  ("Skip blank lines", PlanState::Done),
  (
    "Write each one to import.log with its file and line, and once at the end of a file how many of its lines were blank, \
     so that whoever reads the log finds out at a glance",
    PlanState::AtWork,
  ),
  ("Add tests for your three cases", PlanState::ToCome),
  ("Say in the README where the log is", PlanState::ToCome),
];
const LONG_PLAN: [(&str, PlanState); 5] = [
  ("Read the tables of one PDF page", PlanState::Done),
  ("Join a table that goes on over two pages", PlanState::AtWork),
  ("Tell weekdays, Sundays and holidays apart", PlanState::ToCome),
  (
    "Skip the rows that only say that a ferry is cancelled",
    PlanState::ToCome,
  ),
  ("Take the footnotes in, such as “not on 24 December”", PlanState::ToCome),
];
const ALL_DONE: [(&str, PlanState); 3] = [
  ("Skip blank lines", PlanState::Done),
  ("Add tests for your three cases", PlanState::Done),
  ("Say in the README where the log is", PlanState::Done),
];
const BROKEN_OFF: [(&str, PlanState); 4] = [
  ("Skip blank lines", PlanState::Done),
  ("Add tests for your three cases", PlanState::Done),
  ("Run the tests for CSV files", PlanState::StoppedHere),
  ("Say in the README where the log is", PlanState::ToCome),
];

#[derive(Clone, PartialEq)]
struct DrawnPlan {
  id: &'static str,
  has_headline: bool,
  begins_open: bool,
  hidden: (usize, usize),
  steps: &'static [(&'static str, PlanState)],
}

struct PlanToTry {
  is_open: Signal<bool>,
  on_press: Arc<dyn Fn() + Send + Sync>,
}

impl Component for PlanToTry {
  type Props = DrawnPlan;

  fn create(ctx: &mut Ctx) -> Self {
    let is_open = ctx.signal(ctx.props::<DrawnPlan>().begins_open);
    let on_press = {
      let is_open = is_open.clone();
      Arc::new(move || is_open.update(|open| *open = !*open))
    };
    Self { is_open, on_press }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let DrawnPlan {
      id,
      has_headline,
      hidden,
      steps,
      ..
    } = ctx.props::<DrawnPlan>().clone();
    let words = Words::of(ctx);
    let (before, after) = hidden;
    let done = steps.iter().filter(|(_, state)| *state == PlanState::Done).count();
    let shown = self.is_open.get().then(|| {
      let earlier = (before > 0).then(|| {
        let fold_id = format!("{id}-earlier");
        fold(&words, &fold_id, Fold::Earlier { hidden: before }, || {})
      });
      let more = (after > 0).then(|| fold(&words, &format!("{id}-more"), Fold::More { hidden: after }, || {}));
      let steps = steps.iter().map(|(says, state)| {
        let step = PlanStep {
          words: (*says).to_owned(),
          state: *state,
        };
        plan::step(&words, &step)
      });
      earlier.into_iter().chain(steps).chain(more).collect()
    });
    let shown = Plan {
      id: id.into(),
      headline: (has_headline && self.is_open.get()).then(|| HEADLINE.to_owned()),
      done: before + done,
      all: before + steps.len() + after,
      steps: shown,
      on_press: self.on_press.clone(),
      moves: true,
    };
    plan(&words, shown)
  }
}

fn plan_steps(words: &Words) -> Shown {
  let of = |step: &str, state| {
    let step = PlanStep {
      words: step.to_owned(),
      state,
    };
    plan::step(words, &step)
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
      "At work when its computer was last reached",
      of("Skip blank lines and write them to the log", PlanState::LastSeen),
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

fn folds(words: &Words) -> Shown {
  component("plan::fold")
    .state(
      "Those before",
      fold(words, "fold-earlier", Fold::Earlier { hidden: 10 }, || {}),
    )
    .state("Those after", fold(words, "fold-more", Fold::More { hidden: 9 }, || {}))
    .state("All are there", fold(words, "fold-less", Fold::Less, || {}))
}

fn no_answers(ctx: &mut Ctx) -> Shown {
  let (words, again) = (Words::of(ctx), Clock::of(ctx).now() + 8000);
  component("step::unanswered")
    .within(
      COLUMN,
      "The agent says when it asks again",
      unanswered(&words, Some(again), Some((3, Some(10)))),
    )
    .within(COLUMN, "It does not", unanswered(&words, None, None))
}

fn failures(ctx: &mut Ctx) -> Shown {
  let help = |id: &str, label: &str| quiet(label).id(id.to_owned()).on_click(|_| {});
  let again = |id: &str| help(id, "Try again");
  component("notice::failed")
    .within(
      COLUMN,
      "With what mends it",
      failed(
        ctx,
        "DeepSeek doesn’t accept the key.",
        [help("replace", "Replace key"), again("again-key")],
      ),
    )
    .within(
      COLUMN,
      "Another account is free",
      failed(
        ctx,
        "The Claude Code account Personal is at its limit until 16:00.",
        [help("again-work", "Try again with Work")],
      ),
    )
    .within(
      COLUMN,
      "In several lines",
      failed(
        ctx,
        "The runner, which does the work, can’t be started:\nC:\\Users\\Kim\\AppData\\Local\\Programs\\simpleharness\\simpleharness-runner.exe: The system cannot find the file specified. (os error 2)",
        [again("again-runner")],
      ),
    )
}

fn endings(ctx: &mut Ctx) -> Shown {
  let help = |id: &str, label: &str| quiet(label).id(id.to_owned()).on_click(|_| {});
  component("notice::broke_off")
    .within(
      COLUMN,
      "With what mends it",
      broke_off(
        ctx,
        "broke-off",
        "DeepSeek doesn’t accept the key.",
        [help("ends-replace", "Replace key"), help("ends-again", "Try again")],
      ),
    )
    .within(
      COLUMN,
      "A long reason",
      broke_off(
        ctx,
        "broke-off-long",
        "Codex ended with an error: stream disconnected before completion: the server closed the connection while it sent the answer.",
        [help("ends-again-long", "Try again")],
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
