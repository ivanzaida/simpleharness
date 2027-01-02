pub(super) mod tool;

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::future::join_all;
use futures_util::stream::FuturesUnordered;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value as Json, json};
use simpleharness_link::approval::{FileChange, Part};
use simpleharness_link::chat::{Begun, Message};
use simpleharness_link::commands::Command;
use simpleharness_link::messages::{News, Refusal, With};
use simpleharness_link::question::{ChoiceOption, Who};
use simpleharness_link::scripts::{
  Allows, Fault, FaultKind, ForWindow, NotNamed, Script, ScriptAnswer, ScriptAsks, ScriptEnded, ScriptNews,
  Secret as AskedFor, Since, ToRun,
};
use simpleharness_link::settings::Project;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, FailureKind, Step, ToolAnswer, ToolCall};
use simpleharness_link::visible::written_out;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use super::kit::Kit;
use super::refusal::{of_chat, refused};
use super::{Room, begun, fault};
use crate::conversation::{Chat, Cover, NotAnswered, Sent, TurnReply};
use crate::helpers::rights::Rights;
use crate::hidden::Hidden;
use crate::process;
use crate::scripts::app::{self, Answer, AppError, Asked, Code, Running};
use crate::scripts::count::count;
use crate::scripts::engine::{Broke, Source};
use crate::scripts::find::Loaded;
use crate::scripts::named::in_words;
use crate::scripts::trust::{Allowed, MOST_BYTES_KEPT, Owner};
use crate::scripts::uses::{OfChat, Uses};
use crate::settings::secrets::is_same_name;
use crate::skills::apart;
use crate::tools::Image;
use crate::tools::commands::{RunProgram, shown_line};
use crate::tools::list_files::ListFiles;
use crate::tools::path::Workspace;
use crate::tools::search::Search;
use crate::tools::tool::{Shelf, Tool};
use crate::tools::write_file::WriteFile;
use crate::tools::{Desk, picture, tool::Answer as Output};
use crate::tools::{Door, EditFile, ReadFile, WhyNot};

const MOST_AT_ONCE: usize = 8;
const MOST_SHOWN: usize = 1000;
const MOST_BYTES_SHOWN: usize = 256 * 1024;
const MOST_NOTICES: usize = 20;
const MOST_CHATS: usize = 10;
const MOST_CHOICES: usize = 100;
const LONGEST_QUESTION: usize = 2000;
const LONGEST_LABEL: usize = 200;
const MOST_SAID: usize = 256 * 1024;
const LONGEST_PATH: usize = 1024;
const MOST_PATHS_LOOKED_AT: usize = 100;
const RUN_DURING_A_PLAN: [&str; 3] = ["read_file", "list_files", "search"];
/// The command has all of it.
const MOST_BYTES_OF_A_STEP_IN_THE_CHAT: usize = 4 * 1024;

#[derive(Default)]
pub struct Runs {
  /// Of two in one chat the second waits for the first.
  turn: Arc<tokio::sync::Mutex<()>>,
  agent_turn: Arc<tokio::sync::Mutex<()>>,
  all: Mutex<HashMap<u64, Run>>,
}

struct Run {
  stop: CancellationToken,
  task: AbortOnDropHandle<()>,
}

impl Runs {
  fn all(&self) -> MutexGuard<'_, HashMap<u64, Run>> {
    self.all.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// Comes back when the end of each is in the chat.
  pub async fn stop(&self) {
    let all = std::mem::take(&mut *self.all());
    all.values().for_each(|run| run.stop.cancel());
    // If one broke, that is in the log already.
    join_all(all.into_values().map(|run| run.task)).await;
  }
}

impl Room {
  /// Comes back when the run is in the chat. From there on it says itself what becomes of it.
  pub(super) async fn runs(&self, name: String, file: String, message: Message, with: &With) -> Result<(), Refusal> {
    self.kit.has_its_folder().await?;
    let loaded = self.load(&name, &file).await.map_err(refused)?;
    // In a worktree this can be another one than the window has named.
    let file = loaded.file;
    let by = begun(&self.kit.settings(), with)?;
    let text = message.text;
    let are_hidden = self.kit.covers.are_given_in(&text).await;
    are_hidden.map_err(|why| refused(Told::said(why)))?;
    let run = {
      // In one go, or a stop could miss it, and a window that goes away could leave a run that never ends.
      let mut all = self.scripts.all();
      all.retain(|_, run| !run.task.is_finished());
      let begins = self.chat.begins_run(name, loaded.whose, file.clone(), text.clone());
      let script = begins.map_err(of_chat)?;
      let (run, stop) = (script.run, CancellationToken::new());
      let begins = Begins {
        room: self.me.clone(),
        desk: self.kit.desk.clone(),
        caller: None,
        chat: self.chat.clone(),
        kit: self.kit.clone(),
        with: with.clone(),
        script,
        file,
        text,
        by,
      };
      let task = begins.in_turn(self.scripts.turn.clone(), stop.clone());
      let task = AbortOnDropHandle::new(tokio::spawn(task));
      all.insert(run, Run { stop, task });
      run
    };
    self.chat.run_is_saved(run).await;
    Ok(())
  }

  async fn load(&self, name: &str, file: &str) -> Result<Loaded, Told> {
    load(&self.kit, name, file).await
  }

  /// What a turn gets as well: a room that was just opened knows of no plan that the person waits for, and nobody tells one that the
  /// chat went back or that the settings have changed.
  async fn catches_up(&self) -> Result<(), Refusal> {
    let one_at_a_time = self.beginning.lock().await;
    self.kit.renew_folders().await?;
    self.looks_for_plan(&one_at_a_time).await
  }

  /// Nobody tells a command that runs when the turn with the plan is over.
  async fn plan_may_be_over(&self) -> Result<(), Refusal> {
    if !self.kit.desk.approval().wants_plan() || self.chat.is_answering() {
      return Ok(());
    }
    let one_at_a_time = self.beginning.lock().await;
    self.looks_for_plan(&one_at_a_time).await
  }

