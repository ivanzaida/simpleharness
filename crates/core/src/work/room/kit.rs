use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock, Weak};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::future::{BoxFuture, join_all};
use simpleharness_link::agent::Limit;
use simpleharness_link::chat::{Begun, ChatId, Listed};
use simpleharness_link::helper::{Left, OfHelper, Terms};
use simpleharness_link::messages::{Refusal, With};
use simpleharness_link::question::Who;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::worktree::{Beginning, Worktree, WorktreeId};
use tokio::sync::{Mutex, watch};
use tokio::task::spawn_blocking;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::refusal::{fault, of_chat, of_settings, refused};
use super::scripts::tool::Catalog;
use super::terminal::OfThisChat;
use super::{Parts, begun, system};
use crate::agent::{Agent, Browser};
use crate::commands::{self, OfProject};
use crate::conversation::{Chat, Chats, Cover, Reach};
use crate::helpers::models::{Agents, Labels, Named};
use crate::helpers::rights::{Allowed, Rights};
use crate::helpers::{Equipment, Grounds, Seat, Staff, looks_too_long};
use crate::instructions::{self, About, Worktree as InWorktree};
use crate::mcp::servers::OfChat;
use crate::mcp::{ListMcpResources, ReadMcpResource};
use crate::question::Questions;
use crate::scripts::trust::Trust;
use crate::secrets::{Covers, Secrets};
use crate::settings::{Change, Settings, SettingsError};
use crate::skills;
use crate::skills::roles::{self, RoleFile, Roles};
use crate::tasks::Tasks;
use crate::tools::apply_patch::ApplyPatch;
use crate::tools::ask_user::AskUser;
use crate::tools::browser::{Pane, UseBrowser};
use crate::tools::chat_history::ChatHistory;
use crate::tools::commands::shell::Shells;
use crate::tools::commands::{ListTasks, RunCheck, RunCommand, SendToTask, StopTask, TaskOutput};
use crate::tools::computer;
use crate::tools::find_tools::Finding;
use crate::tools::list_files::ListFiles;
use crate::tools::log::ToolLog;
use crate::tools::path::MadeWorktree;
use crate::tools::replacement::is_held;
use crate::tools::search::Search;
use crate::tools::skill::Skill;
use crate::tools::terminal::{ChatTerminal, SendToTerminal, TerminalOutput};
use crate::tools::tool::{Shelf, Tool};
use crate::tools::update_plan::UpdatePlan;
use crate::tools::web_fetch::WebFetch;
use crate::tools::worktree::NoneForHelpers;
use crate::tools::write_file::WriteFile;
use crate::tools::{Desk, Door, EditFile, ReadFile, Setup};
use crate::work::pages::Pages;
use crate::worktrees::git::GitError;
use crate::worktrees::table::{Row, Stage};
use crate::worktrees::{WorktreeError, is_place};

const PATIENCE: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(20);
const LONGEST_LOOK: Duration = Duration::from_secs(10);
const LONGEST_CONNECTING: Duration = Duration::from_secs(15);

/// Without `delegate`, `helpers`, `present_plan`, `schedule` and `chat_history`, for helpers have these too.
fn tools(
  parts: &Parts,
  questions: Questions,
  tasks: &Tasks,
  shells: Shells,
  secrets: &Secrets,
  browser: &Arc<UseBrowser>,
  skill: &Arc<Skill>,
) -> Vec<Arc<dyn Tool>> {
  vec![
    Arc::new(ReadFile),
    Arc::new(ListFiles),
    Arc::new(Search),
    Arc::new(EditFile),
    Arc::new(WriteFile),
    Arc::new(ApplyPatch),
    Arc::new(RunCommand::new(tasks.clone(), shells, secrets.clone())),
    Arc::new(TaskOutput(tasks.clone())),
    Arc::new(SendToTask(tasks.clone())),
    Arc::new(ListTasks(tasks.clone())),
    Arc::new(StopTask(tasks.clone())),
    parts.search.clone(),
    Arc::new(WebFetch::new(parts.browser.clone())),
    browser.clone(),
    Arc::new(AskUser::new(questions)),
    Arc::new(UpdatePlan),
    skill.clone(),
  ]
}

fn documents(servers: &Arc<OfChat>) -> [Arc<dyn Tool>; 2] {
  [
    Arc::new(ListMcpResources::new(servers.clone())),
    Arc::new(ReadMcpResource::new(servers.clone())),
  ]
}

