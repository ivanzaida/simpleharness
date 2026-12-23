//! Keys that count on the whole page, wherever the focus is: Ctrl+Enter allows what an agent asks, Ctrl+N begins a chat.
//!
//! lurq tells every element of a key, from the outermost one down, until one of them stops it. So the page listens with its
//! last element: it hears only what nobody has taken. While something lies over the page it hears nothing, for a key that
//! was meant for a menu or a dialog must not allow a command behind it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::Row;
use lurq::core::Signal;
use lurq::node::Element;

use crate::desk::Desk;
use crate::place::Dialogs;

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
  /// Whether something lay over the page when this key began its way. Whoever acts on it there may have closed that since.
  covered: AtomicBool,
}

impl Keys {
  pub(crate) fn new(dialogs: Dialogs) -> Self {
    Self(Arc::new(Inner {
      dialogs,
      listeners: Mutex::default(),
      menus: Mutex::default(),
      next: AtomicU64::new(0),
      covered: AtomicBool::new(false),
    }))
  }

  /// Whether a menu or a dialog is open.
  pub fn is_covered(&self) -> bool {
    self.0.dialogs.is_open() || lock(&self.0.menus).iter().any(|(_, open)| open.get_untracked())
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

  /// What the outermost element of the window does with each key, before anybody else.
  pub fn first(&self) -> impl Fn(KeyboardEvent) + Send + Sync + Clone + 'static {
    let keys = self.clone();
    move |_| keys.0.covered.store(keys.is_covered(), Ordering::Relaxed)
  }

  /// The last child of that element: it hears what nobody has taken.
  pub fn last(&self) -> Element {
    let keys = self.clone();
    Row::new()
      .on_key_down(move |event: KeyboardEvent| keys.hear(&event))
      .into()
  }

  fn hear(&self, event: &KeyboardEvent) {
    if event.composing || self.0.covered.load(Ordering::Relaxed) || self.is_covered() {
      return;
    }
    // Who came last is asked first: that is what the person looks at.
    let handlers: Vec<Handler> = lock(&self.0.listeners)
      .iter()
      .rev()
      .filter(|(_, stroke, _)| stroke.is(event))
      .map(|(.., handler)| handler.clone())
      .collect();
    if handlers.iter().any(|handler| handler()) {
      event.stop_propagation();
      event.prevent_default();
    }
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

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
