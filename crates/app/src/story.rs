mod asked;
mod context;
mod helpers;
mod lines;
mod plan;
pub(crate) mod steps;
mod woken;
pub mod words;

use std::fmt;
use std::sync::Arc;

use simpleharness_link::changes::Lines;
use simpleharness_link::chat::{Begun, ChatId, Next, Picture, Question};
use simpleharness_link::commands::Command;
use simpleharness_link::helper::Stopper;
use simpleharness_link::later::{Every, PlannedBy};
use simpleharness_link::mail::{Mail, NotRead, OfFile, SuggestedChat};
use simpleharness_link::memory::Memory;
use simpleharness_link::question::Who;
use simpleharness_link::task::Task;
use simpleharness_link::told;
use simpleharness_link::turn::{Ended, Failure, ToolAnswer};
use simpleharness_link::woken::Held;
use simpleharness_link::worktree::WorktreeId;
use simpleharness_ui::explained::Explained;
use simpleharness_ui::plan::PlanStep;
use simpleharness_ui::question::Answer;
use simpleharness_ui::sent::Sent;
use simpleharness_ui::step::State;
use simpleharness_ui::under_message::Sum;
use simpleharness_ui::waiting::Holds;
use simpleharness_ui::words::ByClock;

use crate::place::Pane;
use crate::side::tasks::shown::Which;

#[derive(Default)]
pub struct Story(lines::SoFar);

impl Story {
  pub(crate) fn sending(&mut self, since: Option<u64>) {
    self.0.sending(since);
  }

  pub fn take(&mut self, next: Next) {
    self.0.take(next);
  }

  pub fn tasks(&mut self, tasks: &[Task]) {
    self.0.tasks(tasks);
  }

  pub fn is_not_read_there(&mut self, all: Vec<NotRead>) -> bool {
    self.0.is_not_read_there(all)
  }

  /// A runner that is lost tells of no end. What still went on then has broken off at that time, until there is `None`.
  pub fn breaks_off(&mut self, at: Option<u64>) {
    self.0.breaks_off(at);
  }

  /// What went on may still do so, but nobody here hears of it: it is shown as it was at that time.
  pub fn is_out_of_reach(&mut self, at: u64) {
    self.0.is_out_of_reach(at);
  }

  pub fn last(&self) -> u64 {
    self.0.last()
  }