fn in_terminal(parts: &Arc<Parts>, chat: ChatId, covers: &Arc<Covers>) -> [Arc<dyn Tool>; 2] {
  let of_chat: Arc<dyn ChatTerminal> = Arc::new(OfThisChat {
    parts: parts.clone(),
    chat,
  });
  [
    Arc::new(TerminalOutput {
      of_chat: of_chat.clone(),
      covers: covers.clone(),
    }),
    Arc::new(SendToTerminal {
      of_chat,
      covers: covers.clone(),
    }),
  ]
}

/// It must not hold the helpers, for they hold it: neither would ever go.
pub struct Kit {
  parts: Arc<Parts>,
  pub(super) chat: ChatId,
  pub project: String,
  pub folder: String,
  pub(super) worktree: Option<Worktree>,
  pub desk: Arc<Desk>,
  pub tasks: Tasks,
  pub secrets: Secrets,
  pub covers: Arc<Covers>,
  shells: Shells,
  questions: Questions,
  pub browser: Arc<UseBrowser>,
  pub(super) chat_history: Arc<ChatHistory>,
  history_of_helpers: Arc<ChatHistory>,
  skill: Arc<Skill>,
  pub(super) scripts: Arc<Catalog>,
  roles: RwLock<Roles>,
  labels: RwLock<(Weak<Settings>, Arc<Labels>)>,
  servers: Arc<OfChat>,
  tools: Arc<dyn Shelf>,
  /// Not among the tools, for it depends on the model, and on the settings at the beginning of a turn.
  pub computer: Arc<computer::Chat>,
  /// Of the folders trusted in this chat, those that the settings have. Held while they are saved.
  saved: Mutex<Vec<PathBuf>>,
  /// Held until the desk has what the database says, so that an older answer never comes last.
  made: Mutex<()>,
}

impl Kit {
  pub async fn open(
    parts: Arc<Parts>,
    chat: Listed,
    live: &Chat,
    works: impl Fn() -> bool + Send + Sync + 'static,
    turn_of: impl Fn(&Who) -> Option<u64> + Send + Sync + 'static,
  ) -> Result<Arc<Self>, Refusal> {
    let (questions, changes) = (live.questions(), live.changes());
    let (look_back, programs) = (live.look_back(), live.programs());
    let worktree = chat.worktree.as_deref().cloned();
    let folder = folder_of(&chat).to_owned();
    let made = match &worktree {
      Some(worktree) => Some(parts.worktrees.still_there(worktree.id).await?),
      None => None,
    };
    blocking(move || {
      is_there(&folder)?;
      let log = open_log(&parts.logs, chat.id)?;
      let setup = Setup {
        workspace: folder.clone().into(),
        trusted: trusted(&parts.settings.now(), &chat.project),
        data: Some(parts.data.clone()),
        mode: chat.mode,
        log,
        questions: questions.clone(),
        changes,
      };
      let desk = Desk::open(setup).map_err(|error| cannot_be_opened(&folder, &error))?;
      if let Some(made) = made {
        desk.works_in_worktree(made.top.into(), made.mark);
      }
      let secrets = Secrets::new(parts.settings.clone(), &chat.project, desk.hidden().clone());
      let covers = Covers::of(secrets.clone());
      desk.hides_with(covers.clone());
      let tasks = Tasks::hiding(&parts.outputs, covers.clone());
      let shells = Shells::find();
      let skill = Arc::new(Skill::new(skills::Found::default()));
      let pane = Pane::new(parts.pages.clone(), chat.id, turn_of, questions.clone());
      let browser = Arc::new(UseBrowser::new(parts.browser.clone(), pane, works));
      let servers = parts.servers.of_chat(chat.id);
      let mut tools = tools(
        &parts,
        questions.clone(),
        &tasks,
        shells.clone(),
        &secrets,
        &browser,
        &skill,
      );
      tools.extend(documents(&servers));
      tools.extend(in_terminal(&parts, chat.id, &covers));
      let computer = Arc::new(computer::Chat::new(parts.computer.clone(), chat.id, programs));
      Ok(Arc::new(Self {
        chat: chat.id,
        project: chat.project,
        folder,
        worktree,
        desk,
        tasks,
        chat_history: Arc::new(ChatHistory::new(look_back.clone(), covers.clone(), false)),
        history_of_helpers: Arc::new(ChatHistory::new(look_back, covers.clone(), true)),
        secrets,
        covers,
        shells,
        questions,
        browser,
        skill,
        scripts: Arc::default(),
        roles: RwLock::default(),
        labels: RwLock::default(),
        servers,
        tools: Arc::new(tools),
        computer,
        saved: Mutex::default(),
        made: Mutex::default(),
        parts,
      }))
    })
    .await
  }

