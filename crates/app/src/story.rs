//! A chat as a person reads it. The runner tells what happens entry by entry; here it becomes lines with their words, their
//! states and their numbers. It is plain data, and nothing in it knows how it looks.

mod asked;
mod context;
mod helpers;
mod lines;
mod plan;
mod steps;

use std::fmt;
use std::sync::Arc;

use serde_json::Value;
use simpleharness_link::changes::Lines;
use simpleharness_link::chat::{Begun, Next, Picture, Question};
use simpleharness_link::question::Who;
use simpleharness_link::task::Task;
use simpleharness_link::turn::{Ended, ToolAnswer};

use crate::place::Pane;

/// What the runner has told of one chat, and what became of it.
#[derive(Default)]
pub struct Story(lines::SoFar);

impl Story {
  /// Takes what comes next.
  pub fn take(&mut self, next: Next) {
    self.0.take(next);
  }

  /// The commands of the chat, all of them, which come by a way of their own. Each names its call.
  pub fn tasks(&mut self, tasks: &[Task]) {
    self.0.tasks(tasks);
  }

  /// The number of the last entry it has. What the runner is asked for next comes after that.
  pub fn last(&self) -> u64 {
    self.0.last()
  }

  /// All of it as it is now. What is as it was before is the same `Arc`, so it is cheap to ask for, and to compare.
  pub fn told(&self) -> Told {
    self.0.told()
  }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
  /// From the first to the last.
  pub lines: Arc<[Arc<Line>]>,
  /// The questions that wait for the person, the oldest first.
  pub asked: Arc<[Arc<Asked>]>,
  /// In the order in which they began.
  pub helpers: Arc<[Arc<Helper>]>,
  /// How full the conversation of each agent is, the last one that worked first.
  pub context: Arc<[Context]>,
  /// Who works on the last turn, or did.
  pub answers: Option<Arc<Begun>>,
}

/// The name of a line. It stays for as long as the line is there, and is the same when the chat is read once more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
  /// The line that begins with the entry of this number. For a text that is the number of its first byte.
  Entry(u64),
  /// Several steps in one line, by the number of the first of them, which has a line of its own in there.
  Several(u64),
}

/// As it stands in the ids of elements: `12`, and `12-more` for several.
impl fmt::Display for Key {
  fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Entry(number) => write!(out, "{number}"),
      Self::Several(number) => write!(out, "{number}-more"),
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
  pub key: Key,
  pub says: Says,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Says {
  /// What the person has said.
  You {
    text: String,
    pictures: Arc<[Picture]>,
  },
  /// Who answers from here on, and with which model.
  Agent(Begun),
  /// What a helper was told. Only among its own lines.
  Task(String),
  /// What the agent says, in Markdown.
  Text(String),
  /// What it does. Several steps that only read are one that has them in it.
  Step(Step),
  Plan(Plan),
  Answers(Answers),
  Unanswered(Unanswered),
  End(End),
}

/// Something that an agent does with a tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
  pub state: State,
  /// What it stands for, first in its line: `Ran`, `Running`, `Edited`, `Delegated`.
  pub did: String,
  /// What it is about, one after another.
  pub about: Vec<Word>,
  /// What it has changed in files.
  pub lines: Option<Lines>,
  /// How it went, in short: `3 passed`, `1 failed`, `exit code 2`.
  pub result: Option<String>,
  pub opens: Opens,
}

/// A part of the line of a step. All of it is written out, so it looks like what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Word {
  Plain(String),
  /// A command, the name of a tool.
  Code(String),
  /// Something that opens by itself, such as the file of an edit: its name, and what it opens.
  Link {
    name: String,
    opens: Pane,
  },
}

/// What a step is at. A time is in milliseconds, and missing where it says nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
  Running {
    /// Since 1970.
    since: u64,
  },
  Done {
    after: Option<u64>,
  },
  Failed {
    after: Option<u64>,
  },
  /// It was over before it was done, because the turn was.
  Stopped {
    after: Option<u64>,
  },
}

/// What a press on the line of a step shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
  Nothing,
  /// Below the line: what a command prints, by its number among the tasks of the chat.
  Output {
    task: u32,
    /// What the agent got of it, for when the runner has the output no longer.
    answer: Option<Arc<ToolAnswer>>,
  },
  /// Below the line: pictures that were read. Such a step is open from the start.
  Pictures(Arc<[Picture]>),
  /// Below the line: what a tool was sent and what came back.
  Sent(Sent),
  /// Below the line: the steps in it, each a line with a [`Says::Step`].
  Steps(Arc<[Arc<Line>]>),
  /// Beside the chat.
  Pane(Pane),
  Written(Arc<str>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
  pub sent: Arc<Value>,
  /// Nothing while it is awaited.
  pub back: Option<Arc<ToolAnswer>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
  pub steps: Arc<[PlanStep]>,
  /// Whether its turn still goes on.
  pub works: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanStep {
  pub words: String,
  pub state: PlanState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanState {
  Done,
  AtWork,
  ToCome,
  /// The turn was over while the agent was at this one.
  StoppedHere,
}

/// What an agent has asked with one call, and what the person said to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answers {
  pub answers: Arc<[Answer]>,
  /// The person has closed them all without an answer.
  pub dropped: bool,
  /// Whether its turn still goes on.
  pub works: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
  pub question: String,
  /// What was chosen and written, as one text. Nothing if this one was left out.
  pub said: Option<String>,
}

/// The model has not answered and is asked again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unanswered {
  /// Which attempt comes next, and of how many if the agent says so.
  pub attempt: u32,
  pub of: Option<u32>,
  /// When, in milliseconds since 1970. It can be over already.
  pub at: u64,
}

/// A turn that broke off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
  /// Never [`Ended::Done`].
  pub how: Ended,
  /// Who worked on it.
  pub by: Begun,
  /// Whether it is the last turn of the chat, which alone can be tried again.
  pub is_last: bool,
}

/// A question that waits for the person.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
  /// By which it is answered.
  pub number: u64,
  pub who: Who,
  pub question: Question,
}

/// Someone who works for the agent of the chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Helper {
  pub number: u32,
  /// What the person knows it by: `tests`.
  pub name: String,
  pub by: Begun,
  /// The name of the agent that it works for.
  pub works_for: String,
  pub state: State,
  /// What it has changed in files, all together.
  pub changed: Option<Lines>,
  /// What it was told, what it did and what it answered.
  pub lines: Arc<[Arc<Line>]>,
}

/// How full the conversation of an agent is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
  pub by: Begun,
  /// In tokens, like the next one.
  pub holds: u64,
  /// How much fits, if the agent has said so itself. Else the list of the account's models may know it.
  pub fits: Option<u64>,
}
