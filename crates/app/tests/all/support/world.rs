use std::collections::BTreeMap;

use serde_json::Value;
use simpleharness::known::{Seen, SignInTo};
use simpleharness_link::agent::{
  AccountUsage, Checked, Installed, Limit, Model, Quota, Said as SaidOfUsage, Standing, Unsaid,
};
use simpleharness_link::approval::{Decision, Mode, Offer};
use simpleharness_link::changes::Returning;
use simpleharness_link::chat::{Begun, ChatId, Message, Outcome, Question, Reply as Said, Suggestion, SuggestionStage};
use simpleharness_link::commands::{Command, Offered};
use simpleharness_link::crash::Crash;
use simpleharness_link::folders::{Folders, Inside, Places, Subfolder, join};
use simpleharness_link::goal::{OfGoal, State};
use simpleharness_link::import::Importable;
use simpleharness_link::mail::{HeldFile, NotRead};
use simpleharness_link::messages::{Ask, Refusal, Reply, TakenOut, Until, With};
use simpleharness_link::project::{Folder, FolderKind, Found, Origin, Page, Surroundings};
use simpleharness_link::question::PlanReply;
use simpleharness_link::server::{Server, ServerPlace, ServerState, ServerStatus, ServerTool};
use simpleharness_link::settings::{Account, AgentKind, CrashReports, Settings, deepseek};
use simpleharness_link::sign_in::Handed;
use simpleharness_link::storage::{self, Storage, Target};
use simpleharness_link::task::Printed;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Failure, FailureKind, Image};
use simpleharness_link::update::{Stands, Update};
use simpleharness_link::visible::seen;
use simpleharness_link::worktree::{Stage, Worktrees};

use super::conversation::{Conversation, MOST_WAIT, fits, one_line};
use super::settings::sign_in_of;
use super::terminals::Terminals;
use super::worktrees::{BesideGit, Tree};

pub type Answer = Result<Reply, Refusal>;

pub(super) const NO_ACCOUNT: &str = "This account is no longer there.";
pub const MESSAGE_GONE: &str = "This message is no longer in the chat.";
const WORKING: &str = "An agent is still working in this chat. Stop it or wait until it is done.";

const LARGEST_PRINTED: usize = 64 * 1024;
const MOST_REMEMBERED: usize = 64 * 1024;

#[derive(Clone, Default)]
pub struct World {
  /// Else [`SIGN_IN_PAGE`](super::stage::SIGN_IN_PAGE).
  pub sign_in_page: Option<url::Url>,
  pub settings: Settings,
  pub servers: Vec<ServerStatus>,
  pub on_in_new: Vec<String>,
  pub held: Vec<HeldFile>,
  pub not_read: Vec<NotRead>,
  /// By the folders of the projects.
  pub origins: BTreeMap<String, Option<Origin>>,
  pub tools: BTreeMap<String, Vec<ServerTool>>,
  pub limits: Vec<Limit>,
  /// An account that is not in it never says anything.
  pub quotas: BTreeMap<String, Quota>,
  pub usage: Vec<AccountUsage>,
  pub update: Update,
  /// `None`: on a Mac nothing is moved.
  pub storage: Option<Storage>,
  pub room_there: Option<Target>,
  pub crash: Option<Box<Crash>>,
  pub chats: Vec<Conversation>,
  pub trees: Vec<Tree>,
  pub beside_git: BTreeMap<String, BesideGit>,
  /// One that is not in it has what its branch says.
  pub can_have: BTreeMap<String, Worktrees>,
  pub standings: BTreeMap<String, Result<Standing, Refusal>>,
  /// By the name of the agent.
  pub installed: BTreeMap<String, Installed>,
  pub models: BTreeMap<String, Result<Vec<Model>, Refusal>>,
  pub surroundings: BTreeMap<String, Surroundings>,
  pub pages: Vec<Page>,
  pub found_for: BTreeMap<String, Found>,
  pub offered: Vec<Offered>,
  pub folders: BTreeMap<String, Result<Folder, Refusal>>,
  /// Each folder with what is in it. The first one is where a dialog begins.
  pub disk: Vec<(String, Vec<Subfolder>)>,
  pub remembered: Option<Value>,
  /// By the id of another computer.
  pub remembered_with: BTreeMap<String, Value>,
  pub seen: Option<Seen>,
  pub importable: Importable,
  pub saw_import: bool,
  pub terminals: Terminals,
  pub given: Given,
}

#[derive(Clone, Default)]
pub struct Given {
  marks: u64,
  chats: ChatId,
  crashes: u64,
}

impl Given {
  pub(super) fn mark(&mut self) -> String {
    self.marks += 1;
    format!("{:016x}", self.marks)
  }
}

fn imported(name: &str) -> Server {
  Server {
    name: name.to_owned(),
    on: true,
    place: ServerPlace::Program {
      command: "npx".into(),
      arguments: vec![name.to_lowercase()],
      folder: None,
      environment: Vec::new(),
    },
    timeout: std::time::Duration::from_secs(60),
  }
}

pub fn refusal(sentence: &str) -> Refusal {
  Refusal {
    kind: FailureKind::Other,
    told: Told::said(sentence),
  }
}

pub(super) fn refused<T>(sentence: &str) -> Result<T, Refusal> {
  Err(refusal(sentence))
}

impl World {
  pub fn stores(&mut self, stands: storage::Stands) {
    if let Some(storage) = &mut self.storage {
      storage.stands = stands;
    }
  }

