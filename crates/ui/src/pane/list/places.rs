use std::sync::Arc;

use lurq::components::Column;
use lurq::core::{ElementRef, Ref, Signal};

use crate::pane::item::Item;
use crate::signals::set;

/// In the place of a row that moved away the next press would meet the "Stop" of another one, and a row that is folded away
/// takes the focus with it. So the rows keep their places for as long as somebody is in them.
pub(crate) struct Places<K> {
  rows: ElementRef,
  has_pointer: Signal<bool>,
  order: Ref<Vec<K>>,
}

impl<K: Clone + PartialEq + Send + Sync + 'static> Places<K> {
  pub fn new() -> Self {
    Self {
      rows: ElementRef::new(),
      has_pointer: Signal::new(false),
      order: Ref::new(Vec::new()),
    }
  }

  pub fn hold<T: Item<Key = K>>(&self, items: Arc<[T]>) -> Arc<[T]> {
    let before = self.order.get();
    if !T::CAN_BE_STOPPED || items.iter().map(Item::key).eq(before.iter().cloned()) {
      return items;
    }
    let shown = match self.is_in_use() {
      true => {
        let place = |item: &T| before.iter().position(|key| *key == item.key());
        let mut kept = items.to_vec();
        kept.sort_by_cached_key(|item| place(item).unwrap_or(before.len()));
        kept.into()
      }
      false => items,
    };
    self.order.set(shown.iter().map(Item::key).collect());
    shown
  }

  /// A focus that came with a press of the mouse does not count: it stays on the chosen row for as long as one reads.
  fn is_in_use(&self) -> bool {
    self.has_pointer.get() || self.rows.focus_visible_within()
  }

  pub fn watches(&self, rows: Column) -> Column {
    let has_pointer = |is_there| {
      let has_pointer = self.has_pointer.clone();
      move || set(&has_pointer, is_there)
    };
    rows
      .ref_element(self.rows.clone())
      .on_mouse_enter(has_pointer(true))
      .on_mouse_leave(has_pointer(false))
  }
}
