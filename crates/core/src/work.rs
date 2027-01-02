use std::collections::{BTreeMap, HashMap};
use std::fmt::{self, Write};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use futures_util::future::BoxFuture;
use simpleharness_link::address::Address;
use simpleharness_link::agent::{Checked, Installed};
use simpleharness_link::changes::Returning;
use simpleharness_link::chat::{Begun, ChatId, Message, Now};
use simpleharness_link::commands::Command;
use simpleharness_link::data_folder::Home;
use simpleharness_link::goal::{self, Check, OfGoal, Run};
use simpleharness_link::import::Importable;
use simpleharness_link::later::Times;
use simpleharness_link::messages::{Ask, Messages, Refusal, Reply, Shown, TakenOut, With};
use simpleharness_link::serve::{Service, Window};
use simpleharness_link::settings::Change;
use simpleharness_link::sign_in::SignInTo;
use simpleharness_link::terminal::Wish;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::FailureKind;
use simpleharness_link::visible::seen;
use simpleharness_link::worktree::WorktreeId;

use tokio::sync::mpsc;
use tokio::task::{JoinSet, spawn_blocking};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::agent::search::Searchers;
use crate::agent::{self, Agent, AgentError, Turns};
use crate::browser::{self, Browser};
use crate::clock::{Clock, SystemClock};
use crate::conversation::{BegunFrom, ChatError, Chats, Happened, Reach, ToPlan};
use crate::imports::{Offered, Others};
use crate::keys::{Keys, SystemKeys};
use crate::mcp::Servers;
use crate::scripts::trust::Trust;
use crate::settings::{SettingsStore, folder};
use crate::storage;
use crate::store::Store;
use crate::tasks::{Outputs, TaskError, Tasks};
use crate::terminal;
use crate::times::Rule;
use crate::tools::computer::{self, Computer};
use crate::tools::in_worktrees::keep_empty;
use crate::tools::web_search::WebSearch;
use crate::update::{Ready, Updates};
use crate::worktrees::Worktrees;
use crashes::{Crashes, Reports};
use daily::Daily;
use installing::Installing;
use limits::Limits;
use mover::ToMove;
use notices::{Notices, Notifier, on_computer};
use on_screen::Stopped;
use origins::Origins;
use pages::Pages;
use project::Lists;
use receptions::Receptions;
use refusal::refused;
use room::kit;
use room::{Agents, OfSettings, Parts, Room, Which, begun, can_be_used, prepare_message, prepare_to_wait};
use rooms::{AtDoor, Rooms};
use searching::Searching;
use sign_ins::{SignIns, Way};
use standstill::Standstill;
use storing::{Storing, worked_in};
use terminals::{Terminals, not_ended};
use timekeeper::Timekeeper;
use updating::{Around, Updating, Wanted};
use usage::Usage;
use windows::Windows;
use worktrees::is_to_be_made;

pub mod limits;
pub(crate) mod log;
pub mod notices;
pub mod on_screen;
mod origins;
pub mod pages;
pub mod program;
mod project;
mod reply_picture;
pub use reply_picture::decode_picture;
pub mod crashes;
mod daily;
mod gate;
mod installing;
mod mover;
mod receptions;
mod refusal;
pub(crate) mod remembered;
mod removal;
pub mod room;
mod rooms;
pub mod searching;
mod sign_ins;
mod standstill;
mod storing;
mod terminals;
mod timekeeper;
mod updating;
pub mod usage;
mod windows;
mod worktrees;

const OF_THE_WINDOW: &str = "window";
const MOST_OF_THE_WINDOW: usize = 64 * 1024;
const WITH_ANOTHER: &str = "window with ";

const IMPORT_WAS_SHOWN: &str = "import was shown";
/// The folder of a person can lie on another computer.
const LOOKS_AT_OTHERS: Duration = Duration::from_secs(10);

/// Tests and `prove` put something else there, so that nothing of the person's is touched.
pub struct Means {
  pub keys: Arc<dyn Keys>,
  /// Only for the skills of all projects. Which folder is the person's own is asked of Windows.
  pub home: Option<PathBuf>,
  pub agents: Arc<dyn Agents>,
  pub browser: browser::Options,
  /// `None` for the accounts in the settings.
  pub searchers: Option<Arc<dyn Searchers>>,
  pub usage_not_twice_within: Duration,
  pub notifier: Arc<dyn Notifier>,
  pub clock: Arc<dyn Clock>,
  pub git: Option<PathBuf>,
  pub computer: computer::Means,
  /// `None` where no other version can be installed.
  pub updates: Option<Updates>,
  /// `None` where the data cannot be moved.
  pub storage: Option<storage::Means>,
  pub others: Others,
  /// `None` where nothing is known of the program that could break.
  pub reports: Option<Reports>,
  /// `None` for the shell of the person.
  pub shell: Option<terminal::Shell>,
}

impl Means {
  pub fn of_this_computer() -> Self {
    Self {
      keys: Arc::new(SystemKeys::default()),
      home: std::env::home_dir(),
      agents: Arc::new(OfSettings),
      browser: browser::Options::default(),
      searchers: None,
      usage_not_twice_within: usage::NOT_TWICE_WITHIN,
      notifier: notices::of_this_computer(),
      clock: Arc::new(SystemClock::default()),
      git: None,
      computer: computer::Means::default(),
      updates: Updates::of_this_computer(),
      storage: None,
      others: Others::of_this_person(),
      reports: Reports::of_this_computer(),
      shell: None,
    }
  }
}

/// Dropping it ends everything that runs.
pub struct Work {
  parts: Arc<Parts>,
  store: Arc<Store>,
  rooms: Arc<Rooms>,
  still: Arc<Standstill>,
  timekeeper: Timekeeper,
  updating: Arc<Updating>,
  storing: Arc<Storing>,
  crashes: Arc<Crashes>,
  windows: Arc<Windows>,
  notices: Arc<Notices>,
  origins: Arc<Origins>,
  sign_ins: SignIns,
  installing: Installing,
  receptions: Receptions,
  pictures: reply_picture::Pictures,
  others: Others,
  _finishes: AbortOnDropHandle<()>,
}

