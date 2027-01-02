use serde::{Deserialize, Serialize};

use crate::question::Who;
use crate::told::Told;

pub const KEPT_LINES: usize = 10_000;

/// Never given twice by a runner. A new shell has another one, and a shell that goes to the background and comes back keeps its
/// own.
pub type TerminalId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
  pub columns: u16,
  pub rows: u16,
}

impl Size {
  /// More than any screen has. Each of the [`KEPT_LINES`] takes memory for every column.
  pub const MOST: Self = Self {
    columns: 1000,
    rows: 500,
  };

  pub fn within_a_screen(self) -> Self {
    Self {
      columns: self.columns.clamp(1, Self::MOST.columns),
      rows: self.rows.clamp(1, Self::MOST.rows),
    }
  }
}

/// With the number of a terminal that the chat no longer has, the answer is [`Answer::Gone`] and nothing happens: so a key never
/// reaches a shell that has come since.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wish {
  /// Gives the one that the chat has, in this size. If there is none, or its shell has ended or was never started, a new one begins.
  Open(Size),
  /// Answered with [`Answer::View`] once there is something that is newer than `seen`. What came between is left out. The next one of
  /// the same window has the one before answered at once.
  Look(Look),
  /// If several windows show it, the last one that has said this counts.
  Resize {
    terminal: TerminalId,
    size: Size,
  },
  /// It reaches the shell in the order in which it is asked.
  Type {
    terminal: TerminalId,
    input: Input,
  },
  /// From the answer on no agent types, also not with a yes that it has already.
  TakeOver(TerminalId),
  GiveBack(TerminalId),
  /// Answered with [`Answer::Runs`]. What is told by itself can be older than that.
  SayWhatRuns(TerminalId),
  /// Answered once nothing of it is left.
  Close {
    terminal: TerminalId,
    /// The person was asked and wants it. Without that the answer is [`Answer::StillRuns`] and nothing ends, unless it is sure that
    /// nothing runs.
    even_if_it_runs: bool,
  },
  /// The shell and the screen go along. Also if it is [not known](Runs::Unknown) whether something runs. Answered with
  /// [`Answer::InBackground`].
  ToBackground {
    terminal: TerminalId,
    /// Otherwise a new shell begins at once in the same folder and size.
    closes: bool,
  },
  /// Of a task that [came from there](crate::task::Task::from_terminal). If something runs in the terminal by then, or that is not
  /// known, it becomes a task in turn. Answered as [`Wish::Open`], or with [`Answer::Gone`] if the task is over.
  BringBack {
    task: u32,
    size: Size,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
  pub terminal: TerminalId,
  /// By [`View::number`]. With `None` all rows come, and at once. So it has to be `None` whenever `top` changes.
  pub seen: Option<u64>,
  /// The [line](View::screen) in the first row. `None` follows the screen, and a line that is no longer kept is the first one
  /// that is.
  pub top: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Input {
  /// With the codes that the program expects by the [`Modes`] of the last view.
  Typed(String),
  /// As it was copied. The runner makes [`marked`] of it: only there it is known for sure whether the program asks for that at this
  /// moment.
  Pasted(String),
}

/// A pasted text as it goes to the shell. Nothing in it can end the mark or be a code: what follows would be taken for typed.
pub fn marked(pasted: &str, marks: bool) -> String {
  let lines = pasted.replace("\r\n", "\r").replace('\n', "\r");
  let text = lines.replace(|letter: char| letter.is_control() && !matches!(letter, '\r' | '\t'), "");
  match marks {
    true => format!("\x1b[200~{text}\x1b[201~"),
    false => text,
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
  Done,
  Opened(Box<Terminal>),
  View(Box<View>),
  /// The task that it has become. `None` if it is sure that nothing runs in it any more: then all stays as it is, and it was not
  /// closed.
  InBackground {
    task: Option<u32>,
    /// Of this task. A runner of an older version does not say it.
    #[serde(default)]
    begun: Option<u64>,
    /// The one in its place, unless it was to close.
    begins: Option<Box<Terminal>>,
  },
  StillRuns(Runs),
  Runs(Runs),
  Gone,
}

/// Comes to every window when something of it has changed, and once for each chat that has one after
/// [`Ask::Follow`](crate::messages::Ask::Follow).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
  /// It comes before all others.
  Possible(bool),
  Terminal(Box<Terminal>),
  Closed(TerminalId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terminal {
  pub id: TerminalId,
  pub folder: String,
  pub shell: Shell,
  pub types: Types,
}

impl Terminal {
  pub fn running(&self) -> u32 {
    match &self.shell {
      Shell::Works(Runs::Programs(running)) => running.programs,
      Shell::Works(Runs::Unknown) => 1,
      _ => 0,
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shell {
  Works(Runs),
  /// `None` if nobody knows the code. Its screen can still be read.
  Ended(Option<i32>),
  FolderGone,
  NotStarted(Told),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Runs {
  Nothing,
  Programs(Running),
  /// The system did not say. It counts as if something ran: nothing is closed without a question, and no task is over by it.
  Unknown,
}

/// A program that another one here has started counts only once that one has ended. So a server stays when its launcher goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Running {
  /// Of the one that began first among those that count.
  pub command: String,
  pub programs: u32,
  /// When the one with this command began.
  /// In milliseconds since 1970.
  pub since: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Types {
  #[default]
  All,
  /// The person can as well.
  Agent(Who),
  /// Since [`Wish::TakeOver`].
  OnlyThePerson,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
  /// Higher than that of every earlier view of this terminal.
  pub number: u64,
  pub size: Size,
  /// Lines are counted from the first one that the shell has printed. In another width they are wrapped anew and get other numbers.
  pub first_kept: u64,
  /// The line in the first row of the screen itself. One who has not scrolled sees from here on.
  pub screen: u64,
  pub top: u64,
  /// Those that differ from the view that was seen, each with its place in this one.
  pub rows: Vec<(u16, Row)>,
  /// `None` if the program hides it, and if it is not within this view.
  pub cursor: Option<Cursor>,
  /// Empty if no program has set one.
  pub title: String,
  pub modes: Modes,
}

/// What is empty at its end is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
  pub pieces: Vec<Piece>,
  /// The next one goes on with the same line, which was too long.
  #[serde(default, skip_serializing_if = "is_default")]
  pub wraps: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
  pub letters: Letters,
  #[serde(default, skip_serializing_if = "is_default")]
  pub ink: Ink,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Letters {
  /// Each `char` has one cell.
  Each(String),
  /// One letter that has two cells, or is made of several `char`, such as an emoji with its colour.
  One { text: String, cells: u8 },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ink {
  /// `None` is the ordinary colour of the theme for letters, and below for what is behind them.
  #[serde(skip_serializing_if = "is_default")]
  pub letters: Option<Colour>,
  #[serde(skip_serializing_if = "is_default")]
  pub behind: Option<Colour>,
  #[serde(skip_serializing_if = "is_default")]
  pub bold: bool,
  #[serde(skip_serializing_if = "is_default")]
  pub dim: bool,
  #[serde(skip_serializing_if = "is_default")]
  pub italic: bool,
  #[serde(skip_serializing_if = "is_default")]
  pub underlined: bool,
  #[serde(skip_serializing_if = "is_default")]
  pub struck: bool,
  /// The two colours change places. Only the window can do that, for it alone knows those of the theme.
  #[serde(skip_serializing_if = "is_default")]
  pub reversed: bool,
  /// Has its place and is not seen, such as a password that a program writes so.
  #[serde(skip_serializing_if = "is_default")]
  pub hidden: bool,
  /// As the program has given it, so it can be anything.
  #[serde(skip_serializing_if = "is_default")]
  pub link: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Colour {
  /// What the first 16 look like is for the theme. The others are the same everywhere.
  Number(u8),
  Own(u8, u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
  /// In this view.
  pub row: u16,
  pub column: u16,
  pub shape: Shape,
  pub blinks: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
  Block,
  Line,
  Bar,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Modes {
  /// The arrows, Home and End are `ESC O A` and the like instead of `ESC [ A`.
  pub arrows_of_program: bool,
  pub keypad_of_program: bool,
  /// It has the second screen, as `vim` and `less` do. That one has no lines above it.
  pub fills_screen: bool,
  /// There the wheel is the arrows up and down, unless `mouse` is asked for.
  pub wheel_is_arrows: bool,
  pub mouse: Mouse,
}

/// Only for a program that takes the codes of SGR, `ESC [ < 0 ; 1 ; 1 M`. For any other it is `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mouse {
  #[default]
  None,
  Presses,
  Drags,
  Moves,
}

fn is_default<T: Default + PartialEq>(what: &T) -> bool {
  *what == T::default()
}
