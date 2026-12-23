//! Keys that count on the whole page, wherever the focus is: Ctrl+Enter allows what an agent asks, Ctrl+N begins a chat.
//!
//! lurq tells every element of a key, from the outermost one down, until one of them stops it. So the page listens with the
//! last element of the window: it hears only what nobody has taken. While something lies over the page it hears nothing,
//! for a key that was meant for a menu or a dialog must not allow a command behind it. What Enter does in a dialog is
//! heard there too, and only for the one on top. lurq's own `Dialog::on_confirm` would take it from a menu that is
//! searched in the dialog, and hears it in a dialog that lies below another.
//!
//! Windows tells of a key again and again while it is held. What comes up meanwhile has not been read, so whatever a key
//! presses, chooses, sends or closes, it does so once.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::{Column, Row};
use lurq::core::Signal;

use crate::desk::Desk;
use crate::place::{Dialogs, Opened};

/// A key with what is held down with it, as the window writes it: "Ctrl+Enter", "Esc", "Ctrl+,".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stroke {
  pub key: String,
  /// Where the key is on an American keyboard. A letter of another alphabet is found by it: Ctrl+N is the same key there.
  pub code: String,
  pub ctrl: bool,
  pub shift: bool,
  pub alt: bool,
}

impl From<&str> for Stroke {
  fn from(written: &str) -> Self {
    let mut parts: Vec<&str> = written.split('+').collect();
    let last = parts.pop().unwrap_or_default();
    let (key, code) = match last {
      "Esc" => ("Escape".to_owned(), "Escape".to_owned()),
      "Space" => (" ".to_owned(), "Space".to_owned()),
      "," => (",".to_owned(), "Comma".to_owned()),
      "." => (".".to_owned(), "Period".to_owned()),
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
      ctrl: parts.contains(&"Ctrl"),
      shift: parts.contains(&"Shift"),
      alt: parts.contains(&"Alt"),
    }
  }
}

impl Stroke {
  /// Whether this is the key that was pressed, and nothing else was held down.
  pub fn is(&self, event: &KeyboardEvent) -> bool {
    if event.meta || (event.ctrl, event.shift, event.alt) != (self.ctrl, self.shift, self.alt) {
      return false;
    }
    let letter = event.key.chars().next().filter(|_| event.key.chars().count() == 1);
    match letter {
      // What is printed on the key counts, as far as it is one of these letters: on another keyboard it is elsewhere.
      Some(letter) if letter.is_ascii_alphanumeric() => event.key.eq_ignore_ascii_case(&self.key),
      Some(_) => event.key == self.key || event.code == self.code,
      None => event.key == self.key,
    }
  }
}

type Handler = Arc<dyn Fn() -> bool + Send + Sync>;

/// Who listens on the page of a window, and what can lie over it.
#[derive(Clone)]
pub struct Keys(Arc<Inner>);

struct Inner {
  dialogs: Dialogs,
  listeners: Mutex<Vec<(u64, Stroke, Handler)>>,
  menus: Mutex<Vec<(u64, Signal<bool>)>>,
  next: AtomicU64,
  way: Mutex<Way>,
}

/// How it was when the last key began its way. Whoever has acted on it since may have changed that.
#[derive(Default)]
struct Way {
  /// The keys that are down, by their places on the keyboard.
  down: HashSet<String>,
  /// It was down before: Windows tells of a key again and again while it is held.
  is_held: bool,
  has_menu: bool,
  /// The number of the topmost dialog.
  dialog: Option<u64>,
}

impl Keys {
  pub(crate) fn new(dialogs: Dialogs) -> Self {
    Self(Arc::new(Inner {
      dialogs,
      listeners: Mutex::default(),
      menus: Mutex::default(),
      next: AtomicU64::new(0),
      way: Mutex::default(),
    }))
  }

  fn has_menu(&self) -> bool {
    lock(&self.0.menus).iter().any(|(_, open)| open.get_untracked())
  }

  /// Whether the key on its way is only held down, and was pressed for something that was there before. This is for whoever
  /// acts on a key of their own, such as Enter in a field of several lines. The controls of lurq do nothing with a held key
  /// that would act once more, and what listens with [`on_page`] is not told of it.
  pub fn is_held(&self) -> bool {
    lock(&self.0.way).is_held
  }

  /// While this signal is true, something lies over the page. `parts/menu.rs` says so for each menu.
  pub fn covers(&self, open: Signal<bool>) -> Covering {
    let number = self.0.next.fetch_add(1, Ordering::Relaxed);
    lock(&self.0.menus).push((number, open));
    Covering {
      number,
      keys: self.clone(),
    }
  }

