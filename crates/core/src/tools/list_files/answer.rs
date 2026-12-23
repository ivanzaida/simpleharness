//! What goes back to the model from many files, found on several threads.

use std::collections::{BTreeMap, BTreeSet};

/// The most that one answer holds beside its notes: some 6,000 tokens, or 300 lines of code.
pub const MOST_BYTES: usize = 20 * 1024;

/// The beginning of a long answer. Its parts come in any order and are sorted by their key, each of which comes once. A
/// part that cannot be in the answer any more is dropped at once, so a million of them need no more memory than a few.
pub struct Kept<K> {
  parts: BTreeMap<K, String>,
  bytes: usize,
  /// All that were added, also those that were dropped.
  pub count: usize,
}

impl<K> Default for Kept<K> {
  fn default() -> Self {
    Self {
      parts: BTreeMap::new(),
      bytes: 0,
      count: 0,
    }
  }
}

impl<K: Ord> Kept<K> {
  /// The part consists of whole lines.
  pub fn add(&mut self, key: K, part: String) {
    self.count += 1;
    self.bytes += part.len();
    self.parts.insert(key, part);
    while let Some(last) = self.parts.last_entry()
      && self.bytes - last.get().len() >= MOST_BYTES
    {
      self.bytes -= last.remove().len();
    }
  }

  /// As many lines as fit, and whether that is all.
  pub fn text(self) -> (String, bool) {
    let whole = self.parts.len() == self.count && self.bytes <= MOST_BYTES;
    let mut text: String = self.parts.into_values().collect();
    if text.len() > MOST_BYTES {
      let fits = &text[..text.floor_char_boundary(MOST_BYTES)];
      text.truncate(fits.rfind('\n').map_or(0, |end| end + 1));
    }
    (text, whole)
  }
}

/// Things that a note names: the first few of them, and how many more there are.
#[derive(Default)]
pub struct Few {
  first: BTreeSet<String>,
  more: usize,
}

impl Few {
  pub fn add(&mut self, name: String) {
    self.first.insert(name);
    if self.first.len() > 5 {
      self.first.pop_last();
      self.more += 1;
    }
  }

  /// Empty if there are none.
  pub fn note(&self, what: &str) -> String {
    if self.first.is_empty() {
      return String::new();
    }
    let names: Vec<_> = self.first.iter().map(String::as_str).collect();
    let more = if self.more > 0 {
      format!(" and {} more", self.more)
    } else {
      String::new()
    };
    format!("[{what}: {}{more}.]\n", names.join(", "))
  }
}

/// `1 file`, `2 files`.
pub fn many(count: usize, one: &str) -> String {
  format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

pub fn with_notes(mut text: String, notes: &str) -> String {
  if !notes.is_empty() {
    text.push('\n');
    text.push_str(notes);
  }
  text
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn list_files_notes_name_only_a_few() {
    let mut few = Few::default();
    assert_eq!(few.note("Left out"), "");
    for name in ["g", "b", "f", "a", "e", "c", "d"] {
      few.add(name.into());
    }
    assert_eq!(few.note("Left out"), "[Left out: a, b, c, d, e and 2 more.]\n");
  }
}
