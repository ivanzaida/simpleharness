use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::components::Row;
use lurq::core::{Effect, ElementRef};
use simpleharness_ui::title_bar::Press;

use crate::desk::Desk;
use crate::frame::room::Part;
use crate::frame::shortcuts::can_act;

/// What lies over the page comes after all of it for Tab, so whoever opens it with the keyboard is led into it, and back.
pub struct Focus {
  desk: Desk,
  handle: FocusHandle,
  over: [Over; 3],
  owed: Arc<Mutex<Option<Owed>>>,
  _pays: Effect,
}

struct Over {
  place: ElementRef,
  way_in: ElementRef,
  opened_by: Mutex<Option<Press>>,
}

/// A dialog has the focus as long as it is open, and what it could give it back to is gone.
struct Owed {
  button: ElementRef,
  before: Asked,
}

#[derive(Clone, Copy)]
pub struct Asked {
  message_box: u64,
  panes: u64,
}

impl Focus {
  pub fn new(ctx: &Ctx, desk: &Desk) -> Self {
    let (handle, owed) = (ctx.focus_handle(), Arc::<Mutex<Option<Owed>>>::default());
    let pays = {
      let (dialogs, message_box) = (desk.dialogs.all().clone(), desk.places.message_box().clone());
      let (handle, owed) = (handle.clone(), owed.clone());
      Effect::new(move || {
        if !dialogs.get().is_empty() {
          return;
        }
        let owed = lock(&owed).take();
        if let Some(owed) = owed.filter(|owed| owed.before.message_box == message_box.get_untracked()) {
          handle.focus(&owed.button);
        }
      })
    };
    Self {
      desk: desk.clone(),
      handle,
      over: std::array::from_fn(|_| Over {
        place: ElementRef::new(),
        way_in: ElementRef::new(),
        opened_by: Mutex::default(),
      }),
      owed,
      _pays: pays,
    }
  }

  pub fn asked(&self) -> Asked {
    Asked {
      message_box: self.desk.places.message_box().get_untracked(),
      panes: self.desk.side.asks().get_untracked(),
    }
  }

  pub fn place(&self, part: Part) -> &ElementRef {
    &self.of(part).place
  }

  /// For the element itself lurq would ask its first control, also where that is disabled. From here the focus goes on to the
  /// first stop of Tab.
  pub fn way_in(&self, part: Part) -> Row {
    let handle = self.handle.clone();
    Row::new()
      .size(0.0, 0.0)
      .focusable(true)
      .ref_element(self.of(part).way_in.clone())
      .on_focus(move || handle.focus_onward())
  }

  /// Without a runner nothing in it takes the focus. What is not laid over the page has no way in, and then lurq leaves the
  /// focus where it is.
  pub fn opens(&self, part: Part, press: &Press) {
    *lock(&self.of(part).opened_by) = Some(press.clone());
    if press.is_by_key && can_act(&self.desk) {
      self.handle.focus(&self.of(part).way_in);
    }
  }

  pub fn is_in(&self, part: Part) -> bool {
    let place = &self.of(part).place;
    place.focus_visible_within_signal().get_untracked()
  }

  pub fn was_opened_by_key(&self, part: Part) -> bool {
    lock(&self.of(part).opened_by)
      .as_ref()
      .is_some_and(|press| press.is_by_key)
  }

  /// To be called while what goes is still in the tree.
  pub fn leaves(&self, part: Part, before: Asked, panes_lie_over: bool) {
    let opened_by = lock(&self.of(part).opened_by).take();
    let now = self.asked();
    let Some(press) = opened_by.filter(|_| self.is_in(part) && now.message_box == before.message_box) else {
      return;
    };
    if panes_lie_over && now.panes != before.panes {
      self.handle.focus(&self.of(Part::Panes).way_in);
      *lock(&self.of(Part::Panes).opened_by) = Some(press);
    } else if self.desk.dialogs.is_open() {
      *lock(&self.owed) = Some(Owed {
        button: press.at,
        before: now,
      });
    } else {
      self.handle.focus(&press.at);
    }
  }

  fn of(&self, part: Part) -> &Over {
    &self.over[part as usize]
  }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