  pub(super) async fn name_helpers(&self, settings: &Arc<Settings>, past: Labels) -> Result<Arc<Labels>, Refusal> {
    let current = Arc::downgrade(settings);
    {
      let saved = self.labels.read().unwrap_or_else(PoisonError::into_inner);
      if saved.0.ptr_eq(&current) {
        return Ok(saved.1.clone());
      }
    }
    let labels = self
      .parts
      .chats
      .helper_labels(self.chat, past, settings.clone())
      .await
      .map_err(of_chat)?;
    let labels = Arc::new(labels);
    let mut saved = self.labels.write().unwrap_or_else(PoisonError::into_inner);
    // A later settings change can finish before the caller of an older write resumes.
    if labels.bindings.len() >= saved.1.bindings.len() {
      *saved = (current, labels.clone());
    }
    Ok(labels)
  }

  fn labels(&self) -> Arc<Labels> {
    self.labels.read().unwrap_or_else(PoisonError::into_inner).1.clone()
  }

  pub fn sent(&self, by: Begun) {
    self.parts.settings.sent(&self.project, by);
  }

  pub fn check(&self) -> Door {
    let check: Arc<dyn Tool> = Arc::new(RunCheck::new(self.tasks.clone(), self.shells.clone()));
    Door::new(self.desk.clone(), vec![Arc::new(vec![check])])
  }

  pub fn settings(&self) -> Arc<Settings> {
    self.parts.settings.now()
  }

  pub fn follow_settings(&self) -> watch::Receiver<Arc<Settings>> {
    self.parts.settings.follow()
  }

  pub fn limit_of(&self, by: &Begun) -> Option<Limit> {
    self.parts.limits.met_by(&by.account, by.model.as_deref())
  }

  pub async fn reach(&self) -> Option<Reach> {
    reach(&self.parts, &self.project, &self.folder, self.worktree.as_ref()).await
  }

  pub fn parts(&self) -> &Arc<Parts> {
    &self.parts
  }

  pub fn chats(&self) -> Arc<Chats> {
    self.parts.chats.clone()
  }

  pub fn commands(&self) -> OfProject {
    let trusted = self.desk.workspace().trusted();
    let mut commands = commands(&self.parts, &self.folder, trusted);
    let worktree = self.worktree.as_ref();
    commands.worktree = worktree.map(|worktree| in_worktree(&self.project, worktree));
    commands
  }

  pub fn trust(&self) -> &Trust {
    &self.parts.trust
  }

  pub fn pages(&self) -> &Pages {
    &self.parts.pages
  }

  pub fn shelves(&self, not_for_helpers: Arc<dyn Shelf>) -> Vec<Arc<dyn Shelf>> {
    with_finding(vec![
      self.tools.clone(),
      self.scripts.clone(),
      not_for_helpers,
      self.servers.clone(),
    ])
  }

  fn shelves_of_helper(
    &self,
    tools: Arc<dyn Shelf>,
    scripts: Arc<Catalog>,
    computer: Option<Arc<dyn Tool>>,
    rights: &Rights,
  ) -> Vec<Arc<dyn Shelf>> {
    let allowed = |shelf: Arc<dyn Shelf>, rights: Rights| -> Arc<dyn Shelf> { Arc::new(Allowed { shelf, rights }) };
    let mut shelves = vec![
      allowed(tools, rights.clone()),
      allowed(scripts, rights.clone()),
      allowed(Arc::new(Vec::from_iter(computer)), rights.clone()),
      allowed(self.servers.clone(), rights.clone()),
    ];
    // They find and call only what is on the others, so the helper has them unless its role names them.
    let finding = Finding::new(shelves.clone());
    shelves.push(allowed(Arc::new(finding), rights.only_without()));
    let own_work: Vec<Arc<dyn Tool>> = vec![self.history_of_helpers.clone()];
    shelves.push(allowed(Arc::new(own_work), rights.only_without()));
    shelves.push(Arc::new(NoneForHelpers));
    shelves
  }

  pub async fn agent(&self, account: &str) -> Result<Arc<dyn Agent>, SettingsError> {
    let nowhere = Browser::new(|_| Err(io::Error::other(told!("sign_in.not_from_a_chat"))));
    self.parts.agent(account, nowhere).await
  }