  pub fn first() -> Self {
    let account = |id: &str, agent| Account {
      id: id.to_owned(),
      name: "Main".to_owned(),
      agent,
      key: None,
      model: None,
      effort: None,
    };
    Self {
      settings: Settings {
        accounts: vec![
          account("claude-code", AgentKind::ClaudeCode { own_folder: false }),
          account("codex", AgentKind::Codex { own_folder: false }),
        ],
        ..Settings::default()
      },
      storage: None,
      room_there: None,
      crash: None,
      update: Update {
        version: "1.0.0".to_owned(),
        is_installed: true,
        ..Update::default()
      },
      ..Self::default()
    }
  }

  pub fn chat(&self, id: ChatId) -> Option<&Conversation> {
    self.chats.iter().find(|chat| chat.listed.id == id)
  }

  pub fn chat_mut(&mut self, id: ChatId) -> Result<&mut Conversation, Refusal> {
    let chat = self.chats.iter_mut().find(|chat| chat.listed.id == id);
    chat.ok_or_else(|| refusal("This chat is no longer there."))
  }

  pub fn server(&mut self, name: &str, state: ServerState) {
    if let Some(status) = self.servers.iter_mut().find(|status| status.name == name) {
      if let ServerState::Ready { tools, .. } = &status.state {
        self.tools.insert(name.to_owned(), tools.clone());
      }
      status.state = state;
    }
  }

  /// Nothing connects by itself: a server stays `Connecting` until a test says how it goes on.
  pub fn connects(&mut self, name: &str) {
    let tools = self.tools.get(name).cloned().unwrap_or_default();
    self.server(
      name,
      ServerState::Ready {
        tools,
        left_out: Vec::new(),
      },
    );
  }

