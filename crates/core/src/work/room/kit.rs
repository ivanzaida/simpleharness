use std::fs;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use simpleharness_link::agent::Limit;
use simpleharness_link::chat::{Begun, ChatId, Listed};
use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use tokio::sync::Mutex;
use tokio::task::spawn_blocking;
use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;

use super::refusal::{fault, of_settings, refused};
use super::{Parts, system};
use crate::agent::{Agent, Browser};
use crate::commands::OfProject;
use crate::conversation::{Chats, Reach};
use crate::helpers::{Equipment, Staff};
use crate::instructions::{self, About};
use crate::mcp::{ListMcpResources, ReadMcpResource};
use crate::question::Questions;
use crate::scripts::trust::Trust;
use crate::settings::{Change, Settings, SettingsError};
use crate::skills;
use crate::tasks::Tasks;
use crate::tools::apply_patch::ApplyPatch;
use crate::tools::ask_user::AskUser;
use crate::tools::browser::{Pane, UseBrowser};
use crate::tools::change::Changes;
use crate::tools::commands::shell::Shells;
use crate::tools::commands::{ListTasks, RunCommand, SendToTask, StopTask, TaskOutput};
use crate::tools::find_tools::Finding;
use crate::tools::list_files::ListFiles;
use crate::tools::log::ToolLog;
use crate::tools::search::Search;
use crate::tools::skill::Skill;
use crate::tools::tool::{Shelf, Tool};
use crate::tools::update_plan::UpdatePlan;
use crate::tools::web_fetch::WebFetch;
use crate::tools::write_file::WriteFile;
use crate::tools::{Desk, EditFile, ReadFile, Setup};
use crate::work::pages::Pages;

const PATIENCE: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(20);

/// Without `delegate`, `present_plan` and `schedule`, for helpers have these too.
fn tools(
  parts: &Parts,
  questions: Questions,
  tasks: &Tasks,
  shells: Shells,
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
    Arc::new(RunCommand::new(tasks.clone(), shells)),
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
    Arc::new(ListMcpResources::new(parts.servers.clone())),
    Arc::new(ReadMcpResource::new(parts.servers.clone())),
  ]
}

/// It must not hold the helpers, for they hold it: neither would ever go.
pub struct Kit {
  parts: Arc<Parts>,
  pub project: String,
  pub desk: Arc<Desk>,
  pub tasks: Tasks,
  shells: Vec<String>,
  pub browser: Arc<UseBrowser>,
  skill: Arc<Skill>,
  tools: Arc<dyn Shelf>,
  /// Of the folders trusted in this chat, those that the settings have. Held while they are saved.
  saved: Mutex<Vec<PathBuf>>,
}

impl Kit {
  pub async fn open(
    parts: Arc<Parts>,
    chat: Listed,
    questions: Questions,
    changes: Changes,
    works: impl Fn() -> bool + Send + Sync + 'static,
  ) -> Result<Arc<Self>, Refusal> {
    blocking(move || {
      is_there(&chat.project)?;
      let log = open_log(&parts.logs, chat.id)?;
      let setup = Setup {
        workspace: chat.project.clone().into(),
        trusted: trusted(&parts.settings.now(), &chat.project),
        data: Some(parts.data.clone()),
        mode: chat.mode,
        log,
        questions: questions.clone(),
        changes,
      };
      let desk = Desk::open(setup).map_err(|error| cannot_be_opened(&chat.project, &error))?;
      let tasks = Tasks::keeping_in(&parts.outputs);
      let shells = Shells::find();
      let names = shells.names().into_iter().map(|(_, name)| name.to_owned()).collect();
      let skill = Arc::new(Skill::new(skills::Found::default()));
      let pane = Pane::new(parts.pages.clone(), chat.id, questions.clone());
      let browser = Arc::new(UseBrowser::new(parts.browser.clone(), pane, works));
      let tools = tools(&parts, questions, &tasks, shells, &browser, &skill);
      Ok(Arc::new(Self {
        project: chat.project,
        desk,
        tasks,
        shells: names,
        browser,
        skill,
        tools: Arc::new(tools),
        saved: Mutex::default(),
        parts,
      }))
    })
    .await
  }

  pub fn settings(&self) -> Arc<Settings> {
    self.parts.settings.now()
  }

  pub fn limit_of(&self, by: &Begun) -> Option<Limit> {
    self.parts.limits.met_by(&by.account, by.model.as_deref())
  }

  pub fn reach(&self) -> Option<Reach> {
    reach(&self.parts, &self.project)
  }

  pub fn chats(&self) -> Arc<Chats> {
    self.parts.chats.clone()
  }

  pub fn commands(&self) -> OfProject {
    commands(&self.parts, &self.project, self.desk.workspace().trusted())
  }

  pub fn trust(&self) -> &Trust {
    &self.parts.trust
  }

  pub fn pages(&self) -> &Pages {
    &self.parts.pages
  }

  pub fn shelves(&self, not_for_helpers: Option<Arc<dyn Shelf>>) -> Vec<Arc<dyn Shelf>> {
    let mut shelves = vec![self.tools.clone()];
    shelves.extend(not_for_helpers);
    shelves.push(self.parts.servers.clone());
    shelves.push(Arc::new(Finding::new(shelves.clone())));
    shelves
  }

  pub async fn agent(&self, account: &str) -> Result<Arc<dyn Agent>, SettingsError> {
    let nowhere = Browser::new(|_| Err(io::Error::other(told!("sign_in.not_from_a_chat"))));
    self.parts.agent(account, nowhere).await
  }