impl Work {
  /// Nobody else may use `folder` meanwhile.
  pub async fn open(folder: &Path, means: Means) -> Result<Self, Told> {
    let Means {
      keys,
      home,
      agents,
      browser,
      searchers,
      usage_not_twice_within,
      notifier,
      clock,
      git,
      computer,
      updates,
      storage,
      others,
      reports,
      shell,
    } = means;
    let logs = folder.join("calls");
    let (file, needed) = (folder.join("simpleharness.db"), logs.clone());
    let turns = Turns::of(folder);
    let (small_file, within) = (storage.as_ref().map(|means| means.home.clone()), folder.to_owned());
    let store = spawn_blocking(move || {
      let moved = small_file.map(|home| storage::holds_what_was_moved(&Home::new(home, None), &within));
      let moved = moved.transpose()?.flatten();
      let made = std::fs::create_dir_all(&needed);
      let folder = needed.display().to_string();
      made.map_err(|error| told!("settings.folder", folder, why = &error))?;
      let store = Store::open(&file).map_err(|error| error.told())?;
      // No turn has begun, so what is there was left by a runner that was killed. In a folder that is not ours nothing may go.
      turns.sweep();
      Ok((store, moved))
    });
    let store = store.await.map_err(|_| told!("database.fault_at_start"))?;
    let (store, moved) = store.map_err(Told::whole)?;
    let store = Arc::new(store);
    let settings = SettingsStore::open(store.clone(), keys.clone(), folder).await;
    let settings = Arc::new(settings.map_err(|error| error.told().whole())?);
    let limits = Limits::open(store.clone(), settings.clone()).await;
    let limits = Arc::new(limits.map_err(|error| error.told().whole())?);
    let usage = Usage::open(
      store.clone(),
      settings.clone(),
      agents.clone(),
      limits.clone(),
      usage_not_twice_within,
    );
    let usage = Arc::new(usage.await.map_err(|error| error.told().whole())?);
    let accounts = || Searching::new(settings.clone(), agents.clone(), limits.clone(), usage.clone());
    let search = WebSearch::new(searchers.unwrap_or_else(|| Arc::new(accounts())));
    let still = Standstill::open(store.clone(), clock.now().timestamp()).await;
    let still = Arc::new(still.map_err(|error| error.told().whole())?);
    let updating = Updating::open(updates, folder, store.clone(), settings.clone(), clock.clone()).await;
    let updating = updating.map_err(|error| error.told().whole())?;
    let crashes = Crashes::new(reports, folder, settings.clone());
    let chats = Chats::open_with(store.clone(), clock.clone()).await;
    let chats = chats.map_err(|error| error.told().whole())?;
    let all = chats.all().await.map_err(|error| error.told().whole())?;
    let data = storing::own_data(storage.as_ref(), folder);
    let storing = Storing::new(storage, data.clone());
    storing.begins().await.map_err(Told::whole)?;
    drop(moved);
    removal::sweep(logs.clone(), all.iter().map(|chat| chat.id).collect()).await;

    let chats = Arc::new(chats);
    let worktrees = Arc::new(Worktrees::new(store.clone(), folder.to_owned(), git));
    let listed = chats.clone();
    worktrees.tell(Box::new(move |chat| listed.mark(chat)));
    if let Err(error) = worktrees.forget_unmade().await {
      tracing::warn!(%error, "some worktrees that were never made are still known");
    }
    let finishes = worktrees.clone();
    let finishes = tokio::spawn(async move { finishes.finish().await });

    let (computer, stopped) = Computer::new(computer, chats.clone(), settings.clone());
    let parts = Arc::new(Parts {
      computer,
      chats,
      worktrees,
      servers: Arc::new(Servers::with_count(keys, settings.count_of_tokens())),
      settings,
      agents,
      limits,
      usage,
      browser: Browser::with(browser),
      pages: Arc::new(Pages::default()),
      search: Arc::new(search),
      data,
      logs,
      home,
      outputs: Outputs::default(),
      lists: Lists::default(),
      models: Default::default(),
      trust: Arc::new(Trust::new(store.clone())),
      clock,
      rooms: OnceLock::new(),
    });
    hold_servers_at_work(&parts);
    let notices = Notices::begin(parts.clone(), notifier, store.clone(), &all);
    terminals::ends_what_was_left(store.clone()).await;
    let terminals = Terminals::new(parts.clone(), store.clone(), shell);
    let shown_terminals = terminals.follow();
    let rooms = Arc::new(Rooms::new(parts.clone(), still.clone(), terminals));
    let _ = parts.rooms.set(Arc::downgrade(&rooms));
    let rooms_of_them = Arc::downgrade(&rooms);
    let stops = move || tokio::spawn(stop_all_who_are_stopped_on_the_screen(stopped, rooms_of_them));
    parts.computer.at_the_first_call(stops);
    let origins = Arc::new(Origins::begin(parts.worktrees.clone(), parts.settings.follow()));
    let work = Self {
      windows: Windows::new(
        parts.clone(),
        (rooms.commands(), shown_terminals),
        notices.clone(),
        updating.follow(),
        storing.follow(),
        crashes.follow(),
        origins.clone(),
      ),
      notices,
      origins,
      timekeeper: Timekeeper::begin(
        parts.clone(),
        rooms.clone(),
        still.clone(),
        Daily::new(updating.clone()),
      ),
      updating,
      storing,
      crashes,
      still,
      rooms,
      parts,
      store,
      sign_ins: SignIns::default(),
      installing: Installing::default(),
      receptions: Receptions::default(),
      pictures: Default::default(),
      others,
      _finishes: AbortOnDropHandle::new(finishes),
    };
    let told = work.parts.tell_servers().await;
    told.map_err(|error| error.told().whole())?;
    work.storing.clears_up();
    Ok(work)
  }

  /// Waits until all that runs in the chats is gone, and the browser. The programs of the MCP servers are only told to
  /// end.
  pub async fn close(&self) {
    self.windows.leave_all();
    self.timekeeper.close().await;
    self.parts.lists.forget();
    self.origins.close().await;
    self.parts.servers.set(Vec::new());
    // First, so that none of the turns that end now is followed by an ask.
    self.parts.usage.close().await;
    self.parts.chats.break_off_goals();
    self.rooms.end_all().await;
    self.notices.close_once_all_is_told().await;
    self.crashes.close().await;
    self.parts.browser.close().await;
    self.parts.computer.close().await;
    self.parts.limits.save().await;
    self.parts.usage.save().await;
    self.still.save().await;
    self.parts.settings.settle().await;
  }

  pub fn take_update(&self) -> Option<Ready> {
    self.updating.take_ready()
  }

  pub async fn take_ready_to_move(&self) -> Option<ToMove> {
    let ready = self.storing.take_ready()?;
    let settings = (*self.parts.settings.now()).clone();
    let chats = self.parts.chats.all().await.unwrap_or_default();
    let chats = chats.into_iter().map(|chat| Shown { chat, commands: 0 });
    let remembered = remembered::find(&self.store, OF_THE_WINDOW).await;
    Some(ToMove {
      ready,
      settings,
      chats: chats.collect(),
      remembered: remembered.unwrap_or_default(),
    })
  }

  async fn stop_everything(&self, window: &Window<Messages>) -> Result<(), Refusal> {
    self.still.begins(self.windows.number(window));
    let stand_still = || {
      self.still.while_it_lasts(|| {
        let working = self.parts.chats.working();
        working.iter().for_each(|chat| chat.stands_still());
      })
    };
    stand_still();
    let (stopped, ()) = tokio::join!(self.rooms.stop_all(), self.still.save());
    // Who had looked at the clock before this can have let one go in the meantime.
    stand_still();
    stopped
  }

  async fn send_now(&self, door: AtDoor, chat: ChatId, which: Which) -> Result<bool, Refusal> {
    let chats = &self.parts.chats;
    if !is_to_be_made(&chats.listed(chat).await?) {
      let send = async |room: &Room, given_up: &CancellationToken| room.send_now(which, given_up).await;
      return self.rooms.begin_at(door, send).await;
    }
    self.has_project(chat).await?;
    let chat = chats.chat(chat).await?;
    let begins = which.send(&chat)?;
    if begins == Some(true) {
      Rooms::begin_beside(door, chat);
    }
    Ok(begins.is_some())
  }

  fn somebody_is_there(&self, window: &Window<Messages>) {
    if self.still.lasts() {
      let window = self.windows.number(window);
      self.still.ends_for(window, self.parts.clock.now().timestamp());
    }
  }

