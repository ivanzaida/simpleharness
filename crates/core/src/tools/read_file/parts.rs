use std::fmt::Write;
use std::ops::RangeInclusive;

use serde::Deserialize;

use super::{MOST_BYTES, MOST_LINES, NAME};
use crate::tools::Image;
use crate::tools::picture::fit_together;
use crate::tools::tool::Answer;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Pages {
  pub first: usize,
  last: Option<usize>,
}

impl Pages {
  pub const ALL: Self = Self { first: 1, last: None };
}

impl TryFrom<String> for Pages {
  type Error = String;

  fn try_from(text: String) -> Result<Self, String> {
    let number = |text: &str| text.trim().parse().ok().filter(|number| *number > 0);
    let pages = match text.split_once('-') {
      None => number(&text).map(|page| (page, Some(page))),
      Some((first, last)) if last.trim().is_empty() => number(first).map(|first| (first, None)),
      Some((first, last)) => number(first).zip(number(last).map(Some)),
    };
    match pages {
      Some((first, last)) if last.is_none_or(|last| first <= last) => Ok(Self { first, last }),
      _ => Err(format!(
        "`pages` has to be one page or one range, such as `3`, `10-20` or `10-`, and not `{text}`"
      )),
    }
  }
}

pub struct Part {
  /// Only a few words, for nothing cuts them.
  pub about: String,
  pub text: String,
  /// No more than [`fit_together`].
  pub images: Vec<Image>,
}

pub struct Naming {
  pub one: &'static str,
  pub many: &'static str,
  pub rest: &'static str,
}

pub struct Parts {
  naming: &'static Naming,
  pub total: usize,
  wanted: RangeInclusive<usize>,
  next: usize,
  last_shown: Option<usize>,
  text: String,
  images: Vec<Image>,
  lines: usize,
}

impl Parts {
  pub fn new(naming: &'static Naming, shown: &str, total: usize, wanted: Pages) -> Result<Self, String> {
    if wanted.first > total {
      let many = naming.many;
      return Err(format!(
        "`{shown}` has {total} {many}. Choose among those with `pages`."
      ));
    }
    Ok(Self {
      naming,
      total,
      wanted: wanted.first..=wanted.last.map_or(total, |last| last.min(total)),
      next: wanted.first,
      last_shown: None,
      text: String::new(),
      images: Vec::new(),
      lines: 0,
    })
  }

  pub fn next(&self) -> Option<usize> {
    self.wanted.contains(&self.next).then_some(self.next)
  }

  pub fn images(&self) -> usize {
    self.images.len()
  }

  pub fn is_empty(&self) -> bool {
    self.last_shown.is_none()
  }

  pub fn count(&self) -> usize {
    self.last_shown.map_or(0, |last| last + 1 - self.wanted.start())
  }

  pub fn shown(&self) -> String {
    let (one, total, first) = (self.naming.one, self.total, *self.wanted.start());
    match self.last_shown {
      Some(last) if last > first => format!("{one} {first} to {last} of {total}"),
      _ => format!("{one} {first} of {total}"),
    }
  }

  pub fn skip(&mut self) {
    self.next += 1;
  }

  /// `false` if there was no room for it. Only the text of the first one is cut to make it fit.
  pub fn add(&mut self, mut part: Part) -> bool {
    // The title and the empty line behind the part.
    let lines_left = MOST_LINES.saturating_sub(self.lines + 2);
    let bytes_left = MOST_BYTES.saturating_sub(self.text.len());
    let text = beginning(&part.text, lines_left, bytes_left);
    let is_whole = lines_left > 0 && text.len() == part.text.len();
    let fits = is_whole && fit_together(self.images.iter().chain(&part.images));
    if !fits && !self.is_empty() {
      return false;
    }

    let Naming { one, rest, .. } = self.naming;
    let (number, total) = (self.next, self.total);
    let _ = writeln!(self.text, "[{} {number} of {total}{}]", capital(one), part.about);
    if !text.is_empty() {
      let _ = writeln!(self.text, "{}", text.trim_end());
    }
    if !is_whole {
      let _ = writeln!(
        self.text,
        "\n[This {one} is longer than one answer can be, and this is its beginning. {rest}]"
      );
    }
    self.text.push('\n');
    self.lines += text.lines().count() + 2;
    self.images.append(&mut part.images);
    self.last_shown = Some(number);
    self.next += 1;
    true
  }

  pub fn finish(mut self, notes: impl IntoIterator<Item = String>) -> Answer {
    for note in notes {
      let _ = writeln!(self.text, "[{note}]");
    }
    if !self.is_empty() && self.next <= self.total {
      let shown = self.shown();
      let _ = writeln!(
        self.text,
        "[This is {shown}. To read on, call `{NAME}` with pages \"{}-\".]",
        self.next
      );
    }
    Answer {
      text: self.text,
      images: self.images,
      ..Answer::default()
    }
  }
}

fn beginning(text: &str, lines: usize, bytes: usize) -> &str {
  let mut end = 0;
  for line in text.split_inclusive('\n').take(lines) {
    if end + line.len() > bytes {
      if end == 0 {
        end = text.floor_char_boundary(bytes);
      }
      break;
    }
    end += line.len();
  }
  &text[..end]
}

fn capital(word: &str) -> String {
  let (first, rest) = word.split_at(1);
  first.to_uppercase() + rest
}
