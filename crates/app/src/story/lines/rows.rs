use std::mem;
use std::sync::Arc;

use simpleharness_ui::step::State;

use crate::story::lines::lane::{Item, What};
use crate::story::steps::explored::Summary;
use crate::story::{Key, Line, Made, Opens, Says, Step};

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
      Self::Text => between
        .iter()
        .all(|item| matches!(item.kind, Self::Hidden | Self::Text)),
      _ => false,
    }
  }
}

struct Row {
  kind: Kind,
  items: Vec<usize>,
  lines: Vec<Arc<Line>>,
  is_stale: bool,
  summary: Option<Box<Counted>>,
  counted: usize,
  is_held: bool,
  made: Option<Made>,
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
      is_held: false,
      made: None,
    }
  }

  fn first(&self) -> usize {
    self.items.first().copied().unwrap_or_default()
  }

  fn last(&self) -> usize {
    self.items.last().copied().unwrap_or_default()
  }

  fn divides_the_steps(&self, items: &[Item]) -> bool {
    let first = &items[self.first()];
    match (self.kind, &first.what) {
      (Kind::Text, _) | (Kind::Alone, What::Says(..)) => true,
      (Kind::Alone, What::Call(_)) => first.step().is_none(),
      _ => false,
    }
  }
}

#[derive(Default)]
pub struct Rows(Vec<Row>);

impl Rows {
  pub fn lines(&self) -> impl Iterator<Item = &Arc<Line>> {
    self.0.iter().flat_map(|row| &row.lines)
  }

  pub fn made(&self, items: &[Item]) -> (u64, Made) {
    let behind = self.0[..self.begins_anew(items)].last();
    let behind = behind.map_or(0, |row| items[row.first()].number);
    let mut held = self.0.iter().filter_map(|row| row.made.as_ref()).peekable();
    let Some(mut all) = held.next().cloned() else {
      return (behind, Made::default());
    };
    if held.peek().is_some() {
      let mut lines = all.lines.to_vec();
      for made in held {
        all.steps += made.steps;
        all.since = all.since.min(made.since);
        lines.extend(made.lines.iter().cloned());
      }
      all.lines = lines.into();
    }
    (behind, all)
  }

  pub fn has_steps_to_hold(&self, items: &[Item]) -> bool {
    let mut held = self.0[self.begins_anew(items)..].iter();
    let is_held = |item: &Item| item.step().is_some() && !is_helper(item);
    held.any(|row| row.kind == Kind::Steps && row.items.iter().any(|at| is_held(&items[*at])))
  }

