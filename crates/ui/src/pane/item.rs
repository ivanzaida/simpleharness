use std::fmt::Display;
use std::sync::Arc;

use simpleharness_link::changes::{How, Lines};
use simpleharness_link::visible::{name_written_out, written_out};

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
  /// Without it that is the name.
  pub(super) read_as: Option<Arc<str>>,
  pub(super) name: String,
  pub(super) is_code: bool,
  pub(super) detail: String,
  /// Only of what is shortened or joined in `name` or `detail` already: a text that only the row cuts has a tip by itself.
  pub(super) whole: Option<String>,
  pub(super) is_whole_code: bool,
  /// With it `whole` is there as well.
  pub(super) said: Option<Arc<str>>,
  pub(super) lines: Option<Lines>,
  pub(super) runs: Option<Runs>,
  pub(super) goes_on_with: Option<Arc<str>>,
}

pub(super) struct Runs {
  pub spins: bool,
  pub note: Note,
  pub button: Option<Button>,
  pub awaits_answer: bool,
}

pub(super) enum Note {
  Nothing,
  Quiet(Arc<str>),
  Trouble(Arc<str>),
  /// In milliseconds since 1970. In seconds up to the first minute, for what goes on for hours would else change each second.
  Since(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Button {
  Stop,
  GoOn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
  pub path: Arc<str>,
  pub instead_of_folder: Option<Arc<str>>,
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
  /// The branch of its own worktree, and empty until that is known.
  pub worktree: Option<Arc<str>>,
  pub stands: Stands,
  pub lines: Option<Lines>,
  pub goes_on: GoesOn,
  pub awaits_answer: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
  WaitsForYou,
  /// `None` if the agent has not said it.
  AtLimit {
    until: Option<Arc<str>>,
  },
  WasAtLimit,
  /// In milliseconds since 1970.
  Works {
    since: u64,
  },
  /// It still worked when its computer was last reached.
  LastSeen {
    after: u64,
  },
  MakesWorktree,
  WaitsFor(Arc<str>),
  WaitsForPlace,
  Failed,
  BrokeOff,
  Done {
    after: Option<u64>,
  },
  StoppedByYou,
  StoppedBy(Arc<str>),
  StoppedWithTheTurn,
}

impl Stands {
  pub fn is_over(&self) -> bool {
    !matches!(
      self,
      Self::WaitsForYou
        | Self::Works { .. }
        | Self::LastSeen { .. }
        | Self::MakesWorktree
        | Self::WaitsFor(_)
        | Self::WaitsForPlace
    )
  }

  fn says(&self, room: Room, words: &Words) -> Note {
    let quiet = |key| Note::Quiet(words.t(key));
    let trouble = |key| Note::Trouble(words.t(key));
    match (self, room) {
      (Self::WaitsForYou, _) => trouble("pane.helper.waits_for_you"),
      (Self::AtLimit { until: Some(until) }, Room::Pane) => {
        Note::Trouble(words.t_args("pane.helper.at_limit_until", [("until", until)]))
      }
      (Self::AtLimit { .. }, _) => trouble("pane.helper.at_limit"),
      (Self::WasAtLimit, _) => quiet("pane.helper.was_at_limit"),
      (Self::Works { since }, _) => Note::Since(*since),
      (Self::LastSeen { after }, _) => Note::Quiet(words.took(*after)),
      (Self::MakesWorktree, _) => quiet("pane.helper.makes_worktree"),
      (Self::WaitsFor(agent), _) => Note::Quiet(words.t_args("pane.helper.waits_for", [("agent", written_out(agent))])),
      (Self::WaitsForPlace, Room::Pane) => quiet("pane.helper.waits_for_place"),
      (Self::WaitsForPlace, Room::Card) => quiet("pane.helper.starts_later"),
      (Self::Failed, _) => trouble("pane.helper.failed"),
      (Self::BrokeOff, _) => quiet("pane.helper.broke_off"),
      (Self::Done { after: Some(after) }, Room::Card) => Note::Quiet(words.took(*after)),
      (Self::Done { .. }, _) => quiet("pane.helper.done"),
      (Self::StoppedByYou, _) => quiet("pane.helper.stopped_by_you"),
      (Self::StoppedBy(agent), Room::Pane) => {
        Note::Quiet(words.t_args("pane.helper.stopped_by", [("agent", written_out(agent))]))
      }
      (Self::StoppedWithTheTurn, Room::Pane) => quiet("pane.helper.stopped_with_the_turn"),
      (Self::StoppedBy(_) | Self::StoppedWithTheTurn, Room::Card) => quiet("pane.helper.stopped"),
    }
  }

  fn read_out(&self, words: &Words) -> Arc<str> {
    match self.says(Room::Pane, words) {
      _ if matches!(self, Self::LastSeen { .. }) => words.t("pane.helper.works"),
      Note::Quiet(says) | Note::Trouble(says) => says,
      Note::Since(_) | Note::Nothing => words.t("pane.helper.works"),
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoesOn {
  No,
  AsBefore,
  WithAccount(Arc<str>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
  pub id: u32,
  pub command: Arc<str>,
  pub agent: Arc<str>,
  /// It can be wrong, so it is never shown without the command.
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
    let did = match (&self.applied_by, self.how) {
      (Some(by), How::Deleted) => words.t_args("pane.file.deleted_by", [("agent", by)]),
      (Some(by), How::New | How::Changed) => words.t_args("pane.file.applied_by", [("agent", by)]),
      (None, How::Deleted) => words.t("pane.file.deleted"),
      (None, How::New | How::Changed) => words.t("pane.file.not_applied"),
    };
    self.describe(words, Some(did))
  }
}

/// If nobody is named, somebody outside of the chat has changed or deleted it. It is not waiting to be applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnDisk(pub File);

impl Item for OnDisk {
  type Key = Arc<str>;

  fn key(&self) -> Arc<str> {
    self.0.key()
  }

  fn says(&self, room: Room, words: &Words) -> Says {
    let Self(file) = self;
    match file.applied_by {
      Some(_) => file.says(room, words),
      None => file.describe(words, (file.how == How::Deleted).then(|| words.t("pane.file.gone"))),
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotApplied(pub File);

impl Item for NotApplied {
  type Key = Arc<str>;

  fn key(&self) -> Arc<str> {
    self.0.key()
  }

  fn says(&self, _: Room, words: &Words) -> Says {
    self.0.describe(words, Some(words.t("pane.file.stays_as_it_was")))
  }
}

impl File {
  pub fn without_status(&self, words: &Words) -> Says {
    self.describe(words, None)
  }

  fn describe(&self, words: &Words, did: Option<Arc<str>>) -> Says {
    let (name, folder) = words::split_path(&self.path);
    let moved = |most| self.from.as_deref().map(|from| moved(words, from, name, folder, most));
    let (was, was_whole) = (moved(LEAST_OF_A_FOLDER), moved(usize::MAX));
    let is_whole = was == was_whole;
    let and = |before: &str, after: &str| words.t_args("pane.file.also", [("before", before), ("after", after)]);
    let behind = match (was, did) {
      (Some(was), Some(did)) => and(&was, &did),
      (was, did) => was.or(did).unwrap_or_default(),
    };
    let taken = name.chars().count() + behind.chars().count() + 4;
    let left = LETTERS_BESIDE_LINES.saturating_sub(taken);
    let folder = self.instead_of_folder.as_deref().unwrap_or(folder);
    let short = words::short_path(folder, left.max(LEAST_OF_A_FOLDER));
    let detail = match (short.is_empty(), behind.is_empty()) {
      (true, _) => behind,
      (_, true) => short.clone().into(),
      _ => and(&short, &behind),
    };
    Says {
      symbol: words::file_symbol(&self.path),
      read_as: None,
      name: in_one_line(name),
      is_code: false,
      detail: from_the_left(in_one_line(&detail)),
      whole: (short != folder || !is_whole).then(|| {
        let lines = [self.path.clone()].into_iter().chain(was_whole);
        lines.map(|line| in_one_line(&line)).collect::<Vec<_>>().join("\n")
      }),
      is_whole_code: false,
      said: None,
      lines: self.lines.filter(|lines| lines.added + lines.removed > 0),
      runs: None,
      goes_on_with: None,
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
    let (name, whole) = named(&self.name);
    let works = matches!(self.stands, Stands::Works { .. });
    let lines = self.lines.filter(|lines| lines.added + lines.removed > 0);
    let lines = lines.filter(|_| room == Room::Pane || works);
    let agent = in_one_line(&self.agent);
    let worktree = self.worktree.as_deref().filter(|_| room == Room::Card);
    let worktree = worktree.map(|branch| match branch.is_empty() || is_called_like(&self.name, branch) {
      true => words.t("details.worktree").to_string(),
      false => name_in_one_line(branch),
    });
    let state = self.stands.read_out(words);
    let read_as = [("helper", &*name), ("agent", &*agent), ("state", &*state)];
    let read_as = match &worktree {
      Some(worktree) => {
        let read_as = read_as.into_iter().chain([("worktree", &**worktree)]);
        words.t_args("pane.helper.read_as_in_worktree", read_as)
      }
      None => words.t_args("pane.helper.read_as", read_as),
    };
    Says {
      symbol: words::agent_symbol(&self.agent),
      read_as: Some(read_as),
      name,
      is_code: false,
      detail: from_the_left(worktree.unwrap_or(agent)),
      whole,
      is_whole_code: false,
      said: None,
      runs: Some(Runs {
        // In a card its lines say that it works, and there is no room for both.
        spins: works && (room == Room::Pane || lines.is_none()) || self.stands == Stands::MakesWorktree,
        note: self.stands.says(room, words),
        button: match (room, &self.goes_on) {
          (Room::Card, _) => None,
          (Room::Pane, _) if !self.stands.is_over() => Some(Button::Stop),
          (Room::Pane, GoesOn::No) => None,
          (Room::Pane, GoesOn::AsBefore | GoesOn::WithAccount(_)) => Some(Button::GoOn),
        },
        awaits_answer: self.awaits_answer,
      }),
      goes_on_with: match &self.goes_on {
        GoesOn::WithAccount(account) => Some(account.clone()),
        GoesOn::No | GoesOn::AsBefore => None,
      },
      lines,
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
    let (command, whole) = named(&self.command);
    let said = self.says.as_ref().map(|says| said(words, &self.agent, says));
    let runs = matches!(self.state, State::Running { .. });
    let quiet = |key| Note::Quiet(words.t(key));
    let note = match self.state {
      State::Running { .. } if self.has_left_programs => quiet("pane.programs_still_run"),
      State::Running { since } => Note::Since(since),
      State::LastSeen { since, at } => Note::Quiet(words.took(at.saturating_sub(since))),
      State::Failed { .. } => Note::Trouble(words.t("pane.failed")),
      State::Stopped { .. } => quiet("pane.stopped"),
      State::Done { after: Some(after) } => Note::Quiet(words.took(after)),
      State::Done { after: None } => Note::Nothing,
    };
    Says {
      symbol: "square-terminal",
      read_as: None,
      is_code: self.says.is_none(),
      detail,
      whole: whole.or_else(|| said.is_some().then(|| command.clone())),
      is_whole_code: true,
      name: self.says.as_deref().map_or(command, in_one_line),
      said,
      lines: None,
      runs: Some(Runs {
        spins: runs,
        note,
        button: (runs && room == Room::Pane).then_some(Button::Stop),
        awaits_answer: self.is_stopping,
      }),
      goes_on_with: None,
    }
  }
}

/// A branch has only small letters, digits and hyphens, so that of “error texts” is `error-texts`.
fn is_called_like(helper: &str, branch: &str) -> bool {
  let words = |name: &str| {
    let name = name.to_lowercase();
    let words = name.split(|letter: char| !letter.is_alphanumeric());
    words
      .filter(|word| !word.is_empty())
      .map(str::to_owned)
      .collect::<Vec<_>>()
  };
  words(helper) == words(branch)
}

fn named(text: &str) -> (String, Option<String>) {
  let (line, whole) = (joined(text), words::in_lines(text));
  let is_there_whole = line.chars().count() <= MOST_IN_A_TIP && !whole.contains('\n');
  (begin(&line, MOST_IN_A_TIP), (!is_there_whole).then_some(whole))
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

/// Two names that differ only in what one cannot see must not look the same, so nothing of it is left out.
pub(crate) fn name_in_one_line(name: &str) -> String {
  let end = name.char_indices().nth(MOST_IN_A_TIP).map(|(end, _)| end);
  let name = &name[..end.unwrap_or(name.len())];
  let without_first = name.trim_start_matches(' ');
  let within = without_first.trim_end_matches(' ');
  let spaces = |many: usize| r"\u{20}".repeat(many);
  let shown = name_written_out(within).replace('\n', r"\u{A}").replace('\t', r"\u{9}");
  let (before, behind) = (name.len() - without_first.len(), without_first.len() - within.len());
  let cut = if end.is_some() { "…" } else { "" };
  format!("{}{shown}{}{cut}", spaces(before), spaces(behind))
}

/// The first letter turns a line: behind a name from right to left "by Claude Code" would stand first.
pub fn from_the_left(line: String) -> String {
  match line.chars().any(|char| char.is_alphabetic() && !char.is_ascii()) {
    true => format!("{LEFT_TO_RIGHT}{line}"),
    false => line,
  }
}
