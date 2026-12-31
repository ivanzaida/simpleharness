use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::{Mutex, PoisonError};

use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Ref, Signal};
use lurq::node::Element;

use super::ALL;
use crate::motion::{Fades, Shift, Shown, Unfolds, takes_a_place, unfolds};
use crate::signals::Watching;
use crate::theme::height;

const ROWS_BETWEEN_RENDERS: f32 = 4.0;
/// Tab goes on to the next one.
const BESIDE: f32 = 1.0;
/// Those before them have folded long ago.
const MOST_GONE: usize = 8;

#[derive(Clone)]
pub(super) struct View(pub ElementRef);

/// Its rows are as high as a line, or those that are not built leave them in the wrong place.
pub struct Near {
  view: ElementRef,
  list: ElementRef,
  rows: Ref<usize>,
  near: Signal<Range<isize>>,
  kept: Memo<BTreeSet<usize>>,
  order: Mutex<Order>,
  _watching: Watching,
}

impl Near {
  pub fn keeping_out_of_view(ctx: &mut Ctx, places: impl Fn() -> Vec<usize> + Send + Sync + 'static) -> Self {
    let View(view) = ctx.use_context::<View>().expect("such a list stands in a sidebar");
    // Where the list stands is known once it is laid out, which is still before anybody sees it.
    let (list, rows, near) = (ElementRef::new(), Ref::new(0), Signal::new(0..0));
    let watching = Watching::default();
    watching.watches_only([&view, &list], {
      let (view, list, rows, near) = (view.clone(), list.clone(), rows.clone(), near.clone());
      move || {
        let rows = rows.get();
        let now = in_view(&view, &list, rows);
        let built = |near: &Range<isize>| [near.start, near.end].map(|place| place.clamp(0, rows as isize));
        if near.with_untracked(|before| built(before) != built(&now)) {
          near.set(now);
        }
      }
    });
    let kept = {
      let near = near.clone();
      ctx.memo(move || {
        let (near, places) = (near.get(), places().into_iter());
        let with_beside = places.flat_map(|place| place.saturating_sub(1)..=place + 1);
        with_beside.filter(|place| !near.contains(&(*place as isize))).collect()
      })
    };
    Self {
      view,
      list,
      rows,
      near,
      kept,
      order: Mutex::default(),
      _watching: watching,
    }
  }

  /// A `row` is an `Element::component_keyed`: one of `ctx.mount_keyed` is rendered already, and lost where the row stays.
  pub fn list(&self, all: &[u64], most: usize, row: impl FnMut(u64) -> Element) -> Column {
    self.list_that_fades(all, most, None, row)
  }

  /// The rows from this place on are those that fade.
  pub fn list_that_fades(
    &self,
    all: &[u64],
    most: usize,
    fading: Option<(usize, &Fades, bool)>,
    mut row: impl FnMut(u64) -> Element,
  ) -> Column {
    let rows = all.len().min(most);
    self.rows.set(rows);
    let (near, kept) = (self.near.get(), self.kept.get());
    // Tab comes in at the ends.
    let is_end = |place| place == 0 || place + 1 == rows;
    let is_built = |place: &usize| near.contains(&(*place as isize)) || kept.contains(place) || is_end(*place);
    let mut order = self.order.lock().unwrap_or_else(PoisonError::into_inner);
    let moves = order.becomes(all, most, self.in_sight());
    let mut built = HashMap::new();
    let mut with_rows = |mut list: Column, part: Range<usize>| {
      let mut next = part.start;
      for place in part.clone().filter(is_built) {
        let number = all[place];
        let shift = match moves.by.get(&number) {
          Some(by) => Shift {
            times: moves.times,
            by: *by,
          },
          None => order.built.get(&number).copied().unwrap_or_default(),
        };
        let comes = moves.new.contains(&number).then(Shown::default);
        let inside = unfolds("row", Some(row(number))).comes(comes);
        list = list
          .with_children(room_of(place - next))
          .child(standing(number, shift, true, inside))
          .with_children(order.gone_behind(Some(number)));
        built.insert(number, shift);
        next = place + 1;
      }
      list.with_children(room_of(part.end - next))
    };
    let list = Column::new().width(ALL).ref_element(self.list.clone());
    let list = list.with_children(order.gone_behind(None));
    let fades_from = fading.map_or(rows, |(from, ..)| from.min(rows));
    let mut list = with_rows(list, 0..fades_from);
    if let Some((_, fades, is_still)) = fading.filter(|_| fades_from < rows) {
      list = list.child(fades.on(with_rows(Column::new().width(ALL), fades_from..rows), is_still));
    }
    order.built = built;
    list
  }

