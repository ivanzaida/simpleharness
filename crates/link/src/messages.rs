use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::agent::{AccountUsage, Checked, Limit, LoginMethod, Model};
use crate::approval::{FileChange, Mode};
use crate::changes::{Edited, Returning};
use crate::chat::{Begun, ChatId, Listed, Message, Next, Reply as Answer};
use crate::commands::Offered;
use crate::crash::Crash;
use crate::folders::Folders;
use crate::goal::{OfGoal, Run};
use crate::helper::WorktreeOfChat;
use crate::import::Importable;
use crate::install::{Command, Install, Installed};
use crate::later::{Times, When};
use crate::mail::{HeldFile, NotRead};
use crate::notice::{Notice, ShownNotice};
use crate::pages::{AllowedPage, Does, PageAnswer, PersonHas};
use crate::project::{Folder, Found, Origin, Page, Surroundings};
use crate::question::Who;
use crate::runner::Talk;
use crate::scripts::{ForWindow, Script, ScriptFolder};
use crate::server::{ServerStatus, Switches};
use crate::settings::{Change, Settings};
use crate::sign_in::{Handed, SignInTo};
use crate::storage::{Storage, Target};
use crate::task::{Printed, Task};
use crate::terminal::{Answer as OfTerminal, Said, Wish};
use crate::told::Told;
use crate::turn::{FailureKind, Image};
use crate::update::Update;
use crate::worktree::{InProject, Kept, Look, Stand, WorktreeId, Worktrees};

pub struct Messages;

impl Talk for Messages {
  const VERSION: &'static str = env!("CARGO_PKG_VERSION");
  type Ask = Ask;
  type Reply = Result<Reply, Refusal>;
  type News = News;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplyPicture {
  Loaded(Image),
  Local { image: Image, folder: String },
  Ask(String),
  Link,
  Missing,
  Broken,
  Large,
  Failed,
  Full,
}

pub fn without_percents(address: &str) -> Option<String> {
  let mut bytes = Vec::new();
  let mut rest = address.as_bytes();
  while let Some((&first, tail)) = rest.split_first() {
    if first == b'%'
      && let Some(hex) = tail
        .get(..2)
        .and_then(|s| std::str::from_utf8(s).ok())
        .filter(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
      bytes.push(u8::from_str_radix(hex, 16).ok()?);
      rest = &tail[2..];
    } else {
      bytes.push(first);
      rest = tail;
    }
  }
  String::from_utf8(bytes).ok()
}

/// `None` for what is no path on a disk of the runner's computer: another scheme, a share, a device or a stream.
pub fn picture_path(address: &str) -> Option<String> {
  let decoded = without_percents(address)?.replace('\\', "/");
  let mut path = decoded.as_str();
  if path.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("file:///")) {
    path = &path[7..];
    if path.as_bytes().get(2) == Some(&b':') {
      path = &path[1..];
    }
  }
  let drive = path.starts_with(|c: char| c.is_ascii_alphabetic()) && path[1..].starts_with(":/");
  let rest = if drive { &path[2..] } else { path };
  (!path.is_empty() && !rest.contains(':') && !rest.starts_with("//") && !path.contains(char::is_control))
    .then(|| path.to_owned())
}

