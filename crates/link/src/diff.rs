//! How two texts differ, line by line.

use std::ops::Range;

use imara_diff::{Algorithm, Diff, InternedInput, Token};

use crate::changes::Lines;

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
/// Two texts of a megabyte take a fraction of a second. Only if they are made of the same short lines in another order, a
/// hundred thousand of them, it is several seconds, as it is with git.
pub fn compare(before: &str, after: &str) -> Comparison {
  let input = InternedInput::new(before, after);
  let [old, new] = without_lost_lines(&input);
  let mut diff = Diff::default();
  diff.compute_with(Algorithm::Myers, &old, &new, input.interner.num_tokens() + 2);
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

/// How often imara-diff may look at a line of a text to find out what the lines around it say.
const MOST_LOOKS: usize = 1 << 26;

/// Both texts, but with other lines in place of some that would cost too much time and say nothing.
///
/// A bracket or an empty line is everywhere. Where nothing else is in both texts, that they have those in common says
/// nothing. imara-diff knows that as well, but 0.2.0 looks from each of them back to the last line that does say
/// something, and in a megabyte that takes minutes. So the longest of these stretches are taken for changed as a whole.
fn without_lost_lines(input: &InternedInput<&str>) -> [Vec<Token>; 2] {
  let mut texts = [input.before.clone(), input.after.clone()];
  let [old, new] = [&input.before[..], &input.after[..]];
  let above = old.iter().zip(new).take_while(|(old, new)| old == new).count();
  let [old, new] = [&old[above..], &new[above..]];
  let below = old.iter().rev().zip(new.iter().rev());
  let below = below.take_while(|(old, new)| old == new).count();
  let kinds = input.interner.num_tokens();
  let counts = [old, new].map(|text| {
    let mut counts = vec![0_u32; kinds as usize];
    for line in &text[..text.len() - below] {
      counts[line.0 as usize] += 1;
    }
    counts
  });
  for (text, (elsewhere, lost)) in texts.iter_mut().zip([(&counts[1], kinds), (&counts[0], kinds + 1)]) {
    let end = text.len() - below;
    let text = &mut text[above..end];
    // From so many on a line is everywhere, for imara-diff.
    let often = 1 << ((usize::BITS - text.len().leading_zeros()) / 2).min(10);
    let count = |line: &Token| elsewhere[line.0 as usize];
    let mut looks = MOST_LOOKS;
    for stretch in text.split_mut(|line| (1..often).contains(&count(line))) {
      let everywhere = stretch.iter().filter(|line| count(line) > 0).count();
      match looks.checked_sub(everywhere * stretch.len()) {
        Some(rest) => looks = rest,
        // A line that the other text does not have.
        None => stretch.fill(Token(lost)),
      }
    }
  }
  texts
}
