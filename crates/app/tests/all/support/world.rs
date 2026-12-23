//! What the runner of a test has in its memory, and what it makes of each ask. As far as a window can tell it does what the
//! real one does. Only that no agent works behind it: what agents do is played by the test, see [`Conversation`].

use std::collections::BTreeMap;

use serde_json::Value;
use simpleharness::known::Seen;
use simpleharness_link::agent::{Limit, Model, Standing};
use simpleharness_link::approval::FileChange;
use simpleharness_link::changes::{Edited, Lines};
use simpleharness_link::chat::{Begun, ChatId, Entry, Listed, Now, Outcome, Picture, Question, Reply as Said, What};
use simpleharness_link::messages::{Ask, Refusal, Reply, Shown, With};
use simpleharness_link::project::{Folder, FolderKind, Page, Surroundings};
use simpleharness_link::question::Who;
use simpleharness_link::server::{self, Server, ServerPlace, ServerState, ServerStatus};
use simpleharness_link::settings::{Account, AgentKind, Change, Project, ServerForm, Settings};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::turn::{Ended, FailureKind, Helped, HelperNews, Image, Step, ToolAnswer, ToolCall};

pub type Answer = Result<Reply, Refusal>;

/// All that there is. A test changes it with `stage.change(..)`, and the window is told of what is different then.
#[derive(Clone, Default)]
pub struct World {
  pub settings: Settings,
  pub servers: Vec<ServerStatus>,
  pub limits: Vec<Limit>,
  pub chats: Vec<Conversation>,
  /// By the account's id. One that is not in here can be used, and nothing more is known of it.
  pub standings: BTreeMap<String, Result<Standing, Refusal>>,
  /// The same. An account that is not in here has no models to tell.
  pub models: BTreeMap<String, Result<Vec<Model>, Refusal>>,
  /// By the project's folder.
  pub surroundings: BTreeMap<String, Surroundings>,
  /// The files of all projects, found by their paths.
  pub pages: Vec<Page>,
  /// Folders that are not ordinary ones, or not there.
  pub folders: BTreeMap<String, Result<Folder, Refusal>>,
  pub remembered: Option<Value>,
  /// When the person has looked at which chat, for a window that is opened on this world.
  pub seen: Option<Seen>,
}

pub fn refusal(sentence: &str) -> Refusal {
  Refusal {
    kind: FailureKind::Other,
    sentence: sentence.to_owned(),
  }
}

fn refused<T>(sentence: &str) -> Result<T, Refusal> {
  Err(refusal(sentence))
}

impl World {
  /// What every runner begins with: the sign-ins of Claude Code and Codex that are on the computer already.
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

  /// Puts a server into another state.
  pub fn server(&mut self, name: &str, state: ServerState) {
    if let Some(status) = self.servers.iter_mut().find(|status| status.name == name) {
      status.state = state;
    }
  }

