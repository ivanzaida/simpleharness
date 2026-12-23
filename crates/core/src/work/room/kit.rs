//! What the agents of one chat work with. The one that answers and its helpers have the same.

use std::fs;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use simpleharness_link::chat::{ChatId, Listed};
use simpleharness_link::messages::Refusal;
use tokio::sync::Mutex;
use tokio::task::spawn_blocking;
use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;

use super::refusal::{fault, of_settings, refused};
use super::{Parts, system};
use crate::agent::{Agent, Browser};
use crate::conversation::Chats;
use crate::helpers::{Equipment, Staff};
use crate::instructions::{self, About};
use crate::mcp::{ListMcpResources, ReadMcpResource};
use crate::question::Questions;
use crate::settings::{Change, Settings, SettingsError};
use crate::skills;
use crate::tasks::Tasks;
use crate::tools::apply_patch::ApplyPatch;
use crate::tools::ask_user::AskUser;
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
use crate::tools::web_search::WebSearch;
use crate::tools::write_file::WriteFile;
use crate::tools::{Desk, EditFile, ReadFile, Setup};

/// How long a room before this one may take to let go of the log.
const PATIENCE: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(20);

/// Our own tools, in the order in which a model reads them. A new one gets its line here.
///
/// `delegate` is not among them, for helpers do not get it. The room puts it beside these.
fn tools(parts: &Parts, questions: Questions, tasks: &Tasks, shells: Shells, skill: &Arc<Skill>) -> Vec<Arc<dyn Tool>> {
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
    Arc::new(WebSearch::with(parts.browser.clone(), parts.engine.clone())),
    Arc::new(WebFetch::new(parts.browser.clone())),
    Arc::new(AskUser::new(questions)),
    Arc::new(UpdatePlan),
    skill.clone(),
    Arc::new(ListMcpResources::new(parts.servers.clone())),
    Arc::new(ReadMcpResource::new(parts.servers.clone())),
  ]
}

/// The desk of a chat and the tools on it. It does not know the helpers, for they have it: neither would ever go.
pub struct Kit {
  parts: Arc<Parts>,
  /// Its folder, as the runner writes it.
  pub project: String,
  pub desk: Arc<Desk>,
  pub tasks: Tasks,
  /// For an agent to read, the default first.
  shells: Vec<String>,
  skill: Arc<Skill>,
  tools: Arc<dyn Shelf>,
  /// Of the folders that the person has trusted in this chat, those that the settings have. Held while they are saved.
  saved: Mutex<Vec<PathBuf>>,
}

