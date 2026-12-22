//! What is known of an open chat, for all who write into it, watch it or wait for something in it.
//!
//! An entry is shown as soon as it is here, and stays here until it is saved. From then on it is read from the database.
//! So nothing has to be kept for somebody who is slow.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use simpleharness_link::chat::{ChatId, Entry, Now, Picture, Reply, What};
use simpleharness_link::turn::{Ended, Failure, FailureKind, Helped, HelperNews, Step};
use tokio::sync::{Notify, oneshot, watch};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;

use super::database::{self, Batch, Session};
use super::list::List;
use super::{ChatError, pieces};
use crate::question::Picked;
use crate::store::Store;
use crate::tools::Image;
use crate::tools::approval::{Decision, Request};
use crate::tools::log::hash;

/// So long a piece of text waits for others, to be saved together with them. A crash may take a second of it, and the
/// database needs its time too.
const LONGEST_UNSAVED: Duration = Duration::from_millis(500);
/// After the database failed.
const NEXT_TRY: Duration = Duration::from_secs(1);
/// So long the runner stays for a chat that cannot be saved, after the last thing that happened in it.
const LONGEST_STAY: Duration = Duration::from_secs(60 * 60);

pub(super) struct Shared {
  pub chat: ChatId,
  pub store: Arc<Store>,
  list: Arc<List>,
  state: Mutex<State>,
  changed: watch::Sender<()>,
  to_save: Notify,
}

pub(super) struct State {
  /// It was deleted, or the runner lets go of all chats. Nothing more comes.
  pub gone: bool,
  /// The numbers since the runner started come after this one.
  base: u64,
  /// The number of the last entry, and of the last one that is saved.
  last: u64,
  pub saved: u64,
  unsaved: Vec<Unsaved>,
  /// To be saved with the next entries.
  session: Option<Session>,
  save_at: Option<Instant>,
  /// Why the database did not take the entries. It is asked again and again, until it does.
  pub trouble: Option<String>,
  stay_until: Instant,
  /// The runner no longer stays for what is unsaved.
  given_up: bool,
  pub turn: Option<Running>,
  /// Those that work, with the number of the entry with which they began.
  helpers: BTreeMap<u32, u64>,
  /// The number with which the last turn ended.
  ended: u64,
  /// The last turn did not come to its end, so its message can be tried again.
  pub unanswered: bool,
  /// By the number of their entry.
  questions: BTreeMap<u64, Waiting>,
}

#[derive(Clone)]
struct Unsaved {
  entry: Arc<Entry>,
  images: Vec<Image>,
}

pub(super) struct Running {
  /// The number of the entry with which it began.
  pub begun: u64,
  pub stop: CancellationToken,
  /// Why we stopped it ourselves.
  pub trouble: Option<String>,
}

/// A question that has no answer yet.
pub(super) enum Waiting {
  Approval(Request, oneshot::Sender<Decision>),
  /// So many answers are expected.
  Choices(usize, oneshot::Sender<Vec<Picked>>),
}

/// An entry with the pictures that belong to it, before it has its number.
pub(super) struct New {
  what: What,
  pictures: Vec<(Picture, Image)>,
}

impl New {
  pub fn with(what: What, images: Vec<Image>) -> Self {
    let named = |image: Image| {
      let picture = Picture {
        name: hash(&image.bytes),
        media_type: image.media_type.clone(),
      };
      (picture, image)
    };
    Self {
      what,
      pictures: images.into_iter().map(named).collect(),
    }
  }
}

impl From<What> for New {
  fn from(mut what: What) -> Self {
    let images = match &mut what {
      What::Step(Step::ToolResult { answer, .. })
      | What::Helped(Helped {
        what: HelperNews::Step(Step::ToolResult { answer, .. }),
        ..
      }) => std::mem::take(&mut answer.images),
      _ => Vec::new(),
    };
    Self::with(what, images)
  }
}

impl Shared {
  /// The first new entry comes after `base`. `saved` is the number of the last one in the database.
  pub fn new(chat: ChatId, list: Arc<List>, base: u64, saved: u64, unanswered: bool) -> Self {
    Self {
      chat,
      store: list.store.clone(),
      list,
      state: Mutex::new(State {
        gone: false,
        base,
        last: base,
        saved,
        unsaved: Vec::new(),
        session: None,
        save_at: None,
        trouble: None,
        stay_until: Instant::now(),
        given_up: false,
        turn: None,
        helpers: BTreeMap::new(),
        ended: saved,
        unanswered,
        questions: BTreeMap::new(),
      }),
      changed: watch::Sender::new(()),
      to_save: Notify::new(),
    }
  }