  async fn looks_for_plan(&self, _: &tokio::sync::MutexGuard<'_, ()>) -> Result<(), Refusal> {
    // The yes to a plan could come between the look for it and what is made of that.
    let _no_yes = self.mode.lock().await;
    let wants = self.chat.still_wants_plan().await.map_err(of_chat)?;
    // Until its turn is over an agent can only read, also when the person has closed its plan without a yes.
    if wants || !self.chat.is_answering() {
      self.kit.desk.approval().set_wants_plan(wants);
    }
    Ok(())
  }

  /// Its message begins a turn of its own, now or when the agent that works is done.
  async fn says_for_run(&self, script: &Script, message: Message, with: &With) -> Result<Sent, Refusal> {
    let _one_at_a_time = self.beginning.lock().await;
    self.can_be_used(&message).await?;
    loop {
      let by = begun(&self.kit.settings(), with)?;
      if self.chat.is_answering() {
        let waits = self.chat.wait_for_run(script.clone(), message.clone(), by).await;
        if let Some(sent) = waits.map_err(of_chat)? {
          return Ok(sent);
        }
      }
      let by = self.answerer(with, &CancellationToken::new()).await?;
      match message.command {
        Some(Command::Plan) => self.wants_plan(&message.command),
        // Only the person can do without a plan that they have asked for.
        _ => self.wants_plan_as_before().await.map_err(of_chat)?,
      }
      let said = self.chat.say_for_run(script.clone(), message.clone(), by).await;
      if let Some(sent) = said.map_err(of_chat)? {
        return Ok(sent);
      }
    }
  }
}

async fn load(kit: &Kit, name: &str, file: &str) -> Result<Loaded, Told> {
  let (commands, name, file) = (kit.commands(), name.to_owned(), file.to_owned());
  let loaded = spawn_blocking(move || commands.script(&name, &file)).await;
  loaded.unwrap_or_else(|_| Err(fault().told))
}

struct Begins {
  caller: Option<(Who, Rights)>,
  desk: Arc<Desk>,
  room: Weak<Room>,
  chat: Arc<Chat>,
  kit: Arc<Kit>,
  with: With,
  script: Script,
  file: String,
  text: String,
  by: Begun,
}

/// A run has an end in the chat whatever happens to it.
struct Ends {
  chat: Arc<Chat>,
  run: u64,
}

impl Drop for Ends {
  fn drop(&mut self) {
    let ended = match thread::panicking() {
      true => ScriptEnded::Unusable(fault().told),
      false => ScriptEnded::Stopped,
    };
    self.chat.ends_run(self.run, ended);
  }
}

impl Begins {
  async fn in_turn(self, turn: Arc<tokio::sync::Mutex<()>>, stop: CancellationToken) {
    let ends = Ends {
      chat: self.chat.clone(),
      run: self.script.run,
    };
    let work = async {
      let _turn = turn.lock_owned().await;
      self.run(None, &mut Output::default()).await
    };
    // A stop drops the work, and with that all it does.
    if let Some(ended) = stop.run_until_cancelled(work).await {
      ends.chat.ends_run(ends.run, ended);
    }
  }

  async fn run(self, loaded: Option<Loaded>, output: &mut Output) -> ScriptEnded {
    if let Err(ended) = self.catches_up().await {
      return ended;
    }
    // Only now, for the one before it can have run for an hour. From here on nobody looks at the files again.
    let loaded = match loaded {
      Some(loaded) => loaded,
      None => match load(&self.kit, &self.script.name, &self.file).await {
        Ok(loaded) => loaded,
        Err(why) => return ScriptEnded::Unusable(told!("script.changed_meanwhile", why).whole()),
      },
    };
    if !self.may_run(&loaded).await {
      return ScriptEnded::Denied;
    }
    // The question can have stood there for an hour as well.
    if let Err(ended) = self.catches_up().await {
      return ended;
    }
    let run = self.script.run;
    self.chat.of_run(run, ScriptNews::Starts);
    let command = match self.command(&loaded).await {
      Ok(command) => command,
      Err(refusal) => return ScriptEnded::Unusable(refusal.told),
    };
    let running = match Running::begin(command) {
      Ok(running) => running,
      Err(error) => return ScriptEnded::Unusable(told!("script.no_engine", why = &error).whole()),
    };
    let host = Arc::new(Host::new(self, loaded.uses()));
    let ended = host.serve(running).await;
    {
      let mut shown = host.shown();
      output.text = shown.for_agent.join("\n");
      output.images = std::mem::take(&mut shown.pictures);
    }
    match ended {
      Ok(()) => ScriptEnded::Done,
      Err(broke) => {
        let code = match broke.code.as_deref() {
          Some(code @ ("denied" | "stopped" | "not-in-manifest" | "not-found" | "limit" | "offline")) => {
            code.to_owned()
          }
          _ => "failed".into(),
        };
        let fault = host.fault(broke);
        output.failed = true;
        let reason = format!("{code}: {}", fault.words);
        if !output.text.is_empty() {
          output.text.insert(0, '\n');
        }
        output.text.insert_str(0, &reason);
        ScriptEnded::Failed(fault)
      }
    }
  }

  async fn catches_up(&self) -> Result<(), ScriptEnded> {
    let room = self.room.upgrade().ok_or(ScriptEnded::Stopped)?;
    let caught_up = room.catches_up().await;
    caught_up.map_err(|refusal| ScriptEnded::Unusable(refusal.told))
  }

  fn who(&self) -> Who {
    match &self.caller {
      Some((caller, _)) => Who {
        script: Some(self.script.clone()),
        ..caller.clone()
      },
      None => who(&self.script),
    }
  }

