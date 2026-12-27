use std::sync::Arc;

use crate::story::lines::lane::{Item, What};
use crate::story::steps::explored::Explored;
use crate::story::{Key, Line, Says};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
  #[default]
  Hidden,
  /// Has no line and still ends what stands before it: a call that waits.
  Between,
  KeepsTextsApart,
  Text,
  Reads,
  Alone,
}

impl Kind {
  fn is_joined(self) -> bool {
    matches!(self, Self::Text | Self::Reads)
  }

  pub fn is_seen(self) -> bool {
    matches!(self, Self::Text | Self::Reads | Self::Alone)
  }

  pub(super) fn has_row(self) -> bool {
    !matches!(self, Self::Hidden | Self::KeepsTextsApart)
  }

  fn joins_over(self, between: &[Item]) -> bool {
    match self {
      Self::Reads => true,
      Self::Text => between.iter().all(|item| item.kind != Self::KeepsTextsApart),
      _ => false,
    }
  }
}

struct Row {
  kind: Kind,
  items: Vec<usize>,
  line: Option<Arc<Line>>,
  is_stale: bool,
  /// `None` after it was cut or put together, and then it is counted anew.
  explored: Option<Explored>,
}

impl Row {
  fn new(kind: Kind, items: Vec<usize>) -> Self {
    Self {
      kind,
      items,
      line: None,
      is_stale: true,
      explored: None,
    }
  }

  fn first(&self) -> usize {
    self.items.first().copied().unwrap_or_default()
  }

  fn last(&self) -> usize {
    self.items.last().copied().unwrap_or_default()
  }
}

#[derive(Default)]
pub struct Rows(Vec<Row>);

impl Rows {
  pub fn lines(&self) -> impl Iterator<Item = &Arc<Line>> {
    self.0.iter().filter_map(|row| row.line.as_ref())
  }

  pub fn turns(&mut self, at: usize, was: Kind, items: &[Item]) {
    let kind = items[at].kind;
    let is_same = was == kind || (!was.is_joined() && !kind.is_joined() && was.has_row() && kind.has_row());
    if is_same {
      self.stays(at, kind, items);
      return;
    }
    if was.has_row() {
      self.take(at, items);
    }
    if kind.has_row() {
      self.put(at, items);
    }
  }

  fn stays(&mut self, at: usize, kind: Kind, items: &[Item]) {
    if !kind.has_row() {
      return;
    }
    let row = self.behind(at) - 1;
    let row = &mut self.0[row];
    (row.kind, row.is_stale) = (kind, true);
    if let (Some(explored), Some((_, step))) = (&mut row.explored, items[at].reads()) {
      explored.stands(at, step);
    }
  }

  fn behind(&self, at: usize) -> usize {
    self.0.partition_point(|row| row.first() <= at)
  }

  fn take(&mut self, at: usize, items: &[Item]) {
    let place = self.behind(at) - 1;
    let row = &mut self.0[place];
    let Ok(inside) = row.items.binary_search(&at) else {
      return;
    };
    row.items.remove(inside);
    row.is_stale = true;
    if let (Some(explored), Some((looks, _))) = (&mut row.explored, items[at].reads()) {
      explored.take(at, looks);
    } else {
      row.explored = None;
    }
    if row.items.is_empty() {
      self.0.remove(place);
      if place > 0 && place < self.0.len() && self.is_one(place, items) {
        let next = self.0.remove(place);
        let row = &mut self.0[place - 1];
        row.items.extend(next.items);
        (row.explored, row.is_stale) = (None, true);
      }
    }
  }

  fn is_one(&self, place: usize, items: &[Item]) -> bool {
    let (row, next) = (&self.0[place - 1], &self.0[place]);
    row.kind == next.kind && row.kind.joins_over(&items[row.last()..next.first()])
  }

  fn joins(&self, place: Option<usize>, at: usize, items: &[Item]) -> bool {
    let Some(row) = place.and_then(|place| self.0.get(place)) else {
      return false;
    };
    let between = match (row.first(), row.last()) {
      (_, last) if last < at => last..at,
      (first, _) if first > at => at..first,
      _ => at..at,
    };
    row.kind == items[at].kind && row.kind.joins_over(&items[between])
  }

  fn put(&mut self, at: usize, items: &[Item]) {
    let kind = items[at].kind;
    let place = self.behind(at);
    if place > 0 && self.0[place - 1].last() > at && !self.joins(Some(place - 1), at, items) {
      let row = &mut self.0[place - 1];
      let rest = row.items.split_off(row.items.partition_point(|item| *item < at));
      (row.explored, row.is_stale) = (None, true);
      let rest = Row::new(row.kind, rest);
      self.0.insert(place, rest);
    }
    let around = [place.checked_sub(1), Some(place)];
    let joins = around.into_iter().find(|place| self.joins(*place, at, items));
    let Some(joins) = joins.flatten() else {
      self.0.insert(place, Row::new(kind, vec![at]));
      return;
    };
    let row = &mut self.0[joins];
    let inside = row.items.partition_point(|item| *item < at);
    row.items.insert(inside, at);
    row.is_stale = true;
    if let (Some(explored), Some((looks, step))) = (&mut row.explored, items[at].reads()) {
      explored.add(at, looks, step);
    }
  }

  pub fn build(&mut self, items: &[Item], keep: impl Fn(Option<&Arc<Line>>, Line) -> Arc<Line>) {
    for row in self.0.iter_mut().filter(|row| row.is_stale) {
      row.is_stale = false;
      let before = row.line.take();
      let before = before.as_ref();
      row.line = match row.kind {
        Kind::Hidden | Kind::Between | Kind::KeepsTextsApart => None,
        Kind::Alone => items[row.first()].line.clone(),
        Kind::Text => Some(keep(before, text(row, items))),
        Kind::Reads => Some(keep(before, explored(row, items))),
      };
    }
  }
}

fn text(row: &Row, items: &[Item]) -> Line {
  // Between two of its texts can stand a blank one, which is hidden and still keeps them apart.
  let pieces = items[row.first()..=row.last()]
    .iter()
    .filter_map(|item| match &item.what {
      What::Text(text) => Some(text.as_str()),
      _ => None,
    });
  Line {
    key: Key::Entry(items[row.first()].number),
    says: Says::Text(pieces.collect()),
  }
}

fn explored(row: &mut Row, items: &[Item]) -> Line {
  let first = row
    .items
    .iter()
    .find(|at| items[**at].reads().is_some())
    .copied()
    .unwrap_or(row.first());
  let key = Key::Several(items[first].number);
  let explored = row.explored.get_or_insert_with(|| {
    let mut explored = Explored::default();
    for at in &row.items {
      if let Some((looks, step)) = items[*at].reads() {
        explored.add(*at, looks, step);
      }
    }
    explored
  });
  // While the first one still reads, its name says more than "Exploring 1 file".
  if let [only] = &*row.items
    && let Some((_, step)) = items[*only].reads()
    && explored.is_running()
  {
    let says = Says::Step(step.clone());
    return Line { key, says };
  }
  let inside = row.items.iter().filter_map(|at| items[*at].line.clone()).collect();
  Line {
    key,
    says: Says::Step(explored.step(inside)),
  }
}