  pub fn state(&self) -> MutexGuard<'_, State> {
    self.state.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// Changes something and tells everybody who waits.
  pub fn change<T>(&self, work: impl FnOnce(&mut State) -> T) -> T {
    let mut state = self.state();
    let (save_at, now) = (state.save_at, state.now());
    let made = work(&mut state);
    if state.save_at != save_at {
      self.to_save.notify_one();
    }
    if state.now() != now {
      self.list.set_now(self.chat, state.now());
    }
    drop(state);
    self.changed.send_replace(());
    made
  }

  pub fn append(&self, what: What) -> u64 {
    let new = New::from(what);
    self.change(|state| state.append(new))
  }

  /// Waits until `look` finds what it wants. It ends with the chat only if `look` does.
  pub async fn until<T>(&self, mut look: impl FnMut(&mut State) -> Option<T>) -> T {
    let mut changed = self.changed.subscribe();
    loop {
      // Whatever changes after this look wakes us, for the receiver was there before it.
      if let Some(found) = look(&mut self.state()) {
        return found;
      }
      // It cannot fail: we hold the sender.
      let _ = changed.changed().await;
    }
  }

  /// Waits until everything up to this entry is saved.
  pub async fn saved(&self, number: u64) -> Result<(), ChatError> {
    let done = |state: &mut State| match &state.trouble {
      _ if state.saved >= number => Some(Ok(())),
      _ if state.gone => Some(Err(ChatError::Gone)),
      Some(trouble) => Some(Err(ChatError::NotSaved(trouble.clone()))),
      None => None,
    };
    self.until(done).await
  }

  /// Stops the turn that runs, and waits until its end is saved.
  pub async fn stop(&self) {
    let Some(begun) = self.state().turn.as_ref().map(|turn| {
      turn.stop.cancel();
      turn.begun
    }) else {
      return;
    };
    let over = |state: &mut State| {
      let ended = state.turn.as_ref().is_none_or(|turn| turn.begun != begun);
      let kept = state.saved >= state.ended || state.trouble.is_some();
      (state.gone || ended && kept).then_some(())
    };
    self.until(over).await;
  }

  /// Nothing more happens in this chat. Whoever still works in it is stopped, and whoever waits is told.
  pub fn close(&self) {
    self.change(|state| {
      state.gone = true;
      state.unsaved.clear();
      state.session = None;
      state.save_at = None;
      state.questions.clear();
      state.helpers.clear();
      if let Some(turn) = &state.turn {
        turn.stop.cancel();
      }
    });
  }

  /// Saves entries when it is time, for as long as the chat is open.
  pub async fn keep_saving(&self) {
    loop {
      let save_at = self.state().save_at;
      match save_at {
        None => self.to_save.notified().await,
        Some(time) if time > Instant::now() => {
          tokio::select! {
            () = sleep_until(time) => {}
            () = self.to_save.notified() => {}
          }
        }
        Some(_) => self.save().await,
      }
    }
  }

  async fn save(&self) {
    let (unsaved, last, session, open) = {
      let mut state = self.state();
      state.save_at = None;
      let Some(last) = state.unsaved.last().map(|last| last.entry.number) else {
        return;
      };
      (state.unsaved.clone(), last, state.session.take(), state.open())
    };
    let count = unsaved.len();
    let mut batch = Batch {
      chat: self.chat,
      entries: Vec::new(),
      pictures: Vec::new(),
      session: session.clone(),
      open,
    };
    for Unsaved { entry, images } in unsaved {
      pieces::join(&mut batch.entries, &entry);
      batch.pictures.extend(entry.pictures.iter().cloned().zip(images));
    }
    // Whoever follows the list is told of these, and not of each step.
    let is_told = batch.entries.iter().any(|entry| match &entry.what {
      What::Said(_) | What::Begun(_) | What::Ended(_) => true,
      What::Helped(helped) => matches!(helped.what, HelperNews::Ended(_)),
      _ => false,
    });
    let done = self.store.write(move |change| database::save(change, &batch)).await;
    self.change(|state| {
      if state.gone {
        return;
      }
      let Err(error) = done else {
        state.unsaved.drain(..count);
        state.saved = last;
        state.trouble = None;
        if is_told {
          self.list.mark(self.chat);
        }
        return;
      };
      if state.trouble.is_none() {
        tracing::error!(%error, chat = self.chat, "the chat cannot be saved");
      }
      if !state.given_up && Instant::now() >= state.stay_until {
        state.given_up = true;
        let (after, entries) = (state.saved, state.unsaved.len());
        tracing::error!(
          chat = self.chat,
          after,
          entries,
          "these entries are lost when the runner ends"
        );
      }
      state.trouble = Some(error.to_string());
      state.session = state.session.take().or(session);
      state.save_at = Some(Instant::now() + NEXT_TRY);
      // What it does now, nobody would find again.
      if let Some(turn) = &mut state.turn {
        turn.trouble = Some(error.to_string());
        turn.stop.cancel();
      }
    });
  }