  async fn may_run(&self, loaded: &Loaded) -> bool {
    let owner = Owner::of(&loaded.whose, &self.kit.project, &loaded.name);
    let trust = self.kit.trust();
    let allowed = trust.all_of(&owner).await.unwrap_or_else(|error| {
      tracing::error!(%error, "what was allowed of a command cannot be read, and it is asked about again");
      Vec::new()
    });
    let is_allowed = allowed.iter().any(|allowed| allowed.holds_for(loaded));
    let project = &self.kit.project;
    let has_secrets = trust.has_secrets_in(project, loaded).await.unwrap_or_else(|error| {
      tracing::error!(%error, "which secrets a command is allowed cannot be read, and it is asked about again");
      false
    });
    if is_allowed && has_secrets {
      return true;
    }
    // Nothing of it has changed if only the project is another, so the question is that before a first run.
    let before = allowed.into_iter().next().filter(|_| !is_allowed);
    let to_run = self.to_run(loaded, before).await;
    match self.chat.questions().may_run(&self.who(), to_run).await {
      Some(Allows::Once) => true,
      Some(Allows::UntilItChanges) => {
        let kept = trust.allow(&owner, loaded).await;
        let kept = match kept {
          Ok(()) => trust.allow_secrets_in(project, loaded).await,
          failed => failed,
        };
        if let Err(error) = kept {
          tracing::error!(%error, "what was allowed of a command cannot be kept, and holds for this run alone");
        }
        true
      }
      Some(Allows::No) | None => false,
    }
  }

  async fn to_run(&self, loaded: &Loaded, allowed: Option<Allowed>) -> ToRun {
    let uses = loaded.uses();
    let code = compared(&loaded.code, allowed.as_ref().map_or(&[], |allowed| &allowed.code));
    let since = allowed.map(|allowed| (uses.new_since(&allowed.uses), allowed.uses.new_since(&uses)));
    let desk = self.desk.clone();
    let trusted_folders = desk.workspace().trusted_in_settings().len() as u64;
    let mut since = since.map(|(new, gone)| Since {
      new: new.wants(),
      gone: gone.wants(),
    });
    let mut wants = uses.wants();
    // If it breaks, the question still says all that the command wants.
    let mut counted = (wants.clone(), since.clone());
    let counted = spawn_blocking(move || {
      let (wants, since) = &mut counted;
      count(desk.workspace(), wants);
      if let Some(Since { new, gone }) = since {
        count(desk.workspace(), new);
        count(desk.workspace(), gone);
      }
      counted
    });
    if let Ok(counted) = counted.await {
      (wants, since) = counted;
    }
    ToRun {
      file: loaded.file.clone(),
      wants,
      trusted_folders,
      since,
      code,
    }
  }

  async fn command(&self, loaded: &Loaded) -> Result<app::Command, Refusal> {
    let uses = loaded.uses();
    let words = Command::Script {
      name: self.script.name.clone(),
      file: String::new(),
    };
    let words = words.words(&self.text).unwrap_or_default();
    let chat = match uses.chat {
      Some(_) => {
        let listed = self.kit.chats().listed(self.chat.id()).await.map_err(of_chat)?;
        let cover = self.kit.chat_history.cover().await;
        let cover = cover.map_err(|why| refused(Told::said(why)))?;
        json!({
          "id": listed.id.to_string(),
          "name": cover(listed.title),
          "agent": self.by.agent,
          "model": self.by.model,
          "mode": listed.mode,
        })
      }
      None => Json::Null,
    };
    let project = Project {
      folder: self.kit.project.clone(),
      ..Project::default()
    };
    let project = match &uses.project {
      Some(_) => json!({"name": project.name(), "folder": self.desk.folder()}),
      None => json!({}),
    };
    Ok(app::Command {
      code: loaded.code.clone(),
      parts: uses.parts(),
      given: json!({
        "forAgent": self.caller.is_some(),
        "args": {"text": words, "words": apart(words)},
        "chat": chat,
        "project": project,
      }),
    })
  }
}

fn who(script: &Script) -> Who {
  Who {
    agent: format!("/{}", script.name),
    helper_of: None,
    helper: None,
    script: Some(script.clone()),
  }
}

/// Also what was allowed and is not there any more.
fn compared(code: &[Source], allowed: &[Source]) -> Vec<FileChange> {
  let text = |files: &[Source], name: &str| {
    let file = files.iter().find(|file| file.name == name)?;
    Some(Part::Whole(file.text.clone()))
  };
  let gone = allowed
    .iter()
    .filter(|file| code.iter().all(|other| other.name != file.name));
  let files = code.iter().chain(gone).map(|file| FileChange {
    path: written_out(&file.name).into_owned(),
    before: text(allowed, &file.name),
    after: text(code, &file.name),
  });
  files.collect()
}

/// It answers a command, and trusts nothing that comes from it: not the kind of a value, and not that it was let use a part.
struct Host {
  begins: Begins,
  uses: Arc<Uses>,
  door: Door,
  owner: Owner,
  at_once: Arc<Semaphore>,
  calls: AtomicUsize,
  shown: Mutex<Shown>,
  /// By what the error says.
  not_named: Mutex<HashMap<String, NotNamed>>,
}

#[derive(Default)]
struct Shown {
  for_agent: Vec<String>,
  pictures: Vec<Image>,
  lines: usize,
  bytes: usize,
  notices: usize,
  chats: usize,
}

impl Host {
  fn new(begins: Begins, uses: Uses) -> Self {
    let tools: Vec<Arc<dyn Tool>> = vec![
      Arc::new(ReadFile),
      Arc::new(ListFiles),
      Arc::new(Search),
      Arc::new(EditFile),
      Arc::new(WriteFile),
      Arc::new(RunProgram {
        tasks: begins.kit.tasks.clone(),
        secrets: begins.kit.secrets.clone(),
      }),
    ];
    let shelves: Vec<Arc<dyn Shelf>> = vec![Arc::new(tools)];
    let (script, uses) = (begins.script.clone(), Arc::new(uses));
    Self {
      door: Door::for_script(begins.desk.clone(), shelves, script.clone(), uses.clone()),
      owner: Owner::of(&script.whose, &begins.kit.project, &script.name),
      uses,
      begins,
      at_once: Arc::new(Semaphore::new(MOST_AT_ONCE)),
      calls: AtomicUsize::new(0),
      shown: Mutex::default(),
      not_named: Mutex::default(),
    }
  }

