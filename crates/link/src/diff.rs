//! How two texts differ, line by line.

use std::ops::Range;

use imara_diff::{Algorithm, Diff, InternedInput, Token};

use crate::changes::Lines;
use pairs::pairs;

mod pairs;

/// What differs between two texts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
  /// From the top to the bottom. Between two of them, before the first and after the last, both texts are the same.
  pub changes: Vec<Change>,
  /// How many lines were added and removed in all of them together.
  pub lines: Lines,
}

/// Lines that were replaced by others. At least one side has some; the other one then says between which lines they were
/// added or removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
  pub before: Range<usize>,
  pub after: Range<usize>,
}

/// Compares like `git diff`, with the same method and nearly always the same result.
///
/// The lines are those of [`str::split_inclusive`] at `'\n'`, counted from 0. So a line has its end with it: a last one
/// without an end, or one that ends with `\r\n`, is not the same as one that ends with `\n`.
///
/// Two texts of a megabyte take a fraction of a second, but it can be more: up to six seconds in a debug build if they are
/// made of the same few lines in quite another order, and with longer texts as many times more. Nothing can stop it. So a
/// window never compares on the thread that draws it.
pub fn compare(before: &str, after: &str) -> Comparison {
  let input = InternedInput::new(before, after);
  let kinds = input.interner.num_tokens() as usize;
  let together = pairs(&input.before, &input.after, kinds);
  // Two lines that belong together are given a number that no other line has, so imara-diff can only find just these.
  let mut old = vec![Token(0); input.before.len()];
  let mut new = vec![Token(1); input.after.len()];
  for (number, [before, after]) in (2..).zip(&together) {
    (old[*before], new[*after]) = (Token(number), Token(number));
  }
  let mut diff = Diff::default();
  diff.compute_with(Algorithm::Myers, &old, &new, together.len() as u32 + 2);
  // Without this, a change is cut in two by a bracket that could as well be the one of the next line, and begins with the
  // end of the function before the one that is new.
  diff.postprocess_lines(&input);
  let range = |lines: Range<u32>| lines.start as usize..lines.end as usize;
  let changes = diff.hunks().map(|hunk| Change {
    before: range(hunk.before),
    after: range(hunk.after),
  });
  Comparison {
    changes: changes.collect(),
    lines: Lines {
      added: diff.count_additions().into(),
      removed: diff.count_removals().into(),
    },
  }
}
