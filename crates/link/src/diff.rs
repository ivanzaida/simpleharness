use std::ops::Range;

use imara_diff::{Algorithm, Diff, InternedInput, Token};

use crate::changes::Lines;
use pairs::pairs;

mod pairs;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
  pub changes: Vec<Change>,
  pub lines: Lines,
}

/// A side that is empty says between which lines those of the other one were added or removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
  pub before: Range<usize>,
  pub after: Range<usize>,
}

/// Can take seconds if long texts are made of the same few lines, and nothing can stop it: not on the window's thread.
/// The lines count from 0 and have their end with them, so one with `\r\n` is not the same as one with `\n`.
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
  // Without this, a change is cut in two by a bracket that could as well be the one of the next line.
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
