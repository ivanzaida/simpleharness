use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::app::ctx::{Ctx, FocusHandle};
use lurq::components::Row;
use lurq::core::{Effect, ElementRef, Signal};
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::title_bar::{Button, Press};

use crate::desk::Desk;
use crate::frame::room::{Fit, Part};
use crate::frame::shortcuts::can_act;
use crate::place::{Led, Place, Places};

/// What lies over the page comes after all of it for Tab, so whoever opens it with the keyboard is led into it, and back.
pub struct Focus {
  desk: Desk,
  handle: FocusHandle,
  over: [Over; 3],
  owed: Arc<Mutex<Option<Owed>>>,
  led_at: Arc<Mutex<Option<Duration>>>,
  entered: AtomicU64,
  /// Out of a pane of which another tab stays, which would take the focus over.
  was_led_back: AtomicBool,
  _rules: [Effect; 3],
}

struct Over {
  place: ElementRef,
  way_in: ElementRef,
  opened_by: Arc<Mutex<Option<OpenedBy>>>,
  /// Not as it was opened: a pane can be open in the next chat as well, and to go there asks for the message box.
  as_the_focus_came: Arc<Mutex<Asked>>,
  /// As Esc came: what has the focus in it can go a render before the part itself.
  had_the_focus: AtomicBool,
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
      opened_by: Arc::default(),
      as_the_focus_came,
      had_the_focus: AtomicBool::new(false),
      _comes: comes,
    }
  }
}

#[derive(Clone)]
pub struct OpenedBy {
  at: ElementRef,
  pub button_of_title_bar: Option<Button>,
  is_by_key: bool,
}

impl From<&Press> for OpenedBy {
  fn from(press: &Press) -> Self {
    Self {
      at: press.at.clone(),
      button_of_title_bar: Some(press.button),
      is_by_key: press.is_by_key,
    }
  }
}

impl From<Led> for OpenedBy {
  fn from(led: Led) -> Self {
    Self {
      at: led.back_to,
      button_of_title_bar: None,
      is_by_key: true,
    }
  }
}