  async fn serve(self: &Arc<Self>, mut running: Running) -> Result<(), Broke> {
    let mut answers = FuturesUnordered::new();
    loop {
      tokio::select! {
        news = running.next() => match news {
          app::News::Asks(asked) => {
            self.begins.kit.covers.renew().await;
            let host = self.clone();
            answers.push(async move {
              let (answer, room) = host.answer(&asked).await;
              (asked, answer, room)
            });
          }
          app::News::Ended(ended) => {
            self.begins.kit.covers.renew().await;
            return ended;
          }
        },
        Some((asked, answer, room)) = answers.next(), if !answers.is_empty() => running.answer(asked, answer, room),
      }
    }
  }

  fn fault(&self, broke: Broke) -> Fault {
    let is = |code: &str| broke.code.as_deref() == Some(code);
    let not_named = self.not_named.lock().unwrap_or_else(PoisonError::into_inner);
    let kind = match not_named.get(&broke.words) {
      Some(not_named) if is("not-in-manifest") => FaultKind::NotNamed(not_named.clone()),
      _ if is("denied") => FaultKind::Denied,
      _ if is("not-found") => FaultKind::NotFound,
      _ if is("limit") => FaultKind::Limit,
      _ if is("offline") => FaultKind::Offline,
      _ => FaultKind::Threw,
    };
    Fault {
      file: broke.file.map(|file| written_out(&file).into_owned()),
      line: broke.line,
      kind,
      words: written_out(&self.covered(&broke.words)).into_owned(),
    }
  }

  /// With its place among those that work at the same time, which it keeps until the command has the answer.
  async fn answer(&self, asked: &Asked) -> (Answer, Option<OwnedSemaphorePermit>) {
    let values = &asked.values;
    let answer = match &*asked.what {
      "chat.send" | "chat.fill" | "chats.open" if self.begins.caller.is_some() => Err(AppError::new(
        Code::NotInManifest,
        "A command called by an agent cannot send or prepare another message (depth limit: two commands).",
      )),
      "store.set" | "store.delete" | "you.notify" if self.only_reads() => {
        Err(AppError::new(Code::Denied, "This caller may only read."))
      }
      "picture" => self.uses_tool("picture", values).await,
      "show" => self.show(values).await,
      "markdown" => self.show_markdown(values),
      "you.tell" => self.tell(values).await,
      "you.notify" => self.notify(values),
      "you.ask" => self.ask(values).await,
      "you.choose" => self.choose(values).await,
      "you.confirm" => self.confirm(values).await,
      "chat.about" => Err(self.not_named(NotNamed::ReadChat)),
      "chat.fill" => self.fill(values).await,
      "chat.last" => self.last().await,
      "chat.changes" => self.changes().await,
      "chat.send" => self.send(values).await,
      "chats.open" => self.open(values).await,
      "store.get" => self.get(values).await,
      "store.set" => self.set(values).await,
      "store.delete" => self.delete(values).await,
      other => match other.strip_prefix("project.") {
        Some(does) => {
          let room = self.at_once.clone().acquire_owned().await.ok();
          return (self.uses_tool(does, values).await, room);
        }
        None => Err(AppError::new(Code::Failed, "There is no such part of `app`.")),
      },
    };
    (answer, None)
  }

  fn only_reads(&self) -> bool {
    self
      .begins
      .caller
      .as_ref()
      .is_some_and(|(_, rights)| rights.read_only || self.begins.desk.approval().wants_plan())
  }

  fn not_named(&self, what: NotNamed) -> AppError {
    let words = in_words(&what);
    let mut all = self.not_named.lock().unwrap_or_else(PoisonError::into_inner);
    all.insert(words.clone(), what);
    AppError::new(Code::NotInManifest, words)
  }

  fn may_read_chat(&self) -> Result<(), AppError> {
    match self.uses.chat {
      Some(_) => Ok(()),
      None => Err(self.not_named(NotNamed::ReadChat)),
    }
  }

  fn shown(&self) -> MutexGuard<'_, Shown> {
    self.shown.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn has_window(&self) -> Result<(), AppError> {
    match self.begins.kit.pages().all().is_empty() {
      true => Err(no_window()),
      false => Ok(()),
    }
  }

  fn of_run(&self, news: ScriptNews) {
    self.begins.chat.of_run(self.begins.script.run, news);
  }

  async fn show(&self, values: &[Json]) -> Answer {
    let text = self.line(values)?;
    match self.begins.caller {
      Some(_) => self.shown().for_agent.push(text),
      None => self.shows_the_person(text).await,
    }
    Ok(Json::Null)
  }

  fn show_markdown(&self, values: &[Json]) -> Answer {
    let text = self.line(values)?;
    match self.begins.caller {
      Some(_) => self.shown().for_agent.push(text),
      None => {
        let reads = self.uses.reads();
        self.of_run(ScriptNews::ShowsMarkdown { text, reads });
      }
    }
    Ok(Json::Null)
  }

  async fn tell(&self, values: &[Json]) -> Answer {
    self.has_window()?;
    let text = self.line(values)?;
    match self.begins.caller {
      Some(_) => self.of_run(ScriptNews::Shows(written_out(&text).into_owned())),
      None => self.shows_the_person(text).await,
    }
    Ok(Json::Null)
  }

