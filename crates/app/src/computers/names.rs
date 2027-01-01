use std::sync::Arc;

use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;

use crate::desk::Desk;
use crate::way::Computer;

pub const IS_A_MAC: bool = cfg!(target_os = "macos");

pub fn this(words: &Words) -> Arc<str> {
  words.t(if IS_A_MAC {
    "computers.this_mac"
  } else {
    "computers.this_pc"
  })
}

pub fn name(words: &Words, desk: &Desk) -> Arc<str> {
  match desk.known.elsewhere().filter(|_| desk.computer != Computer::THIS) {
    Some(name) => written_out(name).into(),
    None => this(words),
  }
}

/// Of a dialog about what belongs to one computer alone. `there` is its text with the name of another one.
pub fn title(words: &Words, desk: &Desk, here: &str, there: &str) -> Arc<str> {
  match desk.known.elsewhere() {
    Some(name) => words.t_args(there, [("computer", written_out(name))]),
    None => words.t(here),
  }
}

fn within_a_sentence(words: &Words, desk: &Desk) -> Arc<str> {
  match desk.computer {
    Computer::THIS if IS_A_MAC => words.t("computers.here_mac"),
    Computer::THIS => words.t("computers.here_pc"),
    _ => name(words, desk),
  }
}

/// As they stand within a sentence.
pub fn names<'d>(words: &Words, desks: impl IntoIterator<Item = &'d Desk>) -> Arc<str> {
  let names: Vec<_> = desks.into_iter().map(|desk| within_a_sentence(words, desk)).collect();
  match &*names {
    [] => "".into(),
    [one] => one.clone(),
    [first, second] => words.t_args("computers.two", [("first", first), ("second", second)]),
    more => words.t_count("computers.many", more.len()),
  }
}
