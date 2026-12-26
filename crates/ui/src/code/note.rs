use std::sync::Arc;

use simpleharness_link::visible::written_out;

use crate::i18n::Words;

/// It is worked out once, on another thread than the window's, and a text would not change with the language there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Note {
  EmptyFile,
  GoesOn { bytes: u64 },
  MovedFrom(Arc<str>),
  New { is_empty: bool },
  Deleted { is_empty: bool },
  LeftOut { bytes: u64 },
  LeftOutBefore { bytes: u64 },
  LeftOutNow { bytes: u64 },
  BothLeftOut { before: u64, now: u64 },
  NothingChanged,
  OtherLineEnds { was: Ends, is: Ends },
  OtherLineEndsIn { lines: usize },
  NoNewlineAtEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ends {
  Unix,
  Windows,
  Mixed,
}

impl Note {
  pub(crate) fn says(&self, words: &Words) -> Arc<str> {
    let with_size = |key: &str, bytes: u64| words.t_args(key, [("size", words.size(bytes))]);
    match self {
      Self::EmptyFile => words.t("code.empty_file"),
      Self::GoesOn { bytes } => with_size("code.goes_on", *bytes),
      Self::MovedFrom(path) => words.t_args("diff.moved_from", [("path", written_out(path))]),
      Self::New { is_empty: false } => words.t("diff.new_file"),
      Self::New { is_empty: true } => words.t("diff.new_empty_file"),
      Self::Deleted { is_empty: false } => words.t("diff.deleted_file"),
      Self::Deleted { is_empty: true } => words.t("diff.deleted_empty_file"),
      Self::LeftOut { bytes } => with_size("diff.left_out.whole", *bytes),
      Self::LeftOutBefore { bytes } => with_size("diff.left_out.before", *bytes),
      Self::LeftOutNow { bytes } => with_size("diff.left_out.now", *bytes),
      Self::BothLeftOut { before, now } => words.t_args(
        "diff.left_out.both",
        [("before", words.size(*before)), ("now", words.size(*now))],
      ),
      Self::NothingChanged => words.t("diff.nothing_changed"),
      Self::OtherLineEnds { was, is } => words.t_args(
        "diff.line_ends.changed",
        [("was", was.says(words)), ("is", is.says(words))],
      ),
      Self::OtherLineEndsIn { lines } => words.t_count("diff.line_ends.changed_in", *lines),
      Self::NoNewlineAtEnd => words.t("diff.no_newline_at_end"),
    }
  }
}

impl Ends {
  fn says(self, words: &Words) -> Arc<str> {
    words.t(match self {
      Self::Unix => "diff.line_ends.unix",
      Self::Windows => "diff.line_ends.windows",
      Self::Mixed => "diff.line_ends.mixed",
    })
  }
}
