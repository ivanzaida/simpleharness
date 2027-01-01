use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent};
use lurq::components::{Column, Row};
use lurq::core::{Effect, Signal};

use crate::dialogs::{Dialog, Dialogs, Entered};
use crate::presses::Presses;
use crate::signals::set;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stroke {
  pub key: String,
  /// Where the key is on an American keyboard. By this Ctrl+N is found on one with another alphabet.
  pub code: String,
  pub ctrl: bool,
  pub cmd: bool,
  pub shift: bool,
  pub alt: bool,
}

/// What is written `Ctrl` is the key ⌘ there.
pub const IS_A_MAC: bool = cfg!(target_os = "macos");

/// The keys with which lurq goes back and forward by itself.
pub const BACK: &str = if IS_A_MAC { "Ctrl+[" } else { "Alt+Left" };
pub const FORWARD: &str = if IS_A_MAC { "Ctrl+]" } else { "Alt+Right" };

/// The texts that name a shortcut.
pub const CTRL_ENTER: &str = if IS_A_MAC { "keys.cmd_enter" } else { "keys.ctrl_enter" };
pub const CTRL_K: &str = if IS_A_MAC { "keys.cmd_k" } else { "keys.ctrl_k" };
pub const CTRL_N: &str = if IS_A_MAC { "keys.cmd_n" } else { "keys.ctrl_n" };

impl From<&str> for Stroke {
  fn from(written: &str) -> Self {
    Self::on(written, IS_A_MAC)
  }
}

impl Stroke {
  pub fn on(written: &str, is_a_mac: bool) -> Self {
    let mut parts: Vec<&str> = written.split('+').collect();
    let last = parts.pop().unwrap_or_default();
    let (key, code) = match last {
      "Esc" => ("Escape".to_owned(), "Escape".to_owned()),
      "Space" => (" ".to_owned(), "Space".to_owned()),
      "," => (",".to_owned(), "Comma".to_owned()),
      "." => (".".to_owned(), "Period".to_owned()),
      "[" => ("[".to_owned(), "BracketLeft".to_owned()),
      "]" => ("]".to_owned(), "BracketRight".to_owned()),
      "Up" | "Down" | "Left" | "Right" => (format!("Arrow{last}"), format!("Arrow{last}")),
      letter if letter.len() == 1 && letter.is_ascii() => {
        let place = if letter.as_bytes()[0].is_ascii_digit() {
          "Digit"
        } else {
          "Key"
        };
        (
          letter.to_ascii_lowercase(),
          format!("{place}{}", letter.to_ascii_uppercase()),
        )
      }
      other => (other.to_owned(), other.to_owned()),
    };
    Self {
      key,
      code,
      ctrl: !is_a_mac && parts.contains(&"Ctrl"),
      cmd: is_a_mac && parts.contains(&"Ctrl"),
      shift: parts.contains(&"Shift"),
      alt: parts.contains(&"Alt"),
    }
  }

  pub fn is(&self, event: &KeyboardEvent) -> bool {
    let held = [event.ctrl, event.meta, event.shift, event.alt];
    if held != [self.ctrl, self.cmd, self.shift, self.alt] {
      return false;
    }
    let letter = event.key.chars().next().filter(|_| event.key.chars().count() == 1);
    match letter {
      // On a German or French keyboard some of these are elsewhere, so what is printed on the key counts.
      Some(letter) if letter.is_ascii_alphanumeric() => event.key.eq_ignore_ascii_case(&self.key),
      Some(_) => event.key == self.key || event.code == self.code,
      None => event.key == self.key,
    }
  }
}

/// So soon after a key somebody is still writing.
const WRITES_ON: Duration = Duration::from_millis(500);

type Handler = Arc<dyn Fn() -> bool + Send + Sync>;

pub(crate) type SignalId = usize;

#[derive(Clone)]
pub struct Keys(Arc<Inner>);

struct Inner {
  topmost: Box<dyn Fn() -> Option<Entered> + Send + Sync>,
  in_front: Signal<bool>,
  listeners: Mutex<Vec<(u64, Stroke, Handler)>>,
  menus: Mutex<Vec<(u64, Signal<bool>)>>,
  next: AtomicU64,
  way: Mutex<Way>,
  presses: Presses,
}

/// How it was when the last key came. Whoever it passed since may have closed what it was meant for.
#[derive(Default)]
struct Way {
  down: HashSet<String>,
  is_held: bool,
  were_last: bool,
  has_menu: bool,
  dialog: Option<u64>,
  last: Option<Duration>,
  /// When that into which one wrote went by itself, until the keys have rested.
  lost: Option<Duration>,
  /// Of an input method lurq tells only when its keys are let go of.
  writes_with_a_method: bool,
}

