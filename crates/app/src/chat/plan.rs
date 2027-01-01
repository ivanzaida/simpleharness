use std::ops::Range;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Ref, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::motion::{room_above, unfolds};
use simpleharness_ui::plan::{self, Fold as Row, PlanState, PlanStep};
use simpleharness_ui::theme::Space;

use crate::chat::transcript::reading::Reading;
use crate::known::{Fold, OpenChat};
use crate::story::{Key, Plan};

const ALL: Dimension = Dimension::Pct(100.0);
const MOST: usize = 8;
const NEXT: usize = 3;
const AROUND_ITS_FRAME: f32 = Space::Xs.px();

#[derive(Clone, PartialEq)]
pub struct PlanLineProps {
  pub chat: OpenChat,
  pub key: Key,
  pub plan: Plan,
}

pub struct PlanLine {
  folding: Folding,
  buttons: Buttons,
  reading: Option<Reading>,
  worked: Ref<Option<bool>>,
}

struct Buttons {
  earlier: ElementRef,
  later: ElementRef,
}

impl Component for PlanLine {
  type Props = PlanLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      folding: Folding::new(),
      buttons: Buttons::new(),
      reading: ctx.use_context(),
      worked: Ref::new(None),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let PlanLineProps { chat, key, plan } = ctx.props::<PlanLineProps>().clone();
    let is_open = self.folding.is_open(&chat, key, plan.works);
    let is_away = |reading: &Reading| reading.is_away().get_untracked();
    // Once its turn is over it is another line in another place, and its frame goes where it stood.
    let is_another = self.worked.get().is_some_and(|worked| worked != plan.works);
    self.worked.set(Some(plan.works));
    let moves = !is_another && (self.folding.was_pressed(is_open) || !self.reading.as_ref().is_some_and(is_away));
    let done = plan.steps.iter().filter(|step| step.state == PlanState::Done).count();
    let words = Words::of(ctx);
    let shown = plan::Plan {
      id: format!("plan-{key}").into(),
      headline: plan.headline.clone().filter(|_| is_open || plan.works),
      done,
      all: plan.steps.len(),
      steps: is_open.then(|| {
        self
          .buttons
          .around_steps(&words, &Keys::of(ctx), (&chat, key), &plan, self.reading.as_ref())
      }),
      on_press: self.folding.on_press(),
      moves,
    };
    stands(&words, shown)
  }
}

fn stands(words: &Words, plan: plan::Plan) -> Column {
  let around = if plan.steps.is_some() { AROUND_ITS_FRAME } else { 0.0 };
  let moves = plan.moves;
  Column::new()
    .width(ALL)
    .overflow_visible()
    .child(room_above("above-it", around).moves(moves))
    .child(plan::plan(words, plan))
    .child(room_above("below-it", around).moves(moves))
}

pub fn stood_open(chat: &OpenChat, key: Key) -> bool {
  is_open(chat.fold(key).get_untracked(), true)
}

pub fn leaving(ctx: &mut Ctx, chat: &OpenChat, key: Key, plan: &Plan, is_open: bool) -> Column {
  let words = Words::of(ctx);
  let shown = plan::Plan {
    id: format!("leaving-plan-{key}").into(),
    headline: plan.headline.clone(),
    done: plan.steps.iter().filter(|step| step.state == PlanState::Done).count(),
    all: plan.steps.len(),
    steps: is_open.then(|| Buttons::new().around_steps(&words, &Keys::of(ctx), (chat, key), plan, None)),
    on_press: Arc::new(|| {}),
    moves: false,
  };
  stands(&words, shown).describe("a11y_hidden", "true")
}

#[derive(Clone, Copy, Default)]
struct Unfolded {
  earlier: bool,
  later: bool,
}

impl Buttons {
  fn new() -> Self {
    Self {
      earlier: ElementRef::new(),
      later: ElementRef::new(),
    }
  }