  /// Only between two turns: an agent at work was told of the folders and skills that this replaces.
  pub async fn renew(&self) -> Result<(), Refusal> {
    self.renew_folders().await?;
    self.name_helpers(&self.settings(), Labels::default()).await?;
    let own = self.parts.home.as_deref().map(skills::kept_in).unwrap_or_default();
    let (desk, skill, folder) = (self.desk.clone(), self.skill.clone(), self.folder.clone());
    let home = self.parts.home.clone();
    let data = self.parts.data.clone();
    let scripts = self.scripts.clone();
    let commands = self.commands();
    let roles = blocking(move || {
      scripts.offer(commands, desk.clone(), &Rights::default());
      let trusted = desk.workspace().trusted();
      let folder = folder.as_ref();
      skill.offer(skills::find(folder, &trusted, Some(&data), &own));
      Ok(roles::find(folder, &trusted, Some(&data), home.as_deref()))
    });
    *self.roles.write().unwrap_or_else(PoisonError::into_inner) = roles.await?;
    Ok(())
  }

  pub async fn has_its_servers(&self, given_up: &CancellationToken) {
    let connected = timeout(LONGEST_CONNECTING, self.servers.are_connected());
    // Without one that takes longer it still works.
    let _ = given_up.run_until_cancelled(connected).await;
  }

  pub async fn has_its_folder(&self) -> Result<(), Refusal> {
    if let Some(worktree) = &self.worktree {
      self.parts.worktrees.still_there(worktree.id).await?;
    }
    let folder = self.folder.clone();
    blocking(move || is_there(&folder)).await
  }

  pub async fn knows_what_it_made(&self) -> Result<(), Refusal> {
    let _made = self.made.lock().await;
    let rows = self.parts.worktrees.of_chat(self.chat).await?.into_iter();
    let was_made = |row: &Row| matches!(row.stage, Stage::Made | Stage::Removing | Stage::Removed);
    let made = rows.filter(was_made).map(|row| MadeWorktree {
      folder: row.shown().folder.into(),
      top: row.top.into(),
      mark: row.mark,
    });
    self.desk.workspace().set_made(made.collect());
    Ok(())
  }

  /// Also in the middle of a turn, for a command in JavaScript: the agent that works then asks about a folder that is no longer
  /// trusted.
  pub async fn renew_folders(&self) -> Result<(), Refusal> {
    let mut saved = self.saved.lock().await;
    self.save_folders(&mut saved).await;
    self.has_its_folder().await?;
    self.knows_what_it_made().await?;
    let gone = mem::take(&mut *saved);
    let (parts, desk, project) = (self.parts.clone(), self.desk.clone(), self.project.clone());
    let now = move || trusted(&parts.settings.now(), &project);
    blocking(move || {
      // The person can take one back while this waits for a thread or for a slow disk.
      let mut folders = now();
      loop {
        desk.workspace().set_trusted(&folders, &gone);
        let after = now();
        if after == folders {
          return Ok(());
        }
        folders = after;
      }
    })
    .await
  }

  pub async fn instructions(&self, agent: Arc<dyn Agent>, tools: Vec<String>) -> Result<String, Refusal> {
    let worktree = self.worktree.clone().map(|worktree| (self.project.clone(), worktree));
    let folder = self.folder.clone();
    self.instructions_at(folder, worktree, agent, tools, None).await
  }

  /// The worktree comes with the folder that it was made beside.
  async fn instructions_at(
    &self,
    folder: String,
    worktree: Option<(String, Worktree)>,
    agent: Arc<dyn Agent>,
    tools: Vec<String>,
    helper: Option<&Rights>,
  ) -> Result<String, Refusal> {
    let shells = self.shells.names().into_iter().map(|(_, name)| name.to_owned());
    let shells: Vec<_> = shells.collect();
    let (is_helper, only_reads) = (helper.is_some(), helper.is_some_and(|rights| rights.read_only));
    let (trusted, mode) = (self.desk.workspace().trusted(), self.desk.approval().mode());
    let (data, servers) = (self.parts.data.clone(), self.servers.words());
    blocking(move || {
      let from = worktree.as_ref().map(|(_, worktree)| from(&worktree.from));
      let worktree = worktree.as_ref().zip(from.as_ref());
      let worktree = worktree.map(|((project, worktree), from)| InWorktree {
        project,
        branch: &worktree.branch,
        from,
      });
      Ok(instructions::write(&About {
        worktree,
        folder: folder.as_ref(),
        trusted: &trusted,
        system: system::name(),
        shells: &shells,
        date: jiff::ZonedDateTime::now().date(),
        mode,
        tools: &tools,
        called: &|tool| agent.tool_name(tool),
        servers: &servers,
        data: Some(&data),
        helper: is_helper,
        only_reads,
      }))
    })
    .await
  }

