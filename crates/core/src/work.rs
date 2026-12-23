//! What the runner does for its windows: every message of theirs is answered here.

use std::fmt::{self, Write};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use futures_util::future::BoxFuture;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Messages, Refusal, Reply};
use simpleharness_link::serve::{Service, Window};
use simpleharness_link::settings::Change;
use simpleharness_link::visible::seen;

use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use crate::agent::{self, Agent, Turns};
use crate::browser::{self, Browser};
use crate::conversation::Chats;
use crate::keys::Keys;
use crate::keys::windows::WindowsKeys;
use crate::mcp::Servers;
use crate::settings::{SettingsStore, folder};
use crate::store::Store;
use crate::tasks::Outputs;
use crate::tools::web_search::Engine;
use limits::Limits;
use refusal::{refused, sentence};
use room::{Agents, OfSettings, Parts, Room};
use rooms::Rooms;
use sign_ins::{SignIns, To, Way};
use windows::Windows;

pub mod limits;
mod log;
pub mod program;
mod project;
mod refusal;
pub(crate) mod remembered;
mod removal;
pub mod room;
mod rooms;
mod sign_ins;
mod windows;

/// Under which name the runner keeps what the window wants to remember, and how much that can be, in bytes.
const OF_THE_WINDOW: &str = "window";
const MOST_OF_THE_WINDOW: usize = 64 * 1024;

/// What the runner works with outside its own folder. Tests and `prove` put something else there, so that nothing of the
/// person's is touched.
pub struct Means {
  pub keys: Arc<dyn Keys>,
  /// The person's own folder, where they keep skills for all projects.
  pub home: Option<PathBuf>,
  pub agents: Arc<dyn Agents>,
  pub browser: browser::Options,
  pub engine: Engine,
}

impl Means {
  /// Those of the person who runs it.
  pub fn of_this_computer() -> Self {
    Self {
      keys: Arc::new(WindowsKeys::default()),
      home: std::env::home_dir(),
      agents: Arc::new(OfSettings),
      browser: browser::Options::default(),
      engine: Engine::google(),
    }
  }
}

/// All that the runner does. Dropping it ends everything that runs.
pub struct Work {
  parts: Arc<Parts>,
  store: Arc<Store>,
  rooms: Rooms,
  windows: Arc<Windows>,
  sign_ins: SignIns,
  /// Held while the servers are told of the settings.
  telling: Mutex<()>,
}

impl Work {
  /// `folder` is where the runner has its data, and nobody else may use it meanwhile. The error is for the person, in whole
  /// sentences.
  pub async fn open(folder: &Path, means: Means) -> Result<Self, String> {
    let Means {
      keys,
      home,
      agents,
      browser,
      engine,
    } = means;
    let logs = folder.join("calls");
    let (file, needed) = (folder.join("simpleharness.db"), logs.clone());
    let turns = Turns::of(folder);
    let store = spawn_blocking(move || {
      // No turn has begun, so whatever is there was left by a runner that was killed.
      turns.sweep();
      let made = std::fs::create_dir_all(&needed);
      made.map_err(|error| format!("The folder {} cannot be made: {error}", needed.display()))?;
      Store::open(&file).map_err(|error| error.to_string())
    });
    let store = store
      .await
      .map_err(|_| "A fault in simpleharness kept it from opening its database.")?;
    let store = Arc::new(store.map_err(|error| sentence(&error))?);
    let settings = SettingsStore::open(store.clone(), keys.clone(), folder).await;
    let settings = Arc::new(settings.map_err(|error| sentence(&error))?);
    let limits = Limits::open(store.clone(), settings.clone()).await;
    let limits = limits.map_err(|error| sentence(&error))?;
    let chats = Chats::open(store.clone()).await.map_err(|error| sentence(&error))?;
    let all = chats.all().await.map_err(|error| sentence(&error))?;
    removal::sweep(logs.clone(), all.iter().map(|chat| chat.id).collect()).await;

    let parts = Arc::new(Parts {
      chats: Arc::new(chats),
      settings,
      agents,
      limits,
      servers: Arc::new(Servers::new(keys)),
      browser: Browser::with(browser),
      engine,
      data: folder.to_owned(),
      logs,
      home,
      outputs: Outputs::default(),
    });
    let rooms = Rooms::new(parts.clone());
    let work = Self {
      windows: Windows::new(parts.clone(), rooms.commands()),
      rooms,
      parts,
      store,
      sign_ins: SignIns::default(),
      telling: Mutex::default(),
    };
    work.tell_servers();
    Ok(work)
  }

  /// Ends what runs and waits until it is gone, also the browser. The programs of the MCP servers are only told to end.
  pub async fn close(&self) {
    self.windows.leave_all();
    self.parts.servers.set(Vec::new());
    self.rooms.stop_all().await;
    self.parts.browser.close().await;
    self.parts.limits.save().await;
  }

