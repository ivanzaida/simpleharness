use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::question::{Choice, ChoiceOption, Picked};
use simpleharness_ui::controls::{focus, quiet};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::{self, Listening};
use simpleharness_ui::question::{Answer, End, Press, Question, Round, answers};
use simpleharness_ui::step::{Opens, State, Word, step};
use simpleharness_ui::theme::{Radius, Space};

use crate::show::keeps;

const ALL: Dimension = Dimension::Pct(100.0);
const SECOND: Duration = Duration::from_secs(1);

pub(super) fn asks(question: &str, options: &[(&str, &str)], several: bool) -> Choice {
  let options = options.iter().map(|(label, description)| ChoiceOption {
    label: (*label).to_owned(),
    description: (*description).to_owned(),
  });
  Choice {
    question: question.to_owned(),
    options: options.collect(),
    several,
  }
}

pub(super) fn questions() -> [Choice; 3] {
  [
    asks(
      "What should the import do with a blank line inside a file?",
      &[
        (
          "Skip it and write it to the log",
          "The rows after it are imported, and the log says which line it was.",
        ),
        ("Skip it", "Nobody learns that something may be missing there."),
        (
          "Stop there, as it does today",
          "Whoever sent the file has to mend it first.",
        ),
      ],
      false,
    ),
    asks(
      "Which cases should the tests cover?",
      &[
        ("One blank line between two rows", ""),
        ("Several blank lines at the end", ""),
        ("A line with only spaces", ""),
        ("A file with nothing but blank lines", ""),
      ],
      true,
    ),
    asks("What should the log file be called?", &[], false),
  ]
}

#[derive(Clone, PartialEq)]
enum Stage {
  Asks,
  Sends(Vec<Picked>),
  Over(Asked),
}

#[derive(Clone, PartialEq)]
struct Asked {
  answers: Arc<[Answer]>,
  is_closed: bool,
  is_open: bool,
}

impl Asked {
  fn answered(picked: &[Picked]) -> Self {
    let answers = questions().into_iter().zip(picked);
    Self {
      answers: answers
        .map(|(asked, picked)| Answer::of(&asked.question, picked))
        .collect(),
      is_closed: false,
      is_open: true,
    }
  }

  fn closed() -> Self {
    let nothing = questions().map(|_| Picked::default());
    Self {
      is_closed: true,
      is_open: false,
      ..Self::answered(&nothing)
    }
  }
}

pub(super) struct ToTry {
  round: Signal<Round>,
  stage: Signal<Stage>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
  focus: Focus,
  _answers: Listening,
}

#[derive(Clone)]
struct Focus {
  moves: FocusHandle,
  place: ElementRef,
  begins: ElementRef,
  again: ElementRef,
}

impl Focus {
  /// For when what has the focus is about to go or to be dimmed. Whoever uses the mouse sees no focus, and it is not moved.
  fn goes_to(&self, element: &ElementRef) {
    if self.place.focus_visible_within_signal().get_untracked() {
      self.moves.focus(element);
    }
  }
}

impl Component for ToTry {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let (round, stage) = (ctx.signal(Round::new(&questions())), ctx.signal(Stage::Asks));
    let focus = Focus {
      moves: ctx.focus_handle(),
      place: ElementRef::new(),
      begins: ElementRef::new(),
      again: ElementRef::new(),
    };
    let arrives = {
      let (stage, focus) = (stage.clone(), focus.clone());
      ctx.create_timeout(SECOND, move || {
        if let Stage::Sends(picked) = stage.get_untracked() {
          stage.set(Stage::Over(Asked::answered(&picked)));
          focus.goes_to(&focus.again);
        }
      })
    };
    let on_press: Arc<dyn Fn(Press) + Send + Sync> = {
      let (round, stage, focus) = (round.clone(), stage.clone(), focus.clone());
      Arc::new(move |press| {
        if stage.with_untracked(|stage| *stage != Stage::Asks) {
          return;
        }
        let mut end = None;
        round.update(|round| end = round.press(press));
        match end {
          Some(End::Answered(picked)) => {
            stage.set(Stage::Sends(picked));
            focus.goes_to(&focus.place);
            arrives.restart();
          }
          Some(End::Closed) => {
            stage.set(Stage::Over(Asked::closed()));
            focus.goes_to(&focus.again);
          }
          None => {}
        }
      })
    };
    let answers = {
      let (stage, on_press) = (stage.clone(), on_press.clone());
      keys::on_page(ctx, "Ctrl+Enter", move || {
        let is_there = stage.with_untracked(|stage| !matches!(stage, Stage::Over(_)));
        if is_there {
          on_press(Press::Answer);
        }
        is_there
      })
    };
    Self {
      round,
      stage,
      on_press,
      focus,
      _answers: answers,
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let place = Column::new()
      .ref_element(self.focus.place.clone())
      .width(ALL)
      .spacing(Space::Md)
      .align_items(Alignment::Start)
      .focusable(true)
      .rounded(Radius::Xl)
      .focus_visible(|style| style.outline(focus()));
    let stage = self.stage.get();
    if let Stage::Over(asked) = stage {
      let (round, stage, focus) = (self.round.clone(), self.stage.clone(), self.focus.clone());
      let again = quiet("Ask again")
        .id("ask-again")
        .ref_element(self.focus.again.clone())
        .on_click(move |_| {
          round.set(Round::new(&questions()));
          stage.set(Stage::Asks);
          focus.goes_to(&focus.begins);
        });
      return place.child(keeps(asked, line)).child(again);
    }
    place.child(Question {
      is_busy: stage != Stage::Asks,
      begins: Some(self.focus.begins.clone()),
      ..self
        .round
        .with(|round| round.question("to-try", "Codex", self.on_press.clone()))
    })
  }
}

fn line(ctx: &mut Ctx, asked: &Signal<Asked>) -> Element {
  let folds = {
    let asked = asked.clone();
    Arc::new(move || asked.update(|asked| asked.is_open = !asked.is_open))
  };
  let Asked {
    answers: said,
    is_closed,
    is_open,
  } = asked.get();
  let line = step("to-try-asked", State::Done { after: None }, "Asked")
    .about([Word::Plain("3 questions".to_owned())])
    .result(is_closed.then(|| "closed without an answer".to_owned()))
    .opens(Opens::Below { is_open }, folds);
  match is_open {
    true => line.below(answers(&Words::of(ctx), &said)).into(),
    false => line.into(),
  }
}
