use std::borrow::Cow;
use std::iter;
use std::mem;
use std::ops::Range;

use lurq::app::ctx::Ctx;
use lurq::code::ScanState;
use lurq::components::Text;
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::TextStyle;
use simpleharness_link::visible::written_out;

use super::coloured::{Run, colour, within};
use super::language::Language;
use crate::theme::{Shade, Type};

struct Hidden {
  raw: Range<usize>,
  shown: Range<usize>,
}

/// Text that only gets its colours later is the same element then, so that what is selected in it stays selected.
pub(crate) fn painted(ctx: &Ctx, text: &str, runs: &[Run]) -> Text {
  let theme = ctx.theme();
  let style = theme.typography_style(Type::Code.wrapped());
  let mut begins = 0;
  let spans = ends(text, runs).into_iter().map(|(ends, shade)| {
    let color = theme.palette_color(shade);
    RichTextSpan::new(
      &text[mem::replace(&mut begins, ends)..ends],
      TextStyle { color, ..style.clone() },
    )
  });
  Text::rich(spans).selectable(true)
}

/// Each line in the pieces that have a colour of their own.
pub struct ColouredLines(pub Vec<Vec<(String, Shade)>>);

impl ColouredLines {
  /// For code that is short enough to be coloured where it is drawn.
  pub fn of(code: &str, language: &str) -> Self {
    let language = Language::named(language);
    let mut state = ScanState::default();
    let lines = code.lines().map(|line| {
      let mut runs = Vec::new();
      if let Some(language) = language {
        colour(language, line, 0, &mut state, &mut runs);
      }
      let mut begins = 0;
      let parts = ends(line, &runs).into_iter();
      let parts = parts.map(|(ends, shade)| (line[mem::replace(&mut begins, ends)..ends].to_owned(), shade));
      parts.collect()
    });
    Self(lines.collect())
  }
}

/// As few as there can be, for each costs time when it is laid out. No one sees the colour of a space.
fn ends(text: &str, runs: &[Run]) -> Vec<(usize, Shade)> {
  let mut ends: Vec<(usize, Shade)> = Vec::new();
  let mut paint = |until: usize, shade: Shade| match ends.last_mut() {
    Some((last, of)) if *of == shade || text[*last..until].trim().is_empty() => *last = until,
    Some(_) => ends.push((until, shade)),
    None if until > 0 || text.is_empty() => ends.push((until, shade)),
    None => {}
  };
  for run in runs {
    paint(run.bytes.start, Shade::Text);
    paint(run.bytes.end, run.shade);
  }
  paint(text.len(), Shade::Text);
  ends
}

/// A character that is written out has the colour of the text, also in a string or a comment: it is no code.
pub(crate) fn shown(raw: &str, runs: impl Iterator<Item = Run>) -> (String, Vec<Run>) {
  let runs: Vec<Run> = runs.collect();
  match written_out(raw) {
    Cow::Borrowed(raw) => (raw.to_owned(), runs),
    Cow::Owned(shown) => {
      let runs = without(&runs, &hidden(raw, &shown), raw.len());
      (shown, runs)
    }
  }
}

/// For a text whose characters are written out already. One that the code itself writes in this way looks the same.
pub(crate) fn without_written_out(text: &str, runs: &[Run]) -> Vec<Run> {
  if runs.is_empty() {
    return Vec::new();
  }
  let hidden: Vec<Hidden> = text
    .match_indices(r"\u{")
    .filter_map(|(at, begins)| {
      let digits = at + begins.len();
      let many = text[digits..].bytes().take(7).position(|byte| byte == b'}')?;
      let char = char::from_u32(u32::from_str_radix(&text[digits..digits + many], 16).ok()?)?;
      let place = at..digits + many + 1;
      let is_hidden = written_out(char.encode_utf8(&mut [0; 4])) == text[place.clone()];
      is_hidden.then(|| Hidden {
        raw: place.clone(),
        shown: place,
      })
    })
    .collect();
  without(runs, &hidden, text.len())
}

fn hidden(raw: &str, shown: &str) -> Vec<Hidden> {
  let mut hidden = Vec::new();
  let mut stands = 0;
  for (at, char) in raw.char_indices() {
    let rest = &shown[stands..];
    // What is written out begins with a backslash, which is never hidden itself.
    if rest.starts_with(char) {
      stands += char.len_utf8();
      continue;
    }
    let ends = stands + rest.find('}').map_or(rest.len(), |end| end + 1);
    hidden.push(Hidden {
      raw: at..at + char.len_utf8(),
      shown: stands..ends,
    });
    stands = ends;
  }
  hidden
}

fn without(runs: &[Run], hidden: &[Hidden], ends: usize) -> Vec<Run> {
  let (mut from, mut stands) = (0, 0);
  let mut left = Vec::new();
  let between = hidden
    .iter()
    .map(|hidden| (hidden.raw.start, hidden.raw.end, hidden.shown.end));
  for (until, next, stands_next) in between.chain(iter::once((ends, ends, 0))) {
    left.extend(within(runs, from..until).map(|run| run.moved_by(stands)));
    (from, stands) = (next, stands_next);
  }
  left
}
