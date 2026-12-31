use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, ElementRefMut, Memo, Ref, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;

use super::ALL;
use crate::motion::{Fades, Shift, Shown, folds_away, takes_a_place, unfolds};
use crate::signals::Watching;
use crate::theme::height;

const ROWS_BETWEEN_RENDERS: f32 = 4.0;
/// Tab goes on to the next one.
const BESIDE: f32 = 1.0;
/// Those before them have folded long ago.
const MOST_GONE: usize = 8;
const UNSEEN: Shown = Shown {
  high: height::LINE,
  seen: 0.0,
};

#[derive(Clone)]
pub(super) struct View {
  view: ElementRef,
  content: ElementRef,
  above: ElementRefMut,
  top: ElementRef,
  lists: Arc<Mutex<Vec<List>>>,
}

struct List {
  at: ElementRef,
  order: Weak<Mutex<Order>>,
}

impl View {
  pub fn of(view: ElementRef) -> Self {
    Self {
      view,
      content: ElementRef::new(),
      above: ElementRefMut::new(),
      top: ElementRef::new(),
      lists: Arc::default(),
    }
  }

  pub fn around(&self, rows: Column) -> Column {
    let top = Column::new()
      .absolute_position(0.0, 0.0)
      .size(0.0, 0.0)
      .overflow_visible()
      .pointer_events_none()
      .child(
        Column::new()
          .height(0.0)
          .flex_shrink(0.0)
          .ref_element(self.above.clone()),
      )
      .child(Column::new().size(0.0, 0.0).ref_element(self.top.clone()));
    rows.ref_element(self.content.clone()).child(top)
  }

  fn holds(&self, list: List) {
    let mut lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner);
    lists.retain(|other| other.order.strong_count() > 0);
    lists.push(list);
  }

  fn folds_above(&self, list: &ElementRef) -> f32 {
    let lists = self.lists.lock().unwrap_or_else(PoisonError::into_inner);
    let above = lists
      .iter()
      .filter(|other| other.at.is_attached() && other.at.y() < list.y());
    let orders = above.filter_map(|other| other.order.upgrade());
    orders
      .map(|order| order.lock().unwrap_or_else(PoisonError::into_inner).still_folds())
      .sum()
  }
}

/// Its rows are as high as a line, or those that are not built leave them in the wrong place.
pub struct Near {
  view: View,
  list: ElementRef,
  rows: Ref<usize>,
  near: Signal<Range<isize>>,
  kept: Memo<BTreeSet<usize>>,
  order: Arc<Mutex<Order>>,
  _watching: Watching,
}

impl Near {
  pub fn keeping_out_of_view(ctx: &mut Ctx, places: impl Fn() -> Vec<usize> + Send + Sync + 'static) -> Self {
    let around = ctx.use_context::<View>().expect("such a list stands in a sidebar");
    // Where the list stands is known once it is laid out, which is still before anybody sees it.
    let (list, rows, near) = (ElementRef::new(), Ref::new(0), Signal::new(0..0));
    let (view, order) = (around.view.clone(), Arc::<Mutex<Order>>::default());
    around.holds(List {
      at: list.clone(),
      order: Arc::downgrade(&order),
    });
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
      view: around,
      list,
      rows,
      near,
      kept,
      order,
      _watching: watching,
    }
  }

  /// A `row` is an `Element::component_keyed`: one of `ctx.mount_keyed` is rendered already, and lost where the row stays.
  pub fn list(&self, all: &[u64], most: usize, row: impl FnMut(u64) -> Element) -> Column {
    self.list_that_fades(all, most, None, row)
  }

  /// For the row that gets the focus in this render: lurq scrolls to where that stands now, and not to where it will once all has
  /// folded. Of two requests this one has the last word.
  pub fn scrolls_to(&self, ctx: &Ctx, row: u64) {
    let order = self.order.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(place) = order.place_in_the_end(row) else {
      return;
    };
    drop(order);
    let View {
      view,
      content,
      above,
      top,
      ..
    } = &self.view;
    let from_top = self.list.y() - self.view.folds_above(&self.list) + place - view.y();
    let too_low = (from_top + height::LINE - view.height()).max(0.0);
    let scrolls = if from_top < 0.0 { from_top } else { too_low };
    above.set_size(None, Some(Dimension::Px(view.y() - content.y() + scrolls)));
    ctx.scroll_into_view_start(top);
  }

  pub fn list_that_fades(
    &self,
    all: &[u64],
    most: usize,
    fading: Option<(usize, &Fades)>,
    mut row: impl FnMut(u64) -> Element,
  ) -> Column {
    let rows = all.len().min(most);
    self.rows.set(rows);
    let (near, kept) = (self.near.get(), self.kept.get());
    // Tab comes in at the ends.
    let is_end = |place| place == 0 || place + 1 == rows;
    let mut order = self.order.lock().unwrap_or_else(PoisonError::into_inner);
    let moves = order.becomes(all, most, self.in_sight());
    let is_near = |place: usize| near.contains(&(place as isize)) || kept.contains(&place);
    let is_built = |place: &usize| {
      is_near(*place) || is_end(*place) || moves.new.contains(&all[*place]) || order.is_moved_at(all[*place])
    };
    let mut built = HashMap::new();
    let mut with_rows = |mut list: Column, part: Range<usize>| {
      let mut next = part.start;
      for place in part.clone().filter(is_built) {
        let number = all[place];
        let mut own = order.built.get(&number).cloned().unwrap_or_default();
        if let Some(by) = moves.by.get(&number) {
          own.shift = Shift {
            times: moves.times,
            by: *by,
          };
        }
        let comes = moves.new.contains(&number).then(Shown::default);
        let inside = unfolds("row", Some(row(number))).comes(comes);
        list = list
          .with_children(room_of(place - next))
          .child(standing(number, &own, true, inside.into()))
          .with_children(order.gone_behind(Some(number)));
        built.insert(number, own);
        next = place + 1;
      }
      list.with_children(room_of(part.end - next))
    };
    let list = Column::new().width(ALL).ref_element(self.list.clone());
    let list = list.with_children(order.gone_behind(None));
    let fades_from = fading.map_or(rows, |(from, _)| from.min(rows));
    let mut list = with_rows(list, 0..fades_from);
    if let Some((_, fades)) = fading.filter(|_| fades_from < rows) {
      list = list.child(fades.on(with_rows(Column::new().width(ALL), fades_from..rows)));
    }
    order.built = built;
    list
  }

  fn in_sight(&self) -> Range<f32> {
    let view = &self.view.view;
    let top = view.y() - self.list.y();
    top..top + view.height()
  }
}