  fn in_sight(&self) -> Range<f32> {
    let top = (self.view.y() - self.list.y()) / height::LINE;
    top..top + self.view.height() / height::LINE
  }
}

fn meets(sight: &Range<f32>, from: usize, to: usize) -> bool {
  (from.min(to) as f32) < sight.end && (from.max(to) + 1) as f32 > sight.start
}

#[derive(Default)]
struct Order {
  all: Vec<u64>,
  most: usize,
  is_known: bool,
  /// With the last movement that each was told of, for it is heard only once.
  built: HashMap<u64, Shift>,
  gone: Vec<Gone>,
  changes: u64,
}

struct Gone {
  row: u64,
  shift: Shift,
  behind: Option<u64>,
}

#[derive(Default)]
struct Moves {
  times: u64,
  new: BTreeSet<u64>,
  by: HashMap<u64, f32>,
}

impl Order {
  fn becomes(&mut self, all: &[u64], most: usize, sight: Range<f32>) -> Moves {
    let shown = |all: &[u64], most: usize| all[..all.len().min(most)].to_vec();
    let (before, now) = (shown(&self.all, self.most), shown(all, most));
    let moves = self.is_known && self.most == most && before != now;
    let is_known = std::mem::replace(&mut self.is_known, true);
    (self.all, self.most) = (all.to_vec(), most);
    if !moves {
      if is_known && before != now {
        self.gone.clear();
      }
      return Moves::default();
    }
    let (was, is): (BTreeSet<u64>, BTreeSet<u64>) = (before.iter().copied().collect(), now.iter().copied().collect());
    let mut behind = None;
    for (place, row) in before.iter().enumerate() {
      if is.contains(row) {
        behind = Some(*row);
        continue;
      }
      for other in self.gone.iter_mut().filter(|other| other.behind == Some(*row)) {
        other.behind = behind;
      }
      if let Some(shift) = self.built.get(row).filter(|_| meets(&sight, place, place)) {
        self.gone.push(Gone {
          row: *row,
          shift: *shift,
          behind,
        });
      }
    }
    self.gone.retain(|gone| !is.contains(&gone.row));
    let too_many = self.gone.len().saturating_sub(MOST_GONE);
    self.gone.drain(..too_many);
    self.changes += 1;
    let stayed = before.iter().filter(|row| is.contains(row));
    let places: HashMap<u64, usize> = stayed.enumerate().map(|(place, row)| (*row, place)).collect();
    let stay = now.iter().filter(|row| was.contains(row)).enumerate();
    let new = now.iter().enumerate();
    let new = new.filter(|(place, row)| !was.contains(row) && meets(&sight, *place, *place));
    Moves {
      times: self.changes,
      new: new.map(|(_, row)| *row).collect(),
      by: stay
        .filter(|(place, row)| places[row] != *place && meets(&sight, places[row], *place))
        .map(|(place, row)| (*row, (places[row] as f32 - place as f32) * height::LINE))
        .collect(),
    }
  }

  fn gone_behind(&self, row: Option<u64>) -> impl Iterator<Item = Element> {
    let gone = self.gone.iter().filter(move |gone| gone.behind == row);
    gone.map(|gone| standing(gone.row, gone.shift, false, unfolds("row", None)))
  }
}

fn standing(row: u64, shift: Shift, is_there: bool, inside: Unfolds) -> Element {
  takes_a_place(&row.to_string(), shift, u64::from(is_there), inside)
}

fn in_view(view: &ElementRef, list: &ElementRef, rows: usize) -> Range<isize> {
  let top = view.y() - list.y();
  // A row in which a name is written says below what is wrong with it.
  let higher = (list.height() - rows as f32 * height::LINE).max(0.0);
  let first = (top - higher) / height::LINE - BESIDE;
  let last = (top + view.height()) / height::LINE + BESIDE;
  let place = |steps: f32| (steps * ROWS_BETWEEN_RENDERS) as isize;
  place((first / ROWS_BETWEEN_RENDERS).floor())..place((last / ROWS_BETWEEN_RENDERS).ceil())
}

fn room_of(rows: usize) -> Option<Column> {
  (rows > 0).then(|| Column::new().height(rows as f32 * height::LINE))
}