  async fn reply(&self, window: &Window<Messages>, ask: Ask) -> Result<Reply, Refusal> {
    if is_of_somebody_there(&ask) {
      self.somebody_is_there(window);
      // It would be ended a moment later, and the window that has said it is about to close.
      if self.updating.is_installing() && !matches!(ask, Ask::Follow) {
        return Err(refused(told!("update.installs")));
      }
      if self.storing.is_moving() && !matches!(ask, Ask::Follow) {
        return Err(refused(told!("storage.moves")));
      }
    }
    let Parts {
      chats,
      settings,
      servers,
      ..
    } = &*self.parts;
    let steer = matches!(ask, Ask::Steer { .. });
    match ask {
      Ask::Follow => {
        self.crashes.look().await;
        self.windows.follow(window).await?;
      }

      Ask::Change(change) => return self.change(change).await.map(Reply::Changed),
      Ask::Standing(account) => {
        let agent = self.agent(&account, no_browser()).await?;
        let look = while_there(window, async { Ok(agent.look().await) }).await?;
        let settings = settings.now();
        let of_account = settings.account(&account).zip(look.version);
        return Ok(Reply::Standing(Checked {
          installed: of_account.map(|(account, version)| Installed {
            trial: self.updating.trial(&account.agent, &version),
            version,
          }),
          standing: look.standing.map_err(Refusal::from),
        }));
      }
      Ask::Models(account) => {
        let listing = self
          .parts
          .settings
          .now()
          .account(&account)
          .map(|own| self.parts.models.for_account(own));
        let agent = self.agent(&account, no_browser()).await?;
        let models = while_there(window, async {
          let result = agent.models().await;
          if let Some(listing) = listing {
            listing.update(result.as_ref().ok().cloned());
          }
          match result {
            Err(AgentError::ModelsUnsaid { documented, .. }) => Ok(Reply::DocumentedModels(documented)),
            models => Ok(Reply::Models(models?)),
          }
        });
        return models.await;
      }
      Ask::Usage { account, again } => {
        if settings.now().account(&account).is_none() {
          return Err(refused(told!("account.gone")));
        }
        self.parts.usage.ask(&account, again);
      }
      Ask::ClaudeLogins => {
        let methods = self.parts.agents.claude_logins(self.parts.data.folder());
        return while_there(window, async { Ok(Reply::LoginMethods(methods.await)) }).await;
      }
      ref request @ (Ask::SignIn(ref account) | Ask::SignInWith(ref account, _)) => {
        let method = match request {
          Ask::SignInWith(_, method) => Some(*method),
          _ => None,
        };
        let sign_in = async |way: Way| Ok(self.agent(account, way.browser()).await?.sign_in_with(method).await?);
        self
          .sign_ins
          .run(SignInTo::Account(account.clone()), window, sign_in)
          .await?;
        self.parts.models.forget(account);
      }
      Ask::CancelSignIn(account) => self.sign_ins.end(&SignInTo::Account(account)).await,
      Ask::Receive(port) => return Ok(Reply::Receives(self.receptions.open(window, port).await?)),
      Ask::StopReceiving(reception) => self.receptions.close(reception),
      Ask::ShowBrowser { visit, page } => self.receptions.answer(window, visit, page),
      Ask::BrowserCameBack { port, path } => {
        return Ok(Reply::Handed(self.sign_ins.comes_back(window, port, &path).await?));
      }
      Ask::HowToInstall(install) => return Ok(Reply::HowToInstall(install.command())),
      Ask::Install(install) => {
        let gate = self.rooms.gate();
        let pass = gate.enters().ok_or_else(|| refused(told!("update.installs")))?;
        let installs = self.parts.agents.installs(install, self.parts.data.folder().to_owned());
        let installs = async move {
          let _pass = pass;
          installs.await
        };
        return Ok(Reply::Installed(self.installing.run(install.program, installs).await?));
      }

      Ask::Reconnect(server) => servers.reconnect(&server),
      Ask::SignInToServer(server) => {
        let sign_in = async |way: Way| Ok(servers.sign_in(&server, &way.browser()).await?);
        self
          .sign_ins
          .run(SignInTo::Server(server.clone()), window, sign_in)
          .await?;
      }
      Ask::CancelSignInToServer(server) => self.sign_ins.end(&SignInTo::Server(server)).await,
      Ask::SignOutOfServer(server) => {
        let _nobody = self.sign_ins.close(SignInTo::Server(server.clone())).await;
        servers.sign_out(&server).await?;
      }

      Ask::SwitchServer { chat, server, on } => {
        if settings.now().server(&server).is_none() {
          return Err(refused(told!("server.gone", name = server)));
        }
        chats.switch_server(chat, &server, on).await?;
        self.parts.tell_servers().await?;
      }
      Ask::ServersOfNewChat(names) => self.windows.holds_servers(window, names),

      Ask::Begin { project, mode, servers } => {
        let chat = self.begin_chat(&project, mode, false, None, servers).await?;
        self.remember_choice(&project, false).await;
        return Ok(Reply::Begun(chat));
      }
      Ask::BeginDraft {
        project,
        in_worktree,
        servers,
      } => {
        return self
          .begin_chat(&project, None, in_worktree, None, servers)
          .await
          .map(Reply::Begun);
      }
      Ask::Rename { chat, title } => chats.rename(chat, &title).await?,
      Ask::PutAway { chat, away } => {
        chats.put_away(chat, away).await?;
        if away {
          self.rooms.releases_all_of(chat).await?;
          if !chats.chat(chat).await?.is_answering() {
            self.rooms.gives_mail_back(chat, &told!("mail.put_away")).await?;
          }
        }
      }
      Ask::ReleaseFile(file) => self.rooms.releases_for_the_person(file).await?,
      Ask::RemoveMail { chat, untold } => {
        self
          .rooms
          .gives_one_back(chat, Some(untold), &told!("mail.removed"))
          .await?;
      }
      Ask::Delete(chat) => self.delete(chat, BTreeMap::new()).await?,
      Ask::DeleteWithWorktrees { chat, seen } => self.delete(chat, seen).await?,

      Ask::Worktrees(project) => {
        if settings.now().project(&project).is_none() {
          return Err(refused(told!("project.not_in_settings", folder = project)));
        }
        let possible = while_there(window, async { Ok(self.parts.worktrees.possible(&project).await) });
        return possible.await.map(Reply::Worktrees);
      }
      Ask::BeginInWorktree {
        project,
        mode,
        from,
        servers,
      } => {
        let chat = self.begin_chat(&project, mode, true, from.as_deref(), servers).await?;
        self.remember_choice(&project, true).await;
        return Ok(Reply::Begun(chat));
      }
      Ask::LookAtWorktree(worktree) => {
        let look = while_there(window, self.look_at_worktree_for_a_while(worktree));
        return look.await.map(|look| Reply::Worktree(Box::new(look)));
      }
      Ask::WorktreesOfChat(chat) => {
        let looks = while_there(window, self.worktrees_of_chat(chat));
        return looks.await.map(Reply::WorktreesOfChat);
      }
      Ask::AllWorktrees => return self.all_worktrees().await.map(Reply::AllWorktrees),
      Ask::WorktreesInProject(project) => {
        let looks = while_there(window, self.worktrees_in_project(&project));
        return looks.await.map(Reply::WorktreesInProject);
      }
      Ask::LookAtMadeWithGit { project, folder } => {
        let look = while_there(window, self.look_at_made_with_git(&project, &folder));
        return look.await.map(|stand| Reply::MadeWithGit(Box::new(stand)));
      }
      Ask::RemoveWorktree { worktree, seen } => {
        let branches = self.remove_worktree(worktree, &seen).await?;
        return Ok(Reply::WorktreeRemoved(branches));
      }
      Ask::ForgetWorktree(worktree) => self.forget_worktree(worktree).await?,
      Ask::RestoreWorktree(worktree) => self.restore_worktree(worktree).await?,

      Ask::Open { chat, after, look } => {
        let last = self.windows.open(window, chat, after, look).await?;
        return Ok(Reply::Opened(last));
      }
      Ask::Close { chat, look } => self.windows.close(window, chat, look).await,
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
        says_something(&message)?;
        let mut door = self.rooms.door_to_begin(chat).await?;
        let listed = chats.listed(chat).await?;
        // A command in JavaScript cannot wait in the chat, so its answer waits for the worktree.
        let can_wait = !matches!(message.command, Some(Command::Script { .. }));
        if is_to_be_made(&listed) && can_wait {
          self.say_first(door, &listed, message, &with, place).await?;
        } else {
          if is_to_be_made(&listed) {
            self.can_run_first(&listed, &message, &with, &door.given_up).await?;
          }
          door.called = Some(Message {
            text: message.text.clone(),
            images: Vec::new(),
            command: message.command.clone(),
            device: None,
          });
          let say = async |room: &Room, given_up: &CancellationToken| {
            room
              .say_at(message, &with, place, steer, thinking_since, given_up)
              .await
          };
          self.rooms.begin_at(door, say).await?;
        }
      }
      Ask::TakeOut { chat, waiting } => {
        let chat = chats.chat(chat).await?;
        if let Some((message, by, times)) = chat.take_planned_out(waiting).await? {
          return Ok(Reply::TookOut(Some(taken_out(message, by, Some(times)))));
        }
        let holder = self.windows.number(window);
        let taken = chat.take_into_box(waiting, holder, window.gone()).await?;
        if taken.is_none() && chat.has_entered(waiting) {
          return Ok(Reply::AgentHasIt);
        }
        return Ok(Reply::TookOut(taken.map(|(message, by)| taken_out(message, by, None))));
      }
      Ask::LetGo { chat, waiting } => {
        let holder = self.windows.number(window);
        chats.chat(chat).await?.let_go(waiting, Some(holder));
      }
      // Without a room: its project may be gone, and what the person has written must not go with it.
      Ask::PutBack {
        chat,
        waiting,
        mut message,
        with,
        once,
      } => {
        says_something(&message)?;
        let chat = chats.chat(chat).await?;
        if chat.went_back(once).await.is_some() {
          return Ok(Reply::WentBackBefore);
        }
        prepare_to_wait(&mut message, &CancellationToken::new()).await?;
        let by = match chat.taken_out(waiting) {
          Some(by) => by,
          None => begun(&settings.now(), &with)?,
        };
        chat.put_back_once(waiting, once, message, by).await?;
      }
      Ask::PutBackChanged {
        chat: id,
        waiting,
        mut message,
        with,
        once,
      } => {
        let chat = chats.chat(id).await?;
        if let Some(answer) = chat.went_back(once).await {
          return answer.map(|()| Reply::WentBackBefore);
        }
        let ready = async {
          says_something(&message)?;
          self.can_be_used(id, &message).await?;
          prepare_message(&mut message, &CancellationToken::new()).await?;
          begun(&settings.now(), &with)
        };
        let changed = ready.await.map(|by| (message, by));
        let holder = self.windows.number(window);
        chat.put_back_changed(waiting, once, holder, changed).await??;
      }
      Ask::SendNow { chat, waiting } => {
        let door = self.rooms.door_to_begin(chat).await?;
        self.send_now(door, chat, Which::Waiting(waiting)).await?;
      }
      Ask::SendFirst { chat } => {
        if !chats.chat(chat).await?.has_first_to_send() {
          return Ok(Reply::SentFirst(false));
        }
        self.somebody_is_there(window);
        // First, so that nothing has happened to the chat if it is refused.
        let door = self.rooms.door_to_begin(chat).await?;
        if chats.listed(chat).await?.put_away {
          chats.put_away(chat, false).await?;
        }
        return self.send_now(door, chat, Which::First).await.map(Reply::SentFirst);
      }
      Ask::TellNow { chat, untold, with } => {
        let tell =
          async |room: &Room, given_up: &CancellationToken| room.tell_now(untold, with.as_ref(), given_up).await;
        self.rooms.begin(chat, tell).await?;
      }
      Ask::Plan {
        chat,
        mut message,
        with,
        when,
      } => {
        says_something(&message)?;
        self.has_project(chat).await?;
        self.can_be_used(chat, &message).await?;
        prepare_message(&mut message, &CancellationToken::new()).await?;
        let now = self.parts.clock.now();
        let to_plan = ToPlan {
          message,
          by: begun(&settings.now(), &with)?,
          rule: Rule::of(&when, &now).map_err(ChatError::Later)?,
          agent: None,
        };
        chats.chat(chat).await?.plan(to_plan, &now).await?;
      }
      Ask::HoldPlanned { chat, planned } => {
        let holder = self.windows.number(window);
        let chat = chats.chat(chat).await?;
        let held = chat.hold_planned(planned, holder).await?;
        if held.is_some() {
          let window = window.clone();
          tokio::spawn(async move {
            tokio::select! {
              () = window.gone() => chat.let_go_planned(planned, holder),
              () = chat.is_let_go(planned, holder) => {}
            }
          });
        }
        return Ok(Reply::TookOut(
          held.map(|(message, by, times)| taken_out(message, by, Some(times))),
        ));
      }
      Ask::LetGoPlanned { chat, planned } => {
        let holder = self.windows.number(window);
        chats.chat(chat).await?.let_go_planned(planned, holder);
      }
      Ask::ChangePlanned {
        chat,
        planned,
        mut message,
        with,
        when,
      } => {
        says_something(&message)?;
        self.can_be_used(chat, &message).await?;
        prepare_message(&mut message, &CancellationToken::new()).await?;
        let (holder, now) = (self.windows.number(window), self.parts.clock.now());
        let by = begun(&settings.now(), &with)?;
        let chat = chats.chat(chat).await?;
        chat
          .change_planned(planned, holder, message, by, when.as_ref(), &now)
          .await?;
      }
      Ask::SayInstead {
        thinking_since,
        chat,
        of,
        message,
        with,
      } => {
        says_something(&message)?;
        match &message.command {
          Some(Command::Compact) => return Err(refused(told!("compact.not_instead"))),
          Some(Command::Script { name, .. }) => return Err(refused(told!("script.not_instead", name))),
          _ => {}
        }
        let say_instead = async |room: &Room, given_up: &CancellationToken| {
          room.say_instead(of, message, &with, thinking_since, given_up).await
        };
        self.rooms.begin(chat, say_instead).await?;
      }
      Ask::TryAgain { chat, with } => {
        let try_again = async |room: &Room, given_up: &CancellationToken| room.try_again(&with, given_up).await;
        self.rooms.begin(chat, try_again).await?;
      }
      Ask::GoBack { chat, before } => {
        let went_back = self.go_back(chat, before, Vec::new()).await;
        return went_back.map(|(message, _)| Reply::WentBack(message));
      }
      Ask::FilesOfGoingBack { chat, before } => {
        let reach = self.reach(chat).await?;
        let chat = chats.chat(chat).await?;
        let files = while_there(window, async { Ok(chat.files_of_going_back(before, reach).await?) });
        return files.await.map(Reply::FilesOfGoingBack);
      }
      Ask::GoBackWithFiles { chat, before, files } => {
        let (message, stay_after_all) = self.go_back(chat, before, files).await?;
        return Ok(Reply::WentBackWithFiles {
          message,
          stay_after_all,
        });
      }
      Ask::BeginFrom { chat, until } => {
        self.has_project(chat).await?;
        let BegunFrom { chat, left_out } = chats.begin_from(chat, until).await?;
        self.told_servers().await;
        return Ok(Reply::BegunFrom { chat, left_out });
      }
      // Always through the room: one that is made at this moment could still have the old mode.
      Ask::Mode { chat, mode } => {
        let set_mode = async |room: &Room, _: &CancellationToken| room.set_mode(mode).await;
        if is_to_be_made(&chats.listed(chat).await?) {
          chats.set_mode(chat, mode).await?;
          // Its room may be coming, with the old one.
          if chats.chat(chat).await?.is_answering() {
            let _ = self.rooms.enter(chat, set_mode).await;
          }
        } else {
          self.rooms.enter(chat, set_mode).await?;
        }
      }
      Ask::Answer { chat, question, reply } => match self.rooms.there(chat) {
        Some(room) => room.answer(question, reply).await?,
        None => chats.chat(chat).await?.answer(question, reply)?,
      },
      Ask::Stop(chat) => {
        self.pictures.stop(Some(chat));
        self.rooms.stop(chat).await;
        // For a chat that is not there this is refused.
        chats.chat(chat).await?;
      }
      Ask::StopHelper { chat, helper } => {
        if let Some(room) = self.rooms.there(chat) {
          room.stop_helper(helper).await;
        }
      }
      Ask::GoOnHelper { chat, helper, with } => {
        let go_on =
          async |room: &Room, given_up: &CancellationToken| room.go_on_helper(helper, with.as_ref(), given_up).await;
        self.rooms.begin(chat, go_on).await?;
      }
      Ask::Goal { chat, does } => match does {
        OfGoal::GoOn(ref with) => {
          let by = begun(&settings.now(), with)?;
          let go_on = async |room: &Room, _: &CancellationToken| Ok(room.chat().change_goal(does, Some(by)).await?);
          self.rooms.begin(chat, go_on).await?;
        }
        OfGoal::CheckWith(Check::Command(run)) => {
          let command = run.command.trim().to_owned();
          if command.is_empty() {
            return Err(refused(told!("goal.no_command")));
          }
          let check = OfGoal::CheckWith(Check::Command(Run { command, ..run }));
          chats.chat(chat).await?.change_goal(check, None).await?;
        }
        does => chats.chat(chat).await?.change_goal(does, None).await?,
      },
      Ask::CommandsThatRan(chat) => {
        let listed = chats.listed(chat).await?;
        let folder = Path::new(kit::folder_of(&listed));
        let ran = chats.chat(chat).await?.commands_that_ran(folder).await?;
        return Ok(Reply::CommandsThatRan(ran));
      }
      Ask::StopTask { chat, task } => {
        if let Some(room) = self.rooms.there(chat) {
          // Otherwise it fails only if there is no such task, and then nothing of it runs.
          if let Err(TaskError::NotEnded(names)) = room.tasks().stop(task).await {
            return Err(not_ended(&names));
          }
        }
      }
      Ask::Terminal { chat, wish } => {
        let terminals = self.rooms.terminals();
        let answer = match wish {
          Wish::Look(look) => while_there(window, async { Ok(terminals.look(window, chat, look).await) }).await?,
          wish => terminals.wish(&self.rooms, chat, wish).await?,
        };
        return Ok(Reply::Terminal(answer));
      }
      Ask::Output {
        chat,
        task,
        begun,
        from,
      } => {
        // Not the room itself, which would stay for as long as this waits.
        let tasks = self.rooms.there(chat).map(|room| room.tasks().clone());
        let is_it = |tasks: &Tasks| begun.is_none() || tasks.get(task).map(|task| task.begun) == begun;
        let Some(tasks) = tasks.filter(is_it) else {
          return Ok(Reply::Output(None));
        };
        let printed = while_there(window, async { Ok(tasks.output(task, from).await) });
        return printed.await.map(Reply::Output);
      }
      Ask::ReplyPicture {
        chat,
        entry,
        helper,
        address,
        show,
      } => {
        let by = reply_picture::Writer { chat, entry, helper };
        let picture = self.reply_picture(by, address, show).await;
        return Ok(Reply::ReplyPicture(picture));
      }
      Ask::Picture { chat, name } => {
        let picture = chats.chat(chat).await?.picture(&name).await?;
        return Ok(Reply::Picture(picture));
      }

      Ask::RefreshChanges(chat) => chats.chat(chat).await?.refresh_changes(),
      Ask::FileChange { chat, path } => {
        let change = chats.chat(chat).await?.file_change(&path).await?;
        return Ok(Reply::FileChange(change));
      }
      Ask::Folder(path) => {
        let found = while_there(window, async { Ok(folder::find(path).await?) });
        return found.await.map(Reply::Folder);
      }
      Ask::Folders(path) => {
        let projects = &self.parts.settings.now().projects;
        let projects = projects.iter().map(|project| project.folder.clone()).collect();
        let found = while_there(window, project::folders::inside(path, projects)).await?;
        return Ok(Reply::Folders(Box::new(found)));
      }
      Ask::NewFolder { within, name } => {
        return project::folders::make(within, name).await.map(Reply::Folder);
      }
      Ask::Surroundings(project) => {
        let surroundings = while_there(window, project::surroundings(&self.parts, project));
        return surroundings.await.map(Reply::Surroundings);
      }
      Ask::File { project, path } => {
        let page = while_there(window, project::page(&self.parts, project, path));
        return page.await.map(Reply::File);
      }
      Ask::Find {
        project,
        letters,
        changed,
        reads_again,
      } => {
        let found = while_there(
          window,
          project::find(&self.parts, project, letters, changed, reads_again),
        );
        return found.await.map(Reply::Found);
      }
      Ask::Commands(project) => {
        let commands = while_there(window, project::commands(&self.parts, project));
        return commands.await.map(Reply::Commands);
      }

      Ask::Scripts(project) => {
        let scripts = while_there(window, project::scripts(&self.parts, project));
        return scripts.await.map(Reply::Scripts);
      }
      Ask::PrepareScriptFolder(project) => {
        let folder = project::prepare_scripts(&self.parts, project).await?;
        return Ok(Reply::Changed(Some(folder)));
      }
      Ask::NewScript { project, name } => {
        let file = project::new_script(&self.parts, project, name).await?;
        return Ok(Reply::Changed(Some(file)));
      }
      Ask::TakeBackScript { project, name } => project::take_back(&self.parts, project, &name).await?,

      Ask::Remember(value) => {
        remembered::keep(&self.store, OF_THE_WINDOW, of_a_window(&value)?).await?;
      }
      Ask::Remembered => {
        let value = remembered::find(&self.store, OF_THE_WINDOW).await?;
        return Ok(Reply::Remembered(value));
      }
      Ask::RememberWith { computer, value } => {
        let name = format!("{WITH_ANOTHER}{computer}");
        match value {
          Some(value) => remembered::keep(&self.store, &name, of_a_window(&value)?).await?,
          None => remembered::forget_all_that_begin_with(&self.store, &name).await?,
        }
      }
      Ask::RememberedWith(computer) => {
        let value = remembered::find(&self.store, &format!("{WITH_ANOTHER}{computer}")).await?;
        return Ok(Reply::Remembered(value));
      }
      Ask::ForgetOthers => remembered::forget_all_that_begin_with(&self.store, WITH_ANOTHER).await?,

      Ask::LooksAt(chat) => self.windows.looks_at(window, chat),
      Ask::IsUsed { is_elsewhere } => self.windows.is_used(window, is_elsewhere),
      Ask::FollowOrigins => self.windows.follows_origins(window),
      Ask::ShowNotice {
        computer,
        name,
        chat,
        notice,
        mark,
      } => {
        if let Some(at) = Address::on(&computer, chat) {
          let notice = notice.map(|notice| on_computer(notice, &name));
          self.notices.of_another(at, mark, notice);
        }
      }
      Ask::NoticesOf(computer) => return Ok(Reply::Notices(self.notices.shown_of(computer).await)),
      Ask::NoticesOver(shown) => return Ok(Reply::Notices(self.notices.over(window, shown).await)),
      Ask::Suggest { chat, reply } => {
        if settings.now().general.suggest_next && !self.still.lasts() {
          let rooms = self.rooms.clone();
          // The first look at a long chat takes a moment, and the window has nothing to wait for.
          tokio::spawn(async move {
            if let Err(why) = rooms.suggests(chat, reply).await {
              tracing::info!(chat, kind = ?why.kind, "no next message is suggested");
            }
          });
        }
      }
      Ask::StopSuggesting(chat) => chats.chat(chat).await?.stops_suggestion(),

      Ask::PageSays { call, answer } => self.parts.pages.says(window, call, answer),
      Ask::PageWaits {
        call,
        for_person,
        until,
      } => self.parts.pages.waits(window, call, for_person, until),

      Ask::StopAll => {
        self.pictures.stop(None);
        self.stop_everything(window).await?;
      }
      Ask::KeepWorking => self.still.ends(self.parts.clock.now().timestamp()),

      Ask::LookForUpdate => while_there(window, self.updating.look()).await?,
      Ask::Update {
        version,
        stops_everything,
      } => {
        if self.storing.is_under_way() {
          return Err(refused(told!("storage.under_way")));
        }
        let around = self.around(window);
        self.updating.update(around, &version, stops_everything)?;
      }
      Ask::UpdateTo {
        version,
        stops_everything,
        by_itself,
      } => {
        if self.storing.is_under_way() {
          return Err(refused(told!("storage.under_way")));
        }
        let wanted = Wanted {
          version,
          stops_everything,
          by_itself,
        };
        while_there(window, self.updating.update_to(self.around(window), wanted)).await?;
      }
      Ask::DoNotUpdate => self.updating.take_back(),
      Ask::SawWhatChanged => self.updating.saw_what_changed().await,

      Ask::CountData => self.storing.counts()?,
      Ask::LookAtFolder(folder) => {
        let looks = while_there(window, self.storing.looks(folder, worked_in(&settings.now())));
        return looks.await.map(Reply::Target);
      }
      Ask::MoveData { to, stops_everything } => {
        if self.updating.is_under_way() {
          return Err(refused(told!("storage.updates")));
        }
        let worked_in = worked_in(&settings.now());
        self
          .storing
          .moves(self.around(window), to, worked_in, stops_everything)?;
      }
      Ask::DoNotMove => self.storing.take_back(),
      Ask::LeavesData => {}
      Ask::SawNotMoved => self.storing.saw_not_moved(),

      Ask::Importable { at_start } => {
        let found = while_there(window, self.importable(at_start)).await?;
        return Ok(Reply::Importable(found));
      }
      Ask::SawImport => remembered::keep(&self.store, IMPORT_WAS_SHOWN, true.to_string()).await?,
      Ask::Import(ids) => return self.import(&ids).await.map(Reply::Imported),
      Ask::SendCrash { crash, always } => while_there(window, self.crashes.send(crash, always)).await?,
      Ask::ForgetCrash(number) => self.crashes.forget(&number).await,
    }
    Ok(Reply::Done)
  }

  fn around(&self, window: &Window<Messages>) -> Around {
    // So that it is known as one that is there.
    self.windows.number(window);
    Around {
      rooms: self.rooms.clone(),
      windows: self.windows.clone(),
    }
  }

  async fn has_project(&self, chat: ChatId) -> Result<(), Refusal> {
    let project = self.parts.chats.listed(chat).await?.project;
    match self.parts.settings.now().project(&project) {
      Some(_) => Ok(()),
      None => Err(refused(told!("project.removed", folder = project))),
    }
  }

  async fn can_be_used(&self, chat: ChatId, message: &Message) -> Result<(), Refusal> {
    if let Some(Command::Script { name, .. }) = &message.command {
      return Err(refused(told!("script.not_later", name)));
    }
    let listed = self.parts.chats.listed(chat).await?;
    let made = listed.worktree.as_ref().filter(|_| !is_to_be_made(&listed));
    if let (Some(Command::Skill { .. }), Some(worktree)) = (&message.command, made) {
      self.parts.worktrees.still_there(worktree.id).await?;
    }
    let folder = made.map_or(&*listed.project, |_| kit::folder_of(&listed));
    let trusted = kit::trusted(&self.parts.settings.now(), &listed.project);
    let mut commands = kit::commands(&self.parts, folder, trusted);
    commands.worktree = made.map(|worktree| kit::in_worktree(&listed.project, worktree));
    can_be_used(commands, message).await
  }

  async fn agent(&self, account: &str, browser: agent::Browser) -> Result<Arc<dyn Agent>, Refusal> {
    Ok(self.parts.agent(account, browser).await?)
  }

  async fn go_back(&self, chat: ChatId, before: u64, files: Vec<String>) -> Result<(Message, Vec<Returning>), Refusal> {
    let files = files.into_iter().collect();
    let go_back = async |room: Option<&Room>| match room {
      Some(room) => room.go_back(before, files).await,
      None => {
        let reach = self.reach(chat).await?;
        let chat = self.parts.chats.chat(chat).await?;
        Ok(chat.go_back(before, files, reach, |_| ()).await?)
      }
    };
    self.rooms.alone(chat, go_back).await
  }

  async fn reach(&self, chat: ChatId) -> Result<Option<Reach>, Refusal> {
    let listed = self.parts.chats.listed(chat).await?;
    let worktree = listed.worktree.as_deref();
    Ok(kit::reach(&self.parts, &listed.project, kit::folder_of(&listed), worktree).await)
  }

  async fn change(&self, change: Change) -> Result<Option<String>, Refusal> {
    // Somebody may be about to sign in to what goes now, or begin to while it goes. What they would get by it would
    // stay behind, and their program has files open in the folder of the account.
    let going = match &change {
      Change::RemoveAccount(account) => Some(SignInTo::Account(account.clone())),
      Change::RemoveServer(server) | Change::ChangeServer { server, .. } => Some(SignInTo::Server(server.clone())),
      _ => None,
    };
    let _nobody = match going {
      Some(going) => Some(self.sign_ins.close(going).await),
      None => None,
    };
    let api = match &change {
      Change::Api { name, .. } => Some(name.clone()),
      _ => None,
    };
    let new_key = match &change {
      Change::AccountKey { account, .. } => Some(account.clone()),
      _ => None,
    };
    let quiet = match &change {
      Change::AccountKey { account, .. } | Change::RemoveAccount(account) => {
        Some((account.clone(), self.parts.usage.quiet(account).await))
      }
      _ => None,
    };
    let suggests_no_more = matches!(change, Change::SuggestNext(false));
    let reports_otherwise = matches!(change, Change::CrashReports(_));
    let removed = match &change {
      Change::RemoveProject(project) => Some(project.clone()),
      _ => None,
    };
    let looks_for_updates = match change {
      Change::LooksForUpdates(looks) => Some(looks),
      _ => None,
    };
    match looks_for_updates {
      Some(true) => self.updating.may_send_again(),
      Some(false) => self.updating.sends_nothing_more().await,
      None => {}
    }
    let choosing = match reports_otherwise {
      true => Some(self.crashes.chooses().await),
      false => None,
    };
    let added = self.parts.settings.change(change).await;
    drop(choosing);
    if looks_for_updates.is_some() {
      self.updating.is_switched().await;
    }
    let added = added?;
    if let Some(name) = api {
      self.parts.models.forget_api(&name);
    }
    if let Some((account, quiet)) = quiet {
      quiet.renew();
      self.parts.models.forget(&account);
    }
    if let Some(account) = new_key {
      self.parts.limits.renew(&account);
    }
    self.told_servers().await;
    if reports_otherwise {
      self.crashes.look().await;
    }
    if suggests_no_more {
      self.parts.chats.forget_suggestions().await?;
    }
    if let Some(project) = removed {
      self.rooms.stop_project(&project).await;
      self.parts.trust.take_back_all_of(&project).await?;
    }
    Ok(added)
  }

  async fn importable(&self, at_start: bool) -> Result<Importable, Refusal> {
    if at_start && remembered::find(&self.store, IMPORT_WAS_SHOWN).await? == Some(true) {
      return Ok(Importable::default());
    }
    match self.offered().await {
      Ok((offered, unread)) if !at_start => Ok(Offered::list(offered, unread)),
      Ok((offered, _)) if offered.iter().any(|one| one.found.can_be_imported()) => {
        Ok(Offered::list(offered, Vec::new()))
      }
      Err(refusal) if !at_start => Err(refusal),
      _ => Ok(Importable::default()),
    }
  }

  async fn offered(&self) -> Result<(Vec<Offered>, Vec<Told>), Refusal> {
    let (others, settings) = (self.others.clone(), self.parts.settings.now());
    let folders = settings
      .projects
      .iter()
      .map(|project| project.folder.clone())
      .collect::<Vec<_>>();
    let parts = self.parts.clone();
    let look = spawn_blocking(move || {
      let opened = parts.settings.opened_servers();
      others.look(&folders).offered(&settings.servers, &opened)
    });
    let looked = timeout(LOOKS_AT_OTHERS, look).await.ok().and_then(Result::ok);
    looked.ok_or_else(|| refused(told!("import.no_answer")))
  }

  async fn import(&self, ids: &[String]) -> Result<Vec<Told>, Refusal> {
    let (offered, _) = self.offered().await?;
    let chosen: Vec<Offered> = offered.into_iter().filter(|one| ids.contains(&one.found.id)).collect();
    let mut told = Vec::new();
    if chosen.len() < ids.len() {
      told.push(told!("import.changed"));
    }
    for one in chosen {
      let name = one.found.name.clone();
      let Some(form) = one.into_form(&self.parts.settings.now().servers) else {
        continue;
      };
      if let Err(error) = self.parts.settings.change(Change::AddServer(form)).await {
        told.push(told!("import.not_added", name, why = error.told().whole()));
      }
    }
    self.told_servers().await;
    Ok(told)
  }

  /// For what is done already, whatever becomes of this.
  async fn told_servers(&self) {
    if let Err(error) = self.parts.tell_servers().await {
      tracing::warn!(%error, "the MCP servers are not told what has changed");
    }
  }

  fn only_works_in(&self, chat: ChatId, worktree: &str) -> Result<(), Refusal> {
    match self.rooms.others_work_in(worktree.as_ref(), &[chat]) {
      true => Err(rooms::busy()),
      false => Ok(()),
    }
  }

  async fn delete(&self, chat: ChatId, seen: BTreeMap<WorktreeId, String>) -> Result<(), Refusal> {
    let Parts {
      chats, logs, worktrees, ..
    } = &*self.parts;
    // Before the agent in it is stopped for nothing.
    for (worktree, _) in self.goes_with(chat, &seen).await? {
      self.only_works_in(chat, &worktrees.row(worktree).await?.top)?;
    }
    let held = chats.between().held().borrow().clone();
    let delete = async || {
      chats.chat(chat).await?.stop().await;
      let go = self.goes_with(chat, &seen).await?;
      let mut nobody = Vec::new();
      for (worktree, seen) in &go {
        let row = worktrees.row(*worktree).await?;
        nobody.push(keep_empty(row.top.as_ref()).ok_or_else(rooms::busy)?);
        self.only_works_in(chat, &row.top)?;
        worktrees.can_go(*worktree, seen).await?;
      }
      for (worktree, seen) in go {
        worktrees.remove(worktree, seen).await?;
      }
      // First, for once the chat is gone nobody knows any more which ones were its.
      removal::forget_sessions(&self.store, chat).await?;
      self.rooms.gives_mail_back(chat, &told!("mail.deleted")).await?;
      Ok(chats.delete(chat).await?)
    };
    self.rooms.close(chat, delete).await?;
    self.told_servers().await;
    let held: Vec<_> = held.into_iter().filter(|file| file.chat == chat).collect();
    self.rooms.are_free(&held).await;
    if let Err(error) = worktrees.forget_unused().await {
      tracing::warn!(%error, chat, "the worktree of a deleted chat is still known");
    }
    removal::remove_log(logs, chat).await;
    if let Err(error) = self.store.clear_log().await {
      tracing::warn!(%error, chat, "some of a deleted chat stays until the runner ends");
    }
    Ok(())
  }
}