pub struct Leaving {
  pub panes_lie_over: bool,
  pub has_entry: bool,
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
  pub fn new(handle: &FocusHandle, desk: &Desk, fit: &Signal<Fit>) -> Self {
    let (handle, owed) = (handle.clone(), Arc::<Mutex<Option<Owed>>>::default());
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
        if has_asked && shows_settings(&places) && keys.were_pressed_last() {
          places.to_entry();
        }
      })
    };
    let (over, led_at) = (std::array::from_fn(|_| Over::new(desk)), Arc::default());
    let leads = leads_into_panes(desk, fit, &handle, &over, &led_at);
    Self {
      desk: desk.clone(),
      handle,
      over,
      owed,
      entered: AtomicU64::new(desk.places.asks_for_entry().get_untracked()),
      led_at,
      was_led_back: AtomicBool::new(false),
      _rules: [pays, enters, leads],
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

  pub fn way_in(&self, part: Part) -> Row {
    way_in(&self.of(part).way_in, &self.handle)
  }

  /// Without a runner nothing in it takes the focus. What is not laid over the page has no way in, and then lurq leaves the
  /// focus where it is.
  pub fn opens(&self, part: Part, press: &Press) {
    let own = self.of(part);
    *lock(&own.opened_by) = Some(press.into());
    // A part can have set it as it went from its place beside the page, where nobody takes it back.
    own.had_the_focus.store(false, Ordering::Relaxed);
    if press.is_by_key && can_act(&self.desk) {
      self.handle.focus(&own.way_in);
    }
  }

  /// The second press of a double click meets whatever has taken the place of what the first one was on, and takes the focus.
  pub fn leads_on_after_a_second_press(&self) {
    let now = self.desk.clock.passed();
    if lock(&self.led_at).is_some_and(|led_at| now.saturating_sub(led_at) < DOUBLE) {
      self.handle.focus(self.desk.side.way_in());
    }
  }

  pub fn is_in(&self, part: Part) -> bool {
    let place = &self.of(part).place;
    place.focus_visible_within_signal().get_untracked()
  }

  /// The box takes the focus only as it is drawn, and until then it is still in the part.
  pub fn is_leaving_for_the_message_box(&self, part: Part) -> bool {
    let before = lock(&self.of(part).as_the_focus_came).message_box;
    before != Asked::now(&self.desk).message_box
  }

  pub fn keeps_whether_it_is_in(&self, part: Part) -> bool {
    let is_in = self.is_in(part);
    self.of(part).had_the_focus.store(is_in, Ordering::Relaxed);
    is_in
  }

  /// For lurq the focus in a menu is not in the part where the menu was opened.
  pub fn is_in_a_menu_of(&self, part: Part) {
    self.of(part).had_the_focus.store(true, Ordering::Relaxed);
  }

  pub fn opened_by_key(&self, part: Part) -> Option<OpenedBy> {
    let opened_by = lock(&self.of(part).opened_by);
    opened_by.as_ref().filter(|opened_by| opened_by.is_by_key).cloned()
  }

  pub fn was_led_back(&self) {
    self.was_led_back.store(true, Ordering::Relaxed);
  }

  pub fn takes_that_it_was_led_back(&self) -> bool {
    self.was_led_back.swap(false, Ordering::Relaxed)
  }

  /// To be called while what goes is still in the tree. Whether the focus goes back to where one came from.
  pub fn leaves(&self, part: Part, leaving: Leaving) -> bool {
    let (own, led) = (self.of(part), self.desk.side.led().get_untracked());
    let is_in = own.had_the_focus.swap(false, Ordering::Relaxed) || self.is_in(part);
    let is_for_settings = shows_settings(&self.desk.places);
    let is_from_details = led.as_ref().is_some_and(Led::is_from_details);
    // The details are kept while the settings are open. An approval is built anew after them, and has another link then.
    if is_for_settings && part == Part::Panes && is_from_details {
      return false;
    }
    let opened_by = lock(&own.opened_by).take();
    // The settings have only the button of the sidebar, and what is asked for here would take the focus from their entry.
    let is_way_there = !is_for_settings || (part == Part::Sidebar && !leaving.has_entry);
    let (before, now) = (*lock(&own.as_the_focus_came), Asked::now(&self.desk));
    let Some(opened_by) = opened_by.filter(|_| is_in && is_way_there && now.message_box == before.message_box) else {
      return false;
    };
    let is_led = led.is_some();
    if part != Part::Panes && (leaving.panes_lie_over || is_led) && now.panes != before.panes {
      let way_in = match is_led {
        true => self.desk.side.way_in(),
        false => &self.of(Part::Panes).way_in,
      };
      self.handle.focus(way_in);
      *lock(&self.of(Part::Panes).opened_by) = Some(opened_by);
    } else if self.desk.dialogs.is_open() {
      *lock(&self.owed) = Some(Owed {
        button: opened_by.at,
        before: now,
      });
    } else {
      self.handle.focus(&opened_by.at);
    }
    true
  }

  fn of(&self, part: Part) -> &Over {
    &self.over[part as usize]
  }
}

/// From here the focus goes on to the first stop of Tab, which of a group is what is chosen in it. For the element itself lurq
/// would take the first control.
pub fn way_in(at: &ElementRef, handle: &FocusHandle) -> Row {
  let handle = handle.clone();
  Row::new()
    .size(0.0, 0.0)
    .focusable(true)
    .ref_element(at.clone())
    .on_focus(move || handle.focus_onward())
}

fn shows_settings(places: &Places) -> bool {
  places.now().with_untracked(|now| matches!(now, Place::Settings(_)))
}

fn leads_into_panes(
  desk: &Desk,
  fit: &Signal<Fit>,
  handle: &FocusHandle,
  over: &[Over; 3],
  led_at: &Arc<Mutex<Option<Duration>>>,
) -> Effect {
  let (desk, fit, handle, led_at) = (desk.clone(), fit.clone(), handle.clone(), led_at.clone());
  let opened_by = over[Part::Panes as usize].opened_by.clone();
  Effect::new(move || {
    let side = &desk.side;
    let are_on_page = || fit.with_untracked(|fit| fit.panes.is_some());
    match side.led().get() {
      Some(led) => {
        *lock(&opened_by) = Some(led.into());
        *lock(&led_at) = Some(desk.clock.passed());
        handle.focus(side.way_in());
      }
      // With the last pane the focus goes back only once that has left the page.
      None if are_on_page() && side.opened().with_untracked(|opened| !opened.is_open) => {}
      None => *lock(&opened_by) = None,
    }
  })
}

pub fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
