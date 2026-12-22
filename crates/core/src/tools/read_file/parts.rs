//! An answer put together from the pages of a PDF or the cells of a notebook, within the limits of one answer.

use std::fmt::Write;
use std::ops::RangeInclusive;

use serde::Deserialize;

use super::{MOST_BYTES, MOST_LINES, NAME};
use crate::tools::Image;
use crate::tools::tool::Answer;

/// Claude takes smaller images only, once a request holds more than 20 of them.
pub const MOST_IMAGES: usize = 20;
/// Together. Every further request of the chat carries them again.
pub const MOST_IMAGE_BYTES: usize = 8 * 1024 * 1024;

/// Whether one answer can hold these images.
pub fn fit_together<'a>(images: impl IntoIterator<Item = &'a Image>) -> bool {
  let sizes = images.into_iter().map(|image| image.bytes.len());
  let (count, bytes) = sizes.fold((0, 0), |(count, bytes), size| (count + 1, bytes + size));
  count <= MOST_IMAGES && bytes <= MOST_IMAGE_BYTES
}

/// Which pages or cells are wanted: `3`, `10-20`, or `10-` for all from there.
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
  /// Behind the number, such as the kind of a cell. A few words, for nothing cuts them.
  pub about: String,
  pub text: String,
  /// No more than [`fit_together`]. The text names each of them.
  pub images: Vec<Image>,
}

/// What such a part is called, and how to see the rest of one that is longer than an answer.
pub struct Naming {
  pub one: &'static str,
  pub many: &'static str,
  pub rest: &'static str,
}

pub struct Parts {
  naming: &'static Naming,
  pub total: usize,
  wanted: RangeInclusive<usize>,
  /// The next one to be added.
  next: usize,
  last_shown: Option<usize>,
  text: String,
  images: Vec<Image>,
  lines: usize,
}

impl Parts {
  /// The error is for the model.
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

  /// The number of the next part, `None` once all that were asked for are there.
  pub fn next(&self) -> Option<usize> {
    self.wanted.contains(&self.next).then_some(self.next)
  }

  /// How many images there are so far.
  pub fn images(&self) -> usize {
    self.images.len()
  }

  pub fn is_empty(&self) -> bool {
    self.last_shown.is_none()
  }

  /// How many parts this holds.
  pub fn count(&self) -> usize {
    self.last_shown.map_or(0, |last| last + 1 - self.wanted.start())
  }

  /// Such as "page 1 to 40 of 120", which is what this holds.
  pub fn shown(&self) -> String {
    let (one, total, first) = (self.naming.one, self.total, *self.wanted.start());
    match self.last_shown {
      Some(last) if last > first => format!("{one} {first} to {last} of {total}"),
      _ => format!("{one} {first} of {total}"),
    }
  }

  /// Leaves the next part out, so that reading on begins behind it.
  pub fn skip(&mut self) {
    self.next += 1;
  }

  /// Adds the next part, and says whether there was room for it. Only the text of the first is cut to make it fit.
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

  /// `notes` go to the end, each in brackets, followed by how to read on.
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

/// As much of the text as fits, whole lines unless the first is too long already.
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