  async fn shows_the_person(&self, text: String) {
    let (desk, whole, hidden) = (self.begins.desk.clone(), text.clone(), self.hidden().clone());
    let parts = spawn_blocking(move || with_files_apart(desk.workspace(), &whole, &hidden)).await;
    let parts = parts.unwrap_or_else(|error| {
      tracing::error!(%error, "looking for the files that a command shows broke");
      vec![ScriptNews::Shows(written_out(&text).into_owned())]
    });
    parts.into_iter().for_each(|part| self.of_run(part));
  }

  fn line(&self, values: &[Json]) -> Result<String, AppError> {
    let text = self.covered(&at::<String>(values, 0)?);
    let mut shown = self.shown();
    (shown.lines, shown.bytes) = (shown.lines + 1, shown.bytes + text.len());
    match shown.lines > MOST_SHOWN || shown.bytes > MOST_BYTES_SHOWN {
      true => Err(too_much(format!(
        "A command can show {MOST_SHOWN} lines and {} KB in one run.",
        MOST_BYTES_SHOWN / 1024
      ))),
      false => Ok(text),
    }
  }

  fn notify(&self, values: &[Json]) -> Answer {
    let (title, text): (String, String) = (at(values, 0)?, at(values, 1)?);
    self.has_window()?;
    fits(&title, LONGEST_LABEL, "The title of a notice")?;
    fits(&text, LONGEST_QUESTION, "The text of a notice")?;
    {
      let mut shown = self.shown();
      shown.notices += 1;
      if shown.notices > MOST_NOTICES {
        return Err(too_much(format!(
          "A command can show {MOST_NOTICES} notices in one run."
        )));
      }
    }
    self.of_run(ScriptNews::Notice {
      title: written_out(&self.covered(&title)).into_owned(),
      text: written_out(&self.covered(&text)).into_owned(),
    });
    Ok(Json::Null)
  }

  async fn asks(&self, asks: ScriptAsks) -> Result<Option<ScriptAnswer>, AppError> {
    self.has_window()?;
    let (ScriptAsks::Words { question, .. }
    | ScriptAsks::Choice { question, .. }
    | ScriptAsks::Confirm { question, .. }
    | ScriptAsks::Secret(AskedFor { name: question, .. })) = &asks;
    if question.trim().is_empty() {
      return Err(AppError::new(Code::Failed, "There is no question in this."));
    }
    fits(question, LONGEST_QUESTION, "A question")?;
    let who = self.begins.who();
    Ok(self.begins.chat.questions().ask_for_script(&who, asks).await)
  }

  async fn ask(&self, values: &[Json]) -> Answer {
    let (question, placeholder): (String, String) = (at(values, 0)?, at(values, 1)?);
    fits(&placeholder, LONGEST_LABEL, "`placeholder`")?;
    let asks = ScriptAsks::Words {
      question: self.readable(&question),
      placeholder: self.readable(&placeholder),
    };
    Ok(match self.asks(asks).await? {
      Some(ScriptAnswer::Words(words)) => words.into(),
      _ => Json::Null,
    })
  }

  async fn choose(&self, values: &[Json]) -> Answer {
    #[derive(Deserialize)]
    struct Choice {
      label: String,
      about: String,
    }
    let (question, choices): (String, Vec<Choice>) = (at(values, 0)?, at(values, 1)?);
    if choices.is_empty() {
      return Err(AppError::new(Code::Failed, "There is nothing to choose from."));
    }
    if choices.len() > MOST_CHOICES {
      return Err(too_much(format!("A question can have {MOST_CHOICES} choices.")));
    }
    for choice in &choices {
      fits(&choice.label, LONGEST_LABEL, "The label of a choice")?;
      fits(&choice.about, LONGEST_QUESTION, "`about` of a choice")?;
    }
    let options = choices.iter().map(|choice| ChoiceOption {
      label: self.readable(&choice.label),
      description: self.readable(&choice.about),
    });
    let asks = ScriptAsks::Choice {
      question: self.readable(&question),
      options: options.collect(),
    };
    Ok(match self.asks(asks).await? {
      Some(ScriptAnswer::Chosen(chosen)) => chosen.into(),
      _ => Json::Null,
    })
  }

  async fn confirm(&self, values: &[Json]) -> Answer {
    let question: String = at(values, 0)?;
    let (yes, no): (Option<String>, Option<String>) = (at(values, 1)?, at(values, 2)?);
    for label in [&yes, &no].into_iter().flatten() {
      fits(label, LONGEST_LABEL, "The label of a button")?;
    }
    let asks = ScriptAsks::Confirm {
      question: self.readable(&question),
      yes: yes.as_deref().map(|label| self.readable(label)),
      no: no.as_deref().map(|label| self.readable(label)),
    };
    let answer = self.asks(asks).await?;
    Ok((answer == Some(ScriptAnswer::Confirmed(true))).into())
  }

  async fn tell_window(&self, what: ForWindow) -> Answer {
    let chat = self.begins.chat.id();
    let news = News::FromScript {
      chat,
      script: self.begins.script.clone(),
      what,
    };
    match self.begins.kit.pages().tell(chat, &news).await {
      true => Ok(Json::Null),
      false => Err(no_window()),
    }
  }

  async fn fill(&self, values: &[Json]) -> Answer {
    let text: String = at(values, 0)?;
    can_be_said(&text)?;
    self.tell_window(ForWindow::Fill(self.covered(&text))).await
  }

  async fn open(&self, values: &[Json]) -> Answer {
    let text: String = at(values, 0)?;
    if !self.uses.opens_chats {
      return Err(self.not_named(NotNamed::OpenChats));
    }
    can_be_said(&text)?;
    {
      let mut shown = self.shown();
      shown.chats += 1;
      if shown.chats > MOST_CHATS {
        return Err(too_much(format!("A command can open {MOST_CHATS} chats in one run.")));
      }
    }
    let (kit, text) = (&self.begins.kit, self.covered(&text));
    let own = kit.parts().chats.listed(self.begins.chat.id()).await;
    let open = ForWindow::OpenChat {
      project: kit.project.clone(),
      text,
      servers: own.map_err(|error| failed(&error.told()))?.servers,
    };
    self.tell_window(open).await
  }