/// A text on its own names an account by its id, a server by its name and a project by its folder. Where a question is about files
/// or commands, the folder of a [`Worktree`](crate::worktree::Worktree) will do as well.
/// What a window asks begins in the order in which it asks, but the replies come in any order.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ask {
  /// Settings, servers, limits, usage, updates, a crash and chats come once as they are now, and [`News::Chats`] last: then nothing is
  /// missing.
  Follow,

  Change(Change),
  Standing(String),
  /// The default comes first.
  Models(String),
  /// Answered at once. What the account says comes to all windows, as [`News::Usage`].
  Usage {
    account: String,
    /// Otherwise an answer of the last minutes will do. The same account is not asked twice within 20 seconds.
    again: bool,
  },
  /// Answered only once the person is signed in. The end of this window or a newer sign-in to the account ends it.
  SignIn(String),
  ClaudeLogins,
  SignInWith(String, LoginMethod),
  CancelSignIn(String),
  /// To the runner on the computer with the browser, for a sign-in on another one. It takes what comes to this port of its
  /// computer and tells it with [`News::BrowserCameBack`].
  Receive(u16),
  StopReceiving(u64),
  /// `None` if there is none to show.
  ShowBrowser {
    visit: u64,
    page: Option<Handed>,
  },
  /// To the runner with the sign-in. The port has to be the one to which the page of a sign-in of this window comes back.
  BrowserCameBack {
    port: u16,
    path: String,
  },
  /// What [`Ask::Install`] would run there.
  HowToInstall(Install),
  /// Answered only once it is over. It goes on if this window is gone.
  Install(Install),

  Reconnect(String),
  SignInToServer(String),
  CancelSignInToServer(String),
  SignOutOfServer(String),
  /// For this chat alone. [`Change::SwitchServer`] is for all of them, and takes this back.
  SwitchServer {
    chat: ChatId,
    server: String,
    on: bool,
  },
  /// Those that are on in the chat that the window has not begun yet, so that they are connected. It takes the place of the last
  /// one, and ends with the window.
  ServersOfNewChat(Vec<String>),

  Folder(String),
  /// Without a path it begins beside the project that was chosen last.
  Folders(Option<String>),
  NewFolder {
    within: String,
    name: String,
  },
  Surroundings(String),
  /// A question has its paths written out: with such a one, a file with a hidden character in its name is not found.
  File {
    project: String,
    path: String,
  },

  Find {
    project: String,
    /// Without any, `changed` comes first and then what lies at the top of the project.
    letters: String,
    changed: Vec<String>,
    /// The answer does not wait for that.
    reads_again: bool,
  },
  /// Looked for anew each time: those of the project first, then those of the folders above it, then the person's own. Behind
  /// them come those in JavaScript, in the same order.
  Commands(String),
  /// Those in JavaScript that this folder has, or with `None` the person's own, with what of them is allowed. The yes to one belongs to
  /// the project and holds in all its worktrees, for the same code.
  Scripts(Option<String>),
  PrepareScriptFolder(Option<String>),
  /// Writes a small one that works, and the types for an editor beside it. The reply is [`Reply::Changed`] with its file.
  NewScript {
    project: Option<String>,
    name: String,
  },
  /// Of every version of it, in the project and in all its worktrees: it asks before its next run. One that runs goes on.
  TakeBackScript {
    project: Option<String>,
    name: String,
  },

  /// Takes the place of all that was there.
  Remember(Value),
  Remembered,
  /// The same for a window here with the runner of another computer, by the id of that. `None` forgets it.
  RememberWith {
    computer: String,
    value: Option<Value>,
  },
  RememberedWith(String),
  /// Of every other computer.
  ForgetOthers,

  /// `None` also while the window is minimized or another program is in front. Holds until the window says something else or
  /// goes.
  LooksAt(Option<ChatId>),
  /// By the person, just now. Notices come where this was heard last. A window on another computer hears them as
  /// [`News::Notice`] and has its own runner show them; for all others this runner does.
  IsUsed {
    is_elsewhere: bool,
  },
  /// By a window that shows more than one computer. Nobody looks for them before that.
  FollowOrigins,
  /// Of a chat on another computer, by the id and the name of its device. Without a notice, the one that is shown goes, but only
  /// if it has this mark or this is 0.
  ShowNotice {
    computer: String,
    name: String,
    chat: ChatId,
    notice: Option<Notice>,
    #[serde(default)]
    mark: u64,
  },
  /// Those that this runner shows for the chats of another computer, by the id of its device, and that stay until they are over.
  NoticesOf(String),
  /// To the runner of the chats, by a window that has come to it from another computer, with what is shown there. The reply has
  /// those that are over.
  NoticesOver(Vec<ShownNotice>),
  /// Nothing comes of it if the runner sees a reason against it.
  Suggest {
    chat: ChatId,
    reply: u64,
  },
  StopSuggesting(ChatId),

  Begin {
    project: String,
    /// Without one it is the mode that is set for new chats of this project.
    mode: Option<Mode>,
    #[serde(default, skip_serializing_if = "Switches::is_empty")]
    servers: Switches,
  },
  /// A script opening a draft has made no choice for future chats.
  BeginDraft {
    project: String,
    in_worktree: bool,
    #[serde(default, skip_serializing_if = "Switches::is_empty")]
    servers: Switches,
  },
  /// If nothing is left of the title on one line, the chat keeps the one it has.
  Rename {
    chat: ChatId,
    title: String,
  },
  PutAway {
    chat: ChatId,
    away: bool,
  },
  /// Refused if a worktree would go with it: that is for the next one.
  Delete(ChatId),
  /// For each of its [`Ask::WorktreesOfChat`] that no other chat has the [`Contents::seen`](crate::worktree::Contents::seen) that the
  /// person was shown, or an empty text if there was nothing to be shown.
  DeleteWithWorktrees {
    chat: ChatId,
    seen: BTreeMap<WorktreeId, String>,
  },

  /// Whether a new chat of this project can have one, and what would not be in it. In a large project it takes seconds.
  Worktrees(String),
  /// [`Ask::Begin`] begins one in the folder of the project. What was chosen last is in
  /// [`Project::in_worktree`](crate::settings::Project::in_worktree).
  BeginInWorktree {
    project: String,
    mode: Option<Mode>,
    /// A commit, a branch or a tag. Without it, it is where the project is at when the first message makes the worktree.
    from: Option<String>,
    #[serde(default, skip_serializing_if = "Switches::is_empty")]
    servers: Switches,
  },
  LookAtWorktree(WorktreeId),
  /// That of the chat, those of its helpers and those that it has made. Deleting the chat takes all of them that no other chat has.
  WorktreesOfChat(ChatId),
  /// Those of all projects, the newest first. Answered without a look at the disk.
  AllWorktrees,
  /// Those that were made with git as well, and whose folder is gone. Refused if the folder of the project is not there.
  WorktreesInProject(String),
  LookAtMadeWithGit {
    project: String,
    folder: String,
  },
  /// Its folder goes. Its branch goes too if the runner has made it and all of it is on another one.
  RemoveWorktree {
    worktree: WorktreeId,
    /// [`Contents::seen`](crate::worktree::Contents::seen).
    seen: String,
  },
  /// Its folder is gone or replaced, or it is refused. Nothing but the worktree is forgotten: its branch stays.
  ForgetWorktree(WorktreeId),
  /// Makes it again from its branch, or from a new one if that is in use somewhere else. Nothing happens if it is there.
  RestoreWorktree(WorktreeId),

  /// From the entry behind `after` on, so 0 is from the beginning. A second one for the same chat begins there again.
  Open {
    chat: ChatId,
    after: u64,
    /// Higher than every number that this window has given before, for whichever chat. The highest opening of a chat
    /// counts, also if another is heard later. News with a lower number are from an earlier one: pass them over.
    look: u64,
  },
  /// Ends the openings of the chat up to this number, also one that is heard after this. News can still arrive later.
  Close {
    chat: ChatId,
    look: u64,
  },
  /// Answered when the message is saved, and also when it cannot be: then it is in the chat, and its turn fails.
  /// Looking at its pictures first can take seconds. Of a message that is refused nothing is in the chat.
  /// While an agent works it waits, and is told as [`Waiting`](crate::chat::Waiting). Too many are refused.
  /// With a [`Command`](crate::commands::Command) it is refused if that is not possible now, such as a skill whose file is gone.
  /// One in JavaScript never waits as a message: it is answered once its run is in the chat, and `with` is for what it tells an
  /// agent.
  Say {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thinking_since: Option<u64>,
    chat: ChatId,
    message: Message,
    with: With,
    /// The number of one that was taken out: if this one has to wait, it does so where that one did.
    #[serde(default)]
    place: Option<u64>,
  },
  Steer {
    chat: ChatId,
    message: Message,
    with: With,
    place: Option<u64>,
    thinking_since: Option<u64>,
  },
  /// Of a message that waits. Then nobody else gets it. If an agent is just getting it, the answer comes once that is sure.
  /// One that is planned goes at none of its times any more.
  /// Nothing that waits behind it goes until it is back, is sent with its number as the place, is let go with [`Ask::LetGo`], or
  /// this window is gone.
  TakeOut {
    chat: ChatId,
    waiting: u64,
  },
  /// Of one that this window has taken out and does not give back.
  LetGo {
    chat: ChatId,
    waiting: u64,
  },
  /// Gives back what was taken out, to its place and as it was. Not sent is what was not sent before, or was stopped
  /// meanwhile with all that waits. A window that has lost the answer asks again with the same `once`, and whatever has become of
  /// the message since then stays: [`Reply::WentBackBefore`]. One from before there was `once` leaves it out.
  PutBack {
    chat: ChatId,
    waiting: u64,
    message: Message,
    with: With,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    once: Option<u64>,
  },
  /// As [`Ask::PutBack`], of one that the person has changed: then `with` counts as well. It is no more sent by this than it was
  /// before. Asked again, it is refused again if it was.
  PutBackChanged {
    chat: ChatId,
    waiting: u64,
    message: Message,
    with: With,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    once: Option<u64>,
  },
  /// If an agent works, one for it comes to the front. One for another, or with a command, is the next after this turn.
  /// Otherwise its turn begins at once, and this is refused like [`Ask::Say`]. Nothing happens if it does not wait any more.
  /// One that is planned goes now and not at its time. If it repeats, it goes now as well.
  SendNow {
    chat: ChatId,
    waiting: u64,
  },
  /// As [`Ask::SendNow`], of the first one that can go now by the queue of the runner: one that was not sent, or that the agent at
  /// work can take. What was planned is passed over. [`Reply::SentFirst`] says whether there was one.
  SendFirst {
    chat: ChatId,
  },
  /// The agent hears of all else as well that it has not been told, and it counts as a word from the person. `with` has to be
  /// another account of the same agent. Refused like [`Ask::Say`]. Nothing happens if the agent has been told.
  TellNow {
    chat: ChatId,
    untold: u64,
    #[serde(default)]
    with: Option<With>,
  },
  /// Answered when it is saved. Then it is told as [`Planned`](crate::later::Planned). At its time it goes as if it were said then.
  Plan {
    chat: ChatId,
    message: Message,
    with: With,
    when: When,
  },
  /// For a window that lets the person change it. Until then it does not go, no list has it and no other window gets it.
  /// It is back as it was once this window lets it go or is gone. The reply is [`Reply::TookOut`]: to the window that holds it
  /// already the same as before, and `None` if it is no longer planned.
  HoldPlanned {
    chat: ChatId,
    planned: u64,
  },
  LetGoPlanned {
    chat: ChatId,
    planned: u64,
  },
  /// Refused if it is no longer planned, or if another window holds it.
  ChangePlanned {
    chat: ChatId,
    planned: u64,
    message: Message,
    with: With,
    /// Without it, its times stay.
    when: Option<When>,
  },
  /// Not a field of [`Ask::Say`]: a runner that does not know it would pass over it and only add the message.
  SayInstead {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thinking_since: Option<u64>,
    chat: ChatId,
    of: u64,
    message: Message,
    with: With,
  },
  /// Refused if there is no message, or if the last one has its answer. If that began with
  /// [`Command::Plan`](crate::commands::Command::Plan), the agent still can only read, unless a plan got its yes or was closed.
  TryAgain {
    chat: ChatId,
    with: With,
  },
  /// Refused while something works in the chat, but a command in the background goes on. The files stay as they are.
  GoBack {
    chat: ChatId,
    before: u64,
  },
  FilesOfGoingBack {
    chat: ChatId,
    before: u64,
  },
  GoBackWithFiles {
    chat: ChatId,
    before: u64,
    /// By [`Returning::path`]: those of which the person was told that they do not stay. No other is touched.
    files: Vec<String>,
  },
  BeginFrom {
    chat: ChatId,
    until: Until,
  },
  /// Counts from the next call of a tool on.
  Mode {
    chat: ChatId,
    mode: Mode,
  },
  Answer {
    chat: ChatId,
    question: u64,
    reply: Answer,
  },
  /// Also stops what a message that is just being taken would begin, every run of a command in JavaScript, and every helper with the
  /// commands that it has started, whether it works or waits. What the agent has in the background goes on, and what waits is not sent.
  Stop(ChatId),
  /// With the commands that it has started. Answered when all of it is over.
  StopHelper {
    chat: ChatId,
    helper: u32,
  },
  /// For one that has ended, but not because it was done. It goes on in the background with the task that it had, or begins with it, and
  /// this counts as a word from the person. `with` has to be an account of the same agent. Without it, it is the one that it had.
  GoOnHelper {
    chat: ChatId,
    helper: u32,
    #[serde(default)]
    with: Option<With>,
  },
  StopTask {
    chat: ChatId,
    task: u32,
  },
  /// The terminal of the chat. Answered with [`Reply::Terminal`].
  Terminal {
    chat: ChatId,
    wish: Wish,
  },
  /// By [`HeldFile::id`]. The chat that holds it is told, and each one that was refused it goes on. Nothing happens if nobody
  /// holds it any more.
  ReleaseFile(u64),
  /// One that another chat has written, by [`Untold::number`](crate::woken::Untold::number). That chat is told. Nothing happens
  /// if somebody has read it by then.
  RemoveMail {
    chat: ChatId,
    untold: u64,
  },
  Goal {
    chat: ChatId,
    does: OfGoal,
  },
  CommandsThatRan(ChatId),
  /// Answered only when there is a next piece.
  Output {
    chat: ChatId,
    task: u32,
    /// Each runner counts from 1, so there is none for a task with this number that has begun at another time. A window of an older
    /// version does not say it, and gets that of whichever has the number.
    #[serde(default)]
    begun: Option<u64>,
    from: u64,
  },
  /// `helper` is the one that wrote the entry: its paths begin in its own folder.
  ReplyPicture {
    chat: ChatId,
    entry: u64,
    helper: Option<u32>,
    address: String,
    show: bool,
  },
  Picture {
    chat: ChatId,
    name: String,
  },
  RefreshChanges(ChatId),
  FileChange {
    chat: ChatId,
    path: String,
  },

  /// To a [`News::InPage`]. Only the first answer of the window that was asked counts, and none after [`News::LeavePage`].
  PageSays {
    call: u64,
    answer: PageAnswer,
  },
  /// An answer has 60 seconds, and this call shares them with all else in the agent's script. They stand still for as long as
  /// it waits for the person: they use the page, or have taken it over.
  PageWaits {
    call: u64,
    for_person: bool,
    /// With it the chat asks them for that until the call no longer waits, or says something else here. Without it the chat asks
    /// for nothing, and takes back what it has asked before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    until: Option<PersonHas>,
  },

  /// It lasts until somebody opens a window, begins something in another one or says [`Ask::KeepWorking`].
  StopAll,
  KeepWorking,

  /// Answered once the place where updates come from has said which version is the newest. What it says comes to all windows, as
  /// [`News::Update`].
  LookForUpdate,
  /// Answered at once. It is installed as soon as nothing works any more, and asked again it can still stop everything. Refused for
  /// any `version` but the one that is offered, and none but this one is installed.
  Update {
    version: String,
    stops_everything: bool,
  },
  /// For another computer, which has this version already. Looks for it first, and is answered once the windows are told to close, or
  /// refused with the reason why nothing is installed.
  UpdateTo {
    version: String,
    stops_everything: bool,
    /// Nobody has pressed anything: then what has failed is not tried again.
    by_itself: bool,
  },
  /// Without effect once the windows were told to close.
  DoNotUpdate,
  SawWhatChanged,

  /// Answered at once. What comes of it comes to all windows, as [`News::Storage`].
  CountData,
  /// Where the data would lie if a person chose this folder. Refused with the reason if they cannot lie there. Nothing is made.
  LookAtFolder(String),
  /// Answered at once. `to` is a [`Target::folder`]. They move as soon as nothing works any more, and asked again it can still stop
  /// everything.
  MoveData {
    to: String,
    stops_everything: bool,
  },
  /// Without effect once the app is about to open on the new folder.
  DoNotMove,
  /// Said while they move, by a window that opens no browser until they lie there.
  LeavesData,
  SawNotMoved,

  /// Reads the files of other programs anew. `at_start` nothing is found once [`Ask::SawImport`] was said, or if there is
  /// nothing that can be imported, and what cannot be read is not told.
  Importable {
    at_start: bool,
  },
  SawImport,
  Import(Vec<String>),

  /// Answered once it has arrived. With `always` the next ones are sent without a question, unless somebody has chosen otherwise
  /// meanwhile. Without effect if the person is not asked about exactly this crash any more.
  SendCrash {
    crash: Box<Crash>,
    always: bool,
  },
  ForgetCrash(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Until {
  BeforeMessage(u64),
  /// Any number in the reply will do. Refused while the reply goes on.
  ThroughReply(u64),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct With {
  pub account: String,
  /// Without one it is the model that is set for the account, with its effort, and else the agent's own default.
  #[serde(default)]
  pub model: Option<String>,
  #[serde(default)]
  pub effort: Option<String>,
}

impl With {
  // An empty id reserves the agent's own default. None asks the runner for the account's current settings.
  #[must_use]
  pub fn fixed(mut self) -> Self {
    self.model.get_or_insert_with(String::new);
    self
  }

  pub fn begun(&self, settings: &Settings) -> Option<Begun> {
    let account = settings.account(&self.account)?;
    let (model, effort) = match &self.model {
      Some(model) if model.is_empty() => (None, self.effort.clone()),
      Some(model) => (Some(model.clone()), self.effort.clone()),
      // The effort that is set for the account goes with the model that is.
      None => (
        account.model.clone(),
        self.effort.clone().or_else(|| account.effort.clone()),
      ),
    };
    Some(Begun {
      agent: account.agent.name().into(),
      account: account.id.clone(),
      model,
      effort,
    })
  }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
  Done,
  /// The name of what was added, if the runner chose it.
  Changed(Option<String>),
  Importable(Importable),
  Imported(Vec<Told>),
  Standing(Checked),
  LoginMethods(Vec<LoginMethod>),
  /// Its number, by which it is ended.
  Receives(u64),
  Handed(Handed),
  HowToInstall(Command),
  Installed(Installed),
  Models(Vec<Model>),
  DocumentedModels(Vec<Model>),
  Begun(ChatId),
  WentBack(Message),
  /// `None` if it does not wait any more, for another window has taken it out.
  TookOut(Option<TakenOut>),
  /// Instead of [`Reply::TookOut`].
  AgentHasIt,
  /// Only to a question with `once`. The message need not wait any more: another window can have taken it since then.
  WentBackBefore,
  /// `false` if none could go.
  SentFirst(bool),
  /// Those that stay come first.
  FilesOfGoingBack(Vec<Returning>),
  WentBackWithFiles {
    message: Message,
    stay_after_all: Vec<Returning>,
  },
  BegunFrom {
    chat: Listed,
    left_out: Option<Message>,
  },
  /// The number of the last entry at this moment, 0 if there is none: with it the window has all that was there.
  Opened(u64),
  /// `None` if the command is no longer in the list.
  Output(Option<Printed>),
  Terminal(OfTerminal),
  Picture(Option<Image>),
  ReplyPicture(ReplyPicture),
  /// `None` if the chat has not changed this file, or it is again as it was.
  FileChange(Option<FileChange>),
  /// Also the answer to [`Ask::NewFolder`].
  Folder(Folder),
  Folders(Box<Folders>),
  Surroundings(Surroundings),
  File(Page),
  Found(Found),
  Commands(Vec<Offered>),
  CommandsThatRan(Vec<Run>),
  Scripts(ScriptFolder),
  Remembered(Option<Value>),
  Worktrees(Worktrees),
  Worktree(Box<Look>),
  WorktreesOfChat(Vec<WorktreeOfChat>),
  AllWorktrees(Vec<Kept>),
  WorktreesInProject(InProject),
  /// Since nobody knows where it began, its [`Contents::commits`](crate::worktree::Contents::commits) count from the beginning of
  /// its branch.
  MadeWithGit(Box<Stand>),
  /// The branches that stay, for something is left on them that is nowhere else. If the agent was at none, its commits have got one.
  WorktreeRemoved(Vec<String>),
  Target(Target),
  Notices(Vec<ShownNotice>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TakenOut {
  pub message: Message,
  pub with: With,
  /// If it was planned.
  #[serde(default)]
  pub times: Option<Times>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
  pub kind: FailureKind,
  #[serde(flatten)]
  pub told: Told,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum News {
  Settings(Settings),
  /// Like the limits and the tasks, all of them whenever one has changed.
  Servers(Vec<ServerStatus>),
  Limits(Vec<Limit>),
  /// In the order of the settings, without the accounts that nobody has asked yet. All of them whenever one has changed.
  Usage(Vec<AccountUsage>),
  /// Of all projects, the one that was held first comes first. All of them whenever one has changed.
  Held(Vec<HeldFile>),
  /// Between all chats. All of them whenever one has changed.
  NotRead(Vec<NotRead>),
  /// One was made, removed or restored, or goes on with another branch. [`Ask::AllWorktrees`] tells which there are.
  WorktreesChanged,
  /// Of the projects in the settings, by their folder. `None` for one that has none, and one that was not looked at yet is not
  /// in it. All of them whenever one has changed, to a window that has asked with [`Ask::FollowOrigins`].
  Origins(BTreeMap<String, Option<Origin>>),
  Update(Update),
  /// Never comes where the data cannot be moved.
  Storage(Storage),
  Crash(Option<Box<Crash>>),
  /// Comes once, after [`Ask::Follow`].
  Chats(Vec<Shown>),
  Chat(Shown),
  /// A window that had it open hears [`News::Lost`] as well, before or after this.
  Gone(ChatId),

  /// Only to a window on another computer, if it was used last. `None` takes back the one with this mark, and is told to all
  /// windows on other computers, for the one that has shown it can be gone.
  Notice {
    chat: ChatId,
    notice: Option<Notice>,
    #[serde(default)]
    mark: u64,
  },

  /// This, [`News::Tasks`], [`News::Changes`] and [`News::Lost`] have the `look` of the [`Ask::Open`] that they belong to.
  Next {
    chat: ChatId,
    look: u64,
    next: Next,
  },
  Tasks {
    chat: ChatId,
    look: u64,
    tasks: Vec<Task>,
  },
  Terminal {
    /// `None` only for [`Said::Possible`], which is of no chat.
    chat: Option<ChatId>,
    said: Said,
  },
  /// Without those that are again as they were. The one that was changed first comes first.
  Changes {
    chat: ChatId,
    look: u64,
    files: Vec<Edited>,
  },
  /// Unless the chat was deleted, it can be opened again.
  Lost {
    chat: ChatId,
    look: u64,
    why: Told,
  },

  SignInAt {
    page: Url,
    to: SignInTo,
  },
  BrowserCameBack {
    reception: u64,
    visit: u64,
    /// With its query, as the browser has asked for it.
    path: String,
  },
  /// For the one window that shows the chat, and else for the one that the person used last.
  FromScript {
    chat: ChatId,
    script: Script,
    what: ForWindow,
  },

  /// For the one window that has the page or is to open it. It says whether an agent may be there.
  InPage {
    /// Never given twice, not even by the next runner.
    call: u64,
    chat: ChatId,
    who: Who,
    /// By its first entry. `None` for a helper of a turn that was stopped, which can ask later.
    turn: Option<u64>,
    /// `None` for [`Does::Show`] and [`Does::List`].
    page: Option<AllowedPage>,
    does: Does,
  },
  /// Nobody waits for this call any more: it was stopped, its time is over, or the person has answered [`Does::Ask`]. What of it
  /// has not been done is not done any more. A lost connection says the same of all calls. It can name one that never came.
  LeavePage(u64),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
  pub chat: Listed,
  pub commands: u32,
}