  pub(super) fn answer(&mut self, ask: &Ask, now: u64) -> Answer {
    match ask {
      Ask::ClaudeLogins => return Ok(Reply::LoginMethods(Vec::new())),
      Ask::HowToInstall(_) => {
        return Ok(Reply::HowToInstall(simpleharness_link::install::Command {
          shell: "PowerShell".to_owned(),
          command: "irm https://chatgpt.com/codex/install.ps1 | iex".to_owned(),
        }));
      }
      Ask::Install(_) => return refused("Nothing can be installed there."),
      Ask::Receive(port) => return Ok(Reply::Receives(u64::from(*port))),
      Ask::StopReceiving(_) | Ask::ShowBrowser { .. } => {}
      Ask::BrowserCameBack { .. } => {
        return Ok(Reply::Handed(Handed {
          status: 200,
          location: None,
          kind: Some("text/html".to_owned()),
          text: "You are signed in".to_owned(),
        }));
      }
      Ask::Standing(account) => return self.checked(account).map(Reply::Standing),
      Ask::Models(account) => return self.models_of(account).map(Reply::Models),

      Ask::Reconnect(server) => self.connects_anew(server),

      Ask::Folder(path) => return self.folder(path).map(Reply::Folder),
      Ask::Folders(path) => return Ok(Reply::Folders(Box::new(self.in_folder(path.as_deref())))),
      Ask::NewFolder { within, name } => {
        let inside = self.disk.iter_mut().find(|(folder, _)| folder == within);
        let (_, all) = inside.expect("the window makes one only where it has looked");
        if all.iter().any(|folder| folder.name == *name) {
          return refused("It is there already.");
        }
        all.push(Subfolder {
          name: name.clone(),
          ..Subfolder::default()
        });
        return self.folder(&join(within, name)).map(Reply::Folder);
      }
      Ask::Surroundings(project) => {
        self.has_project(project)?;
        let surroundings = self.surroundings.get(project).cloned();
        return Ok(Reply::Surroundings(surroundings.unwrap_or_default()));
      }
      Ask::File { project, path } => {
        self.has_project(project)?;
        return self.page(project, path).map(Reply::File);
      }
      Ask::Find { project, letters, .. } => {
        self.has_project(project)?;
        return Ok(Reply::Found(self.found_for.get(letters).cloned().unwrap_or_default()));
      }
      Ask::Commands(project) => {
        self.has_project(project)?;
        return Ok(Reply::Commands(self.offered.clone()));
      }
      Ask::Scripts(project) => {
        return Ok(Reply::Scripts(simpleharness_link::scripts::ScriptFolder {
          folder: format!(r"{}\.simpleharness\commands", project.as_deref().unwrap_or("home")),
          scripts: vec![],
        }));
      }
      Ask::PrepareScriptFolder(_) | Ask::NewScript { .. } | Ask::TakeBackScript { .. } => {
        return Err(refusal("This runner has no commands in JavaScript."));
      }
      Ask::Remember(value) => {
        if value.to_string().len() > MOST_REMEMBERED {
          return refused(
            "The window wants to remember more than there is room for. What it remembered before is still there.",
          );
        }
        self.remembered = Some(value.clone());
      }
      Ask::Remembered => return Ok(Reply::Remembered(self.remembered.clone())),
      Ask::RememberWith { computer, value } => match value {
        Some(value) => _ = self.remembered_with.insert(computer.clone(), value.clone()),
        None => _ = self.remembered_with.remove(computer),
      },
      Ask::RememberedWith(computer) => {
        return Ok(Reply::Remembered(self.remembered_with.get(computer).cloned()));
      }
      Ask::ForgetOthers => self.remembered_with.clear(),
      Ask::IsUsed { .. } | Ask::FollowOrigins | Ask::ShowNotice { .. } => {}
      Ask::NoticesOf(_) | Ask::NoticesOver(_) => return Ok(Reply::Notices(Vec::new())),

      Ask::Begin { project, mode, servers }
      | Ask::BeginInWorktree {
        project, mode, servers, ..
      } => {
        let in_worktree = matches!(ask, Ask::BeginInWorktree { .. });
        let id = self.begins(project, *mode, now, in_worktree, true)?;
        self.chat_mut(id)?.listed.servers = servers.clone();
        self.connects_what_is_on();
        return Ok(Reply::Begun(id));
      }
      Ask::SwitchServer { chat, server, on } => {
        self.chat_mut(*chat)?.listed.servers.insert(server.clone(), *on);
        self.connects_what_is_on();
      }
      Ask::ServersOfNewChat(servers) => {
        self.on_in_new.clone_from(servers);
        self.connects_what_is_on();
      }
      Ask::BeginDraft {
        project,
        in_worktree,
        servers,
      } => {
        let id = self.begins(project, None, now, *in_worktree, false)?;
        self.chat_mut(id)?.listed.servers = servers.clone();
        self.connects_what_is_on();
        return Ok(Reply::Begun(id));
      }
      Ask::Rename { chat, title } => {
        let chat = self.chat_mut(*chat)?;
        let title = one_line(title);
        if !title.is_empty() {
          chat.listed.title = title;
        }
      }
      Ask::ReleaseFile(file) => self.held.retain(|held| held.id != *file),
      Ask::RemoveMail { chat, untold } => {
        let chat = self.chat_mut(*chat)?;
        chat.untold.retain(|mail| mail.number != *untold);
      }
      Ask::PutAway { chat, away } => self.chat_mut(*chat)?.listed.put_away = *away,
      Ask::Delete(chat) => {
        self.chat_mut(*chat)?;
        return self.deletes(*chat, &BTreeMap::new());
      }

      Ask::Steer {
        thinking_since,
        chat,
        message,
        with,
        place,
      }
      | Ask::Say {
        thinking_since,
        chat,
        message,
        with,
        place,
      } => {
        if seen(&message.text).all(char::is_whitespace) && message.images.is_empty() {
          return refused("There is nothing in this message. Write something or add a picture.");
        }
        self.has_its_project(*chat)?;
        self.can_be_picked(message)?;
        can_be_sent(&message.images)?;
        let by = self.begun(with)?;
        let id = *chat;
        let chat = self.chat_mut(id)?;
        chat.at = now;
        let stage = chat.listed.worktree.as_ref().map(|worktree| worktree.stage);
        if stage == Some(Stage::Wanted) {
          let taken = TakenOut {
            message: message.clone(),
            with: named(&by),
            times: None,
          };
          chat.waits_for_its_worktree(taken, by, *place);
          self.is_making_worktree(id);
        } else if !chat.is_working() {
          if message.command == Some(Command::Compact) && chat.listed.ended.is_none() {
            return refused("Nothing has been said in this chat yet, so there is nothing to compact.");
          }
          chat.begins_with(message, &by, *thinking_since);
        } else if chat.is_full() {
          return refused(&format!(
            "{MOST_WAIT} messages wait here already. Remove one, or send this one later."
          ));
        } else {
          let taken = TakenOut {
            message: message.clone(),
            with: named(&by),
            times: None,
          };
          chat.waits(taken, by, *place, matches!(ask, Ask::Steer { .. }));
        }
      }
      Ask::TakeOut { chat, waiting } => {
        let chat = self.chat_mut(*chat)?;
        let taken = chat.takes_planned_out(*waiting).or_else(|| chat.take_out(*waiting));
        if taken.is_none() && chat.entered.iter().any(|(entered, _)| entered == waiting) {
          return Ok(Reply::AgentHasIt);
        }
        return Ok(Reply::TookOut(taken));
      }
      Ask::LetGo { chat, .. } => _ = self.chat_mut(*chat)?,
      Ask::PutBack {
        chat,
        waiting,
        message,
        with,
        once,
      } => {
        let once = once.expect("a window of today says it");
        if self.chat_mut(*chat)?.went_back.contains_key(&once) {
          return Ok(Reply::WentBackBefore);
        }
        let by = match self.chat_mut(*chat)?.was_for(*waiting) {
          Some(by) => by,
          None => self.begun(with)?,
        };
        let taken = TakenOut {
          message: message.clone(),
          with: with.clone(),
          times: None,
        };
        let chat = self.chat_mut(*chat)?;
        chat.at = now;
        chat.put_back(*waiting, taken, by);
        chat.went_back.insert(once, Ok(()));
      }
      Ask::PutBackChanged {
        chat,
        waiting,
        message,
        with,
        once,
      } => {
        let once = once.expect("a window of today says it");
        if let Some(answer) = self.chat_mut(*chat)?.went_back.get(&once) {
          return answer.clone().map(|()| Reply::WentBackBefore);
        }
        let by = match self.begun(with) {
          Ok(by) => by,
          Err(refusal) => {
            let chat = self.chat_mut(*chat)?;
            chat.put_back_as_it_was(*waiting);
            chat.went_back.insert(once, Err(refusal.clone()));
            return Err(refusal);
          }
        };
        let taken = TakenOut {
          message: message.clone(),
          with: with.clone(),
          times: None,
        };
        let chat = self.chat_mut(*chat)?;
        chat.at = now;
        chat.put_back(*waiting, taken, by);
        chat.went_back.insert(once, Ok(()));
      }
      Ask::SendFirst { chat } => {
        self.has_its_project(*chat)?;
        let chat = self.chat_mut(*chat)?;
        chat.at = now;
        return Ok(Reply::SentFirst(chat.send_first()));
      }
      Ask::SendNow { chat, waiting } => {
        self.has_its_project(*chat)?;
        let chat = self.chat_mut(*chat)?;
        chat.at = now;
        chat.sends_planned_now(*waiting);
        chat.send_now(*waiting);
      }
      Ask::SayInstead {
        thinking_since,
        chat,
        of,
        message,
        with,
      } => {
        self.is_free(*chat)?;
        if message.command == Some(Command::Compact) {
          return refused("The memory cannot take the place of a message. Send the message first.");
        }
        self.can_be_picked(message)?;
        can_be_sent(&message.images)?;
        let by = self.begun(with)?;
        let chat = self.chat_mut(*chat)?;
        if chat.message(*of).is_none() {
          return refused(MESSAGE_GONE);
        }
        chat.at = now;
        chat.goes_back(*of);
        chat.begins_with(message, &by, *thinking_since);
      }
      Ask::GoBack { chat, before } => {
        let (message, _) = self.goes_back(*chat, *before, &[])?;
        return Ok(Reply::WentBack(message));
      }
      Ask::FilesOfGoingBack { chat, before } => {
        return Ok(Reply::FilesOfGoingBack(
          self.can_go_back(*chat, *before)?.returning.clone(),
        ));
      }
      Ask::GoBackWithFiles { chat, before, files } => {
        let (message, stay_after_all) = self.goes_back(*chat, *before, files)?;
        return Ok(Reply::WentBackWithFiles {
          message,
          stay_after_all,
        });
      }
      Ask::BeginFrom { chat, until } => {
        let old = self.chat_mut(*chat)?.clone();
        let (before, left_out) = match until {
          Until::BeforeMessage(number) => (Some(*number), old.message(*number)),
          Until::ThroughReply(number) => (old.behind_reply(*number), None),
        };
        let has_all = left_out.is_some() || matches!(until, Until::ThroughReply(_));
        let Some(before) = before.filter(|_| has_all) else {
          return refused(MESSAGE_GONE);
        };
        self.has_project(&old.listed.project)?;
        self.remembers_the_numbers();
        self.given.chats += 1;
        let new = old.copied(self.given.chats, before, self.next_name(&old.listed.title), now);
        let chat = new.listed.clone();
        self.chats.push(new);
        return Ok(Reply::BegunFrom { chat, left_out });
      }
      Ask::TryAgain { chat, with } => {
        self.is_free(*chat)?;
        let by = self.begun(with)?;
        let chat = self.chat_mut(*chat)?;
        match chat.listed.ended {
          None => return refused("Nobody has said anything in this chat yet, so there is nothing to try again."),
          Some(Outcome::Done) => {
            return refused("The last message has its answer, so there is nothing to try again.");
          }
          Some(_) => {}
        }
        chat.at = now;
        chat.begins(&by);
      }
      Ask::Mode { chat, mode } => self.chat_mut(*chat)?.listed.mode = *mode,
      Ask::Answer { chat, question, reply } => {
        let chat = self.chat_mut(*chat)?;
        let Some(asked) = chat.question(*question) else {
          return refused("This question no longer waits for an answer.");
        };
        if !fits(asked, reply) {
          return refused("This is no answer to that question.");
        }
        let trusted = trusted(asked, reply);
        chat.at = now;
        chat.answered(*question, reply.clone());
        if let Said::Plan(PlanReply::Start { allow_edits: true }) = reply
          && chat.listed.mode == Mode::Read
        {
          chat.listed.mode = Mode::Write;
        }
        let project = chat.listed.project.clone();
        let projects = self.settings.projects.iter_mut();
        for project in projects.filter(|own| own.folder == project) {
          let new = trusted.clone().filter(|folder| !project.trusted.contains(folder));
          project.trusted.extend(new);
        }
      }
      Ask::Stop(chat) => match self.chat_mut(*chat)?.is_making_worktree() {
        true => self.cannot_make_worktree(*chat, None),
        false => self.chat_mut(*chat)?.stops(now),
      },
      // Whoever wants these two to end has what they want if they are not there.
      Ask::Goal { chat, does } => {
        let chat = self.chat_mut(*chat)?;
        let Some(goal) = &mut chat.goal else {
          return refused("This chat has no goal any more.");
        };
        match does {
          OfGoal::Pause => goal.state = State::Paused,
          OfGoal::GoOn(_) => goal.state = State::AtWork,
          OfGoal::CheckWith(check) => goal.check = check.clone(),
          OfGoal::End => chat.goal = None,
        }
      }
      Ask::CommandsThatRan(chat) => return Ok(Reply::CommandsThatRan(self.chat_mut(*chat)?.commands.clone())),
      Ask::StopHelper { chat, helper } => {
        if let Ok(chat) = self.chat_mut(*chat) {
          chat.stops_helper(*helper, now);
        }
      }
      Ask::StopTask { chat, task } => {
        if let Ok(chat) = self.chat_mut(*chat) {
          chat.stops_task(*task, now);
        }
      }
      Ask::ReplyPicture { .. } => return Ok(Reply::ReplyPicture(simpleharness_link::messages::ReplyPicture::Missing)),
      Ask::Picture { chat, name } => return Ok(Reply::Picture(self.chat_mut(*chat)?.pictures.get(name).cloned())),
      Ask::RefreshChanges(_) => {}
      Ask::FileChange { chat, path } => {
        let changes = &self.chat_mut(*chat)?.changes;
        let change = changes.iter().find(|change| change.path == *path).cloned();
        return Ok(Reply::FileChange(change));
      }
      Ask::StopAll => self.chats.iter_mut().for_each(|chat| chat.stops_all(now)),
      Ask::KeepWorking => {}
      Ask::Terminal { chat, wish } => return self.wishes(*chat, wish, now),
      // Only the connection to the relay asks it.
      Ask::UpdateTo { .. } => return refused("No window asks for this."),
      Ask::LookForUpdate => self.update.looked = Some(now),
      Ask::Update { version, .. } => {
        if self.update.offer.is_none() {
          return refused("There is no newer version now.");
        }
        self.update.stands = Stands::Downloading {
          version: version.clone(),
        };
      }
      Ask::CountData | Ask::LeavesData => {}
      Ask::LookAtFolder(folder) => {
        return match &self.room_there {
          Some(target) => Ok(Reply::Target(target.clone())),
          None => refused(&format!("{folder} is on a network drive.")),
        };
      }
      Ask::MoveData { to, .. } => self.stores(storage::Stands::WhenDone { to: to.clone() }),
      Ask::DoNotMove | Ask::SawNotMoved => self.stores(storage::Stands::AtRest),
      Ask::DoNotUpdate => self.update.stands = Stands::AtRest,
      Ask::Importable { at_start } => {
        let found = match *at_start && self.saw_import {
          true => Importable::default(),
          false => self.importable.clone(),
        };
        return Ok(Reply::Importable(found));
      }
      Ask::SawImport => self.saw_import = true,
      Ask::Import(ids) => {
        for found in self.importable.servers.extract_if(.., |one| ids.contains(&one.id)) {
          self.servers.push(ServerStatus {
            name: found.name.clone(),
            state: ServerState::Connecting,
            signed_in: false,
          });
          self.settings.servers.push(imported(&found.name));
        }
        return Ok(Reply::Imported(Vec::new()));
      }
      Ask::SendCrash { always, .. } => {
        self.crash = None;
        if *always {
          self.settings.general.crash_reports = CrashReports::Always;
        }
      }
      Ask::ForgetCrash(_) => self.crash = None,
      Ask::SawWhatChanged => {
        if let Some(changed) = &mut self.update.changed {
          changed.is_seen = true;
        }
      }

      Ask::Follow
      | Ask::Change(_)
      | Ask::Open { .. }
      | Ask::Close { .. }
      | Ask::Output { .. }
      | Ask::SignInWith(_, _)
      | Ask::SignIn(_)
      | Ask::CancelSignIn(_)
      | Ask::SignInToServer(_)
      | Ask::CancelSignInToServer(_)
      | Ask::SignOutOfServer(_)
      | Ask::HoldPlanned { .. } => unreachable!("the runner does this itself"),

      Ask::Worktrees(project) => {
        self.has_project(project)?;
        return Ok(Reply::Worktrees(self.can_have_worktrees(project)));
      }
      Ask::LookAtWorktree(id) => return self.look(*id).map(Box::new).map(Reply::Worktree),
      Ask::AllWorktrees => return Ok(Reply::AllWorktrees(self.all_worktrees())),
      Ask::WorktreesInProject(project) => {
        self.has_project(project)?;
        return Ok(Reply::WorktreesInProject(self.worktrees_in(project)));
      }
      Ask::LookAtMadeWithGit { project, folder } => return self.look_at_made_with_git(project, folder),
      Ask::WorktreesOfChat(chat) => return self.worktrees_of_chat(*chat).map(Reply::WorktreesOfChat),
      Ask::RemoveWorktree { worktree, seen } => return self.removes(*worktree, seen),
      Ask::ForgetWorktree(id) => return self.forgets(*id),
      Ask::RestoreWorktree(id) => return self.restores(*id),
      Ask::DeleteWithWorktrees { chat, seen } => return self.deletes(*chat, seen),
      Ask::GoOnHelper { chat, helper, with } => return self.lets_helper_go_on(*chat, *helper, with.as_ref()),

      Ask::Usage { account, again } => self.asks_for_usage(account, *again, now),
      Ask::Suggest { chat, reply } => {
        let is_it = |suggestion: &&mut Suggestion| suggestion.reply == *reply;
        if let Some(suggestion) = self.chat_mut(*chat)?.suggestion.as_mut().filter(is_it) {
          suggestion.stage = SuggestionStage::OnItsWay;
        }
      }
      Ask::StopSuggesting(chat) => self.chat_mut(*chat)?.suggestion = None,
      Ask::LooksAt(_) | Ask::PageSays { .. } | Ask::PageWaits { .. } => {}
      Ask::TellNow { chat, untold, with } => {
        self.has_its_project(*chat)?;
        let with = with.as_ref().map(|with| self.begun(with)).transpose()?;
        let chat = self.chat_mut(*chat)?;
        chat.at = now;
        chat.tells_now(*untold, with);
      }
      Ask::Plan {
        chat,
        message,
        with,
        when,
      } => {
        self.has_its_project(*chat)?;
        let by = self.begun(with)?;
        let taken = TakenOut {
          message: message.clone(),
          with: with.clone(),
          times: None,
        };
        self.chat_mut(*chat)?.plans(taken, by, when, now)?;
      }
      Ask::LetGoPlanned { chat, planned } => self.chat_mut(*chat)?.lets_go_planned(*planned),
      Ask::ChangePlanned {
        chat,
        planned,
        message,
        with,
        when,
      } => {
        let by = self.begun(with)?;
        let taken = TakenOut {
          message: message.clone(),
          with: with.clone(),
          times: None,
        };
        let chat = self.chat_mut(*chat)?;
        chat.changes_planned(*planned, taken, by, when.as_ref(), now)?;
      }
    }
    Ok(Reply::Done)
  }