impl Service for Work {
  type Talk = Messages;

  fn answer<'a>(&'a self, window: &'a Window<Messages>, ask: Ask) -> BoxFuture<'a, Result<Reply, Refusal>> {
    Box::pin(async move {
      let what = name(&ask);
      let reply = self.reply(window, ask).await;
      if let Err(Refusal { kind, .. }) = &reply
        // That is no fault, and each window asks it of all agents.
        && !matches!(kind, FailureKind::NotInstalled | FailureKind::SignedOut)
      {
        tracing::info!(ask = what, ?kind, "a window was refused something");
      }
      reply
    })
  }

  fn is_large(ask: &Ask) -> bool {
    // Neither a piece of what a command prints nor a picture from the web: these can take long to come.
    matches!(ask, Ask::File { .. } | Ask::FileChange { .. } | Ask::Picture { .. })
  }

  fn works(&self) -> bool {
    // Nothing can begin then. What came in all the same is kept in its chat and goes on with the next runner.
    self.storing.is_moving()
      || self.installing.is_at_work()
      || !self.updating.is_installing() && (!self.parts.chats.working().is_empty() || self.rooms.works())
  }

  fn stays_for(&self) -> Option<String> {
    timekeeper::waits_for(&self.parts)
  }

  fn ends_with_its_windows(&self) -> bool {
    self.still.lasts() || self.updating.is_installing()
  }

