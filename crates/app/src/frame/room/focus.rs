use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::components::Row;
use lurq::core::{Effect, ElementRef};
use simpleharness_ui::title_bar::{Button, Press};

use crate::desk::Desk;
use crate::frame::room::Part;
use crate::frame::shortcuts::can_act;
use crate::place::Place;

/// What lies over the page comes after all of it for Tab, so whoever opens it with the keyboard is led into it, and back.
pub struct Focus {
  desk: Desk,
  handle: FocusHandle,
  over: [Over; 3],
  owed: Arc<Mutex<Option<Owed>>>,
  entered: AtomicU64,
  _pays: Effect,
  _enters: Effect,
}

struct Over {
  place: ElementRef,
  way_in: ElementRef,
  opened_by: Mutex<Option<Press>>,
  /// Not as it was opened: a pinned pane stays when another chat is opened, and that asks for the message box.
  as_the_focus_came: Arc<Mutex<Asked>>,
  _comes: Effect,
}

impl Over {
  fn new(desk: &Desk) -> Self {
    let (place, as_the_focus_came) = (ElementRef::new(), Arc::new(Mutex::new(Asked::now(desk))));
    let comes = {
      let (has_focus, desk) = (place.focus_visible_within_signal(), desk.clone());
      let as_the_focus_came = as_the_focus_came.clone();
      Effect::new(move || {
        if has_focus.get() {
          *lock(&as_the_focus_came) = Asked::now(&desk);
        }
      })
    };
    Self {
      place,
      way_in: ElementRef::new(),
      opened_by: Mutex::default(),
      as_the_focus_came,
      _comes: comes,
    }
  }
}

/// A dialog has the focus as long as it is open, and what it could give it back to is gone.
struct Owed {
  button: ElementRef,
  before: Asked,
}

#[derive(Clone, Copy)]
struct Asked {
  message_box: u64,
  panes: u64,
}

impl Asked {
  fn now(desk: &Desk) -> Self {
    Self {
      message_box: desk.places.message_box().get_untracked(),
      panes: desk.side.asks().get_untracked(),
    }
  }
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
    // What was pressed to open a page of the settings mostly goes with what was there before.
    let enters = {
      let (places, keys) = (desk.places.clone(), desk.keys.clone());
      Effect::new(move || {
        let has_asked = places.asks().get() > 0;
        let is_settings = places.now().with_untracked(|now| matches!(now, Place::Settings(_)));
        if has_asked && is_settings && keys.were_pressed_last() {
          places.to_entry();
        }
      })
    };
    Self {
      desk: desk.clone(),
      handle,
      over: std::array::from_fn(|_| Over::new(desk)),
      owed,
      entered: AtomicU64::new(desk.places.asks_for_entry().get_untracked()),
      _pays: pays,
      _enters: enters,
    }
  }

  /// To be called in a `render` before anything in it reads the page. The runner's thread changes that first and then asks, and
  /// the focus that is asked for elsewhere, while the window is drawn, goes to the entry of the page before.
  pub fn enters(&self, ctx: &Ctx) {
    let places = &self.desk.places;
    let asked = places.asks_for_entry().get();
    if self.entered.swap(asked, Ordering::Relaxed) != asked {
      ctx.focus(places.entry_of_settings());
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

  pub fn opened_by_key_at(&self, part: Part) -> Option<Button> {
    let opened_by = lock(&self.of(part).opened_by);
    opened_by
      .as_ref()
      .filter(|press| press.is_by_key)
      .map(|press| press.button)
  }

  /// To be called while what goes is still in the tree.
  pub fn leaves(&self, part: Part, panes_lie_over: bool) {
    let opened_by = lock(&self.of(part).opened_by).take();
    let (before, now) = (*lock(&self.of(part).as_the_focus_came), Asked::now(&self.desk));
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

pub fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
