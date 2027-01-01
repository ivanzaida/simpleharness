use serde::{Deserialize, Serialize};

use crate::approval::{Approval, Decision, Mode};
use crate::changes::Edited;
use crate::commands::{Command, Whose};
use crate::goal::{Checked, Goal};
use crate::later::{Planned, PlannedBy};
use crate::mail::{AskedToGoOn, SuggestedChat};
use crate::memory::Memory;
use crate::messages::Refusal;
use crate::question::{AskedInPage, Choice, Picked, PlanReply, ProposedPlan, Who};
use crate::scripts::{Allows, Script, ScriptAnswer, ScriptAsks, ScriptNews, ToRun};
use crate::server::Switches;
use crate::tools::OfProgram;
use crate::turn::{Ended, Failure, Helped, HelperNews, Image, Step};
use crate::woken::{Became, Untold};
use crate::worktree::Worktree;

/// The APIs have a limit for all pictures of a request together.
pub const MOST_PICTURES: usize = 20;
/// As Base64, with room for a text beside them, they are no longer than [`crate::wire::LONGEST_MESSAGE`].
pub const MOST_BYTES_OF_PICTURES: usize = 45_000_000;

/// The one of a deleted chat is not given to another.
pub type ChatId = u64;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
  pub id: ChatId,
  pub project: String,
  /// One line of 200 characters at most. Empty until somebody has said something in words and not only with a picture.
  pub title: String,
  /// In milliseconds since 1970, like the next one.
  pub begun: u64,
  /// Whoever follows the list is told of it only when a turn begins and when it ends.
  pub changed: u64,
  /// By the person, or when the chat began. 0 from an older runner.
  #[serde(default)]
  pub written: u64,
  pub put_away: bool,
  pub mode: Mode,
  pub now: Now,
  /// Called by the name that the person knows. `None` also from an older runner, or if only a command works.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub agent_at_work: Option<String>,
  /// The one that has answered last. `None` before the first answer, and from an older runner.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub last_agent: Option<String>,
  /// While a turn runs, this is still about the one before it.
  pub ended: Option<Outcome>,
  /// Each turn that began with an entry before this one is over, also while `now` says that the chat works: the next one can
  /// follow at once.
  #[serde(default)]
  pub over_before: u64,
  /// But for the helpers that go on after their turn, by the entries with which they began.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub still_open: Vec<u64>,
  /// In milliseconds since 1970, like the next one.
  #[serde(default)]
  pub next_planned: Option<u64>,
  /// What the person has changed since then no longer counts as the agent's.
  #[serde(default)]
  pub agent_has_planned: bool,
  /// For when the last planned message was that could not go by itself, as long as it waits there to be sent.
  #[serde(default)]
  pub missed: Option<u64>,
  /// `None` if it works in the project's folder.
  #[serde(default)]
  pub worktree: Option<Box<Worktree>>,
  #[serde(default, skip_serializing_if = "Switches::is_empty")]
  pub servers: Switches,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
  Done,
  Failed,
  Stopped,
  Interrupted,
}