  pub fn keep_folders(self: &Arc<Self>) {
    let (kit, mut trusting) = (Arc::downgrade(self), self.desk.workspace().trusting());
    // It does not keep the desk, and ends with it.
    tokio::spawn(async move {
      while trusting.changed().await.is_ok()
        && let Some(kit) = kit.upgrade()
      {
        kit.keep_new_folders().await;
      }
    });
  }

  pub async fn keep_new_folders(&self) {
    self.save_folders(&mut *self.saved.lock().await).await;
  }

  /// One that cannot be saved counts in this chat all the same, and is tried again later. If somebody lets the agent of a
  /// worktree into the project's own folder, that is for this chat alone: saved, it would hold for every worktree.
  async fn save_folders(&self, saved: &mut Vec<PathBuf>) {
    for folder in self.desk.workspace().newly_trusted() {
      let is_in_project = folder.starts_with(&self.project) || Path::new(&self.project).starts_with(&folder);
      let is_from_worktree = self.worktree.is_some() || self.desk.workspace().was_trusted_beside(&folder);
      if saved.contains(&folder) || is_from_worktree && is_in_project {
        continue;
      }
      let trust = Change::Trust {
        project: self.project.clone(),
        folder: folder.to_string_lossy().into_owned(),
      };
      match self.parts.settings.change(trust).await {
        Ok(_) => saved.push(folder),
        Err(error) => tracing::warn!(%error, "a folder that was trusted in a chat is not in the settings"),
      }
    }
  }
}

