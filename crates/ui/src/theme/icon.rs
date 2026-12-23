use std::cell::Cell;

use lurq::ui::Icon;

use super::{SAME_SYMBOL, symbols};

thread_local! {
  static LEAVES_EMPTY: Cell<bool> = const { Cell::new(false) };
}

/// lurq itself draws nothing for a name that it does not know, and tells nobody.
#[expect(clippy::disallowed_methods, reason = "everybody else comes through here")]
#[track_caller]
pub fn icon(name: &'static str) -> Icon {
  has_symbol(name);
  Icon::new(name)
}

/// For a window that a person uses, on the thread that draws it: the place of a symbol without a drawing stays empty, and
/// the window goes on.
pub fn leave_unknown_symbols_empty() {
  LEAVES_EMPTY.set(true);
}

#[track_caller]
pub(crate) fn has_symbol(name: &str) {
  let is_known = || {
    symbols()
      .chain(SAME_SYMBOL.iter().map(|(name, _)| *name))
      .any(|known| known == name)
  };
  assert!(LEAVES_EMPTY.get() || is_known(), "the theme has no symbol `{name}`");
}