  /// Makes this the outermost element of a window: every key passes it before all others.
  pub fn first(&self, window: Column) -> Column {
    let (pressed, released) = (self.clone(), self.clone());
    window
      .on_key_down(move |event: KeyboardEvent| pressed.begins(&event))
      .on_key_up(move |event: KeyboardEvent| {
        lock(&released.0.way).down.remove(&place(&event));
      })
  }

  /// Hears what nobody has taken. It has no size, and stands behind everything else of the window.
  pub fn last(&self) -> Row {
    let own = self.clone();
    Row::new()
      .id("keys")
      .size(0.0, 0.0)
      .on_key_down(move |event: KeyboardEvent| own.hear(&event))
  }

  fn begins(&self, event: &KeyboardEvent) {
    let (has_menu, dialog) = (self.has_menu(), self.0.dialogs.topmost());
    let is_held = {
      let mut way = lock(&self.0.way);
      way.is_held = !way.down.insert(place(event));
      way.has_menu = has_menu;
      way.dialog = dialog.as_ref().map(Opened::number);
      way.is_held
    };
    if is_held && acts(event) {
      event.prevent_default();
    }
  }

  /// The window is not in front any more: nobody tells it which keys are let go.
  pub(crate) fn let_go(&self) {
    lock(&self.0.way).down.clear();
  }

  fn hear(&self, event: &KeyboardEvent) {
    let (has_menu, dialog) = (self.has_menu(), self.0.dialogs.topmost());
    let is_for_what_is_there = {
      let way = lock(&self.0.way);
      !way.is_held && !way.has_menu && way.dialog == dialog.as_ref().map(Opened::number)
    };
    if !is_for_what_is_there || has_menu || event.composing || event.default_prevented() {
      return;
    }
    let has_acted = match dialog {
      // On a button Enter presses that.
      Some(dialog) => !event.focus_takes_enter && Stroke::from("Enter").is(event) && dialog.enter(),
      None => self.tell_page(event),
    };
    if has_acted {
      event.stop_propagation();
      event.prevent_default();
    }
  }

  fn tell_page(&self, event: &KeyboardEvent) -> bool {
    // Who came last is asked first: that is what the person looks at.
    let handlers: Vec<Handler> = lock(&self.0.listeners)
      .iter()
      .rev()
      .filter(|(_, stroke, _)| stroke.is(event))
      .map(|(.., handler)| handler.clone())
      .collect();
    handlers.iter().any(|handler| handler())
  }
}

/// Listens to a key on the whole page for as long as the result is kept: `keys::on_page(ctx, "Ctrl+Enter", ..)`, in
/// `create`. The handler says whether it has taken the key. If not, the one before it is asked.
#[must_use = "it listens only as long as this is kept"]
pub fn on_page(ctx: &mut Ctx, key: &str, handler: impl Fn() -> bool + Send + Sync + 'static) -> Listening {
  let keys = Desk::of(ctx).keys.clone();
  let number = keys.0.next.fetch_add(1, Ordering::Relaxed);
  lock(&keys.0.listeners).push((number, Stroke::from(key), Arc::new(handler)));
  Listening { number, keys }
}

/// Listens until it is dropped.
pub struct Listening {
  number: u64,
  keys: Keys,
}

impl Drop for Listening {
  fn drop(&mut self) {
    lock(&self.keys.0.listeners).retain(|(number, ..)| *number != self.number);
  }
}

/// Something that can lie over the page, until it is dropped.
pub struct Covering {
  number: u64,
  keys: Keys,
}

impl Drop for Covering {
  fn drop(&mut self) {
    lock(&self.keys.0.menus).retain(|(number, _)| *number != self.number);
  }
}

/// Whether lurq presses, chooses, sends or closes something with this key. Where Enter and Space are written, or scroll,
/// they go on for as long as they are held.
fn acts(event: &KeyboardEvent) -> bool {
  let writes = event.text_input_focused;
  match (&*event.key, &*event.code) {
    ("Escape", _) | (_, "Escape") => true,
    ("Enter", _) | (_, "Enter" | "NumpadEnter") => !(writes && event.focus_takes_enter),
    (" ", _) | (_, "Space") => !writes && event.focus_takes_enter,
    _ => false,
  }
}

/// Where a key is on the keyboard, or what it writes if it is on none, such as one of a program that types.
fn place(event: &KeyboardEvent) -> String {
  let place = if event.code.is_empty() { &event.key } else { &event.code };
  place.clone()
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