  fn begins(
    &mut self,
    project: &str,
    mode: Option<Mode>,
    now: u64,
    in_worktree: bool,
    remember: bool,
  ) -> Result<ChatId, Refusal> {
    if in_worktree && matches!(self.can_have_worktrees(project), Worktrees::Impossible(_)) {
      return refused("No worktree can be made of this project.");
    }
    let own = self.settings.projects.iter_mut().find(|own| own.folder == project);
    let Some(own) = own else {
      return refused(&format!("There is no project `{project}` in the settings."));
    };
    if remember {
      own.in_worktree = in_worktree;
    }
    self.remembers_the_numbers();
    self.given.chats += 1;
    let mut chat = Conversation::new(self.given.chats, project, "", now);
    chat.listed.mode = mode.unwrap_or(self.settings.beginning(project).mode);
    self.chats.push(chat);
    if in_worktree {
      self.wants_worktree(self.given.chats)?;
    }
    Ok(self.given.chats)
  }

  fn can_be_picked(&self, message: &Message) -> Result<(), Refusal> {
    let Some(command) = &message.command else {
      return Ok(());
    };
    let name = command.name();
    match (command, command.words(&message.text)) {
      (_, None) => refused(&format!("This message has to begin with `/{name}`.")),
      (Command::Plan, Some(words)) if seen(words).all(char::is_whitespace) => {
        refused("Write behind `/plan` what the plan is for.")
      }
      (Command::Compact, _) if !message.images.is_empty() => {
        refused("A picture cannot say what the memory has to keep. Take it out, or send it with a message of its own.")
      }
      (Command::Skill { file, .. }, _) if !self.offered.iter().any(|offered| offered.file == *file) => {
        refused(&format!("`/{name}` is no longer there: `{file}`"))
      }
      _ => Ok(()),
    }
  }