  /// Does what is asked. What waits for something, or goes on after its answer, the stage does itself.
  pub fn answer(&mut self, ask: &Ask, now: u64) -> Answer {
    match ask {
      Ask::Change(change) => return self.set(change.clone()).map(Reply::Changed),
      Ask::Standing(account) => {
        let standing = self.standings.get(account).cloned();
        return standing.unwrap_or_else(|| Ok(Standing::default())).map(Reply::Standing);
      }
      Ask::Models(account) => {
        let models = self.models.get(account).cloned();
        return models.unwrap_or_else(|| Ok(Vec::new())).map(Reply::Models);
      }

      Ask::Reconnect(server) => self.server(server, ServerState::Connecting),
      Ask::SignOutOfServer(server) => {
        self.server(server, ServerState::NeedsSignIn);
        for status in self.servers.iter_mut().filter(|status| status.name == *server) {
          status.signed_in = false;
        }
      }

      Ask::Folder(path) => {
        let ordinary = Folder {
          path: path.clone(),
          kind: FolderKind::Ordinary,
        };
        let folder = self.folders.get(path).cloned();
        return folder.unwrap_or(Ok(ordinary)).map(Reply::Folder);
      }
      Ask::Surroundings(project) => {
        let surroundings = self.surroundings.get(project).cloned();
        return Ok(Reply::Surroundings(surroundings.unwrap_or_default()));
      }
      Ask::File { path, .. } => {
        let page = self.pages.iter().find(|page| page.path == *path).cloned();
        return page
          .map(Reply::File)
          .ok_or_else(|| refusal(&format!("There is no file `{path}`.")));
      }
      Ask::Remember(value) => self.remembered = Some(value.clone()),
      Ask::Remembered => return Ok(Reply::Remembered(self.remembered.clone())),

      Ask::Begin { project, mode } => {
        if self.settings.project(project).is_none() {
          return refused("There is no such project in the settings.");
        }
        let id = self.chats.iter().map(|chat| chat.listed.id).max().unwrap_or_default() + 1;
        let mut chat = Conversation::new(id, project, "", now);
        chat.listed.mode = mode.unwrap_or(self.settings.beginning(project).mode);
        self.chats.push(chat);
        return Ok(Reply::Begun(id));
      }
      Ask::Rename { chat, title } => self.chat_mut(*chat)?.listed.title.clone_from(title),
      Ask::PutAway { chat, away } => self.chat_mut(*chat)?.listed.put_away = *away,
      Ask::Delete(chat) => {
        self.chat_mut(*chat)?;
        self.chats.retain(|other| other.listed.id != *chat);
      }
      Ask::Say { chat, message, with } => {
        let by = self.begun(with)?;
        let chat = self.chat_mut(*chat)?;
        chat.at = now;
        chat.said_with(&message.text, &message.images);
        chat.begins(&by);
      }
      Ask::TryAgain { chat, with } => {
        let by = self.begun(with)?;
        let chat = self.chat_mut(*chat)?;
        chat.at = now;
        chat.begins(&by);
      }
      Ask::Mode { chat, mode } => self.chat_mut(*chat)?.listed.mode = *mode,
      Ask::Answer { chat, question, reply } => {
        let chat = self.chat_mut(*chat)?;
        chat.at = now;
        chat.answered(*question, reply.clone());
      }
      Ask::Stop(chat) => self.chat_mut(*chat)?.stops(now),
      Ask::StopHelper { chat, helper } => {
        let chat = self.chat_mut(*chat)?;
        chat.at = now;
        chat.helps(*helper, HelperNews::Ended(Ended::Stopped));
      }
      Ask::StopTask { chat, task } => {
        let tasks = self.chat_mut(*chat)?.tasks.iter_mut();
        for task in tasks.filter(|own| own.id == *task && !own.state.is_over()) {
          task.state = TaskState::Stopped { at: now };
        }
      }
      Ask::Picture { chat, name } => return Ok(Reply::Picture(self.chat_mut(*chat)?.pictures.get(name).cloned())),
      Ask::FileChange { chat, path } => {
        let changes = &self.chat_mut(*chat)?.changes;
        let change = changes.iter().find(|change| change.path == *path).cloned();
        return Ok(Reply::FileChange(change));
      }
      Ask::StopAll => {
        for chat in &mut self.chats {
          chat.stops(now);
          for task in chat.tasks.iter_mut().filter(|task| !task.state.is_over()) {
            task.state = TaskState::Stopped { at: now };
          }
        }
      }

      Ask::Follow
      | Ask::Open { .. }
      | Ask::Close { .. }
      | Ask::Output { .. }
      | Ask::SignIn(_)
      | Ask::CancelSignIn(_)
      | Ask::SignInToServer(_)
      | Ask::CancelSignInToServer(_) => unreachable!("the stage does this itself"),
    }
    Ok(Reply::Done)
  }

  /// Who works on a turn that goes with this.
  pub fn begun(&self, with: &With) -> Result<Begun, Refusal> {
    let account = self.settings.account(&with.account);
    let account = account.ok_or_else(|| refusal("This account is no longer there."))?;
    Ok(Begun {
      agent: account.agent.name().to_owned(),
      account: account.id.clone(),
      model: with.model.clone().or_else(|| account.model.clone()),
      effort: with.effort.clone().or_else(|| account.effort.clone()),
    })
  }

  fn project(&mut self, folder: &str) -> Result<&mut Project, Refusal> {
    let project = self
      .settings
      .projects
      .iter_mut()
      .find(|project| project.folder == folder);
    project.ok_or_else(|| refusal("There is no such project any more."))
  }

  fn account(&mut self, id: &str) -> Result<&mut Account, Refusal> {
    let account = self.settings.accounts.iter_mut().find(|account| account.id == id);
    account.ok_or_else(|| refusal("This account is no longer there."))
  }