impl Staff for Kit {
  fn cover(&self) -> BoxFuture<'_, Result<Cover, String>> {
    Box::pin(self.chat_history.cover())
  }

  fn programs(&self) -> Option<computer::Access> {
    self.computer.access()
  }

  fn agents(&self) -> Agents {
    self.labels().agents(&self.settings().accounts)
  }

  fn accounts(&self, agent: &str) -> Vec<Named> {
    self
      .labels()
      .accounts(&self.settings().accounts, agent)
      .into_iter()
      .map(|(own, name)| Named {
        account: own.id.clone(),
        name,
        choices: self.parts.models.get(own),
      })
      .collect()
  }

  fn limits_of_its_account(&self, seat: &Seat) -> Vec<Limit> {
    let met = self.parts.limits.of(&seat.account);
    let shown = self.parts.usage.used_up(&seat.account, seat.agent.source_of_usage());
    met.into_iter().chain(shown).collect()
  }

  fn roles(&self) -> Vec<(String, String)> {
    self.roles.read().unwrap_or_else(PoisonError::into_inner).described()
  }

  fn role(&self, name: &str) -> Result<RoleFile, String> {
    let roles = self.roles.read().unwrap_or_else(PoisonError::into_inner).clone();
    let shelves = with_finding(vec![self.tools.clone(), self.scripts.clone(), self.servers.clone()]);
    let known = shelves.iter().flat_map(|shelf| shelf.tools());
    let known = known.flat_map(|tool| tool.names_in_roles());
    let computer = self.parts.computer.is_on().then(|| computer::NAME.to_owned());
    let known = known.chain(computer);
    roles.read(name, &known.collect::<Vec<_>>())
  }

  fn seat<'a>(
    &'a self,
    agent: &'a str,
    name: Option<&'a str>,
    with: Option<&'a With>,
  ) -> BoxFuture<'a, Result<Seat, Told>> {
    Box::pin(async move {
      let settings = self.settings();
      let labels = self
        .name_helpers(&settings, Labels::default())
        .await
        .map_err(|why| why.told)?;
      let own = labels.accounts(&settings.accounts, agent);
      let several = own.len() > 1;
      let first = own.first().ok_or_else(|| told!("helper.no_account", agent))?;
      let (account, label) = match (name, with) {
        (Some(name), _) => own
          .iter()
          .find(|(own, _)| labels.matches(own, name))
          .ok_or_else(|| told!("helper.unknown_account", agent, name))?,
        (None, Some(last)) => own
          .iter()
          .find(|(own, _)| own.id == last.account)
          .ok_or_else(|| told!("account.gone"))?,
        (None, None) => first,
      };
      let listing = self.parts.models.for_account(account);
      let agent = self.agent(&account.id).await;
      let agent = agent.map_err(|error| of_settings(error).told)?;
      let with = With {
        account: account.id.clone(),
        model: with.and_then(|with| with.model.clone()),
        effort: with.and_then(|with| with.effort.clone()),
      };
      let begun = begun(&settings, &with).map_err(|refusal| refusal.told)?;
      Ok(Seat {
        account_name: several.then(|| label.clone()),
        listing: Some(listing),
        agent,
        account: begun.account,
        model: begun.model,
        effort: begun.effort,
      })
    })
  }

  fn equip<'a>(
    &'a self,
    seat: &'a Seat,
    terms: &'a Terms,
    last_desk: Option<Arc<Desk>>,
    programs: Option<computer::Access>,
  ) -> BoxFuture<'a, Result<Equipment, Told>> {
    Box::pin(async move {
      let rights = Rights::of(terms);
      let told = |refusal: Refusal| refusal.told;
      let (tools, own) = match terms.worktree {
        Some(worktree) => {
          let workplace = self.workplace(worktree, last_desk).await.map_err(told)?;
          let Workplace { desk, worktree, tools } = workplace;
          (tools, Some((desk, worktree)))
        }
        None => (self.tools.clone(), None),
      };
      let scripts = Arc::new(self.scripts.beside());
      let desk = own.as_ref().map_or(&self.desk, |(desk, _)| desk).clone();
      let folder = desk.folder().to_string_lossy().into_owned();
      let commands = commands(&self.parts, &folder, desk.workspace().trusted());
      let for_helper = rights.clone();
      let scripts = blocking(move || {
        scripts.offer(commands, desk, &for_helper);
        Ok(scripts)
      })
      .await
      .map_err(told)?;
      let computer = self.computer.tool(seat.agent.sight(seat.model.as_deref()), programs);
      let shelves = self.shelves_of_helper(tools, scripts, computer, &rights);
      let offered = shelves.iter().flat_map(|shelf| shelf.tools());
      let offered = offered.filter(|tool| !tool.on_demand());
      let names = offered.map(|tool| tool.definition().name).collect();
      // What it was made beside is where the one that gave the task works.
      let worktree = match &own {
        Some((_, worktree)) => Some((self.folder.clone(), worktree.clone())),
        None => self.worktree.clone().map(|worktree| (self.project.clone(), worktree)),
      };
      let folder = own
        .as_ref()
        .map_or(&self.folder, |(_, worktree)| &worktree.folder)
        .clone();
      let instructions = self.instructions_at(folder, worktree, seat.agent.clone(), names, Some(&rights));
      Ok(Equipment {
        shelves,
        instructions: instructions.await.map_err(told)?,
        own: own.map(|(desk, worktree)| (desk, worktree.folder.into())),
      })
    })
  }

  fn grounds(&self) -> Option<&dyn Grounds> {
    Some(self)
  }

  fn end_commands_of<'a>(&'a self, helpers: &'a BTreeSet<u32>) -> BoxFuture<'a, ()> {
    let running = {
      let list = self.tasks.watch();
      let list = list.borrow();
      let of_them = list
        .iter()
        .filter(|task| task.who.helper.is_some_and(|helper| helpers.contains(&helper)));
      let running = of_them.filter(|task| !task.state.is_over());
      running.map(|task| task.id).collect::<Vec<_>>()
    };
    Box::pin(async move {
      join_all(running.into_iter().map(|task| self.tasks.stop(task))).await;
    })
  }
}

struct Workplace {
  desk: Arc<Desk>,
  worktree: Worktree,
  tools: Arc<dyn Shelf>,
}

impl Kit {
  /// The rules and the skills there are those that are committed in it.
  async fn workplace(&self, worktree: WorktreeId, last_desk: Option<Arc<Desk>>) -> Result<Workplace, Refusal> {
    let row = self.worktree_of_helper(worktree).await?;
    let worktree = row.shown();
    let (chats, folder) = (self.desk.clone(), PathBuf::from(&worktree.folder));
    let own = self.parts.home.as_deref().map(skills::kept_in).unwrap_or_default();
    let data = self.parts.data.clone();
    let made = blocking(move || {
      let same = last_desk.filter(|desk| desk.is_at(&folder));
      let desk = match same {
        Some(desk) => desk,
        None => chats
          .beside(&folder)
          .map_err(|error| cannot_be_opened(&folder.to_string_lossy(), &error))?,
      };
      desk.works_in_worktree(row.top.into(), row.mark);
      let found = skills::find(&folder, &desk.workspace().trusted(), Some(&data), &own);
      Ok((desk, Arc::new(Skill::new(found))))
    });
    let (desk, skill) = made.await?;
    let (questions, shells) = (self.questions.clone(), self.shells.clone());
    let mut tools = tools(
      &self.parts,
      questions,
      &self.tasks,
      shells,
      &self.secrets,
      &self.browser,
      &skill,
    );
    tools.extend(documents(&self.servers));
    tools.extend(in_terminal(&self.parts, self.chat, &self.covers));
    Ok(Workplace {
      desk,
      worktree,
      tools: Arc::new(tools),
    })
  }

