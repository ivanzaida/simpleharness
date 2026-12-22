//! What the window asks of the runner, and what the runner tells it.
//!
//! A window that has just connected knows nothing. It follows the overview and opens the chats it shows; from then on it is
//! told of every change. After a lost connection it does the same again, with the number of the last entry it has.

use serde::{Deserialize, Serialize};
use url::Url;

use crate::agent::{Model, Standing};
use crate::approval::Mode;
use crate::chat::{ChatId, Listed, Message, Next, Reply as Answer};
use crate::runner::Talk;
use crate::server::ServerStatus;
use crate::settings::{Change, Settings};
use crate::task::{Printed, Task};
use crate::turn::{FailureKind, Image};

/// The conversation of simpleharness.
pub struct Messages;

impl Talk for Messages {
  const VERSION: &'static str = env!("CARGO_PKG_VERSION");
  type Ask = Ask;
  type Reply = Result<Reply, Refusal>;
  type News = News;
}

/// A chat goes by its number, an account by its id, a server by its name and a project by its folder.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
  /// From now on this window is told of the settings, the servers and the list of chats, first as they are now.
  Follow,

  Change(Change),
  /// Whether the account can be used now.
  Standing(String),
  /// The models of an account, the default first.
  Models(String),
  /// Answered when the person is signed in. What the browser has to show comes as [`News::Show`]. It is over with this
  /// window, and when somebody begins to sign in to the same account anew, for the page can have been closed.
  SignIn(String),
  /// Answered when it is over. It is no error if there is none.
  CancelSignIn(String),

  /// Connects a server at once.
  Reconnect(String),
  /// Like [`Ask::SignIn`]. The server is connected after it.
  SignInToServer(String),
  CancelSignInToServer(String),
  SignOutOfServer(String),

  /// Makes an empty chat in a project of the settings.
  Begin {
    project: String,
    /// Without one it is the mode that is set for new chats of this project.
    mode: Option<Mode>,
  },
  Rename {
    chat: ChatId,
    title: String,
  },
  PutAway {
    chat: ChatId,
    away: bool,
  },
  /// Stops what runs in it and removes it with all that was said.
  Delete(ChatId),

  /// From now on this window is told what happens in the chat, beginning behind the entry with this number, or with 0 from
  /// the beginning, and of its commands, first as they are now. Once more for the same chat, it begins there again.
  Open {
    chat: ChatId,
    after: u64,
    /// Higher than every number that this window has given before, for whichever chat. Of two openings of a chat the higher
    /// one counts, also if the other one is heard later. Whatever the window is told because of this has the same number. So
    /// it knows what is still on the way from an earlier time, which can arrive after this, and passes that over.
    look: u64,
  },
  /// Ends the opening of a chat that has this number, and those before it, also one that is heard after this. A later one
  /// goes on. What was told before can still arrive after the reply, and is passed over as well.
  Close {
    chat: ChatId,
    look: u64,
  },
  /// Answered when the message is saved.
  Say {
    chat: ChatId,
    message: Message,
    with: With,
  },
  /// Lets an agent, the same or another, answer the last message once more.
  TryAgain {
    chat: ChatId,
    with: With,
  },
  /// Counts from the next call of a tool on.
  Mode {
    chat: ChatId,
    mode: Mode,
  },
  /// Answers a question of an agent.
  Answer {
    chat: ChatId,
    question: u64,
    reply: Answer,
  },
  /// Stops the agent and its helper, also if a message is just being taken and they have not begun yet. Commands in the
  /// background go on.
  Stop(ChatId),
  /// Stops this helper alone. The agent that gave it the task is told. It is no error if it does nothing now.
  StopHelper {
    chat: ChatId,
    helper: u32,
  },
  /// Ends a command with everything it has started. It is no error if it is over.
  StopTask {
    chat: ChatId,
    task: u32,
  },
  /// The next piece of what a command has printed. Answered when there is one.
  Output {
    chat: ChatId,
    task: u32,
    from: u64,
  },
  /// A picture of a chat, by its name.
  Picture {
    chat: ChatId,
    name: String,
  },

  /// Stops every agent and every command in every chat, before the last window closes.
  StopAll,
}

/// Who answers, and with what. The window keeps it for the next message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct With {
  pub account: String,
  /// Without one it is the model that is set for the account, with its effort, and else the agent's own default.
  #[serde(default)]
  pub model: Option<String>,
  #[serde(default)]
  pub effort: Option<String>,
}

/// Each ask has one of these. Those that have nothing to say get `Done`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
  Done,
  /// To [`Ask::Change`]: the name of what was added, if the runner chose it.
  Changed(Option<String>),
  Standing(Standing),
  Models(Vec<Model>),
  /// To [`Ask::Begin`].
  Begun(ChatId),
  /// `None` if the command is no longer in the list.
  Output(Option<Printed>),
  Picture(Option<Image>),
}

/// It was not done, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
  pub kind: FailureKind,
  /// The whole of it, for the person.
  pub sentence: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum News {
  /// Everything that is set, whenever something has changed.
  Settings(Settings),
  /// How each server is doing.
  Servers(Vec<ServerStatus>),
  /// All chats of all projects. It comes once, after [`Ask::Follow`].
  Chats(Vec<Shown>),
  /// One that is new or has changed.
  Chat(Shown),
  /// It was deleted. A window that had it open hears [`News::Lost`] as well, before or after this.
  Gone(ChatId),

  /// What happens in an open chat. This and the next two have the `look` of the [`Ask::Open`] that they belong to.
  Next { chat: ChatId, look: u64, next: Next },
  /// The commands of an open chat, all of them whenever one has changed.
  Tasks { chat: ChatId, look: u64, tasks: Vec<Task> },
  /// An open chat cannot be followed any further. Unless it was deleted, it can be opened again.
  Lost { chat: ChatId, look: u64, why: String },

  /// To be opened in the person's browser. Only the window that asked for a sign-in gets it.
  Show(Url),
}

/// A chat in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
  pub chat: Listed,
  /// How many commands run in its background. They go on when no agent works.
  pub commands: u32,
}
