use std::fmt::Display;
use std::sync::Arc;

use simpleharness_link::changes::{How, Lines};
use simpleharness_link::visible::written_out;

use crate::explained::said;
use crate::i18n::Words;
use crate::rows::MOST_IN_A_TIP;
use crate::step::State;
use crate::words;

/// Counted in a pane as wide as it is drawn. A wider one shows no more.
const LETTERS_BESIDE_LINES: usize = 52;
const LEAST_OF_A_FOLDER: usize = 16;

const LEFT_TO_RIGHT: char = '\u{200e}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
  Pane,
  Card,
}

pub trait Item: Clone + PartialEq + Send + Sync + 'static {
  type Key: Clone + PartialEq + Display + Send + Sync + 'static;

  const CAN_BE_STOPPED: bool = false;

  fn key(&self) -> Self::Key;

  fn says(&self, room: Room, words: &Words) -> Says;
}

/// Hidden characters are written out in it already.
pub struct Says {
  pub(super) symbol: &'static str,
  pub(super) name: String,
  pub(super) is_code: bool,
  pub(super) detail: String,
  /// Only of what is shortened in `name` or `detail` already: a text that only the row cuts has a tip by itself.
  pub(super) whole: Option<String>,
  /// With it `whole` is there as well.
  pub(super) said: Option<Arc<str>>,
  pub(super) lines: Option<Lines>,
  pub(super) runs: Option<Runs>,
}

#[derive(Clone, Copy)]
pub(super) struct Runs {
  pub state: State,
  pub is_stopping: bool,
  pub has_left_programs: bool,
  pub counts: Counts,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Counts {
  Seconds,
  /// From the first minute on. What serves for hours would else change each second.
  Minutes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
  pub path: Arc<str>,
  pub from: Option<Arc<str>>,
  pub how: How,
  pub lines: Option<Lines>,
  pub applied_by: Option<Arc<str>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Helper {
  pub number: u32,
  pub name: Arc<str>,
  pub agent: Arc<str>,
  pub works_for: Arc<str>,
  pub state: State,
  pub is_stopping: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
  pub id: u32,
  pub command: Arc<str>,
  pub agent: Arc<str>,
  /// Of the command. It can be wrong, so it is never shown without it.
  pub says: Option<Arc<str>>,
  /// It runs as long as the programs do that its command has left behind.
  pub state: State,
  pub has_left_programs: bool,
  pub is_stopping: bool,
}

impl Item for File {
  type Key = Arc<str>;

  fn key(&self) -> Arc<str> {
    self.path.clone()
  }

  fn says(&self, _: Room, words: &Words) -> Says {
    let (name, folder) = words::split_path(&self.path);
    let moved = |most| self.from.as_deref().map(|from| moved(words, from, name, folder, most));
    let (was, was_whole) = (moved(LEAST_OF_A_FOLDER), moved(usize::MAX));
    let did = match (&self.applied_by, self.how) {
      (Some(by), How::Deleted) => words.t_args("pane.file.deleted_by", [("agent", by)]),
      (Some(by), How::New | How::Changed) => words.t_args("pane.file.applied_by", [("agent", by)]),
      (None, How::Deleted) => words.t("pane.file.deleted"),
      (None, How::New | How::Changed) => words.t("pane.file.not_applied"),
    };
    let is_whole = was == was_whole;
    let and = |before: &str, after: &str| words.t_args("pane.file.also", [("before", before), ("after", after)]);
    let behind = match was {
      Some(was) => and(&was, &did),
      None => did,
    };
    let taken = name.chars().count() + behind.chars().count() + 4;
    let left = LETTERS_BESIDE_LINES.saturating_sub(taken);
    let short = words::short_path(folder, left.max(LEAST_OF_A_FOLDER));
    let detail = match short.is_empty() {
      true => behind,
      false => and(&short, &behind),
    };
    Says {
      symbol: words::file_symbol(&self.path),
      name: in_one_line(name),
      is_code: false,
      detail: from_the_left(in_one_line(&detail)),
      whole: (short != folder || !is_whole).then(|| {
        let lines = [self.path.clone()].into_iter().chain(was_whole);
        lines.map(|line| in_one_line(&line)).collect::<Vec<_>>().join("\n")
      }),
      said: None,
      lines: self.lines.filter(|lines| lines.added + lines.removed > 0),
      runs: None,
    }
  }
}

fn moved(words: &Words, from: &str, name: &str, folder: &str, most: usize) -> Arc<str> {
  let (before, was_in) = words::split_path(from);
  if was_in == folder {
    words.t_args("pane.file.was", [("path", before)])
  } else if before == name && !was_in.is_empty() {
    words.t_args("pane.file.was_in", [("folder", words::short_path(was_in, most))])
  } else {
    words.t_args("pane.file.was", [("path", words::short_path(from, most))])
  }
}

impl Item for Helper {
  type Key = u32;

  const CAN_BE_STOPPED: bool = true;

  fn key(&self) -> u32 {
    self.number
  }

  fn says(&self, room: Room, words: &Words) -> Says {
    let detail = match room {
      Room::Pane => words.t_args("words.asked_by", [("helper", &self.agent), ("agent", &self.works_for)]),
      Room::Card => self.agent.clone(),
    };
    let (name, whole) = named(&self.name);
    Says {
      symbol: words::agent_symbol(&self.agent),
      name,
      is_code: false,
      detail: from_the_left(in_one_line(&detail)),
      whole,
      said: None,
      lines: None,
      runs: Some(Runs {
        state: self.state,
        is_stopping: self.is_stopping,
        has_left_programs: false,
        counts: Counts::Seconds,
      }),
    }
  }
}

impl Item for Task {
  type Key = u32;

  const CAN_BE_STOPPED: bool = true;

  fn key(&self) -> u32 {
    self.id
  }

  fn says(&self, room: Room, words: &Words) -> Says {
    let detail = match room {
      Room::Pane => in_one_line(&self.agent),
      Room::Card => String::new(),
    };
    let (name, whole) = named(&self.command);
    let said = self.says.as_ref().map(|says| said(words, &self.agent, says));
    Says {
      symbol: "square-terminal",
      is_code: true,
      detail,
      whole: whole.or_else(|| said.is_some().then(|| name.clone())),
      name,
      said,
      lines: None,
      runs: Some(Runs {
        state: self.state,
        is_stopping: self.is_stopping,
        has_left_programs: self.has_left_programs,
        counts: Counts::Minutes,
      }),
    }
  }
}

fn named(text: &str) -> (String, Option<String>) {
  let line = joined(text);
  if line.chars().count() <= MOST_IN_A_TIP {
    return (written_out(&line).into_owned(), None);
  }
  let lines: Vec<_> = text.trim_end().lines().map(written_out).collect();
  (begin(&line, MOST_IN_A_TIP), Some(lines.join("\n")))
}

pub fn in_one_line(text: &str) -> String {
  begin(&joined(text), MOST_IN_A_TIP)
}

pub(crate) fn joined(text: &str) -> String {
  let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
  lines.collect::<Vec<_>>().join(" ")
}

pub(crate) fn begin(line: &str, letters: usize) -> String {
  match line.char_indices().nth(letters) {
    Some((end, _)) => format!("{}…", written_out(&line[..end])),
    None => written_out(line).into_owned(),
  }
}

/// The first letter turns a line: behind a name from right to left "by Claude Code" would stand first.
pub fn from_the_left(line: String) -> String {
  match line.chars().any(|char| char.is_alphabetic() && !char.is_ascii()) {
    true => format!("{LEFT_TO_RIGHT}{line}"),
    false => line,
  }
}