  async fn worktree_of_helper(&self, worktree: WorktreeId) -> Result<Row, Refusal> {
    let row = self.parts.worktrees.still_there(worktree).await;
    row.map_err(|error| match error {
      WorktreeError::NotThere { folder } => refused(told!("helper.worktree_gone", folder)),
      error => error.into(),
    })
  }

  pub async fn looks_at_what_was_cut_off(&self, helper: OfHelper, given_up: &CancellationToken) -> OfHelper {
    let worktrees = &self.parts.worktrees;
    let all = worktrees.of_helpers(self.chat).await.unwrap_or_default();
    let left = match all.into_iter().find(|own| own.helper == Some(helper.helper)) {
      Some(own) => {
        // Whoever stops the chat waits until the room is open.
        let too_long = looks_too_long(LONGEST_LOOK, given_up);
        worktrees.left_or_unknown(own.worktree, too_long).await.map(Box::new)
      }
      None => None,
    };
    OfHelper { left, ..helper }
  }
}

impl Grounds for Kit {
  fn wanted(&self) -> BoxFuture<'_, Result<Row, String>> {
    Box::pin(async {
      let wanted = self.parts.worktrees.wanted_beside(&self.project, &self.folder);
      wanted.await.map_err(|error| {
        let why = error.told().whole().sentence;
        format!("No worktree can be made here: {why} Leave out `worktree`, or tell the user.")
      })
    })
  }

  fn give(&self, helper: u32, wanted: Row) -> BoxFuture<'_, Result<WorktreeId, String>> {
    Box::pin(async move {
      let given = self.parts.worktrees.give_to_helper(self.chat, helper, wanted);
      given.await.map_err(|error| error.told().whole().sentence)
    })
  }

  fn has_to_make(&self, worktree: WorktreeId) -> BoxFuture<'_, bool> {
    Box::pin(async move { self.parts.worktrees.is_to_be_made(worktree).await.unwrap_or(false) })
  }

  fn is_usable(&self, worktree: WorktreeId) -> BoxFuture<'_, Result<(), Told>> {
    Box::pin(async move {
      if !self.has_to_make(worktree).await {
        let there = self.worktree_of_helper(worktree).await;
        there.map_err(|refusal| refusal.told)?;
      }
      Ok(())
    })
  }

  fn make<'a>(
    &'a self,
    worktree: WorktreeId,
    name: &'a str,
    given_up: &'a CancellationToken,
    on_making: &'a (dyn Fn(&Row) + Send + Sync),
  ) -> BoxFuture<'a, Option<Result<(), Told>>> {
    Box::pin(async move {
      match self
        .parts
        .worktrees
        .make_and_say(worktree, name, self.chat, given_up, on_making)
        .await
      {
        Ok(_) => Some(Ok(())),
        Err(WorktreeError::Git(GitError::Stopped)) => None,
        Err(error) => Some(Err(error.told())),
      }
    })
  }

  fn left<'a>(&'a self, worktree: WorktreeId, too_long: BoxFuture<'a, ()>) -> BoxFuture<'a, Option<Left>> {
    Box::pin(self.parts.worktrees.left_or_unknown(worktree, too_long))
  }
}

fn with_finding(mut shelves: Vec<Arc<dyn Shelf>>) -> Vec<Arc<dyn Shelf>> {
  shelves.push(Arc::new(Finding::new(shelves.clone())));
  shelves
}

pub fn folder_of(chat: &Listed) -> &str {
  let worktree = chat.worktree.as_deref().filter(|worktree| !worktree.folder.is_empty());
  worktree.map_or(&chat.project, |worktree| &worktree.folder)
}

/// The project need not be all of its repository, and then it is not all of the worktree either.
fn top_of(worktree: &Worktree) -> PathBuf {
  let folder = Path::new(&worktree.folder);
  let top = folder.ancestors().find(|folder| folder.parent().is_some_and(is_place));
  top.unwrap_or(folder).into()
}

