use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FrameCallback};
use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;

use super::{ALL, LONGEST, Shown, room_above, unfolds};
use crate::theme::Space;

/// Its rows are there at once where they come together with it. One that comes later opens, one that is left out folds.
pub fn come_and_go(id: &str) -> ComeAndGo {
  ComeAndGo {
    id: id.into(),
    gap: 0.0,
    rows: Vec::new(),
    inside: Vec::new(),
  }
}

#[must_use = "it is an element once it is put into one"]
pub struct ComeAndGo {
  id: Arc<str>,
  gap: f32,
  rows: Vec<Arc<str>>,
  inside: Vec<Element>,
}

#[derive(Clone, PartialEq)]
struct Listed {
  gap: f32,
  rows: Vec<Arc<str>>,
}

impl ComeAndGo {
  pub fn gap(mut self, gap: Space) -> Self {
    self.gap = gap.px();
    self
  }

  pub fn row(mut self, key: impl Into<Arc<str>>, inside: impl Into<Element>) -> Self {
    self.rows.push(key.into());
    self.inside.push(inside.into());
    self
  }

  pub fn row_if(self, key: impl Into<Arc<str>>, inside: Option<impl Into<Element>>) -> Self {
    match inside {
      Some(inside) => self.row(key, inside),
      None => self,
    }
  }

  pub fn rows<Key: Into<Arc<str>>, Inside: Into<Element>>(self, rows: impl IntoIterator<Item = (Key, Inside)>) -> Self {
    rows.into_iter().fold(self, |all, (key, inside)| all.row(key, inside))
  }
}

impl From<ComeAndGo> for Element {
  fn from(rows: ComeAndGo) -> Self {
    let listed = Listed {
      gap: rows.gap,
      rows: rows.rows,
    };
    Element::component_with::<Rows>(listed, rows.inside).key(rows.id)
  }
}

#[derive(Clone)]
struct Held {
  key: Arc<str>,
  above: f32,
  comes: Option<Shown>,
  is_there: bool,
}

struct Rows {
  held: Mutex<Option<Vec<Held>>>,
  passed: Arc<Mutex<Duration>>,
  forgets: FrameCallback,
}

impl Component for Rows {
  type Props = Listed;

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
    let Listed { gap, rows } = ctx.props::<Listed>().clone();
    let mut inside: Vec<_> = ctx.children().iter().cloned().map(Some).collect();
    let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
    let mut passed = self.passed.lock().unwrap_or_else(PoisonError::into_inner);
    let is_over = *passed >= LONGEST || ctx.reduced_motion();
    let is_first = held.is_none();
    let before = held.take().unwrap_or_default();
    let mut now: Vec<_> = rows
      .iter()
      .enumerate()
      .map(|(at, key)| Held {
        key: key.clone(),
        above: if at == 0 { 0.0 } else { gap },
        comes: match before.iter().find(|held| held.key == *key) {
          Some(held) => held.comes,
          None => (!is_first).then(Shown::default),
        },
        is_there: true,
      })
      .collect();
    let mut at = 0;
    let mut goes = false;
    for mut gone in before {
      if let Some(own) = now.iter().position(|held| held.key == gone.key) {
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
      let own = rows.iter().position(|key| *key == held.key);
      let inside = own.and_then(|own| inside.get_mut(own)?.take()).map(|inside| {
        let row = Column::new().width(ALL).overflow_visible();
        row.child(room_above("above", held.above)).child(inside).into()
      });
      Element::from(unfolds(&held.key, inside).comes(held.comes).comes_only_in_view())
    });
    let drawn: Vec<_> = drawn.collect();
    *held = Some(now);
    Column::new().width(ALL).with_children(drawn)
  }
}
