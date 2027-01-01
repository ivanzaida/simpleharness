use std::iter;
use std::mem;
use std::ops::Range;
use std::sync::Arc;

use lurq::code::ScanState;

use super::language::Language;
use super::lines::{LONGEST, shown_of, text_of};
use crate::theme::Shade;
use crate::theme::code::shade_of;

/// In bytes, and for what is only built where one looks. Without optimization the colours of so much take two seconds.
pub(crate) const LARGEST: usize = 4 * 1024 * 1024;

/// Not more in one text, for it is laid out again as a whole when something is added to it.
const LINES: usize = 128;
const BYTES: usize = 8192;

/// A line can take lurq a time that grows with the square of its length. One that is no longer than this does not.
const SHORT: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Run {
  pub(crate) bytes: Range<usize>,
  pub(crate) shade: Shade,
}

impl Run {
  pub(crate) fn moved_by(self, bytes: usize) -> Self {
    Self {
      bytes: bytes + self.bytes.start..bytes + self.bytes.end,
      shade: self.shade,
    }
  }
}

#[derive(Clone)]
pub(crate) struct Coloured {
  language: Language,
  largest: usize,
  pieces: Vec<Piece>,
  is_whole: bool,
}

#[derive(Clone)]
struct Piece {
  bytes: Range<usize>,
  /// From the beginning of the piece.
  runs: Arc<[Run]>,
  /// No text that comes after the end of a line changes the colours of it.
  settled: Settled,
}

#[derive(Clone, Default)]
struct Settled {
  until: usize,
  runs: usize,
  state: ScanState,
}

#[derive(Default)]
struct Unsettled {
  bytes: Range<usize>,
  /// From the beginning of `bytes`.
  runs: Vec<Run>,
}

impl Unsettled {
  fn is_in(&self, was: &str, is: &str) -> bool {
    was.get(..self.bytes.end).is_some_and(|was| is.starts_with(was))
  }
}

/// Each but the last one ends with the end of a line.
pub(crate) fn pieces(text: &str) -> impl Iterator<Item = Range<usize>> {
  let mut next = Some(0);
  iter::from_fn(move || {
    let begins = next?;
    let mut ends = begins;
    for line in text[begins..].split_inclusive('\n').take(LINES) {
      if ends > begins && ends + line.len() > begins + BYTES {
        break;
      }
      ends += line.len();
    }
    next = text[begins..ends].ends_with('\n').then_some(ends);
    Some(begins..ends)
  })
}

/// From the beginning of `bytes`.
pub(crate) fn within(runs: &[Run], bytes: Range<usize>) -> impl Iterator<Item = Run> {
  let first = runs.partition_point(|run| run.bytes.end <= bytes.start);
  let inside = runs[first..].iter().take_while({
    let ends = bytes.end;
    move |run| run.bytes.start < ends
  });
  inside.map(move |run| Run {
    bytes: run.bytes.start.max(bytes.start) - bytes.start..run.bytes.end.min(bytes.end) - bytes.start,
    shade: run.shade,
  })
}

impl Coloured {
  /// A text with more bytes than `largest` stays as it is by then, which is plain if it is not one that grows.
  pub(crate) fn of(language: Language, largest: usize) -> Self {
    Self {
      language,
      largest,
      pieces: Vec::new(),
      is_whole: false,
    }
  }

  pub(crate) fn language(&self) -> Language {
    self.language
  }

  /// Else some lines are still plain because it was not allowed to look at them.
  pub(crate) fn is_whole(&self) -> bool {
    self.is_whole
  }

  pub(crate) fn runs(&self, piece: usize) -> Arc<[Run]> {
    self
      .pieces
      .get(piece)
      .map(|piece| piece.runs.clone())
      .unwrap_or_default()
  }

  /// Of a line or a part of one, for that is never in two pieces.
  pub(crate) fn within(&self, bytes: Range<usize>) -> impl Iterator<Item = Run> {
    let piece = self.pieces.partition_point(|piece| piece.bytes.end <= bytes.start);
    let piece = self.pieces.get(piece).filter(|piece| piece.bytes.start <= bytes.start);
    let runs = piece.map(|piece| {
      within(
        &piece.runs,
        bytes.start - piece.bytes.start..bytes.end - piece.bytes.start,
      )
    });
    runs.into_iter().flatten()
  }

