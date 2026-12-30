use std::sync::Arc;

use lurq::components::Column;
use lurq::core::Signal;
use lurq::layout::quad::Quad;
use simpleharness_link::question::Picked;
use simpleharness_link::settings::Theme;
use simpleharness_ui::answers::Answers;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::plan::{self, Fold, Plan, PlanState, PlanStep, fold, plan};
use simpleharness_ui::question::Answer;

use crate::support::Screen;

const LONG: &str = "Write each one to import.log with its file and line, and say at the end how many there were";

fn beside_answers(theme: Theme) -> Screen {
  let is_open = Signal::new(true);
  let on_press: Arc<dyn Fn() + Send + Sync> = {
    let is_open = is_open.clone();
    Arc::new(move || is_open.update(|open| *open = !*open))
  };
  let mut screen = Screen::in_theme(theme, (420, 520), move |ctx| {
    let words = Words::of(ctx);
    let steps = is_open.get().then(|| {
      let steps = [
        ("Skip blank lines", PlanState::Done),
        (LONG, PlanState::AtWork),
        ("Add tests", PlanState::ToCome),
      ];
      let steps = steps.map(|(says, state)| {
        let step = PlanStep {
          words: says.to_owned(),
          state,
        };
        plan::step(&words, &step)
      });
      let more = fold(&words, "plan-more", Fold::More { hidden: 2 }, || {});
      steps.into_iter().chain([more]).collect()
    });
    let shown = Plan {
      id: "plan".into(),
      headline: None,
      done: 1,
      all: 5,
      steps,
      on_press: on_press.clone(),
    };
    Column::new()
      .child(Answers {
        id: "answers".into(),
        answers: [Answer::for_card("When?", &Picked::default())].into(),
        closed: false,
      })
      .child(plan(&words, shown))
      .into()
  });
  screen.settle();
  screen
}

fn frame(screen: &mut Screen, id: &str) -> Option<Quad> {
  let at = screen.bounds(id);
  let is_there = |quad: &Quad| (quad.x, quad.y, quad.width, quad.height) == (at.x, at.y, at.width, at.height);
  screen
    .painted()
    .into_iter()
    .find(|quad| quad.border.is_some() && is_there(quad))
}

#[test]
fn plan_has_the_frame_of_the_answers_while_it_is_open() {
  for theme in [Theme::Dark, Theme::Light] {
    let mut screen = beside_answers(theme);
    let answers = frame(&mut screen, "answers").expect("the answers have a frame");
    let framed = frame(&mut screen, "plan-block").expect("an open plan has a frame");
    let of = |quad: &Quad| {
      let sides = quad.border.unwrap();
      let line =
        [sides.top, sides.right, sides.bottom, sides.left].map(|side| side.map(|side| (side.width, side.color)));
      (
        quad.x,
        quad.width,
        quad.border_radius.map(|radius| radius.to_array()),
        line,
      )
    };
    assert_eq!(of(&framed), of(&answers));

    let (block, head) = (screen.bounds("plan-block"), screen.bounds("plan"));
    assert_eq!((head.x - block.x, head.y - block.y), (16.0, 12.0));
    let more = screen.bounds("plan-more");
    assert_eq!(more.y + more.height, block.y + block.height - 12.0);
    let steps = more.y - (head.y + head.height + 4.0);
    assert!(steps > 3.0 * 24.0, "the long step wraps: {steps}");
    assert!(screen.shows(LONG));
    assert_eq!(screen.sticks_out_of("plan-block"), Vec::<String>::new());
    screen.picture(&format!("plan-{theme:?}"));
  }
}

#[test]
fn plan_folds_into_a_line_without_a_frame_and_keeps_the_focus() {
  let mut screen = beside_answers(Theme::Dark);
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("plan"));
  screen.key("Enter");
  screen.settle();
  assert!(frame(&mut screen, "plan-block").is_none());
  assert_eq!(screen.bounds("plan-block").height, 20.0);
  assert_eq!(screen.bounds("plan").x, screen.bounds("plan-block").x);
  assert_eq!(screen.label("plan"), "Plan 1 of 5 done");
  assert_eq!(screen.said("plan", "a11y_expanded").as_deref(), Some("false"));
  assert_eq!(screen.focus().as_deref(), Some("plan"));
  screen.key("Enter");
  screen.settle();
  assert!(frame(&mut screen, "plan-block").is_some());
  assert_eq!(screen.said("plan", "a11y_expanded").as_deref(), Some("true"));
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("plan-more"));
}
