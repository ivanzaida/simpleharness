use std::sync::Arc;

use crate::story::lines::lane::{Item, What};
use crate::story::steps::explored::Explored;
use crate::story::{Key, Line, Says};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
  #[default]
  Hidden,
  /// Has no line and still ends what stands before it: a call that waits, or the plan in its place.
  Between,
  Text,
  Reads,
  Alone,
}

impl Kind {
  fn is_joined(self) -> bool {
    matches!(self, Self::Text | Self::Reads)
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
    let is_same = was == kind || (!was.is_joined() && !kind.is_joined() && was != Kind::Hidden && kind != Kind::Hidden);
    if is_same {
      self.stays(at, kind, items);
      return;
    }
    if was != Kind::Hidden {
      self.take(at, items);
    }
    if kind != Kind::Hidden {
      self.put(at, items);
    }
  }

  fn stays(&mut self, at: usize, kind: Kind, items: &[Item]) {
    if kind == Kind::Hidden {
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
      if place > 0 && place < self.0.len() && self.is_one(place) {
        let next = self.0.remove(place);
        let row = &mut self.0[place - 1];
        row.items.extend(next.items);
        (row.explored, row.is_stale) = (None, true);
      }
    }
  }

  fn is_one(&self, place: usize) -> bool {
    let kind = self.0[place].kind;
    kind.is_joined() && self.0[place - 1].kind == kind
  }

  fn put(&mut self, at: usize, items: &[Item]) {
    let kind = items[at].kind;
    let place = self.behind(at);
    let is_like = |row: Option<&Row>| kind.is_joined() && row.is_some_and(|row| row.kind == kind);
    if place > 0 && self.0[place - 1].last() > at && !is_like(self.0.get(place - 1)) {
      let row = &mut self.0[place - 1];
      let rest = row.items.split_off(row.items.partition_point(|item| *item < at));
      (row.explored, row.is_stale) = (None, true);
      let rest = Row::new(row.kind, rest);
      self.0.insert(place, rest);
    }
    let joins = match place {
      0 => None,
      _ => is_like(self.0.get(place - 1)).then(|| place - 1),
    };
    let Some(joins) = joins.or_else(|| is_like(self.0.get(place)).then_some(place)) else {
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
        Kind::Hidden | Kind::Between => None,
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
  let key = Key::Several(items[row.first()].number);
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
