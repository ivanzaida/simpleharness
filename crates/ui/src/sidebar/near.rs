use std::collections::BTreeSet;
use std::ops::Range;

use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Ref, Signal};
use lurq::node::Element;

use super::ALL;
use crate::signals::Watching;
use crate::theme::height;

/// The list renders only when so many rows have gone past.
const STEP: f32 = 4.0;
/// Tab goes on to the next one.
const BESIDE: f32 = 1.0;

#[derive(Clone)]
pub(super) struct View(pub ElementRef);

/// Its rows are as high as a line, or those that are not built leave them in the wrong place.
pub struct Near {
  list: ElementRef,
  rows: Ref<usize>,
  near: Signal<Range<usize>>,
  kept: Memo<BTreeSet<usize>>,
  _watching: Watching,
}

impl Near {
  /// The rows of these places are built out of view as well.
  pub fn and(ctx: &mut Ctx, places: impl Fn() -> Vec<usize> + Send + Sync + 'static) -> Self {
    let View(view) = ctx.use_context::<View>().expect("such a list stands in a sidebar");
    // Where the list stands is known once it is laid out, which is still before anybody sees it.
    let (list, rows, near) = (ElementRef::new(), Ref::new(0), Signal::new(0..0));
    let watching = Watching::default();
    watching.watches_only([&view, &list], {
      let (view, list, rows, near) = (view.clone(), list.clone(), rows.clone(), near.clone());
      move || {
        let rows = rows.get();
        let now = in_view(&view, &list, rows);
        let built = |near: &Range<usize>| near.start.min(rows)..near.end.min(rows);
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
        with_beside.filter(|place| !near.contains(place)).collect()
      })
    };
    Self {
      list,
      rows,
      near,
      kept,
      _watching: watching,
    }
  }

  pub fn list(&self, rows: usize, mut row: impl FnMut(usize) -> Element) -> Column {
    self.rows.set(rows);
    let (near, kept) = (self.near.get(), self.kept.get());
    // Tab comes in at the ends.
    let is_end = |place| place == 0 || place + 1 == rows;
    let is_built = |place: &usize| near.contains(place) || kept.contains(place) || is_end(*place);
    let (mut list, mut next) = (Column::new().width(ALL).ref_element(self.list.clone()), 0);
    for place in (0..rows).filter(is_built) {
      list = list.with_children(room_of(place - next)).child(row(place));
      next = place + 1;
    }
    list.with_children(room_of(rows - next))
  }
}

fn in_view(view: &ElementRef, list: &ElementRef, rows: usize) -> Range<usize> {
  let top = view.y() - list.y();
  // A row in which a name is written says below what is wrong with it.
  let higher = list.height() - rows as f32 * height::LINE;
  let first = (top - higher) / height::LINE - BESIDE;
  let last = (top + view.height()) / height::LINE + BESIDE;
  let place = |steps: f32| (steps.max(0.0) * STEP) as usize;
  place((first / STEP).floor())..place((last / STEP).ceil())
}

fn room_of(rows: usize) -> Option<Column> {
  (rows > 0).then(|| Column::new().height(rows as f32 * height::LINE))
}
