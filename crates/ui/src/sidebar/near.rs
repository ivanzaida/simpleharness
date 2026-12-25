use std::collections::BTreeSet;
use std::ops::Range;

use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Ref, Signal};
use lurq::node::Element;

use super::ALL;
use crate::signals::Watching;
use crate::theme::height;

const ROWS_BETWEEN_RENDERS: f32 = 4.0;
/// Tab goes on to the next one.
const BESIDE: f32 = 1.0;

#[derive(Clone)]
pub(super) struct View(pub ElementRef);

/// Its rows are as high as a line, or those that are not built leave them in the wrong place.
pub struct Near {
  list: ElementRef,
  rows: Ref<usize>,
  near: Signal<Range<isize>>,
  kept: Memo<BTreeSet<usize>>,
  _watching: Watching,
}

impl Near {
  /// `scrolls_to` can also be a place in another list, counted on from the rows of this one: below 0, or after its last.
  pub fn keeping_out_of_view(
    ctx: &mut Ctx,
    places: impl Fn() -> Vec<usize> + Send + Sync + 'static,
    scrolls_to: impl Fn() -> Option<isize> + Send + Sync + 'static,
  ) -> Self {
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
        let (near, places, scrolls_to) = (near.get(), places().into_iter(), scrolls_to());
        let with_beside = places.flat_map(|place| place.saturating_sub(1)..=place + 1);
        // lurq scrolls only after the last look at what is in view, and then draws the frame.
        let in_view = (view.height() / height::LINE + BESIDE).ceil() as isize;
        let comes_into_view = scrolls_to
          .filter(|place| !near.contains(place))
          .map(|place| match place < near.start {
            true => place..=place + in_view,
            false => place - in_view..=place,
          });
        let comes_into_view = comes_into_view.into_iter().flatten();
        let kept = with_beside.chain(comes_into_view.filter_map(|place| usize::try_from(place).ok()));
        kept.filter(|place| !near.contains(&(*place as isize))).collect()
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
    let is_built = |place: &usize| near.contains(&(*place as isize)) || kept.contains(place) || is_end(*place);
    let (mut list, mut next) = (Column::new().width(ALL).ref_element(self.list.clone()), 0);
    for place in (0..rows).filter(is_built) {
      list = list.with_children(room_of(place - next)).child(row(place));
      next = place + 1;
    }
    list.with_children(room_of(rows - next))
  }
}

fn in_view(view: &ElementRef, list: &ElementRef, rows: usize) -> Range<isize> {
  let top = view.y() - list.y();
  // A row in which a name is written says below what is wrong with it.
  let higher = list.height() - rows as f32 * height::LINE;
  let first = (top - higher) / height::LINE - BESIDE;
  let last = (top + view.height()) / height::LINE + BESIDE;
  let place = |steps: f32| (steps * ROWS_BETWEEN_RENDERS) as isize;
  place((first / ROWS_BETWEEN_RENDERS).floor())..place((last / ROWS_BETWEEN_RENDERS).ceil())
}

fn room_of(rows: usize) -> Option<Column> {
  (rows > 0).then(|| Column::new().height(rows as f32 * height::LINE))
}