  fn can_go_back(&mut self, chat: ChatId, before: u64) -> Result<&mut Conversation, Refusal> {
    let chat = self.chat_mut(chat)?;
    if chat.is_working() {
      return refused(WORKING);
    }
    match chat.message(before) {
      Some(_) => Ok(chat),
      None => refused(MESSAGE_GONE),
    }
  }

  fn goes_back(&mut self, chat: ChatId, before: u64, files: &[String]) -> Result<(Message, Vec<Returning>), Refusal> {
    let chat = self.can_go_back(chat, before)?;
    let message = chat.message(before).expect("it was there just now");
    let wanted = chat.returning.drain(..).filter(|file| files.contains(&file.path));
    let (stay, returned): (Vec<_>, Vec<_>) = wanted.partition(Returning::stays);
    let is_returned = |path: &str| returned.iter().any(|returned| returned.path == path);
    chat.files.retain(|file| !is_returned(&file.path));
    chat.changes.retain(|change| !is_returned(&change.path));
    chat.goes_back(before);
    Ok((message, stay))
  }

  fn next_name(&self, title: &str) -> String {
    let is_taken = |name: &String| self.chats.iter().any(|chat| chat.listed.title == *name);
    let mut names = (2..).map(|number| format!("{title} {number}"));
    let name = names
      .find(|name| !is_taken(name))
      .expect("there are always more numbers");
    if title.is_empty() { String::new() } else { name }
  }