impl Way {
  fn have_rested(&self, now: Duration, time: Duration) -> bool {
    let has_paused = |since: Option<Duration>| since.is_none_or(|since| now.saturating_sub(since) >= time);
    self.down.is_empty() && !self.writes_with_a_method && has_paused(self.last) && has_paused(self.lost)
  }
}

impl Keys {
  pub fn new<D: Dialog>(dialogs: Dialogs<D>, in_front: Signal<bool>) -> Self {
    Self(Arc::new(Inner {
      topmost: Box::new(move || dialogs.topmost()),
      in_front,
      listeners: Mutex::default(),
      menus: Mutex::default(),
      next: AtomicU64::new(0),
      way: Mutex::default(),
      presses: Presses::default(),
    }))
  }

  pub fn of(ctx: &mut Ctx) -> Self {
    ctx
      .use_context::<Self>()
      .expect("the outermost component provides what is around the page")
  }

  pub fn presses(&self) -> &Presses {
    &self.0.presses
  }

  pub(crate) fn has_menu(&self) -> bool {
    lock(&self.0.menus).iter().any(|(_, open)| open.get_untracked())
  }

  pub fn close_all_menus(&self) {
    self.close_menus(&[]);
  }

  pub(crate) fn close_menus(&self, but: &[SignalId]) {
    let menus: Vec<Signal<bool>> = lock(&self.0.menus).iter().map(|(_, open)| open.clone()).collect();
    let others = menus.iter().filter(|open| !but.contains(&open.id()));
    others.for_each(|open| set(open, false));
  }

  /// lurq closes a menu only for a left press beside it. One in a menu or a dialog is heard there alone, so each of them asks for
  /// this as well. Of a press of another button on a control that is off lurq tells nobody, and the menu stays open.
  pub(crate) fn pressed(&self, event: &MouseEvent, but: &[SignalId]) {
    let mut way = lock(&self.0.way);
    (way.were_last, way.lost) = (false, None);
    drop(way);
    match event.button {
      MouseButton::Left => self.0.presses.pointer_goes_down(event),
      MouseButton::Middle => {}
      _ => self.close_menus(but),
    }
  }

  /// Windows tells of a key again and again while it is held, and then it was pressed for something that was there before.
  /// lurq's controls and [`on_page`] know that; a handler of one's own has to ask here.
  pub fn is_held(&self) -> bool {
    lock(&self.0.way).is_held
  }

  pub fn were_pressed_last(&self) -> bool {
    lock(&self.0.way).were_last
  }

  /// What comes by itself may take the focus only then, or it gets the rest of a word that is being written, or a key that is
  /// held.
  pub fn are_at_rest(&self) -> bool {
    self.have_rested(WRITES_ON)
  }

  pub fn have_rested(&self, time: Duration) -> bool {
    let now = self.0.presses.passed();
    lock(&self.0.way).have_rested(now, time)
  }

  /// A key that does more than write was still meant for what has gone, and counts as held until the keys have rested or
  /// something is pressed with the pointer.
  pub fn have_lost_what_they_were_for(&self) {
    lock(&self.0.way).lost = Some(self.0.presses.passed());
  }

  pub fn covers(&self, open: Signal<bool>) -> Covering {
    let number = self.0.next.fetch_add(1, Ordering::Relaxed);
    lock(&self.0.menus).push((number, open));
    Covering {
      number,
      keys: self.clone(),
    }
  }

  pub fn first(&self, window: Column) -> Column {
    let (pressed, released, own) = (self.clone(), self.clone(), self.clone());
    window
      .on_mouse_down(move |event: MouseEvent| own.pressed(&event, &[]))
      .on_key_down(move |event: KeyboardEvent| pressed.begins(&event))
      .on_key_up(move |event: KeyboardEvent| {
        let now = released.0.presses.passed();
        let mut way = lock(&released.0.way);
        way.down.remove(&place(&event));
        way.last = Some(now);
        way.writes_with_a_method = event.composing;
      })
  }

  /// Has to come after everything else in the window: lurq tells one element after the other of a key until one stops it, and
  /// this is for what nobody has taken.
  pub fn last(&self) -> Row {
    let own = self.clone();
    Row::new()
      .id("keys")
      .size(0.0, 0.0)
      .on_key_down(move |event: KeyboardEvent| own.hear(&event))
  }

