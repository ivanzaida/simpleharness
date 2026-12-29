use std::mem;
use std::sync::Arc;

use simpleharness_ui::step::State;

use crate::story::lines::lane::{Item, What};
use crate::story::steps::explored::Summary;
use crate::story::{Key, Line, Opens, Says, Step};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
  #[default]
  Hidden,
  KeepsTextsApart,
  Text,
  Steps,
  Alone,
}

impl Kind {
  fn is_joined(self) -> bool {
    matches!(self, Self::Text | Self::Steps)
  }

  pub(super) fn is_seen(self) -> bool {
    matches!(self, Self::Text | Self::Steps | Self::Alone)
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
  is_open: bool,
  /// How many lines it has, with the one that a thought will have once it is over.
  high: usize,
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
      is_open: false,
      high: 0,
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

  pub fn end_with_steps(&self, items: &[Item]) -> bool {
    self.0.last().is_some_and(|row| {
      let is_step = |at: &usize| items[*at].step().is_some();
      row.kind == Kind::Steps && row.items.iter().any(is_step)
    })
  }

  pub fn turns(&mut self, at: usize, was: Kind, items: &[Item]) {
    let kind = items[at].kind;
    let is_same = was == kind || (!was.is_joined() && !kind.is_joined() && was.is_seen() && kind.is_seen());
    if is_same {
      self.stays(at, kind);
      return;
    }
    if was.is_seen() {
      self.take(at, items);
    }
    if kind.is_seen() {
      self.put(at, items);
    }
  }

  fn stays(&mut self, at: usize, kind: Kind) {
    if !kind.is_seen() {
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
    // The reason why a turn has ended comes in place of what was at work, and moves nothing above it.
    let closed = self.0.iter().rposition(|row| !items[row.first()].is_end());
    let closed = closed.unwrap_or_default();
    for (at, row) in self.0.iter_mut().enumerate() {
      let is_open = at >= closed;
      if row.is_open != is_open {
        row.is_open = is_open;
        row.is_stale |= row.kind == Kind::Steps;
      }
      if !row.is_stale {
        continue;
      }
      row.is_stale = false;
      let old = mem::take(&mut row.lines);
      let before = old.first();
      match row.kind {
        Kind::Hidden | Kind::KeepsTextsApart => {}
        Kind::Alone => row.lines.extend(items[row.first()].line.clone()),
        Kind::Text => row.lines.push(keep(before, text(row, items))),
        Kind::Steps => {
          let group = old.iter().find(|line| matches!(line.key, Key::Several(_)));
          row.puts_together(items, |line| keep(group, line));
        }
      }
    }
  }
}

impl Row {
  fn puts_together(&mut self, items: &[Item], keep: impl Fn(Line) -> Arc<Line>) {
    if self.summary.is_none() {
      self.counted = 0;
    }
    let group = self.summary.get_or_insert_default();
    let new = self.items.iter().skip(self.counted);
    for (call, step) in new.filter_map(|at| items[*at].step()) {
      group.add(call, step);
    }
    self.counted = self.items.len();
    let line = |at: &usize| items[*at].line.clone();
    let (mut thoughts, mut steps, mut plans) = (Vec::new(), Vec::new(), Vec::new());
    for at in &self.items {
      match () {
        () if items[*at].step().is_some() => steps.push(*at),
        () if items[*at].is_thought() => thoughts.push(*at),
        () => plans.push(*at),
      }
    }
    let (Some(first), Some(last)) = (steps.first(), steps.last()) else {
      self.lines.extend(self.items.iter().filter_map(line));
      self.high = self.items.len();
      return;
    };
    // While more can come, the last thought keeps its line, so that there are never fewer of them.
    let inside = match self.is_open {
      true => thoughts.len().saturating_sub(self.high.saturating_sub(1).max(1)),
      false => thoughts.partition_point(|at| at < last),
    };
    let (inside, outside) = thoughts.split_at(inside);
    let (above, below) = outside.split_at(outside.partition_point(|at| at < first));
    let together = match (&*steps, inside) {
      ([only], []) => line(only).expect("a step has a line"),
      _ => {
        let mut places = [&steps, inside].concat();
        // A step that was over later comes below, or it would push down what one reads there.
        places.sort_by_key(|at| match items[*at].step() {
          Some((call, _)) => call.came_back.unwrap_or(u64::MAX),
          None => items[*at].number,
        });
        keep(folded(group, &places, items))
      }
    };
    self.lines.extend(above.iter().filter_map(line));
    self.lines.push(together);
    self.lines.extend(below.iter().filter_map(line));
    self.lines.extend(plans.iter().filter_map(line));
    self.high = 1 + outside.len();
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
  // The one that was over first, for one that began before it can join the line later.
  let mut steps = places.iter().map(|at| &items[*at]);
  let (first, only) = steps
    .find_map(|item| Some((item.number, item.step()?)))
    .expect("the row has a step");
  let same = |a: &usize, b: &usize| {
    let (Some((a, one)), Some((b, two))) = (items[*a].step(), items[*b].step()) else {
      return false;
    };
    // A failed step needs its own line, even between two calls of the same tool.
    matches!(one.state, State::Done { .. }) && matches!(two.state, State::Done { .. }) && a.same_tool(b)
  };
  let inside: Arc<[_]> = if group.only_reads() {
    places.iter().filter_map(|at| items[*at].line.clone()).collect()
  } else {
    places.chunk_by(same).map(|run| repeated(run, items)).collect()
  };
  let step = match group.len() {
    1 => Step {
      opens: Opens::Steps(inside),
      ..only.1.clone()
    },
    _ => group.step(inside, None),
  };
  Line {
    key: Key::Several(first),
    says: Says::Step(step),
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
    says: Says::Step(group.step(inside, first.step())),
  })
}