  /// Changes the settings, and gives back the name of what was added.
  fn set(&mut self, change: Change) -> Result<Option<String>, Refusal> {
    let general = &mut self.settings.general;
    match change {
      Change::StartWith(account) => general.start_with = account,
      Change::Mode(mode) => general.mode = mode,
      Change::Theme(theme) => general.theme = theme,
      Change::Delegation(on) => general.delegation = on,

      Change::AddAccount(new) => {
        let id = (1..)
          .map(|number| format!("account-{number}"))
          .find(|id| self.settings.account(id).is_none())
          .expect("there is a number for it");
        self.settings.accounts.push(Account {
          id: id.clone(),
          name: new.name,
          agent: new.agent,
          key: new.key.map(|_| format!("{id}/key")),
          model: new.model,
          effort: new.effort,
        });
        return Ok(Some(id));
      }
      Change::RenameAccount { account, name } => self.account(&account)?.name = name,
      Change::AccountModel { account, model, effort } => {
        let account = self.account(&account)?;
        (account.model, account.effort) = (model, effort);
      }
      Change::AccountKey { account, key } => {
        let name = format!("{account}/key");
        self.account(&account)?.key = key.map(|_| name);
      }
      Change::MoveAccount { account, to } => {
        let moved = self.account(&account)?.clone();
        let accounts = &mut self.settings.accounts;
        accounts.retain(|other| other.id != account);
        let same = |other: &Account| other.agent.name() == moved.agent.name();
        let places: Vec<usize> = (0..accounts.len()).filter(|at| same(&accounts[*at])).collect();
        let last = places.last().map_or(accounts.len(), |last| last + 1);
        accounts.insert(places.get(to).copied().unwrap_or(last), moved);
      }
      Change::RemoveAccount(account) => {
        self.account(&account)?;
        self.settings.accounts.retain(|other| other.id != account);
        self.limits.retain(|limit| limit.account != account);
      }
      Change::Api { name, address, images } => {
        for account in &mut self.settings.accounts {
          if account.agent.name() == name {
            account.agent = AgentKind::Api {
              name: name.clone(),
              address: address.clone(),
              images,
            };
          }
        }
      }

      Change::AddServer(form) => self.put_server(form, None)?,
      Change::ChangeServer { server, form } => self.put_server(form, Some(&server))?,
      Change::SwitchServer { server, on } => {
        let set_up = self.settings.servers.iter_mut().find(|other| other.name == server);
        set_up.ok_or_else(|| refusal("There is no such server any more."))?.on = on;
        self.server(&server, if on { ServerState::Connecting } else { ServerState::Off });
      }
      Change::RemoveServer(server) => {
        self.settings.servers.retain(|other| other.name != server);
        self.servers.retain(|other| other.name != server);
      }

      Change::AddProject(folder) => {
        if self.settings.project(&folder).is_none() {
          self.settings.projects.push(Project {
            folder: folder.clone(),
            ..Project::default()
          });
        }
        return Ok(Some(folder));
      }
      Change::RemoveProject(folder) => self.settings.projects.retain(|project| project.folder != folder),
      Change::Trust { project, folder } => {
        let trusted = &mut self.project(&project)?.trusted;
        if !trusted.contains(&folder) {
          trusted.push(folder.clone());
        }
        return Ok(Some(folder));
      }
      Change::Distrust { project, folder } => self.project(&project)?.trusted.retain(|other| *other != folder),
      Change::ProjectStartWith { project, account } => self.project(&project)?.start_with = account,
      Change::ProjectMode { project, mode } => self.project(&project)?.mode = mode,
    }
    Ok(None)
  }

  fn put_server(&mut self, form: ServerForm, old: Option<&str>) -> Result<(), Refusal> {
    let mut server = form.server;
    let is_taken = |other: &&Server| other.name.eq_ignore_ascii_case(&server.name) && Some(&*other.name) != old;
    if self.settings.servers.iter().any(|other| is_taken(&other)) {
      return refused(&format!(
        "There is a server `{}` already. Take another name.",
        server.name
      ));
    }
    // What was typed is known by another name from now on, as with the real runner.
    let own = server.name.clone();
    let locked = |name: &mut String| {
      if form.typed.contains_key(name) {
        *name = format!("server/{own}/{name}");
      }
    };
    let fields = match &mut server.place {
      ServerPlace::Web { headers, client, .. } => {
        client
          .iter_mut()
          .filter_map(|client| client.secret.as_mut())
          .for_each(locked);
        headers
      }
      ServerPlace::Program { environment, .. } => environment,
    };
    for field in fields {
      if let server::Value::Locked(name) = &mut field.value {
        locked(name);
      }
    }
    let status = ServerStatus {
      name: server.name.clone(),
      state: if server.on {
        ServerState::Connecting
      } else {
        ServerState::Off
      },
      signed_in: false,
    };
    let at = |names: Vec<&str>| old.and_then(|old| names.iter().position(|name| *name == old));
    match at(self.settings.servers.iter().map(|server| &*server.name).collect()) {
      Some(at) => self.settings.servers[at] = server,
      None => self.settings.servers.push(server),
    }
    match at(self.servers.iter().map(|status| &*status.name).collect()) {
      Some(at) => self.servers[at] = status,
      None => self.servers.push(status),
    }
    Ok(())
  }
}

