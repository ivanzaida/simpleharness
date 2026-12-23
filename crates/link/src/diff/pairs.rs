//! Which lines of two texts belong together.
//!
//! It is what git does: the method of Myers, "An O(ND) Difference Algorithm and Its Variations", on the lines that say
//! something. imara-diff has it too, but 0.2.0 looks from each line that is everywhere back to the last one that is not. In
//! a long list of the same few lines that takes minutes.

use std::ops::Range;

use imara_diff::Token;

/// So many lines may differ on a way through both texts. If it needs more, it is only gone as far as that.
const LONGEST: isize = 2000;
/// With each part of the way it is half as much, down to this. The time grows with it, and texts that need many parts have
/// little in common.
const SHORTEST: isize = 256;
/// So many lines one after the other are not the same by chance.
const SURE: usize = 20;
/// So many lines above and below one tell whether that one says something.
const NEAR: usize = 100;

/// The lines that are the same in both texts and belong together, by their numbers and from the top to the bottom.
/// `kinds` is how many different lines there are.
pub(super) fn pairs(old: &[Token], new: &[Token], kinds: usize) -> Vec<[usize; 2]> {
  let counts = [old, new].map(|text| {
    let mut counts = vec![0_u32; kinds];
    for line in text {
      counts[line.0 as usize] += 1;
    }
    counts
  });
  let telling = [telling(old, &counts[1]), telling(new, &counts[0])];
  let lines = [(old, &telling[0]), (new, &telling[1])];
  let [old, new] = lines.map(|(text, telling)| telling.iter().map(|at| text[*at]).collect::<Vec<_>>());
  let pairs = follow(&old, &new).into_iter();
  pairs.map(|[old, new]| [telling[0][old], telling[1][new]]).collect()
}

/// The numbers of the lines that say something about how the texts belong together. `elsewhere` is how often the other
/// text has each kind of line.
///
/// One that the other text does not have says nothing. Neither does one that it has very often, such as a bracket, if most
/// lines around it are not there: it would only cut a change into bits. The limits are git's.
fn telling(text: &[Token], elsewhere: &[u32]) -> Vec<usize> {
  let often = 1 << (usize::BITS - text.len().leading_zeros()).div_ceil(2).min(10);
  let count = |at: usize| elsewhere[text[at].0 as usize];
  // How many of the lines above each one the other text does not have, and how far up from it the look goes.
  let mut missing = vec![0; text.len() + 1];
  let mut tops = Vec::with_capacity(text.len());
  let mut top = 0;
  for at in 0..text.len() {
    missing[at + 1] = missing[at] + usize::from(count(at) == 0);
    tops.push(top.max(at.saturating_sub(NEAR)));
    if (1..often).contains(&count(at)) {
      top = at + 1;
    }
  }
  let mut bottom = text.len();
  let mut telling = Vec::new();
  for at in (0..text.len()).rev() {
    let near = tops[at]..bottom.min(at + NEAR + 1);
    let [above, below] = [near.start..at, at..near.end].map(|lines| missing[lines.end] - missing[lines.start]);
    let there = near.len() - above - below;
    if (1..often).contains(&count(at)) {
      bottom = at;
    } else if count(at) == 0 || above > 0 && below > 0 && above + below > 3 * (there + 1) {
      continue;
    }
    telling.push(at);
  }
  telling.reverse();
  telling
}

/// Goes through both texts, from the top and from the bottom, on the way with the fewest lines that differ.
///
/// If there are too many, it goes in parts, and each part ends where the lines are surely the same. So a long block that is
/// new is still found, for it is reached from both sides.
fn follow(old: &[Token], new: &[Token]) -> Vec<[usize; 2]> {
  let (mut above, mut below) = (Vec::new(), Vec::new());
  // What is not gone through yet.
  let [mut o, mut n] = [0..old.len(), 0..new.len()];
  let mut longest = LONGEST;
  loop {
    while !o.is_empty() && !n.is_empty() && old[o.start] == new[n.start] {
      above.push([o.start, n.start]);
      (o.start, n.start) = (o.start + 1, n.start + 1);
    }
    while !o.is_empty() && !n.is_empty() && old[o.end - 1] == new[n.end - 1] {
      (o.end, n.end) = (o.end - 1, n.end - 1);
      below.push([o.end, n.end]);
    }
    if o.is_empty() || n.is_empty() {
      break;
    }
    let lines = [o.len(), n.len()];
    let mut down = Way::find(lines, longest, |x, y| old[o.start + x] == new[n.start + y]);
    if down.end != lines && !down.end_where_sure() {
      let mut up = Way::find(lines, longest, |x, y| old[o.end - 1 - x] == new[n.end - 1 - y]);
      if up.end_where_sure() {
        below.extend(up.pairs.iter().map(|[x, y]| [o.end - 1 - x, n.end - 1 - y]));
        (o.end, n.end) = (o.end - up.end[0], n.end - up.end[1]);
        longest = SHORTEST.max(longest / 2);
        continue;
      }
    }
    above.extend(down.pairs.iter().map(|[x, y]| [o.start + x, n.start + y]));
    (o.start, n.start) = (o.start + down.end[0], n.start + down.end[1]);
    longest = SHORTEST.max(longest / 2);
  }
  above.extend(below.into_iter().rev());
  above
}