  async fn reply(&self, window: &Window<Messages>, ask: Ask) -> Result<Reply, Refusal> {
    let Parts {
      chats,
      settings,
      servers,
      ..
    } = &*self.parts;
    match ask {
      Ask::Follow => self.windows.follow(window).await?,

      Ask::Change(change) => return self.change(change).await.map(Reply::Changed),
      Ask::Standing(account) => {
        let agent = self.agent(&account, no_browser()).await?;
        let standing = while_there(window, async { Ok(agent.standing().await?) });
        return standing.await.map(Reply::Standing);
      }
      Ask::Models(account) => {
        let agent = self.agent(&account, no_browser()).await?;
        let models = while_there(window, async { Ok(agent.models().await?) });
        return models.await.map(Reply::Models);
      }
      Ask::SignIn(account) => {
        let sign_in = async |way: Way| Ok(self.agent(&account, way.browser()).await?.sign_in().await?);
        self.sign_ins.run(To::Account(account.clone()), window, sign_in).await?;
      }
      Ask::CancelSignIn(account) => self.sign_ins.end(&To::Account(account)).await,

      Ask::Reconnect(server) => servers.reconnect(&server),
      Ask::SignInToServer(server) => {
        let sign_in = async |way: Way| Ok(servers.sign_in(&server, &way.browser()).await?);
        self.sign_ins.run(To::Server(server.clone()), window, sign_in).await?;
      }
      Ask::CancelSignInToServer(server) => self.sign_ins.end(&To::Server(server)).await,
      Ask::SignOutOfServer(server) => {
        let _nobody = self.sign_ins.close(To::Server(server.clone())).await;
        servers.sign_out(&server).await?;
      }

      Ask::Begin { project, mode } => {
        let settings = settings.now();
        if settings.project(&project).is_none() {
          return Err(refused(format!("There is no project `{project}` in the settings.")));
        }
        let mode = mode.unwrap_or_else(|| settings.beginning(&project).mode);
        return Ok(Reply::Begun(chats.begin(&project, mode).await?.id()));
      }
      Ask::Rename { chat, title } => chats.rename(chat, &title).await?,
      Ask::PutAway { chat, away } => chats.put_away(chat, away).await?,
      Ask::Delete(chat) => self.delete(chat).await?,

      Ask::Open { chat, after, look } => {
        let last = self.windows.open(window, chat, after, look).await?;
        return Ok(Reply::Opened(last));
      }
      Ask::Close { chat, look } => self.windows.close(window, chat, look).await,
      Ask::Say { chat, message, with } => {
        if seen(&message.text).all(char::is_whitespace) && message.images.is_empty() {
          return Err(refused(
            "There is nothing in this message. Write something or add a picture.",
          ));
        }
        let say = async |room: &Room, given_up: &CancellationToken| room.say(message, &with, given_up).await;
        self.rooms.begin(chat, say).await?;
      }
      Ask::TryAgain { chat, with } => {
        let try_again = async |room: &Room, _: &CancellationToken| room.try_again(&with).await;
        self.rooms.begin(chat, try_again).await?;
      }
      // Always through the room: one that is made at this moment could still have the old mode.
      Ask::Mode { chat, mode } => {
        let set_mode = async |room: &Room, _: &CancellationToken| room.set_mode(mode).await;
        self.rooms.enter(chat, set_mode).await?;
      }
      Ask::Answer { chat, question, reply } => chats.chat(chat).await?.answer(question, reply)?,
      Ask::Stop(chat) => {
        self.rooms.stop(chat).await;
        // For a chat that is not there this is refused.
        chats.chat(chat).await?;
      }
      Ask::StopHelper { chat, helper } => {
        if let Some(room) = self.rooms.there(chat) {
          room.helpers().stop(helper);
        }
      }
      Ask::StopTask { chat, task } => {
        if let Some(room) = self.rooms.there(chat) {
          // It fails only if there is no such task, and then nothing of it runs.
          let _ = room.tasks().stop(task).await;
        }
      }
      Ask::Output { chat, task, from } => {
        // Not the room itself, which would stay for as long as this waits.
        let tasks = self.rooms.there(chat).map(|room| room.tasks().clone());
        let Some(tasks) = tasks else {
          return Ok(Reply::Output(None));
        };
        let printed = while_there(window, async { Ok(tasks.output(task, from).await) });
        return printed.await.map(Reply::Output);
      }
      Ask::Picture { chat, name } => {
        let picture = chats.chat(chat).await?.picture(&name).await?;
        return Ok(Reply::Picture(picture));
      }

      Ask::FileChange { chat, path } => {
        let change = chats.chat(chat).await?.file_change(&path).await?;
        return Ok(Reply::FileChange(change));
      }
      Ask::Folder(path) => {
        let found = while_there(window, async { Ok(folder::find(path).await?) });
        return found.await.map(Reply::Folder);
      }
      Ask::Surroundings(project) => {
        let surroundings = while_there(window, project::surroundings(&self.parts, project));
        return surroundings.await.map(Reply::Surroundings);
      }
      Ask::File { project, path } => {
        let page = while_there(window, project::page(&self.parts, project, path));
        return page.await.map(Reply::File);
      }

      Ask::Remember(value) => {
        let json = value.to_string();
        if json.len() > MOST_OF_THE_WINDOW {
          return Err(refused(
            "The window wants to remember more than there is room for. What it remembered before is still there.",
          ));
        }
        remembered::keep(&self.store, OF_THE_WINDOW, json).await?;
      }
      Ask::Remembered => {
        let value = remembered::find(&self.store, OF_THE_WINDOW).await?;
        return Ok(Reply::Remembered(value));
      }

      Ask::StopAll => self.rooms.stop_all().await,
    }
    Ok(Reply::Done)
  }