/// A chat as the runner has it. What a person and agents do in it is written with the functions below, one after another;
/// each happens at the time `at`, which [`Conversation::wait`] moves on. In a chat of the stage that is the time of its
/// clock.
#[derive(Clone)]
pub struct Conversation {
  pub listed: Listed,
  pub entries: Vec<Entry>,
  pub tasks: Vec<Task>,
  /// The files that are not as they were before the chat.
  pub files: Vec<Edited>,
  /// What each command has printed.
  pub printed: BTreeMap<u32, String>,
  pub pictures: BTreeMap<String, Image>,
  /// The changed files before and after.
  pub changes: Vec<FileChange>,
  pub at: u64,
  /// Whose steps come next, if not those of the agent itself.
  helper: Option<u32>,
}

impl Conversation {
  pub fn new(id: ChatId, project: &str, title: &str, at: u64) -> Self {
    Self {
      listed: Listed {
        id,
        project: project.to_owned(),
        title: title.to_owned(),
        begun: at,
        changed: at,
        put_away: false,
        mode: simpleharness_link::approval::Mode::default(),
        now: Now::Idle,
        ended: None,
      },
      entries: Vec::new(),
      tasks: Vec::new(),
      files: Vec::new(),
      printed: BTreeMap::new(),
      pictures: BTreeMap::new(),
      changes: Vec::new(),
      at,
      helper: None,
    }
  }

  /// As the list of chats has it.
  pub fn shown(&self) -> Shown {
    let running = self.tasks.iter().filter(|task| !task.state.is_over());
    Shown {
      chat: self.listed.clone(),
      commands: u32::try_from(running.count()).expect("they are not so many"),
    }
  }

  pub fn last(&self) -> u64 {
    self.entries.last().map_or(0, |last| last.number)
  }

  /// What happens next, happens so many seconds later.
  pub fn wait(&mut self, seconds: u64) {
    self.at += seconds * 1000;
  }

  /// Moves all that has happened, so that the last of it was at this time.
  pub fn ends_at(&mut self, at: u64) {
    let before = self.at;
    let moved = |time: &mut u64| *time = time.wrapping_add(at).wrapping_sub(before);
    moved(&mut self.listed.begun);
    moved(&mut self.listed.changed);
    for entry in &mut self.entries {
      moved(&mut entry.at);
      if let What::Step(Step::Retry { at, .. }) = &mut entry.what {
        moved(at);
      }
    }
    for task in &mut self.tasks {
      moved(&mut task.begun);
      if let TaskState::LeftRunning { at, .. } | TaskState::Ended { at, .. } | TaskState::Stopped { at } =
        &mut task.state
      {
        moved(at);
      }
    }
    self.at = at;
  }

  /// Puts down what has happened, and gives back its number.
  pub fn add(&mut self, what: What) -> u64 {
    self.add_with(what, Vec::new())
  }

  fn add_with(&mut self, what: What, pictures: Vec<Picture>) -> u64 {
    let length = match &what {
      What::Step(Step::Text(text)) => text.len() as u64,
      What::Helped(Helped {
        what: HelperNews::Step(Step::Text(text)),
        ..
      }) => text.len() as u64,
      _ => 1,
    };
    let number = self.last() + length;
    self.entries.push(Entry {
      number,
      at: self.at,
      what,
      pictures,
    });
    number
  }

  /// The person says something.
  pub fn said(&mut self, text: &str) {
    self.said_with(text, &[]);
  }

  pub fn said_with(&mut self, text: &str, images: &[Image]) {
    let pictures = images.iter().map(|image| self.keep(image)).collect();
    self.add_with(What::Said(text.to_owned()), pictures);
    if self.listed.title.is_empty() {
      let line = text.lines().next().unwrap_or_default();
      self.listed.title = line.chars().take(200).collect();
    }
    self.listed.changed = self.at;
  }

  /// Keeps a picture with the chat, under a name of its own.
  pub fn keep(&mut self, image: &Image) -> Picture {
    let ending = image.media_type.rsplit('/').next().unwrap_or("png");
    let name = format!("{}.{ending}", self.pictures.len() + 1);
    self.pictures.insert(name.clone(), image.clone());
    Picture {
      name,
      media_type: image.media_type.clone(),
    }
  }

  /// An agent begins to answer.
  pub fn begins(&mut self, by: &Begun) {
    self.add(What::Begun(by.clone()));
    self.listed.now = Now::Working;
    self.listed.changed = self.at;
  }