#[derive(Default)]
struct Order {
  all: Vec<u64>,
  most: usize,
  is_known: bool,
  built: HashMap<u64, Built>,
  gone: Vec<Gone>,
  changes: u64,
}

#[derive(Clone, Default)]
struct Built {
  /// The last that it was told of, for it is heard only once.
  shift: Shift,
  room: ElementRef,
}

impl Built {
  fn height(&self) -> f32 {
    if self.room.is_attached() {
      self.room.height()
    } else {
      height::LINE
    }
  }

  fn is_opening(&self) -> bool {
    !self.room.is_attached() || self.room.height() < height::LINE
  }
}

struct Gone {
  row: u64,
  behind: Option<u64>,
  was_built: bool,
  built: Built,
}

#[derive(Default)]
struct Moves {
  times: u64,
  new: BTreeSet<u64>,
  by: HashMap<u64, f32>,
}

impl Order {
  /// What opens or folds above the view moves what is in it, and only what is below it does not.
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
    let stood = self.places(&before, |row, _| self.height_of(row));
    let mut behind = None;
    for row in &before {
      if is.contains(row) {
        behind = Some(*row);
        continue;
      }
      for other in self.gone.iter_mut().filter(|other| other.behind == Some(*row)) {
        other.behind = behind;
      }
      if stood[row] < sight.end {
        let built = self.built.get(row);
        self.gone.push(Gone {
          row: *row,
          behind,
          was_built: built.is_some(),
          built: built.cloned().unwrap_or_default(),
        });
      }
    }
    self.gone.retain(|gone| !is.contains(&gone.row));
    let too_many = self.gone.len().saturating_sub(MOST_GONE);
    self.gone.drain(..too_many);
    self.changes += 1;
    let mut new = BTreeSet::new();
    let stands = self.places(&now, |row, place| {
      if was.contains(&row) {
        return self.height_of(row);
      }
      if place >= sight.end {
        return height::LINE;
      }
      new.insert(row);
      0.0
    });
    let is_seen = |from: f32, to: f32| from.min(to) < sight.end && from.max(to) + height::LINE > sight.start;
    let stayed = now.iter().filter_map(|row| Some((*row, *stood.get(row)?, stands[row])));
    let by = stayed.filter(|(_, from, to)| from != to && is_seen(*from, *to));
    Moves {
      times: self.changes,
      by: by.map(|(row, from, to)| (row, from - to)).collect(),
      new,
    }
  }

  /// Room that is only kept for a row knows no movement.
  fn is_moved_at(&self, row: u64) -> bool {
    let has_gone_behind = self.gone.iter().any(|gone| gone.behind == Some(row));
    has_gone_behind || self.built.get(&row).is_some_and(Built::is_opening)
  }

  fn still_folds(&self) -> f32 {
    let gone: f32 = self.gone.iter().map(|gone| gone.built.height()).sum();
    let opening = self.built.values().filter(|built| built.is_opening());
    gone - opening.map(|built| height::LINE - built.height()).sum::<f32>()
  }

  fn place_in_the_end(&self, row: u64) -> Option<f32> {
    let above = self.all.iter().take(self.most).position(|other| *other == row)?;
    let heights = self.all[..above]
      .iter()
      .map(|row| self.height_of(*row).max(height::LINE));
    Some(heights.sum())
  }

  fn height_of(&self, row: u64) -> f32 {
    self.built.get(&row).map_or(height::LINE, Built::height)
  }

  fn places(&self, rows: &[u64], mut height: impl FnMut(u64, f32) -> f32) -> HashMap<u64, f32> {
    let mut of_gone = HashMap::<Option<u64>, f32>::new();
    for gone in &self.gone {
      *of_gone.entry(gone.behind).or_default() += gone.built.height();
    }
    let folding_behind = |row: Option<u64>| of_gone.get(&row).copied().unwrap_or_default();
    let mut next = folding_behind(None);
    let places = rows.iter().map(|row| {
      let place = next;
      next += height(*row, place) + folding_behind(Some(*row));
      (*row, place)
    });
    places.collect()
  }

  fn gone_behind(&self, row: Option<u64>) -> impl Iterator<Item = Element> {
    let gone = self.gone.iter().filter(move |gone| gone.behind == row);
    gone.map(|gone| {
      let inside = match gone.was_built {
        true => unfolds("row", None).moves_unseen().into(),
        false => folds_away("room", UNSEEN, Column::new(), Arc::new(|| ())).into(),
      };
      standing(gone.row, &gone.built, false, inside)
    })
  }
}

fn standing(row: u64, built: &Built, is_there: bool, inside: Element) -> Element {
  takes_a_place(&row.to_string(), built.shift, u64::from(is_there), &built.room, inside)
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
