use std::fmt::Display;
use std::sync::Arc;

use simpleharness_link::changes::{How, Lines};
use simpleharness_link::visible::written_out;

use crate::step::State;
use crate::words;

/// Counted in a pane as wide as it is drawn. A wider one shows no more.
const LETTERS_BESIDE_LINES: usize = 52;
const LETTERS_BESIDE_STOP: usize = 32;
const LETTERS_IN_A_CARD: usize = 22;
const LEAST_OF_A_FOLDER: usize = 16;

const LEFT_TO_RIGHT: char = '\u{200e}';

/// A tooltip with more letters than this is higher than most windows.
pub(super) const MOST_IN_A_TIP: usize = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
  Pane,
  Card,
}

pub trait Item: Clone + PartialEq + Send + Sync + 'static {
  type Key: Clone + PartialEq + Display + Send + Sync + 'static;

  const CAN_BE_STOPPED: bool;

  fn key(&self) -> Self::Key;

  fn says(&self, room: Room) -> Says;
}

/// Hidden characters are written out in it already.
pub struct Says {
  pub(super) symbol: &'static str,
  pub(super) name: String,
  pub(super) is_code: bool,
  pub(super) detail: String,
  /// Only of what is shortened in `name` or `detail` already: a text that is only cut has a tip by itself.
  pub(super) whole: Option<String>,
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
  /// It runs as long as the programs do that its command has left behind.
  pub state: State,
  pub has_left_programs: bool,
  pub is_stopping: bool,
}

impl Item for File {
  type Key = Arc<str>;

  const CAN_BE_STOPPED: bool = false;

  fn key(&self) -> Arc<str> {
    self.path.clone()
  }

  fn says(&self, _: Room) -> Says {
    let (name, folder) = words::split_path(&self.path);
    let moved = |most| self.from.as_deref().map(|from| moved(from, name, folder, most));
    let (was, was_whole) = (moved(LEAST_OF_A_FOLDER), moved(usize::MAX));
    let did = match (&self.applied_by, self.how) {
      (Some(by), How::Deleted) => format!("deleted by {by}"),
      (Some(by), How::New | How::Changed) => format!("by {by}"),
      (None, How::Deleted) => "deleted, not applied yet".to_owned(),
      (None, How::New | How::Changed) => "not applied yet".to_owned(),
    };
    let is_whole = was == was_whole;
    let behind: Vec<String> = was.into_iter().chain([did]).collect();
    let behind = behind.join(", ");
    let taken = name.chars().count() + behind.chars().count() + 4;
    let left = LETTERS_BESIDE_LINES.saturating_sub(taken);
    let short = words::short_path(folder, left.max(LEAST_OF_A_FOLDER));
    let detail = match short.is_empty() {
      true => behind,
      false => format!("{short}, {behind}"),
    };
    Says {
      symbol: words::file_symbol(&self.path),
      name: in_one_line(name),
      is_code: false,
      detail: from_the_left(in_one_line(&detail)),
      whole: (short != folder || !is_whole).then(|| {
        let lines = [self.path.to_string()].into_iter().chain(was_whole);
        lines.map(|line| in_one_line(&line)).collect::<Vec<_>>().join("\n")
      }),
      lines: self.lines.filter(|lines| lines.added + lines.removed > 0),
      runs: None,
    }
  }
}

fn moved(from: &str, name: &str, folder: &str, most: usize) -> String {
  let (before, was_in) = words::split_path(from);
  if was_in == folder {
    format!("was {before}")
  } else if before == name && !was_in.is_empty() {
    format!("was in {}", words::short_path(was_in, most))
  } else {
    format!("was {}", words::short_path(from, most))
  }
}

impl Item for Helper {
  type Key = u32;

  const CAN_BE_STOPPED: bool = true;

  fn key(&self) -> u32 {
    self.number
  }

  fn says(&self, room: Room) -> Says {
    let detail = match room {
      Room::Pane => format!("{}, for {}", self.agent, self.works_for),
      Room::Card => self.agent.to_string(),
    };
    let (name, whole) = named(&self.name, room);
    Says {
      symbol: words::agent_symbol(&self.agent),
      name,
      is_code: false,
      detail: from_the_left(in_one_line(&detail)),
      whole,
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

  fn says(&self, room: Room) -> Says {
    let detail = match room {
      Room::Pane => in_one_line(&self.agent),
      Room::Card => String::new(),
    };
    let (name, whole) = named(&self.command, room);
    Says {
      symbol: "square-terminal",
      name,
      is_code: true,
      detail,
      whole,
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

fn named(text: &str, room: Room) -> (String, Option<String>) {
  let line = joined(text);
  if line.chars().count() <= MOST_IN_A_TIP {
    return (written_out(&line).into_owned(), None);
  }
  // It is cut here and not by the row, whose tip would stand beside the whole.
  let short = begin(
    &line,
    match room {
      Room::Pane => LETTERS_BESIDE_STOP,
      Room::Card => LETTERS_IN_A_CARD,
    },
  );
  let lines: Vec<_> = text.trim_end().lines().map(written_out).collect();
  (short, Some(lines.join("\n")))
}

pub fn in_one_line(text: &str) -> String {
  begin(&joined(text), MOST_IN_A_TIP)
}

fn joined(text: &str) -> String {
  let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
  lines.collect::<Vec<_>>().join(" ")
}

fn begin(line: &str, letters: usize) -> String {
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