impl Kit {
  pub async fn open(
    parts: Arc<Parts>,
    chat: Listed,
    questions: Questions,
    changes: Changes,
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
      let tools = tools(&parts, questions, &tasks, shells, &skill);
      Ok(Arc::new(Self {
        project: chat.project,
        desk,
        tasks,
        shells: names,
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

  pub fn chats(&self) -> Arc<Chats> {
    self.parts.chats.clone()
  }

  /// All that one agent finds its tools on. `delegate` is for the one that answers.
  pub fn shelves(&self, delegate: Option<Arc<dyn Shelf>>) -> Vec<Arc<dyn Shelf>> {
    let mut shelves = vec![self.tools.clone()];
    shelves.extend(delegate);
    shelves.push(self.parts.servers.clone());
    shelves.push(Arc::new(Finding::new(shelves.clone())));
    shelves
  }

  /// The agent of an account, as it is set now. If it meets a limit, all windows hear of it.
  pub async fn agent(&self, account: &str) -> Result<Arc<dyn Agent>, SettingsError> {
    // A person signs in from the settings, and no agent asks for it while it works.
    let nowhere = Browser::new(|_| Err(io::Error::other("nobody signs in from a chat")));
    let agent = self.parts.agents.agent(&self.parts.settings, account, nowhere);
    Ok(self.parts.limits.watched(account, agent.await?))
  }

  /// Takes the trusted folders as they are set now, and the skills as they are on disk. This belongs between two turns:
  /// an agent at work was told of the others.
  pub async fn renew(&self) -> Result<(), Refusal> {
    let mut saved = self.saved.lock().await;
    self.save_folders(&mut saved).await;
    let trusted = trusted(&self.settings(), &self.project);
    let own = self.parts.home.as_deref().map(skills::kept_in).unwrap_or_default();
    let (desk, skill, project) = (self.desk.clone(), self.skill.clone(), self.project.clone());
    let data = self.parts.data.clone();
    let gone = mem::take(&mut *saved);
    blocking(move || {
      desk.workspace().set_trusted(&trusted, &gone);
      is_there(&project)?;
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

  /// What this agent is told, which is offered these tools.
  pub async fn instructions(&self, agent: Arc<dyn Agent>, tools: Vec<String>, helper: bool) -> Result<String, Refusal> {
    let (project, shells) = (self.project.clone(), self.shells.clone());
    let (trusted, mode) = (self.desk.workspace().trusted(), self.desk.approval().mode());
    let data = self.parts.data.clone();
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
        data: Some(&data),
        helper,
      }))
    })
    .await
  }

  /// Puts each folder that the person trusts in this chat into the settings of the project, for all later chats, as soon
  /// as they do.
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

  /// Comes back when all of them that can be saved are.
  pub async fn keep_new_folders(&self) {
    self.save_folders(&mut *self.saved.lock().await).await;
  }

  /// One that cannot be saved counts in this chat all the same, and is tried again with the next one and the next turn.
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

/// An error is for the model that wants to hand on its work.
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
      let agent = agent.map_err(|error| of_settings(error).sentence)?;
      let shelves = self.shelves(None);
      let offered = shelves.iter().flat_map(|shelf| shelf.tools());
      let offered = offered.filter(|tool| !tool.on_demand());
      let names = offered.map(|tool| tool.definition().name).collect();
      let instructions = self.instructions(agent.clone(), names, true).await;
      Ok(Equipment {
        agent,
        account: account.id.clone(),
        shelves,
        instructions: instructions.map_err(|refusal| refusal.sentence)?,
        model: account.model.clone(),
        effort: account.effort.clone(),
      })
    })
  }
}

/// A project that is not among the settings has none.
pub fn trusted(settings: &Settings, project: &str) -> Vec<PathBuf> {
  let project = settings.project(project);
  let folders = project.iter().flat_map(|project| &project.trusted);
  folders.map(PathBuf::from).collect()
}

/// It may have been moved or deleted, or be on a disk that is not there today.
pub fn is_there(project: &str) -> Result<(), Refusal> {
  match fs::metadata(project) {
    Ok(folder) if folder.is_dir() => Ok(()),
    Err(error) if error.kind() != io::ErrorKind::NotFound => Err(cannot_be_opened(project, &error)),
    _ => Err(refused(format!(
      "The folder of this project is no longer there: `{project}`. Put it back, or go on in a chat of another project."
    ))),
  }
}

pub fn cannot_be_opened(project: &str, error: &io::Error) -> Refusal {
  refused(format!(
    "The folder of this project cannot be opened: `{project}`. Windows says: {error}."
  ))
}

/// The room that this chat had before may be gone, and the last calls of the turn that was stopped with it still there for
/// a moment. Until they are, the log is theirs.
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
  let path = path.display();
  refused(match is_in_use(error) {
    true => format!(
      "Another program has the log of this chat open, and nothing runs without it: `{path}`. Close that program, or start \
       simpleharness again."
    ),
    false => format!(
      "The log of this chat cannot be written, and nothing runs without it: `{path}`. Windows says: {error}. Mend that and \
       try again."
    ),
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
    let said = |path: &Path| no_log(path, &ToolLog::open(path).err().unwrap()).sentence;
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