  async fn last(&self) -> Answer {
    self.may_read_chat()?;
    let last = self
      .begins
      .chat
      .last_reply()
      .await
      .map_err(|error| failed(&error.told()))?;
    match last {
      Some(reply) => self.tells(reply).await,
      None => Ok(Json::Null),
    }
  }

  /// The command can send it to another agent, or answer one with it.
  async fn tells(&self, reply: TurnReply) -> Answer {
    Ok(as_json(&reply.covered(&self.cover().await?)))
  }

  /// Unlike `covered` it fails if a secret cannot be read.
  async fn cover(&self) -> Result<Cover, AppError> {
    let cover = self.begins.kit.chat_history.cover().await;
    cover.map_err(|why| AppError::new(Code::Failed, why))
  }

  async fn changes(&self) -> Answer {
    self.may_read_chat()?;
    let cover = self.cover().await?;
    let files = self.begins.chat.changed_by_now().into_iter().map(|file| {
      let (added, removed) = file.lines.map_or((0, 0), |lines| (lines.added, lines.removed));
      json!({"path": cover(file.path), "added": added, "removed": removed})
    });
    Ok(files.collect())
  }

  async fn send(&self, values: &[Json]) -> Answer {
    #[derive(Deserialize)]
    struct Options {
      agent: Option<String>,
      model: Option<String>,
      skill: Option<String>,
      plan: bool,
      files: Vec<String>,
    }
    let (text, options): (String, Options) = (at(values, 0)?, at(values, 1)?);
    if self.uses.chat != Some(OfChat::Send) {
      return Err(self.not_named(NotNamed::TellAgent));
    }
    can_be_said(&text)?;
    if text.trim().is_empty() {
      return Err(AppError::new(Code::Failed, "There is nothing to send in this."));
    }
    let files = options
      .files
      .iter()
      .map(|file| match file.contains(char::is_whitespace) {
        true => format!("@\"{file}\""),
        false => format!("@{file}"),
      });
    let files: Vec<_> = files.collect();
    let text = match files.is_empty() {
      true => text,
      false => format!("{text}\n\n{}", files.join(" ")),
    };
    let text = self.covered(&text);
    let command = match (options.plan, options.skill) {
      (true, Some(_)) => {
        return Err(AppError::new(
          Code::Failed,
          "`plan` and `skill` cannot go with one message.",
        ));
      }
      (true, None) => Some(Command::Plan),
      (false, Some(skill)) => Some(self.skill(skill).await?),
      (false, None) => None,
    };
    let message = Message {
      text: match &command {
        Some(command) => format!("/{} {text}", command.name()),
        None => text,
      },
      images: Vec::new(),
      command,
      device: None,
    };
    let model = options.model.map(|model| self.covered(&model));
    let with = self.with(options.agent.as_deref(), model)?;
    let gone = || AppError::new(Code::Stopped, "The chat is closed.");
    let sent = {
      let room = self.begins.room.upgrade().ok_or_else(gone)?;
      let sent = room.says_for_run(&self.begins.script, message, &with).await;
      sent.map_err(|refusal| failed(&refusal.told))?
    };
    match self.begins.chat.answer_to(sent).await {
      Ok(reply) => self.tells(reply).await,
      Err(NotAnswered::NotSent(Some(why))) => Err(AppError::new(Code::Failed, why.told.sentence)),
      Err(NotAnswered::NotSent(None)) => Err(AppError::new(
        Code::Denied,
        "The message was not sent: you have stopped it or taken it out.",
      )),
      Err(NotAnswered::Chat(error)) => Err(failed(&error.told())),
    }
  }

  async fn skill(&self, name: String) -> Result<Command, AppError> {
    let (commands, wanted) = (self.begins.kit.commands(), name.clone());
    let found = spawn_blocking(move || {
      let mut offered = commands.offered().into_iter();
      offered.find(|one| one.name == wanted && !one.is_script && one.why_not.is_none())
    });
    let found = found.await.ok().flatten();
    let found = found.ok_or_else(|| AppError::new(Code::NotFound, format!("There is no skill `{name}`.")))?;
    let file = found.file;
    Ok(Command::Skill { name, file })
  }

  fn with(&self, agent: Option<&str>, model: Option<String>) -> Result<With, AppError> {
    let settings = self.begins.kit.settings();
    let own = &self.begins.with;
    let is_agent = |name: &str| agent.is_none_or(|agent| agent.eq_ignore_ascii_case(name));
    let with = if is_agent(&self.begins.by.agent) {
      own.clone()
    } else {
      let mut accounts = settings.accounts.iter();
      let account = accounts.find(|account| is_agent(account.agent.name()));
      let account = account.ok_or_else(|| {
        let agent = agent.unwrap_or_default();
        AppError::new(Code::NotFound, format!("You have no account of an agent `{agent}`."))
      })?;
      With {
        account: account.id.clone(),
        model: None,
        effort: None,
      }
    };
    Ok(match model {
      Some(model) => With {
        model: Some(model),
        effort: None,
        ..with
      },
      None => with,
    })
  }

  async fn get(&self, values: &[Json]) -> Answer {
    let key = self.covered(&at::<String>(values, 0)?);
    let kept = self.begins.kit.trust().kept(&self.owner, &key).await;
    kept.map_err(|error| failed(&error.told()))
  }

  async fn set(&self, values: &[Json]) -> Answer {
    let (key, mut value): (String, Json) = (at(values, 0)?, at(values, 1)?);
    self.hidden().json(&mut value);
    self.keep(&key, Some(value)).await
  }

  async fn delete(&self, values: &[Json]) -> Answer {
    let key: String = at(values, 0)?;
    self.keep(&key, None).await
  }