  pub fn step(&mut self, step: Step) -> u64 {
    self.add(match self.helper {
      None => What::Step(step),
      Some(helper) => What::Helped(Helped {
        helper,
        what: HelperNews::Step(step),
      }),
    })
  }

  /// All steps in here are those of a helper.
  pub fn as_helper(&mut self, helper: u32, does: impl FnOnce(&mut Self)) {
    self.helper = Some(helper);
    does(self);
    self.helper = None;
  }

  pub fn helps(&mut self, helper: u32, what: HelperNews) {
    self.add(What::Helped(Helped { helper, what }));
  }

  pub fn text(&mut self, text: &str) {
    self.step(Step::Text(text.to_owned()));
  }

  pub fn calls(&mut self, id: &str, tool: &str, arguments: Value) {
    self.step(Step::ToolCall(ToolCall {
      id: id.to_owned(),
      tool: tool.to_owned(),
      arguments,
    }));
  }

  /// What a call got back.
  pub fn gives(&mut self, id: &str, text: &str) {
    self.step(Step::ToolResult {
      id: id.to_owned(),
      answer: ToolAnswer::ok(text),
    });
  }

  /// A call that has failed, or was not allowed.
  pub fn fails(&mut self, id: &str, text: &str) {
    self.step(Step::ToolResult {
      id: id.to_owned(),
      answer: ToolAnswer::failed(text),
    });
  }

  /// A call and at once what it got back.
  pub fn uses(&mut self, id: &str, tool: &str, arguments: Value, gives: &str) {
    self.calls(id, tool, arguments);
    self.gives(id, gives);
  }

  /// A call has changed a file.
  pub fn edits(&mut self, call: &str, edited: Edited) {
    self.add(What::Changed(simpleharness_link::chat::Changed {
      call: call.to_owned(),
      files: vec![edited.clone()],
    }));
    match self.files.iter_mut().find(|file| file.path == edited.path) {
      Some(file) => {
        let lines = file.lines.zip(edited.lines);
        file.lines = lines.map(|(before, now)| Lines {
          added: before.added + now.added,
          removed: before.removed + now.removed,
        });
        file.who = edited.who;
      }
      None => self.files.push(edited),
    }
  }

  /// An agent asks, and waits. Gives back the number by which it is answered.
  pub fn asks(&mut self, who: Who, question: Question) -> u64 {
    self.listed.now = Now::Waiting;
    self.add(What::Asked { who, question })
  }

  /// The questions that nobody has answered.
  pub fn open_questions(&self) -> Vec<u64> {
    let mut open = Vec::new();
    for entry in &self.entries {
      match &entry.what {
        What::Asked { .. } => open.push(entry.number),
        What::Answered { question, .. } | What::Withdrawn { question } => open.retain(|other| other != question),
        _ => {}
      }
    }
    open
  }

  pub fn answered(&mut self, question: u64, reply: Said) {
    self.add(What::Answered { question, reply });
    if self.open_questions().is_empty() && self.listed.now == Now::Waiting {
      self.listed.now = Now::Working;
    }
  }

  /// A call runs a command.
  pub fn runs(&mut self, task: Task) {
    self.tasks.push(task);
  }

  pub fn prints(&mut self, task: u32, text: &str) {
    self.printed.entry(task).or_default().push_str(text);
  }

  /// A command is over.
  pub fn is_over(&mut self, task: u32, code: i32) {
    let at = self.at;
    for task in self.tasks.iter_mut().filter(|own| own.id == task) {
      task.state = TaskState::Ended { code, at };
    }
  }

  /// The turn is over.
  pub fn ends(&mut self, how: Ended) {
    self.listed.ended = Some(Outcome::from(&how));
    self.add(What::Ended(how));
    self.listed.now = Now::Idle;
    self.listed.changed = self.at;
  }

  /// The person stops what works here, if anything does.
  fn stops(&mut self, now: u64) {
    if self.listed.now == Now::Idle {
      return;
    }
    self.at = now;
    for question in self.open_questions() {
      self.add(What::Withdrawn { question });
    }
    self.ends(Ended::Stopped);
  }
}

/// An agent of a chat, as it asks or changes something.
pub fn who(agent: &str) -> Who {
  Who {
    agent: agent.to_owned(),
    helper_of: None,
    helper: None,
  }
}

/// The same for a helper.
pub fn helper(agent: &str, of: &str, number: u32) -> Who {
  Who {
    agent: agent.to_owned(),
    helper_of: Some(of.to_owned()),
    helper: Some(number),
  }
}