  pub(super) fn remembers_the_numbers(&mut self) {
    // A test can take a chat out of `chats`, and its number must not come again.
    let highest = self.chats.iter().map(|chat| chat.listed.id).max();
    self.given.chats = self.given.chats.max(highest.unwrap_or_default());
  }

  pub(super) fn breaks_off(&mut self, now: u64) {
    self.given.crashes += 1;
    self.terminals.breaks_off();
    // Far above all that a window can have seen and the crash has lost.
    let base = self.given.crashes << 32;
    self.chats.iter_mut().for_each(|chat| chat.breaks_off(base, now));
  }

  pub fn begun(&self, with: &With) -> Result<Begun, Refusal> {
    with
      .begun(&self.settings)
      .ok_or_else(|| refusal("This account is no longer there. Take another one."))
  }

  fn checked(&self, id: &str) -> Result<Checked, Refusal> {
    let account = self.settings.account(id).ok_or_else(|| refusal(NO_ACCOUNT))?;
    let known = self.standings.get(id).cloned();
    let standing = known.unwrap_or_else(|| Ok(Standing::default()));
    let is_missing = matches!(&standing, Err(refusal) if refusal.kind == FailureKind::NotInstalled);
    let installed = self.installed.get(account.agent.name()).filter(|_| !is_missing);
    Ok(Checked {
      installed: installed.cloned(),
      standing,
    })
  }

  pub fn asks_for_usage(&mut self, id: &str, again: bool, now: u64) {
    let is_known = self.usage.iter().any(|own| own.account == id && own.unsaid.is_none());
    if self.settings.account(id).is_none() || (is_known && !again) {
      return;
    }
    let refused = self.standings.get(id).and_then(|standing| standing.clone().err());
    let quota = self.quotas.get(id).cloned();
    self.usage_of(id, |own| {
      (own.said, own.unsaid) = match (refused, quota) {
        (Some(Refusal { kind, told }), _) => (own.said.take(), Some(Unsaid::Failed(Failure { kind, told }))),
        (None, Some(quota)) => (Some(SaidOfUsage { at: now, quota }), None),
        (None, None) => (None, Some(Unsaid::Never)),
      };
    });
  }