impl From<&Ended> for Outcome {
  fn from(ended: &Ended) -> Self {
    match ended {
      Ended::Done => Self::Done,
      Ended::Failed(_) => Self::Failed,
      Ended::Stopped => Self::Stopped,
      Ended::Interrupted => Self::Interrupted,
    }
  }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Now {
  #[default]
  Idle,
  Working,
  Waiting,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Sent", into = "Sent")]
pub struct Message {
  pub text: String,
  pub images: Vec<Image>,
  /// Refused if `text` does not begin with it.
  pub command: Option<Command>,
  /// The name of the phone on which it was written.
  pub device: Option<String>,
}

/// An older runner would pass over the command and send `/plan` as a word, to an agent that may change everything. Without
/// `text` it understands nothing of the message.
#[derive(Serialize, Deserialize)]
struct Sent {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  text: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  with_command: Option<(Command, String)>,
  #[serde(default)]
  images: Vec<Image>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  device: Option<String>,
}

impl From<Message> for Sent {
  fn from(message: Message) -> Self {
    let Message {
      text,
      images,
      command,
      device,
    } = message;
    let (text, with_command) = match command {
      Some(command) => (None, Some((command, text))),
      None => (Some(text), None),
    };
    Self {
      text,
      with_command,
      images,
      device,
    }
  }
}

impl TryFrom<Sent> for Message {
  type Error = &'static str;

  fn try_from(sent: Sent) -> Result<Self, Self::Error> {
    let (text, command) = match (sent.text, sent.with_command) {
      (Some(text), None) => (text, None),
      (None, Some((command, text))) => (text, Some(command)),
      _ => return Err("a message has either `text` or `with_command`"),
    };
    Ok(Self {
      text,
      images: sent.images,
      command,
      device: sent.device,
    })
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
  /// Never given twice in a chat, and no entry has it either.
  pub number: u64,
  /// All of an unread message, otherwise its beginning. All of it comes with [`Ask::TakeOut`](crate::messages::Ask::TakeOut).
  pub words: String,
  pub pictures: Vec<Picture>,
  /// The same as the [`What::Begun`] of the turn that goes on: then it is for the agent that works.
  pub by: Begun,
  pub goes: Goes,
  /// If its time was planned, in milliseconds since 1970.
  #[serde(default)]
  pub was_for: Option<u64>,
  /// It could not go at that time by itself, for the computer slept or was off.
  #[serde(default)]
  pub is_missed: bool,
  /// Also if the person has sent it before its time, when `was_for` is empty.
  #[serde(default)]
  pub was_planned: bool,
  /// Such a one always begins a turn of its own.
  #[serde(default)]
  pub command: Option<Command>,
  /// Then a command says it and not the person. It goes when that ends.
  #[serde(default)]
  pub script: Option<Script>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goes {
  /// Its turn is being made ready, which can take a few seconds.
  Now,
  /// When the calls of the agent that works have their answers. If it makes none any more, it begins the next turn.
  AfterStep,
  Unread,
  /// When this agent is done, called by the name that the person knows.
  AfterTurn(String),
  /// Never by itself, not even when another turn begins. It has a reason only if its own turn could not begin.
  NotSent(Option<Refusal>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
  /// Each entry counts one, and a piece of text its bytes: what comes after a number is also the rest of a joined text.
  /// None is given twice in a chat, not even after a crash or once somebody has gone back, so it leaves many out.
  pub number: u64,
  /// In milliseconds since 1970.
  pub at: u64,
  pub what: What,
  // On Begun, the window may have been waiting for the runner since before this entry.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub thinking_since: Option<u64>,
  /// Those of a message or of a tool's answer, whose own `images` are empty here.
  #[serde(default, skip_serializing_if = "Vec::is_empty")]
  pub pictures: Vec<Picture>,
  /// Then the words of [`What::Said`] or [`What::SaidMeanwhile`] are those of an agent and not of the person.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub planned_by: Option<PlannedBy>,
  /// Also by the person, when `planned_by` is empty, and also if it was sent before its time.
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub was_planned: bool,
  /// Only of [`What::Said`] and [`What::SentBy`].
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub command: Option<Command>,
  /// As [`Message::device`].
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub device: Option<String>,
}

pub fn has_reply_text(text: &str) -> bool {
  !text.trim_start().is_empty()
}

impl Entry {
  pub fn join_piece(&mut self, next: &Self) -> bool {
    let (joined, more, reply) = match (&mut self.what, &next.what) {
      (What::Step(Step::Text(text)), What::Step(Step::Text(more))) => (text, more, true),
      (What::Step(Step::Thought(text)), What::Step(Step::Thought(more))) => (text, more, false),
      (
        What::Helped(Helped {
          helper: a,
          what: HelperNews::Step(Step::Text(text)),
        }),
        What::Helped(Helped {
          helper: b,
          what: HelperNews::Step(Step::Text(more)),
        }),
      ) if a == b => (text, more, false),
      _ => return false,
    };
    if self.number.checked_add(more.len() as u64) != Some(next.number) {
      return false;
    }
    // A thought ends at the first visible reply piece, even when indentation arrived earlier.
    if reply && has_reply_text(more) && !has_reply_text(joined) {
      self.at = next.at;
    }
    joined.push_str(more);
    self.number = next.number;
    true
  }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Next {
  Entries(Vec<Entry>),
  /// After a crash, or when somebody has gone back: what was shown behind this number is to be taken away. A window that
  /// shows none of it is told as well, for it may wait for the number of `Reply::Opened`.
  Back(u64),
  /// All that waits from now on, in the order in which it goes, and the entries that came until then. Both at once: what an
  /// agent has just got is an entry here and no longer waits. Each opening is told it once, and then with every change.
  /// With it come all that are planned, the next one first, but for one that a window holds.
  Waiting {
    entries: Vec<Entry>,
    waiting: Vec<Waiting>,
    // A large snapshot only replaces the previous one with its last piece.
    #[serde(default)]
    more: bool,
    // Waiting number and entry number, even when several messages have the same words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    entered: Vec<(u64, u64)>,
    #[serde(default)]
    takes_messages: bool,
    #[serde(default)]
    untold: Vec<Untold>,
    #[serde(default)]
    planned: Vec<Planned>,
    #[serde(default)]
    goal: Option<Box<Goal>>,
    #[serde(default)]
    suggestion: Option<Suggestion>,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
  pub reply: u64,
  pub stage: SuggestionStage,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionStage {
  Wanted,
  OnItsWay,
  Words(String),
}

#[derive(Clone, Debug, Default)]
pub struct WaitingParts {
  entries: Vec<Entry>,
  waiting: Vec<Waiting>,
}

impl WaitingParts {
  pub fn join(&mut self, mut next: Next) -> Option<Next> {
    if let Next::Waiting {
      entries, waiting, more, ..
    } = &mut next
      && (*more || !self.entries.is_empty() || !self.waiting.is_empty())
    {
      self.entries.append(entries);
      self.waiting.append(waiting);
      if *more {
        return None;
      }
      *entries = std::mem::take(&mut self.entries);
      *waiting = std::mem::take(&mut self.waiting);
    }
    Some(next)
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
  /// The same picture has the same name, but only within its chat.
  pub name: String,
  pub media_type: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
  Said(String),
  /// Said by the person while the agent worked, and given to it here, in the middle of its turn. So nobody can go back to
  /// before it.
  SaidMeanwhile(String),
  /// Said by a command in JavaScript and not by the person. A turn begins with it as with [`What::Said`].
  SentBy {
    script: Script,
    text: String,
  },
  /// A turn begins with it, or with what the person says right behind it. Whoever goes back to before it gets an empty message,
  /// and it is untold again.
  Woken(Vec<Became>),
  /// Nobody can go back to before it, as with [`What::SaidMeanwhile`].
  WokenMeanwhile(Vec<Became>),
  /// Without a message before it, it tries the last one again. Between the two can stand a [`What::Woken`].
  Begun(Begun),
  Step(Step),
  /// Can still come after the end of the turn, if that was stopped.
  Helped(Helped),
  /// Comes before the result of the call, but can come before its step, and after the end of a turn that was stopped.
  Changed(Changed),
  /// Comes as [`What::Changed`] does.
  Program(OfProgram),
  /// Can come before the step of the call that it is about. `question` in the next two is the number of this entry.
  /// Several can be open at once, from the agent and from each of its helpers, and each is answered for itself. One of a helper
  /// outlives the turn if the helper does.
  Asked {
    who: Who,
    question: Question,
  },
  Answered {
    question: u64,
    reply: Reply,
  },
  Withdrawn {
    question: u64,
  },
  Ended(Ended),
  /// Between two turns nothing else begins before its [`What::Compacted`], and in the middle of one the turn waits for that.
  Compacts {
    by: Begun,
    keep: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    alone: bool,
  },
  Compacted(Compacted),
  Runs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    called: Option<crate::scripts::Called>,
    name: String,
    whose: Whose,
    file: String,
    text: String,
  },
  OfScript {
    run: u64,
    what: ScriptNews,
  },
  Checked(Checked),
  /// All before it is a copy from another chat, which can have another title since then, or be gone.
  GoesOnFrom {
    chat: ChatId,
    title: String,
  },
}

/// After all but the first two everything is as it was before, also for the agents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Compacted {
  Memory(Box<Memory>),
  /// Of a chat from before there was one memory for all: only the agent that has written it goes on from it.
  Done {
    summary: String,
  },
  Failed(Failure),
  Stopped,
  Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
  /// The [`ToolCall::id`](crate::turn::ToolCall::id), or one that no step has if its step could not be found out.
  pub call: String,
  pub files: Vec<Edited>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Begun {
  pub agent: String,
  /// The id, although `agent` is the name that the person knows.
  pub account: String,
  pub model: Option<String>,
  pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Question {
  Approval(Approval),
  Choices(Vec<Choice>),
  Plan(ProposedPlan),
  /// Withdrawn when that page or its window goes.
  InPage(AskedInPage),
  /// Whether a command in JavaScript may run. This one and the next are only withdrawn with their run, and not with a turn.
  ToRun(ToRun),
  OfScript(ScriptAsks),
  /// It stands in both chats, and the answer in one of them is that of the other as well.
  GoesOn(AskedToGoOn),
  NewChat(SuggestedChat),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
  Decision(Decision),
  /// One for each choice, in their order.
  Picked(Vec<Picked>),
  Plan(PlanReply),
  InPage {
    done: bool,
  },
  ToRun(Allows),
  OfScript(ScriptAnswer),
  GoesOn(bool),
  /// A window says `None`, and the runner puts in the chat that it has begun.
  NewChat(Option<ChatId>),
  /// Closed without an answer. It means no.
  Dropped,
}
