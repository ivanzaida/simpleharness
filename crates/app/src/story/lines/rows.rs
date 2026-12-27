use std::sync::Arc;

use simpleharness_ui::step::State;

use crate::story::lines::lane::{Item, What};
use crate::story::steps::explored::Summary;
use crate::story::{Key, Line, Says};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
  #[default]
  Hidden,
  /// Has no line and still ends what stands before it: a call that waits.
  Between,
  KeepsTextsApart,
  Text,
  Steps,
  Alone,
}

impl Kind {
  fn is_joined(self) -> bool {
    matches!(self, Self::Text | Self::Steps)
  }

  pub fn is_seen(self) -> bool {
    matches!(self, Self::Text | Self::Steps | Self::Alone)
  }

  pub(super) fn has_row(self) -> bool {
    !matches!(self, Self::Hidden | Self::KeepsTextsApart)
  }

  fn joins_over(self, between: &[Item]) -> bool {
    match self {
      Self::Steps => true,
      Self::Text => between.iter().all(|item| item.kind != Self::KeepsTextsApart),
      _ => false,
    }
  }
}

struct Row {
  kind: Kind,
  items: Vec<usize>,
  lines: Vec<Arc<Line>>,
  is_stale: bool,
  summary: Option<Box<Summary>>,
  counted: usize,
}

impl Row {
  fn new(kind: Kind, items: Vec<usize>) -> Self {
    Self {
      kind,
      items,
      lines: Vec::new(),
      is_stale: true,
      summary: None,
      counted: 0,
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
    self.0.iter().flat_map(|row| &row.lines)
  }

  pub fn turns(&mut self, at: usize, was: Kind, items: &[Item]) {
    let kind = items[at].kind;
    let is_same = was == kind || (!was.is_joined() && !kind.is_joined() && was.has_row() && kind.has_row());
    if is_same {
      self.stays(at, kind);
      return;
    }
    if was.has_row() {
      self.take(at, items);
    }
    if kind.has_row() {
      self.put(at, items);
    }
  }

  fn stays(&mut self, at: usize, kind: Kind) {
    if !kind.has_row() {
      return;
    }
    let row = self.behind(at) - 1;
    let row = &mut self.0[row];
    (row.kind, row.is_stale) = (kind, true);
    row.summary = None;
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
    row.summary = None;
    if row.items.is_empty() {
      self.0.remove(place);
      if place > 0 && place < self.0.len() && self.is_one(place, items) {
        let next = self.0.remove(place);
        let row = &mut self.0[place - 1];
        row.items.extend(next.items);
        (row.summary, row.is_stale) = (None, true);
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
      (row.summary, row.is_stale) = (None, true);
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
    if inside + 1 != row.items.len() {
      row.summary = None;
    }
  }

  pub fn build(&mut self, items: &[Item], keep: impl Fn(Option<&Arc<Line>>, Line) -> Arc<Line>) {
    for row in self.0.iter_mut().filter(|row| row.is_stale) {
      row.is_stale = false;
      let old = std::mem::take(&mut row.lines);
      let before = old.first();
      match row.kind {
        Kind::Hidden | Kind::Between | Kind::KeepsTextsApart => {}
        Kind::Alone => row.lines.extend(items[row.first()].line.clone()),
        Kind::Text => row.lines.push(keep(before, text(row, items))),
        Kind::Steps => {
          if row.summary.is_none() {
            row.counted = 0;
          }
          let group = row.summary.get_or_insert_default();
          let steps = row.items.iter().map(|at| &items[*at]);
          for (call, step) in steps.clone().skip(row.counted).filter_map(Item::step) {
            group.add(call, step);
          }
          row.counted = row.items.len();
          if group.len() < 3 {
            row.lines.extend(steps.filter_map(|item| item.line.clone()));
          } else {
            let line = folded(group, &row.items, items);
            row.lines.push(keep(before, line));
          }
        }
      }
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

fn folded(group: &Summary, places: &[usize], items: &[Item]) -> Line {
  let first = places
    .iter()
    .map(|at| &items[*at])
    .find(|item| item.step().is_some())
    .expect("the row has at least three steps");
  let same = |a: &usize, b: &usize| {
    let (Some((a, one)), Some((b, two))) = (items[*a].step(), items[*b].step()) else {
      return false;
    };
    // A failed step needs its own line, even between two calls of the same tool.
    matches!(one.state, State::Done { .. }) && matches!(two.state, State::Done { .. }) && a.same_tool(b)
  };
  let inside = if group.only_reads() {
    places.iter().filter_map(|at| items[*at].line.clone()).collect()
  } else {
    places.chunk_by(same).map(|run| repeated(run, items)).collect()
  };
  Line {
    key: Key::Several(first.number),
    says: Says::Step(group.step(inside, None)),
  }
}

fn repeated(run: &[usize], items: &[Item]) -> Arc<Line> {
  let first = &items[run[0]];
  if run.len() == 1 {
    return first.line.clone().expect("a step or a thought has a line");
  }
  let mut group = Summary::default();
  let steps = run.iter().map(|at| &items[*at]);
  for (call, step) in steps.clone().filter_map(Item::step) {
    group.add(call, step);
  }
  let inside = steps.filter_map(|item| item.line.clone()).collect();
  Arc::new(Line {
    key: Key::Repeated(first.number),
    says: Says::Step(group.step(inside, first.step().map(|(_, step)| step))),
  })
}