/// A way from the beginning of two texts to their end, or as far as it was gone.
struct Way {
  /// The lines on it that are the same.
  pairs: Vec<[usize; 2]>,
  /// How many lines of both are behind it.
  end: [usize; 2],
}

impl Way {
  /// Of all ways with one more line that differs each time, those that get furthest. A place on them is named by how many
  /// lines of the old text are behind it, `x`, and how many more these are than those of the new text, `k`.
  fn find([old, new]: [usize; 2], longest: isize, is_same: impl Fn(usize, usize) -> bool) -> Self {
    let [most_old, most_new] = [old as isize, new as isize];
    let mut steps = Steps::default();
    let mut end = None;
    for differ in 0..=longest {
      let low = (-differ).max(-most_new + (differ + most_new) % 2);
      let high = differ.min(most_old - (differ + most_old) % 2);
      let mut row = Vec::with_capacity(steps.0.len() + 1);
      for k in (low..=high).step_by(2) {
        let (mut x, _) = steps.enter(k);
        let mut y = (x as isize - k) as usize;
        while x < old && y < new && is_same(x, y) {
          (x, y) = (x + 1, y + 1);
        }
        row.push(x);
        if x >= old && y >= new {
          end = Some((x, k));
          break;
        }
      }
      steps.0.push((low..high + 1, row));
      if end.is_some() {
        break;
      }
    }
    let (x, k) = end.unwrap_or_else(|| steps.furthest(most_old, most_new));
    Self {
      pairs: steps.back(x, k),
      end: [x, (x as isize - k) as usize],
    }
  }

  /// Goes back to where the last lines were surely the same. `false` if they are nowhere.
  fn end_where_sure(&mut self) -> bool {
    let is_sure = |end: &usize| {
      let ([x, y], [last_x, last_y]) = (self.pairs[end - SURE], self.pairs[end - 1]);
      [last_x - x, last_y - y] == [SURE - 1; 2]
    };
    let Some(sure) = (SURE..=self.pairs.len()).rev().find(is_sure) else {
      return false;
    };
    self.pairs.truncate(sure);
    self.end = self.pairs[sure - 1].map(|at| at + 1);
    true
  }
}

/// For each number of lines that differ, which `k` there are, every second one, and how far one gets there.
#[derive(Default)]
struct Steps(Vec<(Range<isize>, Vec<usize>)>);

impl Steps {
  /// Where one comes to `k` from the last row, by leaving out a line of the old text or one of the new, and from which `k`.
  fn enter(&self, k: isize) -> (usize, isize) {
    let Some((ks, row)) = self.0.last() else {
      return (0, 0);
    };
    let at = |k: isize| ks.contains(&k).then(|| row[((k - ks.start) / 2) as usize]);
    match (at(k - 1), at(k + 1)) {
      (Some(less), more) if more.is_none_or(|more| less >= more) => (less + 1, k - 1),
      (_, more) => (more.unwrap_or_default(), k + 1),
    }
  }

  fn furthest(&self, old: isize, new: isize) -> (usize, isize) {
    let last = self.0.last().into_iter();
    let ends = last.flat_map(|(ks, row)| row.iter().copied().zip(ks.clone().step_by(2)));
    // Behind the end of a text there is nothing.
    let there = ends.filter(|(x, k)| *x as isize <= old && *x as isize - k <= new);
    there.max_by_key(|(x, k)| 2 * *x as isize - k).unwrap_or_default()
  }

  /// The lines that are the same on the way to this place.
  fn back(mut self, mut x: usize, mut k: isize) -> Vec<[usize; 2]> {
    let mut pairs = Vec::new();
    while self.0.pop().is_some() {
      let (entered, from) = self.enter(k);
      pairs.extend((entered..x).rev().map(|x| [x, (x as isize - k) as usize]));
      x = if from < k { entered.saturating_sub(1) } else { entered };
      k = from;
    }
    pairs.reverse();
    pairs
  }
}