  pub async fn past_helpers(&self) -> Result<Vec<Helped>, ChatError> {
    let wanted = |entry: &Entry| match &entry.what {
      What::Helped(helped) => match helped.what {
        HelperNews::Begun { .. } | HelperNews::Step(Step::Session(_)) => Some(helped.clone()),
        HelperNews::Step(_) | HelperNews::Ended(_) => None,
      },
      _ => None,
    };
    let (saved, unsaved) = {
      let state = self.state();
      if state.gone {
        return Err(ChatError::Gone);
      }
      let unsaved = state.unsaved.iter().filter_map(|unsaved| wanted(&unsaved.entry));
      (state.saved, unsaved.collect::<Vec<_>>())
    };
    let chat = self.chat;
    let read = self.store.read(move |look| {
      let mut past = Vec::new();
      // Whatever is saved from now on we have already.
      database::between(look, chat, 0, saved + 1, |entry| past.extend(wanted(&entry)))?;
      Ok(past)
    });
    let mut past = read.await?;
    past.extend(unsaved);
    Ok(past)
  }

  pub async fn picture(&self, name: &str) -> Result<Option<Image>, ChatError> {
    if let Some(image) = self.state().picture(name) {
      return Ok(Some(image));
    }
    let (chat, name) = (self.chat, name.to_owned());
    let found = self.store.read(move |look| database::picture(look, chat, &name));
    Ok(found.await?)
  }
}

impl State {
  /// The number is that of the new entry.
  pub fn append(&mut self, New { what, pictures }: New) -> u64 {
    let length = pieces::length(&what);
    // An empty piece of text is nothing, and nothing comes after the end.
    if self.gone || length == 0 {
      return self.last;
    }
    let now = Instant::now();
    let save_at = match pieces::is_piece(&what) {
      true => now + LONGEST_UNSAVED,
      false => now,
    };
    self.save_at = Some(self.save_at.map_or(save_at, |at| at.min(save_at)));
    self.stay_until = now + LONGEST_STAY;
    self.given_up = false;
    self.last += length;
    if let What::Helped(Helped { helper, what }) = &what {
      match what {
        HelperNews::Begun { .. } => _ = self.helpers.insert(*helper, self.last),
        HelperNews::Ended(_) => _ = self.helpers.remove(helper),
        HelperNews::Step(_) => {}
      }
    }
    let (pictures, images) = pictures.into_iter().unzip();
    let entry = Arc::new(Entry {
      number: self.last,
      at: since_1970(),
      what,
      pictures,
    });
    self.unsaved.push(Unsaved { entry, images });
    self.last
  }

  /// The first entry of what is not over yet.
  fn open(&self) -> Option<u64> {
    let turn = self.turn.as_ref().map(|turn| turn.begun);
    self.helpers.values().copied().chain(turn).min()
  }

  /// Where somebody goes on who has everything up to this number: there, or if the chat never came to that point, at the
  /// last one before it. `None` if that is for the database to say.
  pub fn point(&self, at: u64) -> Option<u64> {
    if at < self.saved {
      return None;
    }
    let last = self.unsaved.last().map_or(self.saved, |last| last.entry.number);
    Some(match at {
      // It is from a runner before this one, which could not save it.
      _ if at <= self.base => self.saved,
      _ => at.min(last),
    })
  }

  /// Everything after this number that is not in the database yet. `None` if some of it is.
  pub fn after(&self, number: u64) -> Option<Vec<Arc<Entry>>> {
    if number < self.saved {
      return None;
    }
    let from = self.unsaved.partition_point(|unsaved| unsaved.entry.number <= number);
    let new = self.unsaved[from..].iter();
    Some(new.map(|unsaved| unsaved.entry.clone()).collect())
  }

