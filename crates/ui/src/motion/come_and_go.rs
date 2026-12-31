use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FrameCallback};
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;

use super::{ALL, LONGEST, Shown, unfolds};

/// Its rows are there at once where they come together with it. One that comes later opens, one that is left out folds.
pub fn come_and_go(id: &str) -> ComeAndGo {
  ComeAndGo {
    id: id.into(),
    rows: Vec::new(),
    inside: Vec::new(),
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct ComeAndGo {
  id: Arc<str>,
  rows: Vec<Row>,
  inside: Vec<Element>,
}

#[derive(Clone, PartialEq)]
struct Row {
  key: Arc<str>,
  above: f32,
}

impl ComeAndGo {
  /// The distance goes with the row, so none is to be set between them.
  pub fn row(mut self, key: impl Into<Arc<str>>, above: f32, inside: impl Into<Element>) -> Self {
    self.rows.push(Row { key: key.into(), above });
    self.inside.push(inside.into());
    self
  }
}

impl From<ComeAndGo> for Element {
  fn from(rows: ComeAndGo) -> Self {
    Element::component_with::<Rows>(rows.rows, rows.inside).key(rows.id)
  }
}

#[derive(Clone)]
struct Held {
  row: Row,
  comes: Option<Shown>,
  is_there: bool,
}

struct Rows {
  held: Mutex<Option<Vec<Held>>>,
  passed: Arc<Mutex<Duration>>,
  forgets: FrameCallback,
}

impl Component for Rows {
  type Props = Vec<Row>;

  fn create(ctx: &mut Ctx) -> Self {
    let (passed, forgotten): (_, Signal<u32>) = (Arc::new(Mutex::new(Duration::ZERO)), ctx.signal(0));
    let passes = passed.clone();
    let forgets = ctx.on_frame(move |frame| {
      let mut passed = passes.lock().unwrap_or_else(PoisonError::into_inner);
      *passed += frame.delta;
      let goes_on = *passed < LONGEST;
      if !goes_on {
        forgotten.update(|times| *times = times.wrapping_add(1));
      }
      goes_on
    });
    forgets.cancel();
    Self {
      held: Mutex::default(),
      passed,
      forgets,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let rows = ctx.props::<Vec<Row>>().clone();
    let mut inside: Vec<_> = ctx.children().iter().cloned().map(Some).collect();
    let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
    let mut passed = self.passed.lock().unwrap_or_else(PoisonError::into_inner);
    let is_over = *passed >= LONGEST || ctx.reduced_motion();
    let is_first = held.is_none();
    let before = held.take().unwrap_or_default();
    let mut now: Vec<_> = rows
      .iter()
      .map(|row| Held {
        row: row.clone(),
        comes: match before.iter().find(|held| held.row.key == row.key) {
          Some(held) => held.comes,
          None => (!is_first).then(Shown::default),
        },
        is_there: true,
      })
      .collect();
    let mut at = 0;
    let mut goes = false;
    for mut gone in before {
      if let Some(own) = now.iter().position(|held| held.row.key == gone.row.key) {
        at = own + 1;
        continue;
      }
      goes |= gone.is_there;
      if gone.is_there || !is_over {
        gone.is_there = false;
        now.insert(at, gone);
        at += 1;
      }
    }
    if goes {
      *passed = Duration::ZERO;
      self.forgets.start();
    }
    let drawn = now.iter().map(|held| {
      let own = rows.iter().position(|row| row.key == held.row.key);
      let inside = own.and_then(|own| inside.get_mut(own)?.take());
      Element::from(
        unfolds(&held.row.key, inside)
          .above(held.row.above)
          .comes(held.comes)
          .comes_only_in_view(),
      )
    });
    let drawn: Vec<_> = drawn.collect();
    *held = Some(now);
    Column::new().width(ALL).with_children(drawn)
  }
}
