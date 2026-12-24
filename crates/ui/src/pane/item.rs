use std::fmt::Display;
use std::sync::Arc;

use simpleharness_link::changes::{How, Lines};
use simpleharness_link::visible::written_out;

use crate::step::State;
use crate::words;

/// So many letters have room beside the lines of a file, in a pane that is as wide as it is drawn.
const LETTERS: usize = 52;
const LEAST_OF_A_FOLDER: usize = 16;

const LEFT_TO_RIGHT: char = '\u{200e}';

/// A tooltip with more letters than this is higher than most windows.
const MOST_OF_A_NAME: usize = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
  Pane,
  Card,
}

pub trait Item: Clone + PartialEq + Send + Sync + 'static {
  type Key: Clone + PartialEq + Display + Send + Sync + 'static;

  fn key(&self) -> Self::Key;

  fn says(&self, room: Room) -> Says;
}

/// Hidden characters are written out in it already.
pub struct Says {
  pub(super) symbol: &'static str,
  pub(super) name: String,
  pub(super) is_code: bool,
  pub(super) detail: String,
  /// Only of what was shortened: a text that is cut has one by itself.
  pub(super) tip: Option<String>,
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
  /// `None` for a change that is only proposed.
  pub by: Option<Arc<str>>,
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

  fn key(&self) -> Arc<str> {
    self.path.clone()
  }

  fn says(&self, _: Room) -> Says {
    let (name, folder) = words::split_path(&self.path);
    let moved = self.from.as_deref().map(|from| moved(from, name, folder));
    let did = match (&self.by, self.how) {
      (Some(by), How::Deleted) => format!("deleted by {by}"),
      (Some(by), How::New | How::Changed) => format!("by {by}"),
      (None, How::Deleted) => "deleted, not applied yet".to_owned(),
      (None, How::New | How::Changed) => "not applied yet".to_owned(),
    };
    let behind: Vec<String> = moved.into_iter().chain([did]).collect();
    let behind = behind.join(", ");
    let taken = name.chars().count() + behind.chars().count() + 4;
    let short = words::short_path(folder, LETTERS.saturating_sub(taken).max(LEAST_OF_A_FOLDER));
    let detail = in_one_line(&match short.is_empty() {
      true => behind,
      false => format!("{short}, {behind}"),
    });
    Says {
      symbol: words::file_symbol(&self.path),
      name: in_one_line(name),
      is_code: false,
      detail: match detail.chars().any(|char| char.is_alphabetic() && !char.is_ascii()) {
        // The first letter turns all that follows: with a folder from right to left "by Claude Code" would stand first.
        true => format!("{LEFT_TO_RIGHT}{detail}"),
        false => detail,
      },
      tip: (short != folder).then(|| in_one_line(&self.path)),
      lines: self.lines.filter(|lines| lines.added + lines.removed > 0),
      runs: None,
    }
  }
}

fn moved(from: &str, name: &str, folder: &str) -> String {
  let (before, was_in) = words::split_path(from);
  if was_in == folder {
    format!("was {before}")
  } else if before == name && !was_in.is_empty() {
    format!("was in {}", words::short_path(was_in, LEAST_OF_A_FOLDER))
  } else {
    format!("was {}", words::short_path(from, LEAST_OF_A_FOLDER))
  }
}

impl Item for Helper {
  type Key = u32;

  fn key(&self) -> u32 {
    self.number
  }

  fn says(&self, room: Room) -> Says {
    let detail = match room {
      Room::Pane => format!("{}, for {}", self.agent, self.works_for),
      Room::Card => self.agent.to_string(),
    };
    Says {
      symbol: words::agent_symbol(&self.agent),
      name: in_one_line(&self.name),
      is_code: false,
      detail: in_one_line(&detail),
      tip: None,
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

  fn key(&self) -> u32 {
    self.id
  }

  fn says(&self, room: Room) -> Says {
    let detail = match room {
      Room::Pane => in_one_line(&self.agent),
      Room::Card => String::new(),
    };
    Says {
      symbol: "square-terminal",
      name: in_one_line(&self.command),
      is_code: true,
      detail,
      tip: None,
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

pub fn in_one_line(text: &str) -> String {
  let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
  let line = lines.collect::<Vec<_>>().join(" ");
  match line.char_indices().nth(MOST_OF_A_NAME) {
    Some((end, _)) => format!("{}…", written_out(&line[..end])),
    None => written_out(&line).into_owned(),
  }
}
