//! A chat: what was said, by whom, and saved as it goes.
//!
//! A chat is a list of entries, as [`simpleharness_link::chat`] describes it. It works by itself: a turn goes on whether
//! or not somebody watches, and whoever comes later finds all of it.
//!
//! Each agent keeps a conversation of its own, under a name that the chat remembers for each account. An agent that
//! others have spoken after is told what it missed, as text.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::Transaction;
use simpleharness_link::approval::{FileChange, Mode};
use simpleharness_link::changes::Edited;
use simpleharness_link::chat::{Begun, ChatId, Listed, Message, Outcome, Reply, What};
use simpleharness_link::turn::Helped;
use tokio::sync::{mpsc, watch as latest};
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::agent::Agent;
use crate::question::Questions;
use crate::store::{Store, StoreError};
use crate::tools::change::Changes;
use crate::tools::{Image, Toolbox};
use changes::notes::{self, SETTLING};
use database::Found;
use keeper::{Begin, Keeper};
use list::{List, to_its_end};
use shared::{New, Running, Shared, since_1970};

mod changes;
mod database;
mod history;
mod keeper;
mod list;
mod pieces;
mod shared;
mod watch;

/// The tables of the chats, for [`Store`].
pub(crate) use database::TABLES;
pub(crate) use database::beginning;
pub use list::{ListNews, ListWatch};
pub use watch::Watch;

#[derive(Debug, thiserror::Error)]
pub enum ChatError {
  /// It was deleted, or never was.
  #[error("this chat is no longer there")]
  Gone,
  #[error("an agent is still working in this chat. Stop it or wait until it is done")]
  Working,
  #[error("the last message has its answer, so there is nothing to try again")]
  NothingToTry,
  #[error("nobody has said anything in this chat yet, so there is nothing to try again")]
  NothingSaid,
  /// Somebody was faster, or the turn is over.
  #[error("this question no longer waits for an answer")]
  Answered,
  #[error("this is no answer to that question")]
  WrongAnswer,
  /// What happened before is not saved yet, and until then nothing new begins in the chat. It is tried again and again.
  #[error("the chat cannot be saved: {0}")]
  NotSaved(String),
  #[error(transparent)]
  Store(#[from] StoreError),
}

/// Who answers a message, and with what.
#[derive(Clone)]
pub struct Answerer {
  pub agent: Arc<dyn Agent>,
  /// As the person and the other agents know it: `Claude Code`.
  pub name: String,
  /// Tells the accounts of this agent apart, and stays the same when the person gives the account another name.
  pub account: String,
  /// Without one the agent takes its own default.
  pub model: Option<String>,
  pub effort: Option<String>,
  /// See [`Turn::instructions`](crate::agent::Turn::instructions).
  pub instructions: String,
  pub workspace: PathBuf,
  /// They ask their questions through [`Chat::questions`].
  pub tools: Arc<dyn Toolbox>,
}

/// All chats of the runner. There is one of these for a database.
pub struct Chats {
  store: Arc<Store>,
  list: Arc<List>,
  /// The numbers of this runner come after this one.
  base: u64,
  /// Those that were used since the runner started. A deleted one stays, so that nobody opens it again.
  open: Mutex<HashMap<ChatId, Arc<Chat>>>,
}

impl Chats {
  /// Also ends what was running when the runner itself ended the last time, and finds out what its last calls have done to
  /// files. That can take a few seconds.
  pub async fn open(store: Arc<Store>) -> Result<Self, ChatError> {
    let settled = notes::settle(&store, &SETTLING).await?;
    let now = since_1970();
    let base = store.write(move |change| database::start(change, now, settled)).await?;
    Ok(Self {
      list: Arc::new(List::new(store.clone())),
      store,
      base,
      open: Mutex::default(),
    })
  }

  /// Makes an empty chat. Its first message gives it a title.
  pub async fn begin(&self, project: &str, mode: Mode) -> Result<Arc<Chat>, ChatError> {
    let (project, now) = (project.to_owned(), since_1970());
    let begin = move |change: &Transaction| database::begin(change, &project, mode, now).map(Some);
    let id = self.list.write(begin).await?;
    Ok(self.enter(id, || Shared::new(id, self.list.clone(), 0, Found::default())))
  }

  /// The chats of a project, the one used last first, also those that were put away.
  pub async fn list(&self, project: &str) -> Result<Vec<Listed>, ChatError> {
    self.list.read(Some(project.to_owned())).await
  }

  /// Those of all projects, in the same order.
  pub async fn all(&self) -> Result<Vec<Listed>, ChatError> {
    self.list.read(None).await
  }