  fn begins(&self, event: &KeyboardEvent) {
    self.0.presses.key_goes_down();
    let (has_menu, dialog) = (self.has_menu(), (self.0.topmost)());
    let now = self.0.presses.passed();
    let mut way = lock(&self.0.way);
    if way.have_rested(now, WRITES_ON) {
      way.lost = None;
    }
    way.down.insert(place(event));
    let is_held = event.repeat || (way.lost.is_some() && does_more_than_write(event));
    way.is_held = is_held;
    way.were_last = true;
    way.has_menu = has_menu;
    way.last = Some(now);
    way.writes_with_a_method = event.composing;
    way.dialog = dialog.as_ref().map(Entered::number);
    drop(way);
    if is_held && acts(event) {
      event.prevent_default();
    }
  }

  pub(crate) fn has_the_window_in_front(&self) -> bool {
    self.0.in_front.get()
  }

  /// For a window that is driven. It counts as being in front while the result is kept, for whoever drives it looks at it.
  #[must_use = "it holds only as long as this is kept"]
  pub fn stay_in_front(&self) -> Effect {
    let in_front = self.0.in_front.clone();
    Effect::new(move || {
      if !in_front.get() {
        in_front.set(true);
      }
    })
  }

  pub(crate) fn window_is_in_front(&self, is_in_front: bool) {
    set(&self.0.in_front, is_in_front);
    if !is_in_front {
      lock(&self.0.way).down.clear();
    }
  }

  fn hear(&self, event: &KeyboardEvent) {
    let (has_menu, dialog) = (self.has_menu(), (self.0.topmost)());
    let is_for_what_is_there = {
      let way = lock(&self.0.way);
      !(way.is_held || way.has_menu) && way.dialog == dialog.as_ref().map(Entered::number)
    };
    if !is_for_what_is_there || has_menu || event.composing || event.default_prevented() {
      return;
    }
    let has_acted = match dialog {
      // lurq's `Dialog::on_confirm` would take Enter from a menu in the dialog, and hear it in one below another.
      Some(dialog) => !event.focus_takes_enter && Stroke::from("Enter").is(event) && dialog.enter(),
      None => self.tell_page(event),
    };
    if has_acted {
      event.stop_propagation();
      event.prevent_default();
    }
  }

  /// Listens for as long as the result is kept. The last one that came is asked first, and says whether it takes the key.
  pub fn listen(&self, key: &str, handler: impl Fn() -> bool + Send + Sync + 'static) -> Listening {
    let number = self.0.next.fetch_add(1, Ordering::Relaxed);
    lock(&self.0.listeners).push((number, Stroke::from(key), Arc::new(handler)));
    Listening {
      number,
      keys: self.clone(),
    }
  }

  fn tell_page(&self, event: &KeyboardEvent) -> bool {
    let handlers: Vec<Handler> = lock(&self.0.listeners)
      .iter()
      .rev()
      .filter(|(_, stroke, _)| stroke.is(event))
      .map(|(.., handler)| handler.clone())
      .collect();
    handlers.iter().any(|handler| handler())
  }
}

/// [`Keys::listen`] for a component, in `create`.
pub fn on_page(ctx: &mut Ctx, key: &str, handler: impl Fn() -> bool + Send + Sync + 'static) -> Listening {
  Keys::of(ctx).listen(key, handler)
}

#[must_use = "it listens only as long as this is kept"]
pub struct Listening {
  number: u64,
  keys: Keys,
}

impl Drop for Listening {
  fn drop(&mut self) {
    lock(&self.keys.0.listeners).retain(|(number, ..)| *number != self.number);
  }
}

pub struct Covering {
  number: u64,
  keys: Keys,
}

impl Drop for Covering {
  fn drop(&mut self) {
    lock(&self.keys.0.menus).retain(|(number, _)| *number != self.number);
  }
}

/// Whether lurq presses, chooses, sends or closes something with this key, and does not write or scroll with it.
fn acts(event: &KeyboardEvent) -> bool {
  let writes = event.text_input_focused;
  match (&*event.key, &*event.code) {
    ("Escape", _) | (_, "Escape") => true,
    ("Enter", _) | (_, "Enter" | "NumpadEnter") => !(writes && event.focus_takes_enter),
    (" ", _) | (_, "Space") => !writes && event.focus_takes_enter,
    _ => false,
  }
}

fn does_more_than_write(event: &KeyboardEvent) -> bool {
  // With AltGr, which is both, one writes.
  let is_shortcut = event.meta || event.ctrl != event.alt;
  is_shortcut || event.key == "Enter" || acts(event)
}

fn place(event: &KeyboardEvent) -> String {
  // One that a program types is nowhere on the keyboard.
  let place = if event.code.is_empty() { &event.key } else { &event.code };
  place.clone()
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