  fn hands_over(&self) -> bool {
    self.storing.is_ready()
  }
}

fn hold_servers_at_work(parts: &Parts) {
  let (servers, holds) = (parts.servers.clone(), Mutex::new(HashMap::new()));
  parts.chats.tell(Box::new(move |chat, happened| {
    let mut holds = holds.lock().unwrap_or_else(PoisonError::into_inner);
    match happened {
      Happened::Now(Now::Idle) | Happened::Deleted => _ = holds.remove(&chat),
      Happened::Now(_) => _ = holds.entry(chat).or_insert_with(|| servers.hold(chat)),
      _ => {}
    }
  }));
}

async fn stop_all_who_are_stopped_on_the_screen(mut stopped: mpsc::UnboundedReceiver<Stopped>, rooms: Weak<Rooms>) {
  let mut stopping = JoinSet::new();
  while let Some(Stopped { chat, helper }) = stopped.recv().await {
    let Some(rooms) = rooms.upgrade() else { return };
    // Side by side, for one that does not end must not keep the others at work.
    stopping.spawn(async move {
      match (helper, rooms.there(chat)) {
        (None, _) => rooms.stop(chat).await,
        (Some(helper), Some(room)) => room.stop_helper(helper).await,
        (Some(_), None) => {}
      }
    });
    while stopping.try_join_next().is_some() {}
  }
}