  /// `was` is what it followed last. `may` is asked before each line, with its length or, of a long one, with what it costs.
  pub(crate) fn follow(&mut self, was: &str, is: &str, mut may: impl FnMut(usize) -> bool) {
    if self.is_whole && was == is {
      return;
    }
    let is_too_large = is.len() > self.largest;
    let mut may = |costs| !is_too_large && may(costs);
    let unsettled = self.pieces.last().map(Piece::unsettled).unwrap_or_default();
    let mut known = mem::take(&mut self.pieces).into_iter();
    let mut is_same = true;
    let mut state = ScanState::default();
    self.is_whole = true;
    for bytes in pieces(is) {
      let same = known.next().filter(|piece| is_same && piece.is_in(was, is));
      is_same = same.as_ref().is_some_and(|piece| piece.settled.until == bytes.end);
      let mut piece = same.unwrap_or_else(|| Piece::begins(bytes.start, state));
      let is_done = piece.follow(self.language, is, bytes, &mut may);
      // An end that only got longer keeps its colours until then, or it would flicker while it is written. It can have become
      // too long for the piece that it was in.
      if !is_done && piece.settled.until == unsettled.bytes.start && unsettled.is_in(was, is) {
        piece.takes_over(&unsettled);
      }
      state = piece.settled.state.clone();
      self.pieces.push(piece);
      if !is_done {
        self.is_whole = is_too_large;
        break;
      }
    }
  }
}

impl Piece {
  fn begins(at: usize, state: ScanState) -> Self {
    let settled = Settled {
      until: at,
      runs: 0,
      state,
    };
    Self {
      bytes: at..at,
      runs: Arc::default(),
      settled,
    }
  }

  fn is_in(&self, was: &str, is: &str) -> bool {
    let settled = self.bytes.start..self.settled.until;
    is.get(settled.clone()).is_some_and(|is| was.get(settled) == Some(is))
  }

  fn unsettled(&self) -> Unsettled {
    let bytes = self.settled.until..self.bytes.end;
    let own = bytes.start - self.bytes.start..bytes.end - self.bytes.start;
    Unsettled {
      bytes,
      runs: within(&self.runs, own).collect(),
    }
  }

  fn takes_over(&mut self, unsettled: &Unsettled) {
    let begins = unsettled.bytes.start - self.bytes.start;
    let more = unsettled.runs.iter().map(|run| run.clone().moved_by(begins));
    self.runs = self.runs.iter().cloned().chain(more).collect();
  }

  fn follow(&mut self, language: Language, is: &str, bytes: Range<usize>, may: &mut impl FnMut(usize) -> bool) -> bool {
    let begins = bytes.start;
    self.bytes = bytes;
    if self.settled.until == self.bytes.end && self.settled.runs == self.runs.len() {
      return true;
    }
    let mut runs = self.runs[..self.settled.runs].to_vec();
    let mut at = self.settled.until;
    for line in is[at..self.bytes.end].split_inclusive('\n') {
      if !may(costs(line)) {
        self.runs = runs.into();
        return false;
      }
      let shown = shown_of(text_of(line));
      let (first, mut state) = (runs.len(), self.settled.state.clone());
      colour(language, &line[..shown], at - begins, &mut state, &mut runs);
      // What a line opens or closes where nobody looks at it is not known. Most lines close what they open.
      if shown < text_of(line).len() && !state.is_clear() {
        state = match leaves_comment_or_string(&runs[first..], at - begins..at - begins + shown) {
          true => ScanState::default(),
          false => self.settled.state.clone(),
        };
      }
      at += line.len();
      if line.ends_with('\n') {
        self.settled = Settled {
          until: at,
          runs: runs.len(),
          state,
        };
      }
    }
    self.runs = runs.into();
    true
  }
}

/// lurq does not say so. The one that a line begins in is a single run, from the start of the line until it ends.
fn leaves_comment_or_string(runs: &[Run], line: Range<usize>) -> bool {
  let begins_in = runs.first().filter(|run| run.bytes.start == line.start);
  begins_in.is_some_and(|run| matches!(run.shade, Shade::Soft | Shade::CodeString) && run.bytes.end < line.end)
}

fn costs(line: &str) -> usize {
  let long = line.len().min(LONGEST);
  long * (1 + long / SHORT)
}