  /// Only between two turns: an agent at work was told of the folders and skills that this replaces.
  pub async fn renew(&self) -> Result<(), Refusal> {
    self.renew_folders().await?;
    let own = self.parts.home.as_deref().map(skills::kept_in).unwrap_or_default();
    let (desk, skill, project) = (self.desk.clone(), self.skill.clone(), self.project.clone());
    let data = self.parts.data.clone();
    blocking(move || {
      skill.offer(skills::find(
        project.as_ref(),
        &desk.workspace().trusted(),
        Some(&data),
        &own,
      ));
      Ok(())
    })
    .await
  }

  /// Also in the middle of a turn, for a command in JavaScript: the agent that works then asks about a folder that is no longer
  /// trusted.
  pub async fn renew_folders(&self) -> Result<(), Refusal> {
    let mut saved = self.saved.lock().await;
    self.save_folders(&mut saved).await;
    let trusted = trusted(&self.settings(), &self.project);
    let (desk, project) = (self.desk.clone(), self.project.clone());
    let gone = mem::take(&mut *saved);
    blocking(move || {
      desk.workspace().set_trusted(&trusted, &gone);
      is_there(&project)
    })
    .await
  }

  pub async fn instructions(&self, agent: Arc<dyn Agent>, tools: Vec<String>, helper: bool) -> Result<String, Refusal> {
    let (project, shells) = (self.project.clone(), self.shells.clone());
    let (trusted, mode) = (self.desk.workspace().trusted(), self.desk.approval().mode());
    let (data, servers) = (self.parts.data.clone(), self.parts.servers.words());
    blocking(move || {
      Ok(instructions::write(&About {
        folder: project.as_ref(),
        trusted: &trusted,
        system: system::name(),
        shells: &shells,
        date: jiff::ZonedDateTime::now().date(),
        mode,
        tools: &tools,
        called: &|tool| agent.tool_name(tool),
        servers: &servers,
        data: Some(&data),
        helper,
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

  /// One that cannot be saved counts in this chat all the same, and is tried again later.
  async fn save_folders(&self, saved: &mut Vec<PathBuf>) {
    for folder in self.desk.workspace().newly_trusted() {
      if saved.contains(&folder) {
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
  fn agents(&self) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for account in &self.settings().accounts {
      if !names.iter().any(|name| name == account.agent.name()) {
        names.push(account.agent.name().into());
      }
    }
    names
  }

  fn equip<'a>(&'a self, agent: &'a str) -> BoxFuture<'a, Result<Equipment, String>> {
    Box::pin(async move {
      let settings = self.settings();
      let mut accounts = settings.accounts.iter();
      let account = accounts
        .find(|account| account.agent.name() == agent)
        .ok_or("The user has no account for it any more.")?;
      let agent = self.agent(&account.id).await;
      let agent = agent.map_err(|error| of_settings(error).told.sentence)?;
      let shelves = self.shelves(None);
      let offered = shelves.iter().flat_map(|shelf| shelf.tools());
      let offered = offered.filter(|tool| !tool.on_demand());
      let names = offered.map(|tool| tool.definition().name).collect();
      let instructions = self.instructions(agent.clone(), names, true).await;
      Ok(Equipment {
        agent,
        account: account.id.clone(),
        shelves,
        instructions: instructions.map_err(|refusal| refusal.told.sentence)?,
        model: account.model.clone(),
        effort: account.effort.clone(),
      })
    })
  }
}

pub fn trusted(settings: &Settings, project: &str) -> Vec<PathBuf> {
  let project = settings.project(project);
  let folders = project.iter().flat_map(|project| &project.trusted);
  folders.map(PathBuf::from).collect()
}

/// `None` once the project has left the settings, and with it the folders that the person trusts there.
pub fn reach(parts: &Parts, project: &str) -> Option<Reach> {
  let settings = parts.settings.now();
  settings.project(project).map(|_| Reach {
    project: project.into(),
    trusted: trusted(&settings, project),
    data: parts.data.clone(),
  })
}

pub fn commands(parts: &Parts, project: &str, trusted: Vec<PathBuf>) -> OfProject {
  OfProject {
    project: project.into(),
    trusted,
    data: parts.data.clone(),
    home: parts.home.clone(),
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
  refused(told!("project.not_opened", folder = project, why = error))
}

/// The last calls of a turn that was stopped can still have the log open for a moment.
fn open_log(folder: &Path, chat: ChatId) -> Result<ToolLog, Refusal> {
  fs::create_dir_all(folder).map_err(|error| no_log(folder, &error))?;
  let file = folder.join(format!("{chat}.jsonl"));
  let give_up = Instant::now() + PATIENCE;
  loop {
    match ToolLog::open(&file) {
      Err(error) if is_in_use(&error) && Instant::now() < give_up => thread::sleep(PAUSE),
      opened => return opened.map_err(|error| no_log(&file, &error)),
    }
  }
}

fn is_in_use(error: &io::Error) -> bool {
  error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32)
}

fn no_log(path: &Path, error: &io::Error) -> Refusal {
  let file = path.display().to_string();
  refused(match is_in_use(error) {
    true => told!("chat.log_in_use", file),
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
  use std::os::windows::fs::OpenOptionsExt;

  use super::*;

  #[test]
  fn room_says_what_to_do_about_its_log() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("1.jsonl");
    let mut open = fs::OpenOptions::new();
    let _held = open.write(true).create(true).share_mode(0).open(&file).unwrap();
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