/// Not what a window does by itself when it closes. [`Ask::SendFirst`] is only if it finds one.
fn is_of_somebody_there(ask: &Ask) -> bool {
  matches!(
    ask,
    Ask::Follow
      | Ask::Steer { .. }
      | Ask::Say { .. }
      | Ask::SayInstead { .. }
      | Ask::SendNow { .. }
      | Ask::TellNow { .. }
      | Ask::TryAgain { .. }
      | Ask::GoOnHelper { .. }
      | Ask::Plan { .. }
      | Ask::ChangePlanned { .. }
      | Ask::Goal {
        does: OfGoal::GoOn(_),
        ..
      }
  )
}

/// For what nobody but this window wants to know. Otherwise the runner would stay for it.
async fn while_there<T>(
  window: &Window<Messages>,
  work: impl Future<Output = Result<T, Refusal>>,
) -> Result<T, Refusal> {
  tokio::select! {
    done = work => done,
    () = window.gone() => Err(refused(told!("runner.window_gone"))),
  }
}

fn taken_out(message: Message, by: Begun, times: Option<Times>) -> TakenOut {
  TakenOut {
    message,
    with: With {
      account: by.account,
      model: by.model,
      effort: by.effort,
    },
    times,
  }
}

fn says_something(message: &Message) -> Result<(), Refusal> {
  if seen(&message.text).all(char::is_whitespace) && message.images.is_empty() {
    return Err(refused(told!("chat.empty_message")));
  }
  let Some(command) = &message.command else {
    return Ok(());
  };
  let is_empty = |words: &str| seen(words).all(char::is_whitespace);
  Err(refused(match (command, command.words(&message.text)) {
    (_, None) => told!("command.not_at_the_beginning", name = command.name()),
    (Command::Plan, Some(words)) if is_empty(words) => told!("command.plan_without_words"),
    (Command::Goal, Some(words)) if is_empty(words) => told!("goal.without_words"),
    (Command::Goal, Some(words)) if words.chars().count() > goal::LONGEST => {
      told!("goal.too_long", most = goal::LONGEST)
    }
    (Command::Compact, _) if !message.images.is_empty() => told!("compact.with_pictures"),
    _ => return Ok(()),
  }))
}

