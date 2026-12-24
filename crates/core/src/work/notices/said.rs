use std::mem;

/// Of a long answer only its beginning is told, but how much of it is taken back is counted from its end.
const KEPT: usize = 16 * 1024;

/// What the agent has said since its last call. That is its answer, if no other call follows.
#[derive(Default)]
pub struct Said {
  beginning: String,
  bytes: u64,
  before: String,
}

impl Said {
  pub fn add(&mut self, piece: &str) {
    let is_whole = self.bytes == self.beginning.len() as u64;
    self.bytes += piece.len() as u64;
    if is_whole {
      let room = KEPT - self.beginning.len();
      self.beginning.push_str(&piece[..piece.floor_char_boundary(room)]);
    }
  }

  pub fn take_back(&mut self, bytes: u64) {
    self.bytes = self.bytes.saturating_sub(bytes);
    if let Ok(left) = usize::try_from(self.bytes)
      && left < self.beginning.len()
    {
      self.beginning.truncate(self.beginning.floor_char_boundary(left));
      self.bytes = self.beginning.len() as u64;
    }
  }

  pub fn calls(&mut self) {
    let beginning = mem::take(&mut self.beginning);
    if !beginning.trim().is_empty() {
      self.before = beginning;
    }
    self.bytes = 0;
  }

  /// If the turn ended with a call, it is what was said before that.
  pub fn answer(mut self) -> String {
    self.calls();
    self.before
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn notice_has_what_was_said_after_the_last_call() {
    let mut said = Said::default();
    said.add("I look ");
    said.add("first.");
    said.calls();
    said.add("Fixed");
    said.add(". It works.");
    assert_eq!(said.answer(), "Fixed. It works.");

    let mut said = Said::default();
    said.add("Fixed.");
    said.calls();
    said.add("\n\n");
    said.calls();
    assert_eq!(said.answer(), "Fixed.");
    assert_eq!(Said::default().answer(), "");
  }

  #[test]
  fn notice_has_nothing_that_was_taken_back() {
    let mut said = Said::default();
    said.add("Gr\u{fc}n");
    said.take_back(2);
    said.add("au");
    // Of a letter that is cut in the middle nothing is left.
    assert_eq!(said.answer(), "Grau");

    let long = "a".repeat(KEPT);
    let mut said = Said::default();
    said.add(&long);
    said.add("bbb");
    said.take_back(3);
    said.add("cc");
    assert_eq!(said.beginning, long);
    said.take_back(KEPT as u64 + 1);
    assert_eq!(said.beginning, "a");
    said.add("d");
    said.take_back(100);
    said.add("e");
    assert_eq!(said.answer(), "e");
  }
}