  pub fn usage_of(&mut self, id: &str, change: impl FnOnce(&mut AccountUsage)) {
    let at = self.usage.iter().position(|own| own.account == id);
    let at = at.unwrap_or_else(|| {
      self.usage.push(AccountUsage {
        account: id.to_owned(),
        ..AccountUsage::default()
      });
      self.usage.len() - 1
    });
    change(&mut self.usage[at]);
    let accounts = &self.settings.accounts;
    self
      .usage
      .sort_by_key(|own| accounts.iter().position(|account| account.id == own.account));
  }

  pub(super) fn forget_what_is_used(&mut self, id: &str) {
    self.limits.retain(|limit| limit.account != id);
    self.usage.retain(|own| own.account != id);
  }

  fn models_of(&self, id: &str) -> Result<Vec<Model>, Refusal> {
    let account = self.settings.account(id).ok_or_else(|| refusal(NO_ACCOUNT))?;
    let known = self.models.get(id).cloned();
    let mut models = known.unwrap_or_else(|| {
      let others = self.of_the_others(&account.agent, &self.models);
      Ok(others.cloned().unwrap_or_default())
    })?;
    if let AgentKind::Api {
      name, images: false, ..
    } = &account.agent
      && name != deepseek().name()
    {
      models.iter_mut().for_each(|model| model.sees_pictures = Some(false));
    }
    Ok(models)
  }

  fn of_the_others<'a, T>(&self, agent: &AgentKind, all: &'a BTreeMap<String, Result<T, Refusal>>) -> Option<&'a T> {
    let accounts = self.settings.accounts.iter();
    let mut own = accounts.filter(|account| account.agent.name() == agent.name());
    own.find_map(|account| all.get(&account.id)?.as_ref().ok())
  }

  pub(super) fn can_be_used(&mut self, id: &str, was: impl Fn(&FailureKind) -> bool) {
    let was = |refusal: &Refusal| was(&refusal.kind);
    let standing = self.standings.get(id);
    if standing.is_some_and(|known| known.as_ref().is_err_and(was)) {
      self.standings.remove(id);
    }
    let models = self.models.get(id);
    if models.is_some_and(|known| known.as_ref().is_err_and(was)) {
      self.models.remove(id);
    }
  }

  pub(super) fn is_signed_out(&mut self, id: &str, agent: &str) {
    let refusal = signed_out(agent);
    self.standings.insert(id.to_owned(), Err(refusal.clone()));
    self.models.insert(id.to_owned(), Err(refusal));
  }

  pub(super) fn has_sign_in(&self, to: &SignInTo) -> Result<(), Refusal> {
    match to {
      SignInTo::Account(id) => match self.settings.account(id).map(|account| &account.agent) {
        None => refused(NO_ACCOUNT),
        Some(AgentKind::Api { .. }) => refused("This account has a key and no sign-in."),
        Some(_) => Ok(()),
      },
      SignInTo::Server(name) => match self.settings.server(name).and_then(sign_in_of) {
        Some(_) => Ok(()),
        None => refused(&format!("`{name}` is no server that one signs in to.")),
      },
    }
  }

  pub(super) fn is_signed_in(&self, server: &Server) -> bool {
    let own = sign_in_of(server);
    let is_same = |name: &str| self.settings.server(name).is_some_and(|other| sign_in_of(other) == own);
    let mut signed_in = self.servers.iter().filter(|status| status.signed_in);
    own.is_some() && signed_in.any(|status| is_same(&status.name))
  }

  pub(super) fn signs(&mut self, to: &SignInTo, signed_in: bool) {
    match to {
      SignInTo::Account(id) => {
        self.can_be_used(id, |_| true);
        self.usage.retain(|own| own.account != *id);
      }
      SignInTo::Server(name) => {
        let settings = &self.settings;
        let own = settings.server(name).and_then(sign_in_of);
        for status in &mut self.servers {
          if settings
            .server(&status.name)
            .is_some_and(|server| sign_in_of(server) == own)
          {
            status.signed_in = signed_in;
          }
        }
        self.connects_anew(name);
      }
    }
  }

  pub(super) fn connects_what_is_on(&mut self) {
    for server in self.settings.servers.clone() {
      let is_on = self.is_on(&server.name);
      let status = self.servers.iter().find(|status| status.name == server.name);
      if status.is_some_and(|status| (status.state == ServerState::Off) == is_on) {
        self.server(&server.name, super::settings::begins(is_on));
      }
    }
  }

  pub(super) fn takes_switches_back(&mut self, server: &str) {
    for chat in &mut self.chats {
      chat.listed.servers.remove(server);
    }
  }

  fn connects_anew(&mut self, server: &str) {
    if self.is_on(server) {
      self.server(server, ServerState::Connecting);
    }
  }

  pub(super) fn is_on(&self, server: &str) -> bool {
    let is_own = |chat: &Conversation| chat.listed.servers.get(server) == Some(&true);
    let is_on_in_one = self.chats.iter().any(is_own) || self.on_in_new.iter().any(|own| own == server);
    self
      .settings
      .server(server)
      .is_some_and(|server| server.on || is_on_in_one)
  }

  pub(super) fn folder(&self, path: &str) -> Result<Folder, Refusal> {
    let known = self.folders.get(path).cloned();
    known.unwrap_or_else(|| {
      Ok(Folder {
        path: path.to_owned(),
        kind: FolderKind::Ordinary,
      })
    })
  }

  fn in_folder(&self, path: Option<&str>) -> Folders {
    let inside = match path {
      Some(path) => self.disk.iter().find(|(folder, _)| folder == path),
      None => self.disk.first(),
    };
    let path = inside.map(|(folder, _)| &**folder).or(path).unwrap_or("/");
    let above = path
      .rsplit_once('/')
      .map(|(above, _)| if above.is_empty() { "/" } else { above });
    Folders {
      path: path.to_owned(),
      above: above.filter(|_| path != "/").map(str::to_owned),
      places: Places {
        home: Some("/home/kim".into()),
        own: vec!["/home/kim/Desktop".into(), "/home/kim/Documents".into()],
        drives: vec!["/".into()],
      },
      inside: match inside {
        Some((_, all)) => Inside::Folders {
          all: all.clone(),
          left_out: 0,
        },
        None => Inside::NotOpened(Told::said(format!("Nobody can open {path}."))),
      },
    }
  }

  fn has_project(&self, folder: &str) -> Result<(), Refusal> {
    let has_chats = || self.chats.iter().any(|chat| chat.listed.project == folder);
    let is_worktree = || self.trees.iter().any(|tree| tree.worktree.folder == folder);
    match self.settings.project(folder).is_some() || has_chats() || is_worktree() {
      true => Ok(()),
      false => refused(&format!("There is no project `{folder}`.")),
    }
  }

  fn page(&self, project: &str, path: &str) -> Result<Page, Refusal> {
    let (project, path) = (project.replace('\\', "/"), path.replace('\\', "/"));
    let inside = path.strip_prefix(&project).and_then(|path| path.strip_prefix('/'));
    let path = inside.unwrap_or(&path);
    match self.pages.iter().find(|page| page.path == path) {
      Some(page) => Ok(page.clone()),
      None => refused(&format!(
        "`{path}` is not there. It may have been moved, renamed or deleted."
      )),
    }
  }

  fn has_its_project(&mut self, chat: ChatId) -> Result<(), Refusal> {
    let project = self.chat_mut(chat)?.listed.project.clone();
    match self.settings.project(&project) {
      Some(_) => Ok(()),
      None => refused(&format!(
        "The project of this chat was removed: `{project}`. Add the folder again to go on here."
      )),
    }
  }

  fn is_free(&mut self, chat: ChatId) -> Result<(), Refusal> {
    self.has_its_project(chat)?;
    match self.chat_mut(chat)?.is_working() {
      true => refused(WORKING),
      false => Ok(()),
    }
  }

  /// The outer `None` says that there is nothing new yet, the inner one that there is no such command.
  pub(super) fn printed(&self, chat: ChatId, (task, begun): (u32, Option<u64>), from: u64) -> Option<Option<Printed>> {
    let Some(chat) = self.chat(chat) else {
      return Some(None);
    };
    let Some(own) = chat
      .tasks
      .iter()
      .find(|own| own.id == task && begun.is_none_or(|begun| own.begun == begun))
    else {
      return Some(None);
    };
    let all = chat.printed.get(&task).map_or("", String::as_str);
    let begins = all.floor_char_boundary(usize::try_from(from).unwrap_or(usize::MAX));
    let ends = all.floor_char_boundary(begins + LARGEST_PRINTED);
    let over = own.state.is_over() && ends == all.len();
    (over || begins < ends).then(|| {
      Some(Printed {
        from: begins as u64,
        text: all[begins..ends].to_owned(),
        next: ends as u64,
        total: all.len() as u64,
        over,
      })
    })
  }
}