fn repository_of(project: &str, worktree: &Worktree) -> PathBuf {
  let folder = Path::new(&worktree.folder);
  let below = folder.strip_prefix(top_of(worktree)).unwrap_or(Path::new(""));
  let above = Path::new(project).ancestors().nth(below.components().count());
  above.unwrap_or(Path::new(project)).into()
}

fn from(from: &Beginning) -> String {
  let commit = from.commit.get(..7).unwrap_or(&from.commit);
  match &from.branch {
    Some(branch) => format!("`{branch}` at {commit}"),
    None => format!("the commit {commit}"),
  }
}

pub fn trusted(settings: &Settings, project: &str) -> Vec<PathBuf> {
  let project = settings.project(project);
  let folders = project.iter().flat_map(|project| &project.trusted);
  folders.map(PathBuf::from).collect()
}

/// `None` once the project has left the settings, and with it the folders that the person trusts there. Also if the worktree is
/// gone: the one of another chat can lie in its folder since.
pub async fn reach(parts: &Parts, project: &str, folder: &str, worktree: Option<&Worktree>) -> Option<Reach> {
  if let Some(worktree) = worktree {
    parts.worktrees.still_there(worktree.id).await.ok()?;
  }
  let settings = parts.settings.now();
  settings.project(project).map(|_| Reach {
    project: folder.into(),
    // From a worktree going back leads nowhere else.
    trusted: match folder == project {
      true => trusted(&settings, project),
      false => Vec::new(),
    },
    data: parts.data.clone(),
  })
}

pub fn commands(parts: &Parts, folder: &str, trusted: Vec<PathBuf>) -> OfProject {
  OfProject {
    worktree: None,
    project: folder.into(),
    trusted,
    data: parts.data.clone(),
    home: parts.home.clone(),
  }
}

pub fn in_worktree(project: &str, worktree: &Worktree) -> commands::InWorktree {
  commands::InWorktree {
    repository: repository_of(project, worktree),
    top: top_of(worktree),
  }
}

pub fn is_there(project: &str) -> Result<(), Refusal> {
  match fs::metadata(project) {
    Ok(folder) if folder.is_dir() => Ok(()),
    Err(error) if error.kind() != io::ErrorKind::NotFound => Err(cannot_be_opened(project, &error)),
    _ => Err(refused(told!("project.folder_gone", folder = project))),
  }
}

pub fn cannot_be_opened(project: &str, error: &io::Error) -> Refusal {
  refused(match cfg!(target_os = "macos") {
    true => told!("project.not_opened_on_a_mac", folder = project, why = error),
    false => told!("project.not_opened", folder = project, why = error),
  })
}

/// The last calls of a turn that was stopped can still have the log open for a moment.
fn open_log(folder: &Path, chat: ChatId) -> Result<ToolLog, Refusal> {
  fs::create_dir_all(folder).map_err(|error| no_log(folder, &error))?;
  let file = folder.join(format!("{chat}.jsonl"));
  let give_up = Instant::now() + PATIENCE;
  loop {
    match ToolLog::open(&file) {
      Err(error) if is_held(&error) && Instant::now() < give_up => thread::sleep(PAUSE),
      opened => return opened.map_err(|error| no_log(&file, &error)),
    }
  }
}

fn no_log(path: &Path, error: &io::Error) -> Refusal {
  let file = path.display().to_string();
  refused(match is_held(error) {
    true => told!("chat.log_in_use", file),
    false if cfg!(target_os = "macos") => told!("chat.log_not_written_on_a_mac", file, why = error),
    false => told!("chat.log_not_written", file, why = error),
  })
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, Refusal> + Send + 'static) -> Result<T, Refusal> {
  spawn_blocking(work).await.unwrap_or_else(|error| {
    tracing::error!(%error, "a chat could not be made ready");
    Err(fault())
  })
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::test_files::log_in_use;

  #[test]
  fn room_says_what_to_do_about_its_log() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("1.jsonl");
    let _held = log_in_use(&file);
    let said = |path: &Path| no_log(path, &ToolLog::open(path).err().unwrap()).told.sentence;
    let in_use = said(&file);
    assert!(
      in_use.starts_with("Another program has the log of this chat open"),
      "{in_use}"
    );
    assert!(
      in_use.ends_with("Close that program, or start simpleharness again."),
      "{in_use}"
    );
    let elsewhere = said(&folder.path().join("gone/1.jsonl"));
    assert!(
      elsewhere.contains("gone") && elsewhere.ends_with("Mend that and try again."),
      "{elsewhere}"
    );
  }
}