  fn around_steps(
    &self,
    words: &Words,
    keys: &Keys,
    (chat, key): (&OpenChat, Key),
    plan: &Plan,
    reading: Option<&Reading>,
  ) -> Vec<Element> {
    let all = plan.steps.len();
    let near = match plan.works && all > MOST {
      true => around_the_one_at_work(&plan.steps),
      false => 0..all,
    };
    let unfolded = chat.own::<Unfolded>(key);
    let now = unfolded.get();
    let shown = |range: Range<usize>| {
      range
        .map(|at| plan::step(words, &plan.steps[at]).key(format!("step-{at}")))
        .collect::<Vec<_>>()
    };
    let hidden = |id: &str, is_unfolded: bool, range: Range<usize>| {
      let steps = is_unfolded.then(|| Column::new().width(ALL).with_children(shown(range)).into());
      Element::from(unfolds(id, steps))
    };

    let folds = |name: &str, hidden: Row, (is_unfolded, at): (bool, &ElementRef), turns: fn(&mut Unfolded)| {
      let (unfolded, id) = (unfolded.clone(), format!("plan-{key}-{name}"));
      let control = keys.presses().control(&id);
      let row = if is_unfolded { Row::Less } else { hidden };
      let (reading, button) = (reading.cloned(), at.clone());
      let row = plan::fold(words, &id, row, move || {
        if control.hears() {
          match &reading {
            Some(reading) if is_unfolded => reading.stays(&button, true),
            Some(reading) => reading.opens_below(),
            None => {}
          }
          unfolded.update(turns);
        }
      });
      Element::from(Column::new().key(name).ref_element(at.clone()).child(row))
    };
    let earlier = (near.start > 0).then(|| {
      let hidden = Row::Earlier { hidden: near.start };
      let button = (now.earlier, &self.earlier);
      folds("earlier", hidden, button, |now| now.earlier = !now.earlier)
    });
    let later = (near.end < all).then(|| {
      let hidden = Row::More { hidden: all - near.end };
      let button = (now.later, &self.later);
      folds("more", hidden, button, |now| now.later = !now.later)
    });
    let before = hidden("those-before", now.earlier, 0..near.start);
    let after = hidden("those-after", now.later, near.end..all);
    let shown = [before].into_iter().chain(shown(near)).chain([after]);
    earlier.into_iter().chain(shown).chain(later).collect()
  }
}

fn around_the_one_at_work(steps: &[PlanStep]) -> Range<usize> {
  let first = |state: PlanState| steps.iter().position(|step| step.state == state);
  let at_work = first(PlanState::AtWork).or_else(|| first(PlanState::LastSeen));
  // Between two steps an agent can have none at work, and in the end none is left.
  let at = at_work.or_else(|| first(PlanState::ToCome)).unwrap_or(steps.len());
  let next = at + usize::from(at_work.is_some());
  at.saturating_sub(1)..(next + NEXT).min(steps.len())
}

pub(super) struct Folding {
  line: Ref<Option<(Signal<Fold>, bool)>>,
  pressed: Ref<Option<bool>>,
  on_press: Arc<dyn Fn() + Send + Sync>,
}

impl Folding {
  pub(super) fn new() -> Self {
    let line: Ref<Option<(Signal<Fold>, bool)>> = Ref::new(None);
    let pressed = Ref::new(None);
    let on_press = {
      let (line, pressed) = (line.clone(), pressed.clone());
      Arc::new(move || {
        if let Some((fold, works)) = line.get() {
          let is_open = is_open(fold.get_untracked(), works);
          pressed.set(Some(!is_open));
          fold.set(match !is_open {
            // Or what was folded and opened again would stay open after its turn.
            opens if opens == works => Fold::AsItBegins,
            true => Fold::Open,
            false => Fold::Folded,
          });
        }
      })
    };
    Self {
      line,
      pressed,
      on_press,
    }
  }

  fn was_pressed(&self, is_open: bool) -> bool {
    self.pressed.get() == Some(is_open)
  }

  pub(super) fn is_open(&self, chat: &OpenChat, key: Key, works: bool) -> bool {
    let fold = chat.fold(key);
    let is_open = is_open(fold.get(), works);
    self.line.set(Some((fold, works)));
    is_open
  }

  pub(super) fn on_press(&self) -> Arc<dyn Fn() + Send + Sync> {
    self.on_press.clone()
  }
}

fn is_open(fold: Fold, works: bool) -> bool {
  match fold {
    Fold::AsItBegins => works,
    Fold::Open => true,
    Fold::Folded => false,
  }
}