fn of_a_window(value: &serde_json::Value) -> Result<String, Refusal> {
  let json = value.to_string();
  match json.len() > MOST_OF_THE_WINDOW {
    true => Err(refused(told!("window.too_much_to_remember"))),
    false => Ok(json),
  }
}

fn no_browser() -> agent::Browser {
  agent::Browser::new(|_| Err(io::Error::other(told!("sign_in.not_wanted"))))
}

/// Without what is in it, for this goes into the log.
fn name(ask: &Ask) -> String {
  struct FirstWord(String);
  impl Write for FirstWord {
    /// An error ends it before the rest is written out.
    fn write_str(&mut self, text: &str) -> fmt::Result {
      let ends = text.find(|letter: char| !letter.is_ascii_alphabetic());
      self.0.push_str(&text[..ends.unwrap_or(text.len())]);
      ends.map_or(Ok(()), |_| Err(fmt::Error))
    }
  }
  let mut name = FirstWord(String::new());
  let _ = write!(name, "{ask:?}");
  name.0
}

#[cfg(test)]
mod tests {
  use std::io;

  use simpleharness_link::chat::Message;

  use super::*;
  use crate::secret::Secret;

  struct NoKeys;

  impl Keys for NoKeys {
    fn read(&self, _: &str) -> io::Result<Option<Secret>> {
      Ok(None)
    }