  async fn keep(&self, key: &str, value: Option<Json>) -> Answer {
    let key = self.covered(key);
    let kept = self.begins.kit.trust().keep(&self.owner, &key, value).await;
    match kept.map_err(|error| failed(&error.told()))? {
      true => Ok(Json::Null),
      false => Err(too_much(format!(
        "A command can keep {} MB for itself.",
        MOST_BYTES_KEPT >> 20
      ))),
    }
  }

  async fn uses_tool(&self, does: &str, values: &[Json]) -> Answer {
    let hidden = self.hidden();
    let (tool, arguments) = tool(does, values, hidden)?;
    if let Some((_, rights)) = &self.begins.caller
      && (!rights.allow(&[tool.into()]) || self.only_reads() && !RUN_DURING_A_PLAN.contains(&tool))
    {
      return Err(AppError::new(Code::Denied, "The caller may not use this tool."));
    }
    self.has_its_secrets(&arguments).await?;
    let number = self.calls.fetch_add(1, Ordering::Relaxed);
    let call = ToolCall {
      id: format!("command_{}_{number}", self.begins.script.run),
      tool: tool.into(),
      arguments,
    };
    if !RUN_DURING_A_PLAN.contains(&tool)
      && let Some(room) = self.begins.room.upgrade()
      && let Err(refusal) = room.plan_may_be_over().await
    {
      return Err(failed(&refusal.told));
    }
    let mut shown = call.clone();
    hidden.json(&mut shown.arguments);
    self.of_run(ScriptNews::Step(Step::ToolCall(shown)));
    let caller = self.begins.caller.as_ref().map(|(who, _)| who);
    let (mut answer, aside) = self.door.call_for(call.clone(), caller).await;
    let pictures = std::mem::take(&mut answer.images);
    let fits = answer.failed || self.takes_in(&pictures);
    if does == "picture" && self.begins.caller.is_none() {
      if fits {
        answer.images = pictures;
      } else {
        let too_many = format!(
          "A command can show {} pictures and {} MB of them in one run.",
          picture::MOST_IMAGES,
          picture::MOST_IMAGE_BYTES >> 20
        );
        answer = ToolAnswer::failed(too_many);
      }
    }
    let words = answer.text.clone();
    answer.text = hidden.text(answer.text);
    if answer.text.len() > MOST_BYTES_OF_A_STEP_IN_THE_CHAT {
      let end = answer.text.floor_char_boundary(MOST_BYTES_OF_A_STEP_IN_THE_CHAT);
      let missing = answer.text.len() - end;
      answer.text.truncate(end);
      answer
        .text
        .push_str(&format!("\n[{missing} more bytes are left out here.]"));
    }
    let is_failed = answer.failed;
    self.of_run(ScriptNews::Step(Step::ToolResult {
      id: call.id.clone(),
      answer,
    }));
    if !fits {
      return Err(too_much(match self.begins.caller {
        Some(_) => "The pictures do not fit in one tool result.".into(),
        None => words,
      }));
    }
    match (aside.why_not, aside.value) {
      (Some(WhyNot::NotNamed(not_named)), _) => Err(self.not_named(not_named)),
      (Some(WhyNot::Denied(why)), _) => Err(AppError::new(Code::Denied, why)),
      (None, Some(Json::Null)) => Err(too_much(words)),
      (None, Some(value)) => Ok(value),
      (None, None) if is_failed => {
        let is_missing = self.is_missing(call).await;
        Err(AppError::new(
          if is_missing { Code::NotFound } else { Code::Failed },
          words,
        ))
      }
      (None, None) => Ok(Json::Null),
    }
  }

  fn takes_in(&self, pictures: &[Image]) -> bool {
    let mut shown = self.shown();
    let fits = picture::fit_together(shown.pictures.iter().chain(pictures));
    if fits {
      shown.pictures.extend_from_slice(pictures);
    }
    fits
  }

  /// One that the manifest does not name is left to the door, which refuses it.
  async fn has_its_secrets(&self, arguments: &Json) -> Result<(), AppError> {
    let names = arguments["secrets"].as_array().into_iter().flatten();
    for name in names.filter_map(Json::as_str) {
      let Some(wanted) = self.uses.secrets.iter().find(|secret| is_same_name(&secret.name, name)) else {
        continue;
      };
      // Before the first look, so that none is missed.
      let mut settings = self.begins.kit.follow_settings();
      let is_there = async { while !self.begins.kit.secrets.has(name) && settings.changed().await.is_ok() {} };
      let asks = ScriptAsks::Secret(AskedFor {
        name: wanted.name.clone(),
        purpose: self.readable(&wanted.purpose),
      });
      tokio::select! {
        biased;
        () = is_there => {}
        no = self.asks(asks) => {
          no?;
          return Err(AppError::new(Code::Denied, format!("You have not added the secret `{name}`.")));
        }
      }
    }
    Ok(())
  }

  /// Also of the secrets that no command was given yet: this one can have read any of them in a file.
  fn hidden(&self) -> &Hidden {
    self.begins.kit.covers.whole()
  }

  fn covered(&self, text: &str) -> String {
    self.hidden().text(text.to_owned())
  }

  fn readable(&self, text: &str) -> String {
    written_out(self.covered(text).trim()).into_owned()
  }

  /// Of what the manifest does not name it is never said, for that is more than the command may know. A search gets this far also
  /// with a file that is only named for changing, or with one outside, behind a link.
  async fn is_missing(&self, call: ToolCall) -> bool {
    let (desk, uses) = (self.begins.desk.clone(), self.uses.clone());
    let looks = spawn_blocking(
      move || match (call.arguments["program"].as_str(), call.arguments["path"].as_str()) {
        (Some(program), _) => process::find(program).is_err(),
        (None, Some(path)) => desk.workspace().find(path).is_ok_and(|place| {
          let is_named = uses.may_read(&place.shown) || call.tool != "search" && uses.may_change(&place.shown);
          !place.outside && is_named && matches!(place.full.try_exists(), Ok(false))
        }),
        (None, None) => false,
      },
    );
    looks.await.unwrap_or(false)
  }
}