  async fn agent(&self, account: &str, browser: agent::Browser) -> Result<Arc<dyn Agent>, Refusal> {
    let Parts {
      agents,
      settings,
      limits,
      ..
    } = &*self.parts;
    let agent = agents.agent(settings, account, browser).await?;
    Ok(limits.watched(account, agent))
  }

  async fn change(&self, change: Change) -> Result<Option<String>, Refusal> {
    // Somebody may be about to sign in to what goes now, or begin to while it goes. What they would get by it would stay
    // behind, and their program has files open in the folder of the account.
    let going = match &change {
      Change::RemoveAccount(account) => Some(To::Account(account.clone())),
      Change::RemoveServer(server) | Change::ChangeServer { server, .. } => Some(To::Server(server.clone())),
      _ => None,
    };
    let _nobody = match going {
      Some(going) => Some(self.sign_ins.close(going).await),
      None => None,
    };
    let new_key = match &change {
      Change::AccountKey { account, .. } => Some(account.clone()),
      _ => None,
    };
    let project = match &change {
      Change::RemoveProject(project) => Some(project.clone()),
      _ => None,
    };
    let save = async || Ok::<_, Refusal>(self.parts.settings.change(change).await?);
    let added = match project {
      Some(project) => self.rooms.close_project(&project, save).await?,
      None => save().await?,
    };
    if let Some(account) = new_key {
      self.parts.limits.renew(&account);
    }
    self.tell_servers();
    Ok(added)
  }

  /// Gives the servers their part of the settings.
  fn tell_servers(&self) {
    // One after the other, and each with what is set by then. So the last one brings the newest.
    let _turn = self.telling.lock().unwrap_or_else(PoisonError::into_inner);
    let settings = self.parts.settings.now();
    self.parts.servers.set(settings.servers.clone());
  }

  async fn delete(&self, chat: ChatId) -> Result<(), Refusal> {
    let Parts { chats, logs, .. } = &*self.parts;
    let delete = async || {
      chats.chat(chat).await?.stop().await;
      // First, for once the chat is gone nobody knows any more which ones were its.
      removal::forget_sessions(&self.store, chat).await?;
      Ok(chats.delete(chat).await?)
    };
    self.rooms.close(chat, delete).await?;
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
      if let Err(Refusal { kind, .. }) = &reply {
        tracing::info!(ask = what, ?kind, "a window was refused something");
      }
      reply
    })
  }

  fn is_large(ask: &Ask) -> bool {
    // Not a piece of what a command prints: that can take long to come.
    matches!(ask, Ask::File { .. } | Ask::FileChange { .. } | Ask::Picture { .. })
  }

  fn works(&self) -> bool {
    !self.parts.chats.working().is_empty() || self.rooms.works()
  }
}

/// Waits for something that nobody but this window wants to know. Otherwise the runner would stay for it.
async fn while_there<T>(
  window: &Window<Messages>,
  work: impl Future<Output = Result<T, Refusal>>,
) -> Result<T, Refusal> {
  tokio::select! {
    done = work => done,
    () = window.gone() => Err(refused("The window is gone.")),
  }
}

/// For an agent that is only asked something.
fn no_browser() -> agent::Browser {
  agent::Browser::new(|_| Err(io::Error::other("nobody wants to sign in")))
}

/// What is asked, without anything that is in it.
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
  use simpleharness_link::messages::With;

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

  /// The runner before it was killed while an agent was at work.
  #[tokio::test]
  async fn runner_begins_without_what_the_turns_of_an_earlier_one_have_left() {
    let folder = tempfile::tempdir().unwrap();
    let turns = Turns::of(folder.path());
    let left = turns.begin().unwrap().keep();
    std::fs::write(left.join("instructions.md"), "The rules.").unwrap();
    let means = Means {
      keys: Arc::new(NoKeys),
      home: None,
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
      chat: 1,
      message: Message {
        text: "a secret".into(),
        images: Vec::new(),
      },
      with: With {
        account: "a".into(),
        model: None,
        effort: None,
      },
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
      (Ask::Output { chat, task: 1, from: 0 }, false),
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