  /// Those of all projects as they are now, and with them whatever changes in the list from then on.
  pub async fn watch(&self) -> Result<(Vec<Listed>, ListWatch), ChatError> {
    self.list.watch().await
  }

  pub async fn chat(&self, id: ChatId) -> Result<Arc<Chat>, ChatError> {
    let open = self.chats().get(&id).cloned();
    let chat = match open {
      Some(chat) => chat,
      None => {
        let found = self.store.read(move |look| database::find(look, id)).await?;
        let found = found.ok_or(ChatError::Gone)?;
        let base = self.base.max(found.last);
        // Somebody else may have opened it, or even deleted it, in the meantime. Then we get that one.
        self.enter(id, || Shared::new(id, self.list.clone(), base, found))
      }
    };
    let gone = chat.shared.state().gone;
    if gone { Err(ChatError::Gone) } else { Ok(chat) }
  }

  /// The title becomes one line, as [`Listed::title`] says. If nothing is left of it, the chat keeps the one it has.
  pub async fn rename(&self, id: ChatId, title: &str) -> Result<(), ChatError> {
    let title = title.to_owned();
    let rename = self.list.write(move |change| database::rename(change, id, &title));
    rename.await.map(drop)
  }

  /// Out of the person's sight, or back.
  pub async fn put_away(&self, id: ChatId, away: bool) -> Result<(), ChatError> {
    let put_away = self.list.write(move |change| database::put_away(change, id, away));
    put_away.await.map(drop)
  }

  /// As it stands in the list.
  pub async fn listed(&self, id: ChatId) -> Result<Listed, ChatError> {
    self.list.listed(id).await
  }

  /// How much an agent may do in this chat without asking.
  pub async fn mode(&self, id: ChatId) -> Result<Mode, ChatError> {
    let found = self.store.read(move |look| database::listed(look, id)).await?;
    found.map(|listed| listed.mode).ok_or(ChatError::Gone)
  }

  /// Only saves it. Whoever runs the tools of this chat has to be told too.
  pub async fn set_mode(&self, id: ChatId, mode: Mode) -> Result<(), ChatError> {
    let set = self.list.write(move |change| database::set_mode(change, id, mode));
    set.await.map(drop)
  }

  /// Stops what runs in it and removes it with all that was said.
  pub async fn delete(&self, id: ChatId) -> Result<(), ChatError> {
    let (chat, list) = (self.chat(id).await?, self.list.clone());
    let delete = async move {
      chat.stop().await;
      list.write(move |change| database::delete(change, id)).await?;
      chat.shared.close();
      Ok(())
    };
    to_its_end(delete).await
  }

  /// The chats in which an agent or a helper works or something is not saved yet. The runner has to stay for them. If
  /// one cannot be saved, it is no longer among them an hour after the last thing that happened in it.
  pub fn working(&self) -> Vec<Arc<Chat>> {
    let chats = self.chats();
    let working = chats.values().filter(|chat| chat.shared.state().works());
    working.cloned().collect()
  }

  fn enter(&self, id: ChatId, make: impl FnOnce() -> Shared) -> Arc<Chat> {
    let mut chats = self.chats();
    chats.entry(id).or_insert_with(|| Arc::new(Chat::new(make()))).clone()
  }

  fn chats(&self) -> MutexGuard<'_, HashMap<ChatId, Arc<Chat>>> {
    self.open.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

/// One chat. Dropping the last handle ends it like a crash would: an agent that works is stopped, and its turn has no end
/// until the chats are opened again.
pub struct Chat {
  shared: Arc<Shared>,
  turns: mpsc::UnboundedSender<Begin>,
  questions: Questions,
  changes: Changes,
  helped: mpsc::Sender<Helped>,
  _tasks: [AbortOnDropHandle<()>; 2],
}

impl Chat {
  fn new(shared: Shared) -> Self {
    let shared = Arc::new(shared);
    let (turns, new_turns) = mpsc::unbounded_channel();
    let (questions, asked) = Questions::new();
    let (changes, made) = Changes::new();
    let (helped, news) = mpsc::channel(64);
    let keeper = Keeper::new(shared.clone(), new_turns, news, asked, made);
    let saver = shared.clone();
    let tasks = [
      tokio::spawn(keeper.run()),
      tokio::spawn(async move { saver.keep_saving().await }),
    ];
    Self {
      shared,
      turns,
      questions,
      changes,
      helped,
      _tasks: tasks.map(AbortOnDropHandle::new),
    }
  }

  pub fn id(&self) -> ChatId {
    self.shared.chat
  }

