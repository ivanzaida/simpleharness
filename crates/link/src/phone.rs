//! What the app on a phone and a computer say to each other. The two are seldom of the same version, and nobody can replace the
//! other. So this is only ever added to: a new field has a default, and what one of them does not know is `Unknown` there.

use serde::{Deserialize, Serialize};

use crate::approval::Mode;
use crate::changes::Lines;
use crate::chat::{ChatId, Picture};
use crate::runner::Talk;
use crate::turn::Image;

pub struct Phone;

impl Talk for Phone {
  /// Another one would shut out every app that is older or newer.
  const VERSION: &'static str = "1";
  type Ask = Ask;
  /// What a person reads, if it was refused.
  type Reply = Result<Reply, String>;
  type News = News;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case")]
pub enum Ask {
  /// All comes once, and [`News::Chats`] last.
  Follow,
  /// Its end first. Takes the place of the one that was open before.
  Open {
    chat: ChatId,
    /// Higher than every number before. The news of the talk have it again.
    look: u64,
  },
  /// The lines before those that came.
  Older {
    look: u64,
  },
  Close {
    look: u64,
  },
  Step {
    chat: ChatId,
    /// [`Did::id`].
    step: String,
  },
  Picture {
    chat: ChatId,
    name: String,
  },
  /// The rest of one that waits, which is told only with its beginning. It goes on waiting.
  Whole {
    chat: ChatId,
    waiting: u64,
  },
  Say {
    chat: ChatId,
    message: Message,
    with: With,
  },
  /// All that came after it is removed.
  SayInstead {
    chat: ChatId,
    of: u64,
    message: Message,
    with: With,
  },
  Change {
    chat: ChatId,
    waiting: u64,
    message: Message,
  },
  Steer {
    chat: ChatId,
    waiting: u64,
  },
  DoNotSend {
    chat: ChatId,
    waiting: u64,
  },
  Stop {
    chat: ChatId,
  },
  TryAgain {
    chat: ChatId,
    with: With,
  },
  Answer {
    chat: ChatId,
    question: u64,
    answer: Answer,
  },
  Mode {
    chat: ChatId,
    mode: Mode,
  },
  Rename {
    chat: ChatId,
    title: String,
  },
  PutAway {
    chat: ChatId,
    away: bool,
  },
  /// What would be lost with it.
  Worktrees {
    chat: ChatId,
  },
  Delete {
    chat: ChatId,
    /// [`Worktree::seen`] of each that the person was shown.
    seen: Vec<(u64, String)>,
  },
  Models {
    account: String,
  },
  Begin {
    project: String,
    mode: Mode,
    message: Message,
    with: With,
  },
  #[serde(other)]
  Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Reply {
  Done,
  Step(Inside),
  Picture {
    /// `None` if it is gone.
    image: Option<Image>,
  },
  /// `None` if it does not wait any more.
  Whole {
    message: Option<Message>,
  },
  Worktrees {
    all: Vec<Worktree>,
  },
  Models {
    all: Vec<Model>,
  },
  Begun {
    chat: ChatId,
  },
  #[serde(other)]
  Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "news", rename_all = "snake_case")]
pub enum News {
  Projects {
    all: Vec<Project>,
  },
  Accounts {
    all: Vec<Account>,
    /// What was chosen last, for each agent that was used.
    #[serde(default)]
    last: Vec<With>,
  },
  Chats {
    all: Vec<Chat>,
  },
  Chat(Box<Chat>),
  Gone {
    chat: ChatId,
  },
  Talk(Talked),
  Stands(Box<Stands>),
  /// That chat can't be shown any more, and why.
  Lost {
    look: u64,
    why: String,
  },
  #[serde(other)]
  Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
  /// Its folder on that computer.
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub branch: Option<String>,
  #[serde(default)]
  pub mode: Mode,
  /// With what a new chat of it begins.
  #[serde(default)]
  pub begins_with: Option<With>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agent {
  Claude,
  Codex,
  #[default]
  #[serde(other)]
  Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
  pub id: String,
  pub name: String,
  #[serde(default)]
  pub agent: Agent,
  pub agent_name: String,
  #[serde(default)]
  pub signed_out: bool,
  #[serde(default)]
  pub at_limit: bool,
  /// In milliseconds since 1970, if the agent has said it.
  #[serde(default)]
  pub back_at: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
  pub id: String,
  pub name: String,
  /// From little to much.
  #[serde(default)]
  pub efforts: Vec<String>,
}

/// Who answers. Without a model it is what is set for the account.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct With {
  pub account: String,
  #[serde(default)]
  pub model: Option<String>,
  #[serde(default)]
  pub effort: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chat {
  pub id: ChatId,
  pub project: String,
  /// Empty until somebody has said something in words.
  pub title: String,
  #[serde(default)]
  pub agent: Agent,
  #[serde(default)]
  pub agent_name: String,
  /// In milliseconds since 1970.
  pub changed: u64,
  #[serde(default)]
  pub now: Now,
  /// What it is about at the moment: a step of its plan, in the words of the agent.
  #[serde(default)]
  pub plans: Option<String>,
  /// Or, without a plan, what it does.
  #[serde(default)]
  pub does: Option<Did>,
  #[serde(default)]
  pub put_away: bool,
  #[serde(default)]
  pub mode: Mode,
  /// Helpers and commands that go on in it.
  #[serde(default)]
  pub commands: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Now {
  AtWork,
  WantsCommand,
  WantsChange,
  /// To do something else, or something that this version does not know.
  Wants,
  HasQuestion,
  HasPlan,
  Done,
  Failed,
  Stopped,
  /// Nothing was said in it yet.
  New,
  #[default]
  #[serde(other)]
  Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Talked {
  pub look: u64,
  /// How many lines of the chat stand before these.
  pub before: usize,
  /// Of those that came last, the ones from `before` on stay, but only so many. `lines` stand behind them.
  pub keep: usize,
  pub lines: Vec<Line>,
}

/// The end of a chat, as a phone has it from all that it was told of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transcript {
  pub before: usize,
  pub lines: Vec<Line>,
}

impl Transcript {
  pub fn takes(&mut self, talked: Talked) {
    let gone = talked.before.checked_sub(self.before).unwrap_or(self.lines.len());
    self.lines.drain(..gone.min(self.lines.len()));
    self.lines.truncate(talked.keep);
    self.lines.extend(talked.lines);
    self.before = talked.before;
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "line", rename_all = "snake_case")]
pub enum Line {
  You {
    number: u64,
    text: String,
    #[serde(default)]
    pictures: Vec<Picture>,
    /// Said while the agent worked, so nobody can go back to before it.
    #[serde(default)]
    meanwhile: bool,
  },
  /// From here on.
  Agent {
    #[serde(default)]
    agent: Agent,
    name: String,
    #[serde(default)]
    model: Option<String>,
  },
  /// In Markdown.
  Text {
    text: String,
  },
  Steps {
    all: Vec<Did>,
    /// The last of them goes on.
    #[serde(default)]
    works: bool,
  },
  Plan {
    steps: Vec<Planned>,
  },
  Answers {
    all: Vec<Answered>,
  },
  Broke {
    #[serde(flatten)]
    broke: Broke,
  },
  #[serde(other)]
  Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Did {
  pub id: String,
  #[serde(default)]
  pub does: Does,
  /// A command, a file, words that were looked for, or the name of a tool.
  pub what: String,
  /// What a command is for, in the words of the agent.
  #[serde(default)]
  pub described: Option<String>,
  #[serde(default)]
  pub became: Became,
  /// Of a command that has ended.
  #[serde(default)]
  pub exit: Option<i32>,
  #[serde(default)]
  pub lines: Option<Lines>,
  /// Whether [`Ask::Step`] brings more.
  #[serde(default)]
  pub opens: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
  Read,
  List,
  Search,
  Write,
  Edit,
  Run,
  SearchWeb,
  OpenPage,
  Browse,
  UseComputer,
  Delegate,
  #[default]
  #[serde(other)]
  Use,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Became {
  Runs,
  Done,
  Failed,
  Denied,
  Stopped,
  #[default]
  #[serde(other)]
  Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Planned {
  pub says: String,
  #[serde(default)]
  pub goes: Goes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goes {
  Done,
  AtWork,
  #[default]
  #[serde(other)]
  Open,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answered {
  pub asked: String,
  /// `None` if it was passed over.
  #[serde(default)]
  pub said: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "broke", rename_all = "snake_case")]
pub enum Broke {
  Stopped,
  Failed {
    why: String,
  },
  Limit {
    account: String,
    #[serde(default)]
    until: Option<u64>,
  },
  #[serde(other)]
  Interrupted,
}

/// All of it whenever something has changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stands {
  pub look: u64,
  /// Whoever answers next, if nobody else is chosen.
  #[serde(default)]
  pub with: Option<With>,
  #[serde(default)]
  pub waiting: Vec<Waiting>,
  #[serde(default)]
  pub asks: Vec<Asked>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
  pub number: u64,
  /// Its beginning.
  pub words: String,
  #[serde(default)]
  pub pictures: Vec<Picture>,
  pub agent: String,
  #[serde(default)]
  pub goes: WhenItGoes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhenItGoes {
  Now,
  /// Steered, and the agent has not read it yet.
  Unread,
  #[default]
  #[serde(other)]
  Later,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
  pub question: u64,
  /// The agent or its helper.
  pub who: String,
  #[serde(flatten)]
  pub what: Asks,
}

/// All texts can be shown as they are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "asks", rename_all = "snake_case")]
pub enum Asks {
  Command {
    command: String,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    why: Option<String>,
    /// What makes this one unusual, such as a secret that it gets.
    #[serde(default)]
    notes: Vec<String>,
    /// For what [`Answer::Allow`] can hold in the whole chat.
    #[serde(default)]
    in_chat: Option<Lasts>,
  },
  Change {
    files: Vec<Changed>,
    #[serde(default)]
    why: Option<String>,
    #[serde(default)]
    notes: Vec<String>,
    #[serde(default)]
    in_chat: Option<Lasts>,
  },
  /// Anything else that a yes or a no answers, one line for each thing it needs.
  Other {
    needs: Vec<String>,
    #[serde(default)]
    why: Option<String>,
    #[serde(default)]
    in_chat: Option<Lasts>,
  },
  Questions {
    all: Vec<Choice>,
  },
  Plan {
    title: String,
    /// In Markdown.
    plan: String,
  },
  /// It is answered at a computer.
  #[serde(other)]
  Elsewhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lasts {
  /// Exactly this command, in the same folder.
  Command,
  File,
  /// Every change of a file that is made in this way.
  Edits,
  Site,
  Tool,
  /// All else, for whoever does not know it cannot say what they allow.
  #[serde(other)]
  Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
  pub path: String,
  #[serde(default)]
  pub lines: Lines,
  /// Only what has changed, with a little around it.
  #[serde(default)]
  pub shows: Vec<ChangedLine>,
  /// It is too large, or no text.
  #[serde(default)]
  pub left_out: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedLine {
  pub number: usize,
  #[serde(default)]
  pub kind: Kind,
  pub text: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
  Added,
  Removed,
  #[default]
  #[serde(other)]
  Same,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
  pub question: String,
  #[serde(default)]
  pub several: bool,
  pub options: Vec<Offered>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offered {
  pub label: String,
  #[serde(default)]
  pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
  Allow {
    #[serde(default)]
    in_chat: bool,
  },
  Deny,
  /// One for each question, in their order.
  Picked {
    all: Vec<Picked>,
  },
  StartPlan {
    allow_edits: bool,
  },
  SendPlanBack {
    different: String,
  },
  #[serde(other)]
  Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picked {
  #[serde(default)]
  pub labels: Vec<String>,
  #[serde(default)]
  pub words: Option<String>,
}

/// What a step has in it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inside {
  #[serde(default)]
  pub output: Option<String>,
  #[serde(default)]
  pub changes: Vec<Changed>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
  pub text: String,
  #[serde(default)]
  pub pictures: Vec<Image>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
  pub id: u64,
  #[serde(default)]
  pub branch: Option<String>,
  #[serde(default)]
  pub commits: u64,
  /// Those that are on no other branch.
  #[serde(default)]
  pub unmerged: u64,
  /// The first of those that are not committed.
  #[serde(default)]
  pub lost: Vec<String>,
  #[serde(default)]
  pub lost_in_all: u64,
  /// Goes back with [`Ask::Delete`], which is refused if something was added since.
  #[serde(default)]
  pub seen: String,
}

#[cfg(test)]
mod tests {
  use serde_json::{from_value, json, to_value};

  use super::*;

  #[test]
  fn what_a_later_version_says_is_passed_over() {
    let ask: Ask = from_value(json!({ "ask": "sing", "song": { "of": 3 } })).unwrap();
    assert_eq!(ask, Ask::Unknown);
    let news: News = from_value(json!({ "news": "weather", "is": ["rain"] })).unwrap();
    assert_eq!(news, News::Unknown);
    let asked = json!({ "question": 7, "who": "Codex", "asks": "riddle", "riddle": "Who?" });
    assert_eq!(from_value::<Asked>(asked).unwrap().what, Asks::Elsewhere);
    let line: Line = from_value(json!({ "line": "broke", "broke": "melted", "how": 1 })).unwrap();
    assert_eq!(
      line,
      Line::Broke {
        broke: Broke::Interrupted
      }
    );
    let did: Did = from_value(json!({ "id": "a", "does": "dance", "what": "x", "became": "odd", "new": 1 })).unwrap();
    assert_eq!((did.does, did.became), (Does::Use, Became::Unknown));
  }

  #[test]
  fn what_is_said_arrives_as_it_was() {
    let news = News::Stands(Box::new(Stands {
      look: 3,
      asks: vec![Asked {
        question: 4,
        who: "Claude".into(),
        what: Asks::Plan {
          title: "Two steps".into(),
          plan: "1. a".into(),
        },
      }],
      ..Stands::default()
    }));
    assert_eq!(from_value::<News>(to_value(&news).unwrap()).unwrap(), news);
    let lines = [
      Line::Broke {
        broke: Broke::Limit {
          account: "Work".into(),
          until: Some(5),
        },
      },
      Line::Text { text: "Hi".into() },
    ];
    for line in lines {
      assert_eq!(from_value::<Line>(to_value(&line).unwrap()).unwrap(), line);
    }
    let reply: Result<Reply, String> = Ok(Reply::Step(Inside::default()));
    assert_eq!(
      from_value::<Result<Reply, String>>(to_value(&reply).unwrap()).unwrap(),
      reply
    );
  }
  #[test]
  fn transcript_takes_what_has_changed_at_its_end() {
    let text = |text: &str| Line::Text { text: text.into() };
    let takes = |shown: &mut Transcript, before, keep, lines: &[&str]| {
      shown.takes(Talked {
        look: 1,
        before,
        keep,
        lines: lines.iter().map(|line| text(line)).collect(),
      });
      assert_eq!(shown.before, before);
      shown.lines.clone()
    };
    let mut shown = Transcript::default();
    let ones = |all: &[&str]| all.iter().map(|line| text(line)).collect::<Vec<_>>();
    assert_eq!(takes(&mut shown, 4, 0, &["e", "f", "g"]), ones(&["e", "f", "g"]));
    assert_eq!(takes(&mut shown, 5, 1, &["G", "h"]), ones(&["f", "G", "h"]));
    assert_eq!(takes(&mut shown, 2, 0, &["c", "d"]), ones(&["c", "d"]));
    assert_eq!(takes(&mut shown, 9, 0, &["j"]), ones(&["j"]));
  }
}