  fn picture(&self, name: &str) -> Option<Image> {
    let mut images = self
      .unsaved
      .iter()
      .flat_map(|unsaved| unsaved.entry.pictures.iter().zip(&unsaved.images));
    let (_, image) = images.find(|(picture, _)| picture.name == name)?;
    Some(image.clone())
  }

  fn now(&self) -> Now {
    match self.open() {
      _ if self.gone => Now::Idle,
      _ if !self.questions.is_empty() => Now::Waiting,
      Some(_) => Now::Working,
      None => Now::Idle,
    }
  }

  /// Something would be lost if the runner ended now.
  pub fn works(&self) -> bool {
    let to_save = !self.unsaved.is_empty() && !self.given_up;
    !self.gone && (self.open().is_some() || to_save)
  }

  /// The agent has the chat in this conversation of its own.
  pub fn remember(&mut self, session: Session) {
    self.session = Some(session);
  }

  pub fn ask(&mut self, new: New, waiting: Waiting) -> u64 {
    let question = self.append(new);
    self.questions.insert(question, waiting);
    question
  }

  /// Nobody waits for the answer any more.
  pub fn withdraw(&mut self, question: u64) {
    if self.questions.remove(&question).is_some() {
      self.append(What::Withdrawn { question }.into());
    }
  }

  pub fn answer(&mut self, question: u64, reply: Reply) -> Result<(), ChatError> {
    let waiting = self.questions.get(&question).ok_or(ChatError::Answered)?;
    let decision = match (waiting, &reply) {
      (_, Reply::Dropped) => None,
      (Waiting::Approval(request, _), Reply::Decision(decision)) => {
        Some(request.decided(decision.clone()).ok_or(ChatError::WrongAnswer)?)
      }
      (Waiting::Choices(count, _), Reply::Picked(picked)) if picked.len() == *count => None,
      _ => return Err(ChatError::WrongAnswer),
    };
    let waiting = self.questions.remove(&question);
    self.append(
      What::Answered {
        question,
        reply: reply.clone(),
      }
      .into(),
    );
    // If it was withdrawn at this moment, nobody hears it. Without an answer the sender is dropped, which means no.
    match (waiting, decision, reply) {
      (Some(Waiting::Approval(_, answer)), Some(decision), _) => drop(answer.send(decision)),
      (Some(Waiting::Choices(_, answer)), _, Reply::Picked(picked)) => drop(answer.send(picked)),
      _ => {}
    }
    Ok(())
  }

  /// Ends the turn, and with it every question that still waits.
  pub fn end(&mut self, ended: Ended) {
    let ended = match self.turn.take().and_then(|turn| turn.trouble) {
      Some(trouble) if ended == Ended::Stopped => Ended::Failed(Failure {
        kind: FailureKind::Other,
        sentence: format!("The agent was stopped, because the chat cannot be saved: {trouble}."),
      }),
      _ => ended,
    };
    let open: Vec<_> = self.questions.keys().copied().collect();
    for question in open {
      self.withdraw(question);
    }
    self.unanswered = ended != Ended::Done;
    self.ended = self.append(What::Ended(ended).into());
  }
}

pub(super) fn since_1970() -> u64 {
  let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
  now.unwrap_or_default().as_millis() as u64
}

#[cfg(test)]
mod tests {
  use super::*;

  #[tokio::test]
  async fn conversation_that_cannot_be_saved_keeps_the_runner_for_an_hour() {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    // There is no chat 1 in the database, so it refuses the entries.
    let chat = Shared::new(1, Arc::new(List::new(store)), 0, 0, false);
    let said = || What::Said("Hello.".into());
    chat.append(said());
    chat.save().await;
    assert!(chat.state().trouble.is_some());
    assert!(chat.state().works());
    let stays = chat.state().stay_until - Instant::now();
    assert!(stays > LONGEST_STAY - Duration::from_secs(60), "{stays:?}");

    chat.change(|state| state.stay_until = Instant::now());
    assert!(chat.state().works());
    chat.save().await;
    assert!(!chat.state().works());
    // Something happens again, and that counts anew.
    chat.append(said());
    chat.save().await;
    assert!(chat.state().works());
  }
}