  /// The number of the last entry, 0 if there is none. One that only a newer version can read is not it: nobody would get
  /// it.
  pub fn newest(&self) -> u64 {
    self.shared.state().newest
  }

  /// Whether an agent answers a message now. While it does, no other message is taken.
  pub fn is_answering(&self) -> bool {
    self.shared.state().turn.is_some()
  }

  /// Whether an agent or a helper works in it, or something is not saved yet, as [`Chats::working`] has it.
  pub fn works(&self) -> bool {
    self.shared.state().works()
  }

  /// Where the tools of this chat ask the person. What they ask while no turn runs is dropped, which means no.
  pub fn questions(&self) -> Questions {
    self.questions.clone()
  }

  /// Where the tools of this chat tell what they have done to files, also after the turn was stopped.
  pub fn changes(&self) -> Changes {
    self.changes.clone()
  }

  /// The files that are not as they were before an agent changed them in this chat, and whenever that changes. The one
  /// that was changed first comes first.
  pub fn changed_files(&self) -> latest::Receiver<Arc<Vec<Edited>>> {
    self.shared.edited()
  }

  /// One of them by its [`Edited::path`], before the first change here and after the last. `None` if it is as it was, or
  /// was never changed.
  pub async fn file_change(&self, path: &str) -> Result<Option<FileChange>, ChatError> {
    self.shared.file_change(path).await
  }

  /// Where the helpers of this chat tell what they do, also after the turn that wanted them was stopped.
  pub fn helped(&self) -> mpsc::Sender<Helped> {
    self.helped.clone()
  }

  /// Which helpers have begun in this chat until now, and the names of their sessions, in the order in which they were
  /// told. With that they can go on. What else they did is left out.
  pub async fn past_helpers(&self) -> Result<Vec<Helped>, ChatError> {
    self.shared.past_helpers().await
  }

  /// Lets an agent answer a message. This comes back when the message is saved, and the turn goes on by itself. An error
  /// means that the message was not taken. If only saving it fails, it is in the chat all the same: its turn then fails,
  /// and it can be tried again.
  pub async fn say(&self, message: Message, by: Answerer) -> Result<(), ChatError> {
    let said = New::with(What::Said(message.text), message.images);
    self.begin(Some(said), by).await
  }

  /// Lets an agent, the same or another, answer the last message, whose turn failed, was stopped or interrupted. What was
  /// done until then stays done, and the agent is told of it.
  pub async fn try_again(&self, by: Answerer) -> Result<(), ChatError> {
    self.begin(None, by).await
  }

  async fn begin(&self, said: Option<New>, by: Answerer) -> Result<(), ChatError> {
    let begun = self.shared.change(|state| {
      if state.gone {
        return Err(ChatError::Gone);
      }
      if state.turn.is_some() {
        return Err(ChatError::Working);
      }
      if let Some(trouble) = &state.trouble {
        return Err(ChatError::NotSaved(trouble.clone()));
      }
      match (said, state.outcome) {
        (Some(said), _) => _ = state.append(said),
        (None, None) => return Err(ChatError::NothingSaid),
        (None, Some(Outcome::Done)) => return Err(ChatError::NothingToTry),
        (None, Some(_)) => {}
      }
      let begun = What::Begun(Begun {
        agent: by.name.clone(),
        account: by.account.clone(),
        model: by.model.clone(),
        effort: by.effort.clone(),
      });
      let begun = state.append(begun.into());
      let stop = CancellationToken::new();
      state.turn = Some(Running {
        begun,
        stop: stop.clone(),
        trouble: None,
      });
      // It is there as long as the chat is not gone.
      let _ = self.turns.send(Begin { begun, by, stop });
      Ok(begun)
    })?;
    // Whatever becomes of it now, the chat has it and shows it.
    let _ = self.shared.saved(begun).await;
    Ok(())
  }

  /// Stops the agent and all it started, and comes back when the end of its turn is saved. It is no error if none works.
  pub async fn stop(&self) {
    self.shared.stop().await;
  }

  /// Answers the question with this number, which only the first one can do.
  pub fn answer(&self, question: u64, reply: Reply) -> Result<(), ChatError> {
    self.shared.change(|state| state.answer(question, reply))
  }

  /// Follows the chat from behind the entry with this number, or from its beginning with 0.
  pub fn watch(&self, after: u64) -> Watch {
    Watch::new(self.shared.clone(), after)
  }

  /// The picture of this name, if there is one in this chat.
  pub async fn picture(&self, name: &str) -> Result<Option<Image>, ChatError> {
    self.shared.picture(name).await
  }
}