// The real runner unpacks them, and so refuses more than this.
fn can_be_sent(images: &[Image]) -> Result<(), Refusal> {
  let is_one = |image: &Image| {
    let begins = |with: &[u8]| image.bytes.starts_with(with);
    let is_webp = begins(b"RIFF") && image.bytes.get(8..12) == Some(b"WEBP");
    is_webp || begins(b"\x89PNG\r\n\x1a\n") || begins(b"\xff\xd8\xff") || begins(b"GIF87a") || begins(b"GIF89a")
  };
  let Some(at) = images.iter().position(|image| !is_one(image)) else {
    return Ok(());
  };
  let which = match images.len() {
    1 => "The picture".to_owned(),
    count => format!("Picture {} of {count}", at + 1),
  };
  Err(Refusal {
    kind: FailureKind::Picture(at),
    told: Told::said(format!(
      "{which} cannot be sent: it is broken, or neither PNG, JPEG, GIF nor WebP. Nothing of the message was taken. Send \
       it again without this picture, or with another copy of it."
    )),
  })
}

fn trusted(question: &Question, reply: &Said) -> Option<String> {
  let Question::Approval(asked) = question else {
    return None;
  };
  let Said::Decision(Decision::Allow { offer: Some(offer) }) = reply else {
    return None;
  };
  match asked.offers.get(*offer)? {
    Offer::Folder(folder) => Some(folder.clone()),
    _ => None,
  }
}

pub(super) fn signed_out(agent: &str) -> Refusal {
  let command = match agent {
    "Codex" => "codex login -c cli_auth_credentials_store=file",
    _ => "claude auth login",
  };
  Refusal {
    kind: FailureKind::SignedOut,
    told: Told::said(format!("{agent} is signed out. Sign in with `{command}`.")),
  }
}

fn named(by: &Begun) -> With {
  With {
    account: by.account.clone(),
    model: by.model.clone(),
    effort: by.effort.clone(),
  }
}
