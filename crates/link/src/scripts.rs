//! The names of commands in JavaScript have only small letters, digits and hyphens. All other texts of one are from somebody else.

use serde::{Deserialize, Serialize};

use crate::approval::{FileChange, Mode};
use crate::commands::Whose;
use crate::question::ChoiceOption;
use crate::server::Switches;
use crate::told::Told;
use crate::turn::Step;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Called {
  pub id: String,
  pub helper: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Script {
  /// The number of its [`What::Runs`](crate::chat::What::Runs).
  pub run: u64,
  pub name: String,
  pub whose: Whose,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptNews {
  /// Its code begins now: the one before it in this chat is over, and the person has allowed it. So its time counts from here.
  Starts,
  /// Only a call and its result, as of an agent, and a long result is cut. Pictures with a result are what a command of the
  /// person shows. Those for an agent go with the result of its own call.
  Step(Step),
  /// One line or several, [written out](crate::visible::written_out).
  Shows(String),
  ShowsFile(String),
  /// As the command wrote it. Whoever draws it writes it out, as a reply.
  ShowsMarkdown {
    text: String,
    /// `uses.project.read` of that run: of the files of the project its pictures come only from these.
    reads: Vec<String>,
  },
  /// Windows shows it as well, unless somebody looks at the chat.
  Notice {
    title: String,
    text: String,
  },
  Ended(ScriptEnded),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptEnded {
  Done,
  Stopped,
  /// The person has not allowed it, and nothing of it ran.
  Denied,
  /// It was changed or removed while it waited, and nothing of it ran.
  Unusable(Told),
  Failed(Fault),
  /// The runner itself ended in the middle. The next one writes this down.
  Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
  /// Below the folder of the commands, `changelog.js` or `lib/dates.js`.
  pub file: Option<String>,
  pub line: Option<u32>,
  pub kind: FaultKind,
  /// What its error says, in the words of the script or of its engine, [written out](crate::visible::written_out).
  pub words: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaultKind {
  Threw,
  NotNamed(NotNamed),
  /// The person has said no to one of its steps.
  Denied,
  NotFound,
  Limit,
  Offline,
}

/// What its manifest does not name, so nothing of it was done and nobody was asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotNamed {
  Run(String),
  Read(String),
  Change(String),
  TellAgent,
  ReadChat,
  OpenChats,
  UseSecret(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Want {
  Agents,
  Run(Program),
  /// Only for programs that it starts. A program that gets one can do with it what it likes.
  Secrets(Vec<Secret>),
  Change(Files),
  /// And to read this chat. In [`Mode::Autopilot`] the agent then does it without a question.
  TellAgent,
  /// In which its text waits for the person.
  OpenChats,
  ReadChat,
  Read(Files),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
  /// Its name and how its arguments begin: `git log`. More can stand behind that.
  pub command: String,
  /// `None` if it can do anything that the person can. Otherwise the command asks before each run with an argument that is
  /// not known to do only this.
  pub only: Option<Only>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secret {
  pub name: String,
  /// In the words of the script, one line of 200 characters at most.
  pub purpose: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Only {
  ReadHistory,
  AddTags,
  ReadState,
  ListBranches,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Files {
  pub patterns: Vec<Pattern>,
  /// One of them takes in every file of the project and of its trusted folders. All others are only about the project.
  pub every: bool,
  /// Of all patterns together. `None` where nobody has counted, as in the settings.
  pub now: Option<Count>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pattern {
  /// As the manifest has it, 200 characters at most.
  pub pattern: String,
  pub now: Option<Count>,
}

/// Of the project alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
  pub files: u64,
  pub or_more: bool,
}

impl Want {
  /// Such a one stands first and never out of sight.
  pub fn can_do_harm(&self, mode: Mode) -> bool {
    match self {
      Self::Run(program) => program.only.is_none(),
      Self::Agents | Self::Secrets(_) => true,
      Self::Change(files) => files.every,
      Self::TellAgent => mode == Mode::Autopilot,
      Self::OpenChats | Self::ReadChat | Self::Read(_) => false,
    }
  }
}

/// Asked in every mode, before anything of the command has run. The name of its file is the only word of it in here that
/// may be shown with the question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToRun {
  pub file: String,
  /// All of it, and first what [can do harm](Want::can_do_harm) in whichever mode.
  pub wants: Vec<Want>,
  pub trusted_folders: u64,
  /// `None` if nothing of it is allowed yet.
  pub since: Option<Since>,
  /// Exactly what runs after a yes, whatever becomes of the files meanwhile: the command and all that it imports, by their
  /// names below the folder of the commands. `before` is what was allowed.
  pub code: Vec<FileChange>,
}

/// If both are empty it wants the same as when it was allowed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Since {
  pub new: Vec<Want>,
  pub gone: Vec<Want>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Allows {
  No,
  Once,
  /// One of the person's own until it wants more.
  UntilItChanges,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptAsks {
  Words {
    question: String,
    placeholder: String,
  },
  /// Only one of these is an answer.
  Choice {
    question: String,
    options: Vec<ChoiceOption>,
  },
  Confirm {
    question: String,
    yes: Option<String>,
    no: Option<String>,
  },
  /// It cannot go on without this one, which its manifest names. No answer holds the value: the window adds it to the settings, and
  /// with that the question is withdrawn.
  Secret(Secret),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptAnswer {
  Words(String),
  /// Its place in the options, counted from 0.
  Chosen(usize),
  Confirmed(bool),
}

/// Each puts its text into a message box, and none sends it to an agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForWindow {
  Fill(String),
  OpenChat {
    project: String,
    text: String,
    #[serde(default, skip_serializing_if = "Switches::is_empty")]
    servers: Switches,
  },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptFolder {
  /// Whole, and it need not be there.
  pub folder: String,
  pub scripts: Vec<InFolder>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InFolder {
  pub name: String,
  pub description: String,
  pub file: String,
  /// Also of one that is gone and still allowed.
  pub why_not: Option<Told>,
  pub wants: Vec<Want>,
  /// What holds for this file, else what was allowed last under its name, here or in another worktree.
  pub allowed: Option<Vec<Want>>,
  /// `allowed` does not hold for what is there now.
  pub asks_again: bool,
}