    fn write(&self, name: &str, _: &Secret) -> io::Result<()> {
      panic!("nobody was to keep {name}")
    }

    fn remove(&self, _: &str) -> io::Result<()> {
      Ok(())
    }
  }

  #[tokio::test]
  async fn runner_begins_without_what_the_turns_of_an_earlier_one_have_left() {
    let folder = tempfile::tempdir().unwrap();
    let turns = Turns::of(folder.path());
    let left = turns.begin().unwrap().keep();
    std::fs::write(left.join("instructions.md"), "The rules.").unwrap();
    let means = Means {
      keys: Arc::new(NoKeys),
      home: None,
      notifier: Arc::new(notices::Nobody),
      others: Others::default(),
      ..Means::of_this_computer()
    };
    let work = Work::open(folder.path(), means).await.unwrap();
    assert!(!left.exists());
    // Those of its own turns stay.
    let own = turns.begin().unwrap();
    work.close().await;
    assert!(own.path().exists());
  }

  fn say() -> Ask {
    Ask::Say {
      thinking_since: None,
      chat: 1,
      message: Message {
        text: "a secret".into(),
        images: Vec::new(),
        command: None,
        device: None,
      },
      with: With {
        account: "a".into(),
        model: None,
        effort: None,
      },
      place: None,
    }
  }

  #[test]
  fn runner_has_a_few_at_a_time_of_what_is_large() {
    let (chat, path) = (1, String::from("a.rs"));
    let project = String::from(r"C:\code\app");
    let name = String::from("a picture");
    for (ask, is_large) in [
      (
        Ask::File {
          project,
          path: path.clone(),
        },
        true,
      ),
      (Ask::FileChange { chat, path }, true),
      (Ask::Picture { chat, name }, true),
      // It can wait for ever, and what it says is never much.
      (
        Ask::Output {
          chat,
          task: 1,
          begun: None,
          from: 0,
        },
        false,
      ),
      (say(), false),
      (Ask::Stop(chat), false),
    ] {
      assert_eq!(Work::is_large(&ask), is_large, "{ask:?}");
    }
  }

  #[test]
  fn runner_names_an_ask_without_what_is_in_it() {
    assert_eq!(name(&say()), "Say");
    assert_eq!(name(&Ask::SignIn("a".into())), "SignIn");
    assert_eq!(name(&Ask::StopAll), "StopAll");
  }
}