  /// What has not changed is the same `Arc` as before, so that only what is new renders.
  pub fn told(&self) -> Told {
    self.0.told()
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lost {
  BrokeOff { at: u64 },
  OutOfReach { at: u64 },
}

impl Lost {
  fn last_seen(self, state: State) -> State {
    match (self, state) {
      (Self::OutOfReach { at }, State::Running { since }) => State::LastSeen { since, at },
      (_, state) => state,
    }
  }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
  pub work: Option<Arc<AtWork>>,
  pub thinking: Option<Thinking>,
  pub held: Option<Holds>,
  pub lines: Arc<[Arc<Line>]>,
  pub asked: Arc<[Arc<Asked>]>,
  pub decided: Option<Arc<Decided>>,
  pub turn: Option<Turn>,
  pub helpers: Arc<[Arc<Helper>]>,
  /// The agent that worked last comes first.
  pub context: Arc<[Context]>,
  pub answers: Option<Arc<Begun>>,
  pub mail: Arc<[Arc<Queued>]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queued {
  /// As in [`Untold`].
  pub number: u64,
  pub mail: Mail,
}

pub fn last_turn_is_over(lines: &[Arc<Line>]) -> bool {
  let mut turns = lines.iter().rev().filter_map(|line| match &line.says {
    Says::Agent { ended, .. } => Some(ended.is_some()),
    _ => None,
  });
  turns.next().unwrap_or(true)
}

pub fn thought_in(line: &Line, first: u64) -> Option<&Thinking> {
  match &line.says {
    Says::Thought(thought) => Some(thought).filter(|thought| thought.first == first),
    Says::Step(Step {
      opens: Opens::Steps(inside),
      ..
    }) => inside.iter().find_map(|line| thought_in(line, first)),
    _ => None,
  }
}

pub fn line_of_thought(lines: &[Arc<Line>], first: u64) -> Option<&Arc<Line>> {
  lines.iter().find_map(|line| match &line.says {
    Says::Thought(thought) => (thought.first == first).then_some(line),
    Says::Step(Step {
      opens: Opens::Steps(inside),
      ..
    }) => line_of_thought(inside, first),
    _ => None,
  })
}

/// It is the same when the chat is read once more: what the person has opened is found again by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
  /// The number of the entry that the line begins with. For a text it is that of its first byte.
  Entry(u64),
  /// The number of the step that was over first, which is in there as an `Entry` of its own.
  Several(u64),
  Repeated(u64),
  GoesOnAfter(u64),
  Run(u64),
  /// By the number that it has as long as no agent has been told.
  Untold(u64),
  Unread(u64),
  Thought(u64, usize),
  AtWork,
}

impl Line {
  /// Steps that are put together, and a single one that can become that, keep it when another one joins them.
  pub fn row(&self) -> Key {
    match (self.key, &self.says) {
      (Key::Entry(number), Says::Step(_)) => Key::Several(number),
      (key, _) => key,
    }
  }
}

impl fmt::Display for Key {
  fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Entry(number) => write!(out, "{number}"),
      Self::Repeated(number) => write!(out, "{number}-times"),
      Self::Several(number) => write!(out, "{number}-more"),
      Self::GoesOnAfter(number) => write!(out, "{number}-goes-on"),
      Self::Run(number) => write!(out, "{number}-run"),
      Self::Untold(number) => write!(out, "{number}-untold"),
      Self::Unread(number) => write!(out, "{number}-unread"),
      Self::Thought(number, part) => write!(out, "{number}-words-{part}"),
      Self::AtWork => write!(out, "at-work"),
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
  pub key: Key,
  pub says: Says,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thinking {
  pub turn: u64,
  pub first: u64,
  pub since: u64,
  pub words: Arc<str>,
  pub end: Option<(u64, ThoughtEnd)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtWork {
  /// 0 as long as it is only sent.
  pub turn: u64,
  pub behind: u64,
  /// `None` as long as it is only sent.
  pub agent: Option<Arc<str>>,
  pub does: Does,
  pub since: u64,
  /// When the last of a text came, to half a second.
  pub wrote: u64,
  pub made: Made,
  /// These alone are told of while there are any. The one that runs longest comes first.
  pub running: Arc<[Arc<Line>]>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Made {
  pub steps: usize,
  pub since: u64,
  pub lines: Arc<[Arc<Line>]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
  Thinks,
  Writes,
  Waits,
  Unanswered(Unanswered),
  SumsUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThoughtEnd {
  Done,
  Stopped,
  Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Says {
  You {
    text: String,
    pictures: Arc<[Picture]>,
    /// In milliseconds since 1970, like `ended`.
    at: u64,
    is_meanwhile: bool,
    was_planned: bool,
    command: Option<Command>,
    device: Option<Arc<str>>,
  },
  OwnMessage(OwnMessage),
  Script(Arc<Run>),
  FromScript {
    script: simpleharness_link::scripts::Script,
    showed: Showed,
    is_named: bool,
  },
  Agent {
    by: Begun,
    /// `None` while its turn goes on, and also once the runner is gone, for its end is told later. Of a turn that a message
    /// has parted only the last part has it.
    ended: Option<u64>,
    /// Is there only with `ended`, and only if the turn has made a step.
    sum: Option<Sum>,
  },
  Task(String),
  Text(String),
  Thought(Thinking),
  Step(Step),
  Wrote(Wrote),
  Plan(Plan),
  Answers(Answers),
  ProposedPlan(ProposedPlan),
  Unanswered(Unanswered),
  SumsUp {
    since: u64,
  },
  SummedUp {
    agent: String,
  },
  Compacts(Compacts),
  End(End),
  Woken(Woken),
  GoesOnFrom {
    chat: ChatId,
    title: String,
  },
  Written(Arc<[Arc<str>]>),
  NewChat {
    question: u64,
    suggested: SuggestedChat,
  },
  GoesOn {
    question: u64,
    with: ChatId,
    title: String,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Showed {
  Text(String),
  File(String),
  Markdown(Arc<str>),
  Pictures(Arc<[Picture]>),
  Notice { title: String, text: String },
  Sent(String),
  Reason(told::Told),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
  pub script: simpleharness_link::scripts::Script,
  pub text: String,
  pub began: Option<u64>,
  pub end: Option<(u64, simpleharness_link::scripts::ScriptEnded)>,
  pub steps: Arc<[Arc<Line>]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnMessage {
  pub text: Arc<str>,
  pub by: PlannedBy,
  pub at_in_ms: u64,
  pub is_meanwhile: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
  pub state: State,
  pub did: Did,
  pub lines: Option<Lines>,
  pub result: Vec<Outcome>,
  /// Of steps that are put together those of all of them, in their order.
  pub pictures: Arc<[Brought]>,
  pub opens: Opens,
  pub is_joined: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brought {
  pub picture: Picture,
  pub from: Option<Arc<str>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Did {
  pub key: &'static str,
  pub key_of_helper: &'static str,
  pub places: Vec<(&'static str, Word)>,
  pub has_chat: bool,
}

/// Characters that hide something are written out in it already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Word {
  Plain(String),
  Code(String),
  Said(Explained),
  Link { name: String, opens: Pane },
  Chat { chat: ChatId, title: Option<String> },
  Task { number: String },
  Text { key: &'static str },
  Servers(Vec<String>),
  Counts(Vec<(&'static str, usize)>),
  Goes(Goes),
}

/// By the clock of the runner's computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goes {
  /// In milliseconds since 1970.
  pub planned_at: u64,
  pub first: ByClock,
  pub every: Option<Every>,
  pub clock: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
  AtSite(String),
  InPrograms(String),
  WithoutBrowser,
  NeedsBrowser,
  Offline,
  Unreachable,
  Denied,
  NotAllowed,
  DeniedProgram(String),
  DeniedInput,
  ForbiddenProgram(String),
  Failed,
  Stopped,
  BrokeOff,
  InBackground,
  GoesOnInBackground,
  LeavesRunning,
  InWorktree,
  OnlyReads,
  WaitsForPlace,
  HasQuestion,
  HeldByAnother,
  NotNow,
  Times(usize),
  StepsFailed(usize),
  Places(usize),
  PlacesOrMore(usize),
  TestsPassed(usize),
  TestsFailed(usize),
  Exit { code: i32 },
  GoalHolds,
  GoalHoldsNotYet,
  JudgedBy { model: String, tokens: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
  Nothing,
  Output {
    /// `None` if the runner does not know it any more.
    task: Option<Which>,
    /// For when the runner has the output no longer.
    answer: Option<Arc<ToolAnswer>>,
    command: Option<Arc<str>>,
  },
  NotKept {
    command: Option<Arc<str>>,
  },
  NotRun {
    command: Arc<str>,
  },
  Pictures(Arc<[Picture]>),
  Sent(Sent),
  Command {
    steps: Arc<[Arc<Line>]>,
    sent: Sent,
    pictures: Arc<[Picture]>,
  },
  Used {
    script: Arc<str>,
    /// `None` while it is awaited.
    back: Option<Arc<ToolAnswer>>,
    pictures: Arc<[Picture]>,
    asks: Option<InBrowser>,
    is_computer: bool,
  },
  Steps(Arc<[Arc<Line>]>),
  Pane(Pane),
  Written(Arc<str>),
  Reason(Arc<str>),
  Brief(Arc<str>),
}
impl Opens {
  pub fn is_below(&self) -> bool {
    !matches!(self, Self::Nothing | Self::Pane(_))
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrote {
  pub to: Word,
  pub text: Arc<str>,
  pub fate: Option<Fate>,
  pub waits: Option<Waits>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fate {
  NotReadYet,
  Denied,
  Stopped,
  BrokeOff,
  StoppedUnread,
  FailedUnread,
  StoppedUnanswered,
  WentOnAlone,
  NotDelivered { why: Unread, after_stop: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
  Said(Arc<str>),
  Told(told::Told),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waits {
  pub did: Did,
  pub state: State,
  pub opens: Option<Pane>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InBrowser {
  pub call: u64,
  pub words: Arc<str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
  pub headline: Option<String>,
  pub steps: Arc<[PlanStep]>,
  pub works: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answers {
  pub answers: Arc<[Answer]>,
  pub dropped: bool,
  pub works: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedPlan {
  pub title: String,
  pub plan: Arc<str>,
  pub became: Became,
  pub works: bool,
}

impl ProposedPlan {
  pub fn begins_open(&self) -> bool {
    self.works && self.became == Became::Approved
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Became {
  Approved,
  SentBack { different: String },
  Dropped,
  Withdrawn(Outcome),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unanswered {
  /// The one that comes next, not the one that has failed.
  pub attempt: u32,
  pub of: Option<u32>,
  /// In milliseconds since 1970. It can be over already.
  pub at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
  /// Never [`Ended::Done`].
  pub how: Ended,
  pub by: Begun,
  pub is_last: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compacts {
  pub by: Begun,
  pub keep: String,
  pub was_planned: bool,
  pub alone: bool,
  pub in_turn: bool,
  /// In milliseconds since 1970.
  pub since: u64,
  pub end: Option<CompactsEnd>,
  pub is_last: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompactsEnd {
  Memory {
    memory: Arc<Memory>,
    after: u64,
  },
  /// In a chat of an older version, whose agents have each summed it up for themselves.
  ForItself {
    after: u64,
  },
  Failed(Failure),
  Stopped,
  Interrupted,
  /// It still went on when its computer was last reached.
  LastSeen {
    at: u64,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Woken {
  pub by: Arc<[WokenBy]>,
  /// `None` also where whichever agent works is told, as of a file.
  pub waits_for: Option<Arc<str>>,
  pub untold: Option<Untold>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WokenBy {
  Task(OfTask),
  Helper(OfHelper),
  Mail(Mail),
  File(OfFile),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfHelper {
  pub helper: u32,
  /// One that has gone on has begun more than once.
  pub begun: u64,
  pub name: Arc<str>,
  pub agent: Arc<str>,
  pub how: HelperEnded,
  pub commits: usize,
  pub not_committed: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperEnded {
  Done { after: u64 },
  Failed(Failure),
  StoppedByYou,
  StoppedWithTheTurn,
  CutOff,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfTask {
  pub task: u32,
  /// Another runner counts its tasks from 1 again, so only both together say which one it is.
  pub begun: u64,
  pub command: Arc<str>,
  pub said: Option<Explained>,
  pub call: Arc<str>,
  pub helper: Option<u32>,
  pub happened: Happened,
  /// Not all of it: what its agent had read already is missing.
  pub printed: Arc<str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Happened {
  Ended {
    result: Vec<Outcome>,
    has_failed: bool,
    after: u64,
  },
  Printed {
    line: String,
    more: usize,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Untold {
  pub number: u64,
  pub by: Begun,
  pub held: Held,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
  pub number: u64,
  pub who: Who,
  pub question: Question,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
  pub number: u64,
  pub is_over: bool,
}

#[derive(Clone, Debug)]
pub struct Decided {
  pub asked: Arc<Asked>,
  pub edit: Edit,
}

impl PartialEq for Decided {
  fn eq(&self, other: &Self) -> bool {
    // Whole files are in it, and it is compared with each word that comes.
    self.edit == other.edit && (Arc::ptr_eq(&self.asked, &other.asked) || self.asked == other.asked)
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
  Allowed,
  Applied,
  NotApplied,
}

impl Asked {
  pub(crate) fn in_chat(&self) -> bool {
    !matches!(self.question, Question::InPage(_))
  }

  pub(crate) fn is_above_the_box(&self) -> bool {
    self.in_chat() && !matches!(self.question, Question::GoesOn(_) | Question::NewChat(_))
  }

  pub(crate) fn asks_to_go_on(&self) -> bool {
    matches!(self.question, Question::GoesOn(_))
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Helper {
  pub number: u32,
  pub name: String,
  pub by: Begun,
  pub works_for: String,
  /// In milliseconds since 1970. Another one each time that it goes on.
  pub begun: u64,
  pub is_at: HelperIsAt,
  pub worktree: Option<WorktreeId>,
  /// One of an older version cannot.
  pub can_go_on: bool,
  pub changed: Option<Lines>,
  pub lines: Arc<[Arc<Line>]>,
  pub work: Option<Arc<AtWork>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelperIsAt {
  Place,
  Worktree,
  Agent,
  Work {
    since: u64,
  },
  /// It still worked when its computer was last reached.
  LastSeen {
    after: u64,
  },
  End {
    how: Ended,
    by: Option<Stopper>,
    after: u64,
  },
}

impl Helper {
  pub fn is_over(&self) -> bool {
    matches!(self.is_at, HelperIsAt::End { .. })
  }

  pub fn works(&self) -> bool {
    !self.is_over()
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
  pub by: Begun,
  /// In tokens, like `fits`.
  pub holds: u64,
  /// `None` if the agent has not said it. The list of the account's models may know it then.
  pub fits: Option<u64>,
}