fn with_files_apart(workspace: &Workspace, text: &str, hidden: &Hidden) -> Vec<ScriptNews> {
  let mut looked_at = 0;
  let mut file = |line: &str| {
    let path = line.trim();
    if path.is_empty() || path.len() > LONGEST_PATH || looked_at == MOST_PATHS_LOOKED_AT {
      return None;
    }
    looked_at += 1;
    let place = workspace.picture(path)?;
    let is_of_the_project = !Path::new(&place.shown).is_absolute() && place.full.is_file();
    let is_shown = is_of_the_project && written_out(&place.shown) == place.shown;
    // Only now a secret can stand in it: `a/./b` has become `a/b`.
    is_shown.then(|| hidden.path(&place.shown).map_or(Ok(place.shown), Err))
  };
  let mut parts = Vec::new();
  let mut lines = Vec::new();
  let words = |lines: &mut Vec<String>, parts: &mut Vec<ScriptNews>| {
    let text = std::mem::take(lines).join("\n");
    if !text.trim().is_empty() {
      parts.push(ScriptNews::Shows(written_out(&text).into_owned()));
    }
  };
  for line in text.split('\n') {
    match file(line) {
      Some(Err(covered)) => lines.push(covered),
      Some(Ok(path)) => {
        words(&mut lines, &mut parts);
        parts.push(ScriptNews::ShowsFile(path));
      }
      None => lines.push(line.to_owned()),
    }
  }
  if parts.is_empty() {
    return vec![ScriptNews::Shows(written_out(&lines.join("\n")).into_owned())];
  }
  words(&mut lines, &mut parts);
  parts
}

fn tool(does: &str, values: &[Json], hidden: &Hidden) -> Result<(&'static str, Json), AppError> {
  let text = |place: usize| at::<String>(values, place);
  Ok(match does {
    "picture" => ("read_file", json!({"path": text(0)?, "picture": true})),
    "read" => ("read_file", json!({"path": text(0)?})),
    "write" => ("write_file", json!({"path": text(0)?, "content": text(1)?})),
    "edit" => (
      "edit_file",
      json!({"path": text(0)?, "old_string": text(1)?, "new_string": text(2)?}),
    ),
    "find" => ("list_files", json!({"pattern": text(0)?})),
    "search" => {
      let mut arguments = json!({"pattern": text(0)?});
      if let Some(within) = at::<Option<String>>(values, 1)? {
        let name = if within.contains(['*', '?']) { "glob" } else { "path" };
        arguments[name] = within.into();
      }
      ("search", arguments)
    }
    "run" => {
      #[derive(Deserialize)]
      struct Options {
        args: Vec<String>,
        folder: Option<String>,
        seconds: Option<f64>,
        background: bool,
        #[serde(default)]
        secrets: Vec<String>,
      }
      let (program, options): (String, Options) = (text(0)?, at(values, 1)?);
      let words: Vec<_> = [&program].into_iter().chain(&options.args).cloned().collect();
      let mut arguments = json!({
        "command": shown_line(&words, hidden),
        "program": program,
        "args": options.args,
      });
      if let Some(folder) = options.folder {
        arguments["workdir"] = folder.into();
      }
      if let Some(seconds) = options.seconds {
        let time = Duration::try_from_secs_f64(seconds);
        let time = time.map_err(|_| AppError::new(Code::Failed, "`seconds` has to be a number, 0 or more."))?;
        arguments["timeout"] = u64::try_from(time.as_millis()).unwrap_or(u64::MAX).into();
      }
      if options.background {
        arguments["run_in_background"] = true.into();
      }
      if !options.secrets.is_empty() {
        arguments["secrets"] = options.secrets.into();
      }
      ("run_command", arguments)
    }
    _ => return Err(AppError::new(Code::Failed, "There is no such part of `project`.")),
  })
}

fn at<T: DeserializeOwned>(values: &[Json], place: usize) -> Result<T, AppError> {
  let value = values.get(place).cloned().unwrap_or(Json::Null);
  serde_json::from_value(value).map_err(|error| AppError::new(Code::Failed, format!("This is given wrongly: {error}.")))
}

fn as_json(reply: &TurnReply) -> Json {
  let (ended, error) = match &reply.ended {
    Ended::Done => ("done", None),
    Ended::Stopped | Ended::Interrupted => ("stopped", None),
    Ended::Failed(failure) => {
      let is_at_limit = matches!(failure.kind, FailureKind::AtLimit { .. });
      (
        if is_at_limit { "limit" } else { "failed" },
        Some(&failure.told.sentence),
      )
    }
  };
  json!({
    "text": reply.text,
    "agent": reply.by.agent,
    "model": reply.by.model,
    "ended": ended,
    "error": error,
  })
}

fn failed(told: &Told) -> AppError {
  let is_limit = told.key == "chat.alone" || told.key == "chat.too_many_wait";
  let code = if is_limit { Code::Limit } else { Code::Failed };
  AppError::new(code, told.clone().whole().sentence)
}

fn too_much(words: String) -> AppError {
  AppError::new(Code::Limit, words)
}

fn no_window() -> AppError {
  AppError::new(Code::Offline, "No window of simpleharness is open.")
}

fn fits(text: &str, most: usize, what: &str) -> Result<(), AppError> {
  match text.chars().count() > most {
    true => Err(too_much(format!("{what} can have {most} characters."))),
    false => Ok(()),
  }
}

fn can_be_said(text: &str) -> Result<(), AppError> {
  match text.len() > MOST_SAID {
    true => Err(too_much(format!(
      "A text for a message can have {} KB.",
      MOST_SAID / 1024
    ))),
    false => Ok(()),
  }
}