pub(crate) fn colour(language: Language, line: &str, at: usize, state: &mut ScanState, runs: &mut Vec<Run>) {
  let mut seen = 0;
  for token in language.0.line_tokens(line, state) {
    // One that overlaps another or cuts through a letter is left out by lurq as well, before it draws them.
    if token.range.start < seen || line.get(token.range.clone()).is_none() {
      continue;
    }
    seen = token.range.end;
    let Some(shade) = shade_of(token.kind.as_str()) else {
      continue;
    };
    let bytes = at + token.range.start..at + token.range.end;
    match runs.last_mut() {
      Some(last) if last.shade == shade && last.bytes.end == bytes.start => last.bytes.end = bytes.end,
      _ => runs.push(Run { bytes, shade }),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::super::language::Language;
  use super::{Coloured, LARGEST, Run, pieces};
  use crate::theme::Shade;

  const LINE: &str = "let some_name = \"it\"; // so\n";

  fn rust() -> Coloured {
    Coloured::of(Language::named("rust").unwrap(), LARGEST)
  }

  fn runs(coloured: &Coloured, text: &str) -> Vec<Vec<Run>> {
    (0..pieces(text).count())
      .map(|piece| coloured.runs(piece).to_vec())
      .collect()
  }

  fn costs_of_following(coloured: &mut Coloured, was: &str, is: &str) -> usize {
    let mut costs = 0;
    coloured.follow(was, is, |line| {
      costs += line;
      true
    });
    assert!(coloured.is_whole());
    costs
  }

  fn at_once(text: &str) -> Vec<Vec<Run>> {
    let mut coloured = rust();
    costs_of_following(&mut coloured, "", text);
    runs(&coloured, text)
  }

  #[test]
  fn coloured_costs_as_much_at_the_end_of_a_long_text_as_of_a_short_one() {
    let costs = [1, 100, 10_000].map(|lines| {
      let mut coloured = rust();
      let mut was = LINE.repeat(lines);
      assert_eq!(costs_of_following(&mut coloured, "", &was), was.len());
      ["let", " a = 1;\n", "/* it", "\nis */"].map(|more| {
        let is = was.clone() + more;
        let costs = costs_of_following(&mut coloured, &was, &is);
        assert_eq!(runs(&coloured, &is), at_once(&is), "{lines} lines and {more:?}");
        was = is;
        costs
      })
    });
    assert_eq!(
      costs[0],
      ["let".len(), "let a = 1;\n".len(), "/* it".len(), "/* it\nis */".len()]
    );
    assert!(costs[1..].iter().all(|others| *others == costs[0]), "{costs:?}");
  }

  #[test]
  fn coloured_follows_every_change_of_a_text() {
    let mut coloured = rust();
    let mut was = String::new();
    let texts = [
      LINE.repeat(1000),
      LINE.repeat(999),
      format!("/* {}*/\n", LINE.repeat(999)),
      LINE.repeat(500) + "/*\n" + &LINE.repeat(499) + "*/ let a = 1;",
      LINE.repeat(500) + "/*\n" + &LINE.repeat(499),
      LINE.repeat(500) + "\n" + &LINE.repeat(499),
      LINE.repeat(500),
      LINE.trim_end().to_owned(),
      String::new(),
      LINE.repeat(2),
    ];
    for (number, is) in texts.into_iter().enumerate() {
      costs_of_following(&mut coloured, &was, &is);
      assert_eq!(runs(&coloured, &is), at_once(&is), "{number}");
      let costs = costs_of_following(&mut coloured, &is, &is);
      assert_eq!(costs, 0, "{number}: nothing is looked at twice");
      was = is;
    }
  }

  #[test]
  fn coloured_goes_on_where_it_had_to_stop() {
    let text = LINE.repeat(1000) + "let a";
    let mut coloured = rust();
    let mut left = 300;
    coloured.follow("", &text, |_| {
      left -= 1;
      left >= 0
    });
    assert!(!coloured.is_whole());
    assert!(!coloured.runs(1).is_empty() && coloured.runs(3).is_empty());
    assert_eq!(
      costs_of_following(&mut coloured, &text, &text),
      text.len() - 300 * LINE.len()
    );
    assert_eq!(runs(&coloured, &text), at_once(&text));

    // Its last line cannot be looked at again. What it had stays, but not if it says something else now.
    for (is, begins) in [
      (format!("{text} = 1;"), Shade::CodeKeyword),
      (text.replace("let a", "met a"), Shade::Soft),
    ] {
      let mut coloured = coloured.clone();
      coloured.follow(&text, &is, |_| false);
      assert!(!coloured.is_whole());
      let last = coloured.runs(pieces(&is).count() - 1);
      assert_eq!(last.last().unwrap().shade, begins, "{:?}", &is[is.len() - 9..]);
    }
  }

  #[test]
  fn coloured_stays_plain_if_it_is_too_large() {
    let text = LINE.repeat(LARGEST / LINE.len());
    let larger = text.clone() + LINE;
    let mut coloured = rust();
    assert_eq!(costs_of_following(&mut coloured, "", &larger), 0);
    assert!(runs(&coloured, &larger).iter().all(Vec::is_empty));

    let mut coloured = rust();
    costs_of_following(&mut coloured, "", &text);
    let (before, last) = (runs(&coloured, &text), pieces(&text).count() - 1);
    assert_eq!(costs_of_following(&mut coloured, &text, &larger), 0);
    assert_eq!(
      runs(&coloured, &larger)[..last],
      before[..last],
      "what stands there does not lose them"
    );
  }

  #[test]
  fn coloured_long_line_is_looked_at_as_far_as_it_is_shown() {
    let text = format!("let a = \"{}\nlet b = 1;\n", "b ".repeat(1 << 20));
    let mut coloured = rust();
    costs_of_following(&mut coloured, "", &text);
    let runs = &runs(&coloured, &text)[0];
    let shades: Vec<_> = runs.iter().map(|run| (run.bytes.len(), run.shade)).collect();
    assert_eq!(shades, [(3, Shade::CodeKeyword), (3992, Shade::CodeString)]);
    let after = text.len() - "let b = 1;\n".len();
    let next: Vec<_> = coloured
      .within(after..text.len() - 1)
      .map(|run| (run.bytes, run.shade))
      .collect();
    assert_eq!(next, [(0..3, Shade::CodeKeyword), (8..9, Shade::CodeNumber)]);
  }

  #[test]
  fn coloured_after_a_long_line_as_what_it_leaves_open() {
    let (numbers, words) = ("1, ".repeat(2000), "it is ".repeat(1000));
    for (language, before, line, after, shade) in [
      (
        "rust",
        "/* a",
        format!("*/ let b = [{numbers}];"),
        "let",
        Shade::CodeKeyword,
      ),
      (
        "rust",
        "/* a",
        format!("*/ let b = \"{words}\";"),
        "let",
        Shade::CodeKeyword,
      ),
      (
        "rust",
        "let a = \"",
        format!("\"; let b = [{numbers}];"),
        "let",
        Shade::CodeKeyword,
      ),
      (
        "rust",
        "let a = \"",
        format!("\\n\" + \"{words}\";"),
        "let",
        Shade::CodeKeyword,
      ),
      ("rust", "/* a", words.clone(), "let", Shade::Soft),
      ("rust", "/* a", format!("/* b {words} */"), "let", Shade::Soft),
      ("rust", "let a = \"", format!("\\n{words}"), "let", Shade::CodeString),
      ("html", "<img", format!("  src=\"{words}\""), "alt", Shade::CodeNumber),
    ] {
      let text = format!("{before}\n{line}\n{after}");
      let mut coloured = Coloured::of(Language::named(language).unwrap(), LARGEST);
      costs_of_following(&mut coloured, "", &text);
      let shades: Vec<_> = coloured
        .within(text.len() - after.len()..text.len())
        .map(|run| (run.bytes, run.shade))
        .collect();
      assert_eq!(shades, [(0..after.len(), shade)], "{before:?} and {:?}", &line[..12]);
    }
  }

  #[test]
  fn coloured_pieces_part_at_the_ends_of_lines() {
    let long = "a".repeat(10_000);
    for (text, ends) in [
      ("", vec![0]),
      ("a", vec![1]),
      ("a\n", vec![2, 2]),
      (&*"a\n".repeat(300), vec![256, 512, 600, 600]),
      (&*format!("a\n{long}\nb"), vec![2, 10_003, 10_004]),
    ] {
      assert_eq!(
        pieces(text).map(|piece| piece.end).collect::<Vec<_>>(),
        ends,
        "{:.9}",
        text
      );
    }
  }

  /// A cut through a letter would end the window.
  #[test]
  fn coloured_never_cuts_through_a_letter() {
    let odd = [
      "é", "\u{202e}", "“", "🦀", "`", "\"", "'", "/*", "<a ", "&", "#", "$", "${", "[", "](", "*", ": ", "\\", "1",
      "\t", "r#\"",
    ];
    let mut number = 7_usize;
    for language in [
      "rust", "toml", "json", "js", "ts", "sh", "py", "css", "html", "xml", "yaml", "sql", "md",
    ] {
      for _ in 0..200 {
        let line: String = (0..30)
          .map(|_| {
            number = number
              .wrapping_mul(6_364_136_223_846_793_005)
              .wrapping_add(1_442_695_040_888_963_407);
            odd[(number >> 33) % odd.len()]
          })
          .collect();
        let text = format!("{line}\n{line}");
        let mut coloured = Coloured::of(Language::named(language).unwrap(), LARGEST);
        costs_of_following(&mut coloured, "", &text);
        let mut seen = 0;
        for run in &*coloured.runs(0) {
          assert!(
            run.bytes.start >= seen && text.get(run.bytes.clone()).is_some(),
            "{language}: {text:?}"
          );
          seen = run.bytes.end;
        }
      }
    }
  }
}