  fn begins_anew(&self, items: &[Item]) -> usize {
    let last = self.0.iter().rposition(|row| row.divides_the_steps(items));
    last.map_or(0, |last| last + 1)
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

  pub fn build(&mut self, items: &[Item], holds: bool, keep: impl Fn(Option<&Arc<Line>>, Line) -> Arc<Line>) {
    let held = if holds { self.begins_anew(items) } else { self.0.len() };
    for (at, row) in self.0.iter_mut().enumerate() {
      let is_held = at >= held && row.kind == Kind::Steps;
      if row.is_held != is_held {
        row.is_held = is_held;
        row.is_stale = true;
      }
      if !row.is_stale {
        continue;
      }
      (row.is_stale, row.made) = (false, None);
      let old = mem::take(&mut row.lines);
      let before = old.first();
      match row.kind {
        Kind::Hidden | Kind::KeepsTextsApart => {}
        Kind::Alone => row.lines.extend(items[row.first()].line.clone()),
        Kind::Text => row.lines.push(keep(before, text(row, items))),
        Kind::Steps => {
          row.puts_together(items, |line| keep(old.iter().find(|old| old.key == line.key), line));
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
    let mut counted = self.summary.take().unwrap_or_default();
    for at in self.items.iter().skip(self.counted) {
      counted.add(&items[*at]);
    }
    self.counted = self.items.len();
    let mut helpers = (0..self.items.len()).filter(|at| is_helper(&items[self.items[*at]]));
    match (helpers.next(), helpers.next()) {
      _ if self.is_held => self.holds_steps(items, &counted, keep),
      (Some(only), None) => {
        let (above, rest) = self.items.split_at(only);
        let (helper, below) = rest.split_at(1);
        let parts = [above, helper, below];
        let parts = parts.map(|part| one_line(part, &summary(part, items), items, &keep));
        self.lines.extend(parts.into_iter().flatten());
      }
      (None, _) => self.lines = one_line(&self.items, &counted.others, items, &keep),
      _ => self.lines = one_line(&self.items, &summary(&self.items, items), items, &keep),
    }
    self.summary = Some(counted);
  }

  /// Helpers that are done stay in sight above the line at work, and only the other steps go into it.
  fn holds_steps(&mut self, items: &[Item], counted: &Counted, keep: impl Fn(Line) -> Arc<Line>) {
    let Parts { steps, thoughts, .. } = Parts::of(&self.items, items);
    let (helpers, others): (Vec<usize>, Vec<usize>) = steps.iter().partition(|at| is_helper(&items[**at]));
    // As many thoughts keep a line as had one when the first step was over, or what is below would move up.
    let first_over = others.iter().filter_map(|at| items[*at].step()?.0.came_back).min();
    let beside = match first_over {
      Some(over) => thoughts.iter().filter(|at| items[**at].number < over).count().max(1),
      None => thoughts.len(),
    };
    let (inside, outside) = thoughts.split_at(thoughts.len().saturating_sub(beside));
    if !others.is_empty() {
      let places = in_their_order([&others, inside].concat(), items);
      let began = others.iter().filter_map(|at| Some(items[*at].step()?.0.since()));
      self.made = Some(Made {
        steps: others.len(),
        since: began.min().unwrap_or(u64::MAX),
        lines: each(&counted.others, &places, items),
      });
    }
    let line = |at: &usize| items[*at].line.clone();
    let above = helpers
      .first()
      .map_or(outside.len(), |first| outside.partition_point(|at| at < first));
    let (above, below) = outside.split_at(above);
    let together = match &*helpers {
      [] => None,
      [only] => line(only),
      _ => {
        let places = in_their_order(helpers.clone(), items);
        Some(keep(folded(&counted.helpers, &places, items)))
      }
    };
    self.lines.extend(above.iter().filter_map(line));
    self.lines.extend(together);
    self.lines.extend(below.iter().filter_map(line));
  }
}

#[derive(Default)]
struct Counted {
  helpers: Summary,
  others: Summary,
}

impl Counted {
  fn add(&mut self, item: &Item) {
    if let Some((call, step)) = item.step() {
      let own = if is_helper(item) {
        &mut self.helpers
      } else {
        &mut self.others
      };
      own.add(call, step);
    }
  }
}

#[derive(Default)]
struct Parts {
  thoughts: Vec<usize>,
  steps: Vec<usize>,
  plans: Vec<usize>,
}

impl Parts {
  fn of(places: &[usize], items: &[Item]) -> Self {
    let mut parts = Self::default();
    for at in places {
      match () {
        () if items[*at].step().is_some() => parts.steps.push(*at),
        () if items[*at].is_thought() => parts.thoughts.push(*at),
        () => parts.plans.push(*at),
      }
    }
    parts
  }
}

fn one_line(places: &[usize], group: &Summary, items: &[Item], keep: impl Fn(Line) -> Arc<Line>) -> Vec<Arc<Line>> {
  let line = |at: &usize| items[*at].line.clone();
  let Parts { thoughts, steps, plans } = Parts::of(places, items);
  let Some(last) = steps.last() else {
    return places.iter().filter_map(line).collect();
  };
  let (inside, below) = thoughts.split_at(thoughts.partition_point(|at| at < last));
  let together = match (&*steps, inside) {
    ([only], []) => line(only).expect("a step has a line"),
    _ => keep(folded(group, &in_their_order([&steps, inside].concat(), items), items)),
  };
  let below = below.iter().chain(&plans).filter_map(line);
  [together].into_iter().chain(below).collect()
}

fn is_helper(item: &Item) -> bool {
  item.step().is_some_and(|(call, _)| call.is("delegate"))
}

fn summary(places: &[usize], items: &[Item]) -> Summary {
  let mut summary = Summary::default();
  for (call, step) in places.iter().filter_map(|at| items[*at].step()) {
    summary.add(call, step);
  }
  summary
}

/// A step that was over later comes below, or it would push down what one reads there.
fn in_their_order(mut places: Vec<usize>, items: &[Item]) -> Vec<usize> {
  places.sort_by_key(|at| match items[*at].step() {
    Some((call, _)) => call.came_back.unwrap_or(u64::MAX),
    None => items[*at].number,
  });
  places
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

fn each(group: &Summary, places: &[usize], items: &[Item]) -> Arc<[Arc<Line>]> {
  let same = |a: &usize, b: &usize| {
    let (Some((a, one)), Some((b, two))) = (items[*a].step(), items[*b].step()) else {
      return false;
    };
    // A failed step needs its own line, even between two calls of the same tool.
    matches!(one.state, State::Done { .. }) && matches!(two.state, State::Done { .. }) && a.same_tool(b)
  };
  if group.counts_each_step() {
    return places.iter().filter_map(|at| items[*at].line.clone()).collect();
  }
  places.chunk_by(same).map(|run| repeated(run, items)).collect()
}

fn folded(group: &Summary, places: &[usize], items: &[Item]) -> Line {
  // The one that was over first, for one that began before it can join the line later.
  let mut steps = places.iter().map(|at| &items[*at]);
  let (first, only) = steps
    .find_map(|item| Some((item.number, item.step()?)))
    .expect("the row has a step");
  let reads_one_task = group.only_reads_outputs()
    && places
      .iter()
      .filter_map(|at| items[*at].step())
      .all(|(call, _)| call.same_tool(only.0));
  let mut inside = each(group, places, items);
  // The folded line says "3 times" already, and one line below it would only say so again.
  if reads_one_task && inside.len() == 1 {
    inside = places.iter().filter_map(|at| items[*at].line.clone()).collect();
  }
  let step = match group.len() {
    1 => Step {
      opens: Opens::Steps(inside),
      ..only.1.clone()
    },
    _ => group.step(inside, reads_one_task.then_some(only)),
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
  let group = summary(run, items);
  let inside = run.iter().filter_map(|at| items[*at].line.clone()).collect();
  Arc::new(Line {
    key: Key::Repeated(first.number),
    says: Says::Step(group.step(inside, first.step())),
  })
}
