use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use rusqlite::Transaction;
use simpleharness_link::approval::{FileChange, Mode};
use simpleharness_link::changes::{Edited, Returning};
use simpleharness_link::chat::{
  Begun, Changed, ChatId, Compacted, Entry, Message, Now, Outcome, Picture, Question, Reply, Suggestion,
  Waiting as Waits, What,
};
use simpleharness_link::commands::Command;
use simpleharness_link::goal::Goal;
use simpleharness_link::helper::OfHelper;
use simpleharness_link::later::{Planned, PlannedBy};
use simpleharness_link::mail::SuggestedChat;
use simpleharness_link::messages::Until;
use simpleharness_link::on_screen;
use simpleharness_link::question::Who;
use simpleharness_link::scripts::{Allows, Script, ScriptAnswer, ScriptAsks, ScriptNews};
use simpleharness_link::told;
use simpleharness_link::tools::OfProgram;
use simpleharness_link::turn::{Ended, Failure, FailureKind, Helped, HelperNews, Step};
use simpleharness_link::woken::Untold;
use tokio::sync::{Notify, oneshot, watch};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;

use super::alone::{Alone, Reason};
use super::back::{self, Forgotten, Left, Said};
use super::changes::notes::Note;
use super::changes::returning::{self, Put, Reach};
use super::changes::{Files, Texts, Told, WithMark};
use super::database::{self, Batch, Ends, Found, Session};
use super::goal::Own as OwnGoal;
use super::kind::Kind;
use super::later::{Later, Timetable};
use super::list::{Happened, List, Open};
use super::masks::Masks;
use super::scripts::Runs;
use super::suggestion::Own as OwnSuggestion;
use super::turns::{Turn, with_mark};
use super::waiting::{self, Letter, Queue};
use super::woken::News;
use super::woken::asking::Asks;
use super::{Answerer, ChatError, pieces};
use crate::question::{Choice, Picked, PlanReply, answers, fits};
use crate::secrets::Covers;
use crate::store::Store;
use crate::tools::Image;
use crate::tools::approval::{Decision, Request};
use crate::tools::change::Meant;
use crate::tools::log::hash;
use crate::tools::send_message;
use crate::tools::steered::{Steered, Steering};

const LONGEST_UNSAVED: Duration = Duration::from_millis(500);
const NEXT_TRY: Duration = Duration::from_secs(1);
/// So long the runner stays for a chat that cannot be saved, after the last thing that happened in it.
const LONGEST_STAY: Duration = Duration::from_secs(60 * 60);

pub(super) struct Shared {
  pub chat: ChatId,
  pub project: String,
  pub store: Arc<Store>,
  list: Arc<List>,
  state: Mutex<State>,
  changed: watch::Sender<()>,
  edited: watch::Sender<Arc<Vec<Edited>>>,
  to_save: Notify,
  lets_go: watch::Sender<Option<Steering>>,
  covers: Mutex<Option<Arc<Covers>>>,
}

pub(super) struct State {
  pub gone: bool,
  /// The numbers since the runner started come after this one.
  base: u64,
  last: u64,
  pub saved: u64,
  /// As the list was told.
  written: Option<u64>,
  /// The last entry that somebody who follows the chat gets. After a start `last` is already further, at `base`.
  pub newest: u64,
  unsaved: Vec<Unsaved>,
  /// The notes of calls that are over. They go with the same save as what the calls did.
  over: Vec<u64>,
  session: Option<Session>,
  unsaved_mode: Option<Mode>,
  save_at: Option<Instant>,
  pub trouble: Option<told::Told>,
  stay_until: Instant,
  given_up: bool,
  pub turn: Option<Running>,
  helpers: BTreeMap<u32, u64>,
  pub helpers_work_for: BTreeMap<u32, Begun>,
  pub left_by_helpers: BTreeMap<u32, (Begun, OfHelper)>,
  /// The keeper can be behind, and only knows with the end of a helper what that one has read.
  pub ends_on_their_way: BTreeSet<u32>,
  pub asking: BTreeMap<u32, Asks>,
  pub ended: u64,
  pub outcome: Option<Outcome>,
  questions: BTreeMap<u64, OpenQuestion>,
  pub runs: Runs,
  pub files: Arc<Files>,
  unsaved_files: bool,
  /// Since the last turn began, for a helper goes on after its end.
  this_turn: Turn,
  /// The last entry of its agent for each ID of a call that sends a message.
  pub messages_of_turn: HashMap<String, u64>,
  pub goes_back: bool,
  backs: Vec<Back>,
  pub went_back: u64,
  pub queue: Queue,
  /// Until the next one that waits has begun its turn, this counts as one.
  pub follows: bool,
  pub later: Later,
  pub alone: Alone,
  pub news: News,
  pub goal: OwnGoal,
  pub suggestion: OwnSuggestion,
  pub masks: Masks,
}

pub(super) struct ToldOfQueue {
  at: ([u64; 5], Option<u64>, [bool; 2]),
  pub waiting: Vec<Waits>,
  pub takes_messages: bool,
  pub untold: Vec<Untold>,
  pub planned: Vec<Planned>,
  pub goal: Option<Goal>,
  pub suggestion: Option<Suggestion>,
}

impl ToldOfQueue {
  /// Each window is told once, also that nothing waits.
  pub fn is_news_after(&self, told: Option<&Self>) -> bool {
    told.is_none_or(|told| {
      (told.takes_messages, &told.goal, &told.suggestion) != (self.takes_messages, &self.goal, &self.suggestion)
        || (&told.waiting, &told.untold, &told.planned) != (&self.waiting, &self.untold, &self.planned)
    })
  }
}

struct Back {
  nth: u64,
  to: u64,
  last_given: u64,
}

pub(super) struct Instead {
  pub said: New,
  pub by: Answerer,
  pub stop: CancellationToken,
}

pub(super) struct WithFiles {
  pub files: HashSet<String>,
  pub reach: Option<Reach>,
}

struct TakenOut {
  message: Message,
  left: Left,
  begun: Option<u64>,
  put: Put,
}

pub(super) struct WentBack {
  pub message: Message,
  pub stay_after_all: Vec<Returning>,
  pub helpers: Forgotten,
  pub begun: Option<u64>,
}

#[derive(Clone)]
struct Unsaved {
  entry: Arc<Entry>,
  images: Vec<Image>,
  texts: Texts,
  turn: Option<Turn>,
}

pub(super) struct Running {
  pub begun: u64,
  pub by: Begun,
  /// `None` if it tries again, for then that is as with the turn before it.
  pub is_begun_by_a_message_of_the_person: Option<bool>,
  pub takes_messages: bool,
  pub stop: CancellationToken,
  pub trouble: Option<told::Told>,
}

impl Running {
  pub fn new(begun: u64, by: &Answerer, by_a_message_of_the_person: Option<bool>, stop: CancellationToken) -> Self {
    Self {
      begun,
      by: by.begun(),
      is_begun_by_a_message_of_the_person: by_a_message_of_the_person,
      takes_messages: by.agent.takes_messages(),
      stop,
      trouble: None,
    }
  }

  pub fn compacting(begun: u64, by: &Answerer, stop: CancellationToken) -> Self {
    Self {
      takes_messages: false,
      ..Self::new(begun, by, Some(false), stop)
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Asker {
  Agent,
  Helper(u32),
  Run(u64),
  Chats,
}

impl Asker {
  pub fn of(who: &Who, question: &Question) -> Self {
    match (&who.script, who.helper) {
      _ if matches!(question, Question::GoesOn(_)) => Self::Chats,
      (Some(script), _) => Self::Run(script.run),
      (None, Some(helper)) => Self::Helper(helper),
      (None, None) => Self::Agent,
    }
  }
}

pub(super) enum Waiting {
  Approval(Request, oneshot::Sender<Decision>),
  Choices(Vec<Choice>, oneshot::Sender<Vec<Picked>>),
  Plan(oneshot::Sender<PlanReply>),
  InPage(oneshot::Sender<bool>),
  ToRun(oneshot::Sender<Allows>),
  OfScript(ScriptAsks, oneshot::Sender<ScriptAnswer>),
  GoesOn(oneshot::Sender<bool>),
  NewChat(SuggestedChat, oneshot::Sender<ChatId>),
}

fn is_word_of_the_person(entry: &Entry) -> bool {
  entry.planned_by.is_none() && matches!(entry.what, What::Said(_) | What::SaidMeanwhile(_))
}

fn is_written_by_the_person(entry: &Entry) -> bool {
  is_word_of_the_person(entry) || matches!(entry.what, What::Runs { called: None, .. })
}

pub struct AskedOnTheScreen {
  pub question: u64,
  pub helper: Option<u32>,
  pub asks: on_screen::Asks,
}

/// `None` if no agent of this chat waits for it.
pub(crate) fn asks_on_the_screen(who: &Who, question: &Question) -> Option<on_screen::Asks> {
  // A command that the person has started asks for itself.
  if who.agent.starts_with('/') {
    return None;
  }
  Some(match question {
    Question::GoesOn(asked) if !asked.is_asked_here => return None,
    Question::Approval(_) => on_screen::Asks::Yes,
    Question::Plan(_) => on_screen::Asks::Plan,
    Question::Choices(_)
    | Question::InPage(_)
    | Question::ToRun(_)
    | Question::OfScript(_)
    | Question::GoesOn(_)
    | Question::NewChat(_) => on_screen::Asks::Question,
  })
}

struct OpenQuestion {
  asker: Asker,
  /// Also if a command that it has called asks.
  helper: Option<u32>,
  on_the_screen: Option<on_screen::Asks>,
  waiting: Waiting,
}

/// If it is dropped, the agent takes that for a no.
pub(super) type TellAgent = Box<dyn FnOnce() + Send>;

pub(super) struct New {
  pub thinking_since: Option<u64>,
  /// `None` is now.
  at: Option<u64>,
  what: What,
  pictures: Vec<Picture>,
  /// Empty if they are saved already.
  images: Vec<Image>,
  planned_by: Option<PlannedBy>,
  was_planned: bool,
  command: Option<Command>,
  device: Option<String>,
}

pub(super) fn named(images: Vec<Image>) -> Vec<(Picture, Image)> {
  let named = |image: Image| {
    let picture = Picture {
      name: hash(&image.bytes),
      media_type: image.media_type.clone(),
    };
    (picture, image)
  };
  images.into_iter().map(named).collect()
}

impl New {
  pub fn with(what: What, images: Vec<Image>) -> Self {
    let (pictures, images) = named(images).into_iter().unzip();
    Self {
      thinking_since: None,
      at: None,
      what,
      pictures,
      images,
      planned_by: None,
      was_planned: false,
      command: None,
      device: None,
    }
  }

  pub fn planned_if(self, was_planned: bool) -> Self {
    Self { was_planned, ..self }
  }

  pub fn said(message: Message, thinking_since: Option<u64>) -> Self {
    Self {
      thinking_since,
      command: message.command,
      device: message.device,
      ..Self::with(What::Said(message.text), message.images)
    }
  }

  pub fn sent_by(script: Script, message: Message) -> Self {
    let text = message.text;
    Self {
      command: message.command,
      ..Self::with(What::SentBy { script, text }, message.images)
    }
  }

  fn new_goal(&self) -> Option<String> {
    match &self.what {
      What::Said(message) if self.command == Some(Command::Goal) => Some(condition(message)),
      _ => None,
    }
  }

  pub fn of(letter: &Letter, what: fn(String) -> What) -> Self {
    let text = letter.text.clone();
    Self {
      thinking_since: None,
      at: letter.sent_at,
      what: match letter.script.clone() {
        Some(script) => What::SentBy { script, text },
        None => what(text),
      },
      pictures: letter.pictures.clone(),
      images: Vec::new(),
      planned_by: letter.planned_by(),
      was_planned: letter.planned.is_some(),
      command: letter.command.clone(),
      device: letter.device.clone(),
    }
  }
}

fn condition(message: &str) -> String {
  Command::Goal.words(message).unwrap_or_default().into()
}

impl Instead {
  fn after(self, chat: ChatId, last: u64, at: u64) -> Batch {
    let (said, begun) = (last + 1, last + 2);
    let New {
      what,
      pictures,
      images,
      command,
      device,
      thinking_since,
      ..
    } = self.said;
    let entry = |number, what, pictures, command, device| Entry {
      thinking_since: None,
      number,
      at,
      what,
      pictures,
      planned_by: None,
      was_planned: false,
      command,
      device,
    };
    let mut begins = entry(begun, What::Begun(self.by.begun()), Vec::new(), None, None);
    begins.thinking_since = thinking_since;
    let pictures_with_images = pictures.iter().cloned().zip(images).collect();
    let said = entry(said, what, pictures, command, device);
    Batch {
      chat,
      written: is_written_by_the_person(&said).then_some(at),
      pictures: pictures_with_images,
      entries: vec![said, begins],
      session: None,
      open: Some(begun),
      files: None,
      texts: Texts::new(),
      turns: Vec::new(),
      over: Vec::new(),
      mode: None,
      waiting: None,
      untold: None,
      later: None,
      goal: None,
      suggestion: None,
    }
  }
}

impl From<What> for New {
  fn from(mut what: What) -> Self {
    let images = match &mut what {
      What::Step(Step::ToolResult { answer, .. })
      | What::OfScript {
        what: ScriptNews::Step(Step::ToolResult { answer, .. }),
        ..
      }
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
  pub fn new(chat: ChatId, list: Arc<List>, base: u64, found: Found) -> Self {
    let Found {
      project,
      ends,
      outcome,
      files,
      waiting,
      entered,
      went_back,
      untold,
      later,
      goal,
      suggestion,
    } = found;
    let Ends { last: saved, newest } = ends;
    let edited = watch::Sender::new(Arc::new(files.shown()));
    Self {
      chat,
      project,
      store: list.store.clone(),
      state: Mutex::new(State {
        gone: false,
        base,
        last: base,
        saved,
        written: None,
        newest,
        unsaved: Vec::new(),
        over: Vec::new(),
        session: None,
        unsaved_mode: None,
        save_at: None,
        trouble: None,
        stay_until: Instant::now(),
        given_up: false,
        turn: None,
        helpers: BTreeMap::new(),
        helpers_work_for: BTreeMap::new(),
        left_by_helpers: BTreeMap::new(),
        ends_on_their_way: BTreeSet::new(),
        asking: BTreeMap::new(),
        ended: saved,
        outcome,
        questions: BTreeMap::new(),
        runs: Runs::new(),
        files: Arc::new(files),
        unsaved_files: false,
        this_turn: Turn::begun(saved),
        messages_of_turn: HashMap::new(),
        goes_back: false,
        backs: Vec::new(),
        went_back: 0,
        queue: Queue::new(base, waiting, entered, went_back),
        follows: false,
        later: Later::new(base, later),
        alone: Alone::default(),
        news: News::new(base, untold),
        goal: OwnGoal::new(goal, list.clock.clone()),
        suggestion: OwnSuggestion::new(suggestion, list.clock.clone()),
        masks: Masks::default(),
      }),
      list,
      changed: watch::Sender::new(()),
      edited,
      to_save: Notify::new(),
      lets_go: watch::Sender::new(None),
      covers: Mutex::default(),
    }
  }

  pub fn state(&self) -> MutexGuard<'_, State> {
    self.state.lock().unwrap_or_else(PoisonError::into_inner)
  }

  pub fn change<T>(&self, work: impl FnOnce(&mut State) -> T) -> T {
    let mut state = self.state();
    let (save_at, before) = (state.save_at, state.what_is_open());
    let (later, news) = (state.later.version(), state.news.version());
    let goal = state.goal.shown().map(|goal| goal.state.clone());
    let known = state.unsaved.len();
    let made = work(&mut state);
    for new in state.unsaved.get(known..).unwrap_or_default() {
      if is_word_of_the_person(&new.entry) {
        self.list.between.hears_the_person(self.chat);
      }
      self.list.tells(self.chat, Happened::Entry(new.entry.clone()));
    }
    if state.save_at != save_at {
      self.to_save.notify_one();
    }
    let now = state.goal.shown();
    if now.map(|now| &now.state) != goal.as_ref() {
      self.list.tells(self.chat, Happened::Goal(now.cloned().map(Box::new)));
    }
    let after = state.what_is_open();
    if after != before {
      self.list.set_now(self.chat, after);
    }
    if state.news.version() != news {
      self
        .list
        .between
        .has_not_read(self.chat, state.news.not_read(self.chat));
    }
    if state.later.version() != later {
      self.tell_timetable(&state);
    }
    let is_let_go = !state.gone && !state.asks_the_person() && state.is_steered();
    let turn = state.turn.as_ref().filter(|_| is_let_go).map(|turn| turn.begun);
    self.lets_go.send_if_modified(|before| {
      let is_other = before.as_ref().map(Steering::turn) != turn;
      if is_other {
        *before = turn.map(Steering::of);
      }
      is_other
    });
    drop(state);
    self.changed.send_replace(());
    made
  }

  pub fn hides(&self, covers: Arc<Covers>) {
    self.state().masks.hides(covers.whole().clone());
    *self.covers.lock().unwrap_or_else(PoisonError::into_inner) = Some(covers);
  }

  pub fn covers(&self) -> Option<Arc<Covers>> {
    self.covers.lock().unwrap_or_else(PoisonError::into_inner).clone()
  }

  /// To be called before something of an agent comes in: a secret can be added at any moment.
  pub async fn knows_secrets(&self) {
    if let Some(covers) = self.covers() {
      covers.renew().await;
    }
  }

  pub fn steered(&self) -> Steered {
    Steered::hearing(self.lets_go.subscribe())
  }

  pub fn hears_the_person_in_queue(&self) {
    self.list.between.hears_the_person(self.chat);
  }

  pub fn timetable(&self) -> &Timetable {
    &self.list.timetable
  }

  pub fn append_helped(&self, helped: Helped) {
    self.change(|state| {
      if let HelperNews::Ended(_) = helped.what {
        state.withdraw_all_of(Asker::Helper(helped.helper));
      }
      state.append(What::Helped(helped).into());
    });
  }

  /// Nothing while somebody goes back, for that takes out all that comes after a message.
  pub fn append_program(&self, of: OfProgram) {
    self.change(|state| {
      if !state.goes_back {
        state.append(What::Program(of).into());
      }
    });
  }

  /// Not with the entry of the beginning: a turn that takes the place of another one is written with it in one go.
  pub fn begins(&self, agent: &str, account: &str) {
    let (agent, account) = (agent.to_owned(), account.to_owned());
    self.list.tells(self.chat, Happened::Begins { agent, account });
  }

  pub async fn note(&self, what: Arc<Meant>) -> Result<u64, String> {
    self.add_note(what).await.map_err(|error| {
      tracing::error!(%error, chat = self.chat, "a call that changes files cannot be noted, and is refused");
      format!("The chat cannot take a note of this change: {error}. So nothing was changed. Tell the user.")
    })
  }

  pub async fn add_note(&self, what: Arc<Meant>) -> Result<u64, ChatError> {
    let files = {
      let state = self.state();
      if state.gone {
        return Err(ChatError::Gone);
      }
      state.files.clone()
    };
    let chat = self.chat;
    let add = move |change: &Transaction| database::add_note(change, chat, &Note::new(&files, &what), &what);
    Ok(self.store.write(add).await?)
  }

  /// Comes back when the note is gone: after a crash before that, the next runner would look at a call that is over.
  pub async fn forget(&self, note: u64) {
    self.change(|state| state.forget(note));
    let gone = |state: &mut State| {
      let is_there = state.over.contains(&note);
      (!is_there || state.trouble.is_some()).then_some(())
    };
    self.until(gone).await;
  }

  pub fn append_changed(&self, note: u64, call: String, told: Told) {
    let Told {
      edited,
      files,
      texts,
      kept,
      before,
    } = told;
    let here = self.change(|state| {
      state.forget(note);
      if state.gone || edited.is_empty() {
        return false;
      }
      state.this_turn.files.then(&kept);
      let turn = Turn {
        texts: before,
        ..state.this_turn.clone()
      };
      state.append(What::Changed(Changed { call, files: edited }).into());
      if let Some(entry) = state.unsaved.last_mut() {
        (entry.texts, entry.turn) = (texts, Some(turn));
      }
      state.files = Arc::new(files);
      state.unsaved_files = true;
      true
    });
    if here {
      self.tell_files();
    }
  }

  pub async fn names_with_mark(&self) -> Result<WithMark, ChatError> {
    let chat = self.chat;
    let mut names = self.store.read(move |look| with_mark(look, chat)).await?;
    self.state().files.with_mark(&mut names);
    Ok(names)
  }

  pub fn refresh_files(&self, before: &Arc<Files>, after: Option<Files>) -> bool {
    let Some(files) = after else {
      return Arc::ptr_eq(before, &self.state().files);
    };
    let current = self.change(|state| {
      if !Arc::ptr_eq(before, &state.files) {
        return false;
      }
      state.files = Arc::new(files);
      state.unsaved_files = true;
      state.save_in(Duration::ZERO);
      true
    });
    if current {
      self.tell_files();
    }
    current
  }

  fn tell_files(&self) {
    let shown = self.state().files.shown();
    self.edited.send_if_modified(|now| {
      let is_new = **now != shown;
      if is_new {
        *now = Arc::new(shown);
      }
      is_new
    });
  }

  pub fn edited(&self) -> watch::Receiver<Arc<Vec<Edited>>> {
    self.edited.subscribe()
  }

  /// It does not end with the chat unless `look` does.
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

  pub async fn saved(&self, number: u64) -> Result<(), ChatError> {
    let done = |state: &mut State| match &state.trouble {
      // It is also over if somebody has gone back since: only what is saved is taken out.
      _ if state.saved >= number || state.still(number) != number => Some(Ok(())),
      _ if state.gone => Some(Err(ChatError::Gone)),
      Some(trouble) => Some(Err(ChatError::NotSaved(trouble.clone()))),
      None => None,
    };
    self.until(done).await
  }

  pub async fn stop(&self) {
    let begun = self.change(|state| {
      let begun = state.turn.as_ref().map(|turn| {
        turn.stop.cancel();
        turn.begun
      });
      if begun.is_none() {
        state.hold_back();
      }
      // The call that asks can be one of the other chat, which does not end with this turn.
      state.withdraw_all_of(Asker::Chats);
      state.is_stopped();
      state.suggestion_stops();
      begun
    });
    let over = |state: &mut State| {
      // Another one may begin meanwhile, and that is not waited for.
      let works = state.turn.as_ref().is_some_and(|turn| Some(turn.begun) == begun);
      let kept = state.saved >= state.ended || state.trouble.is_some();
      (state.gone || !works && kept).then_some(())
    };
    self.until(over).await;
  }

  pub async fn helpers_ended(&self) {
    let ended = |state: &mut State| (state.gone || state.helpers.is_empty()).then_some(());
    self.until(ended).await;
  }

  /// As the next runner would do it. If one of them still says how it has ended, that comes after this and counts.
  pub fn end_helpers(&self) {
    self.change(|state| {
      for helper in std::mem::take(&mut state.helpers).into_keys() {
        let what = HelperNews::Ended(Ended::Interrupted);
        state.withdraw_all_of(Asker::Helper(helper));
        state.append(What::Helped(Helped { helper, what }).into());
        state.outcome = Some(Outcome::Interrupted);
      }
    });
  }

  pub async fn all_saved(&self) {
    let kept = |state: &mut State| (state.gone || state.is_saved() || state.trouble.is_some()).then_some(());
    self.until(kept).await;
  }

  pub async fn entry_containing(&self, number: u64) -> Result<Option<What>, ChatError> {
    let unsaved = self.state().unsaved_containing(number);
    if let Some(entry) = unsaved {
      return Ok(Some(entry.what.clone()));
    }
    let chat = self.chat;
    let read = self.store.read(move |look| database::containing(look, chat, number));
    Ok(read.await?.map(|entry| entry.what))
  }

  pub async fn saved_for_copy(&self, until: Until) -> Result<(), ChatError> {
    let needed = {
      let state = self.state();
      let begun = state.turn.as_ref().map(|turn| turn.begun);
      match (until, begun) {
        _ if state.gone => return Err(ChatError::Gone),
        (Until::ThroughReply(number), Some(begun)) if (begun..=state.newest).contains(&number) => {
          return Err(ChatError::ReplyGoesOn);
        }
        (_, begun) => begun.unwrap_or(state.newest),
      }
    };
    self.saved(needed).await
  }

  pub async fn files_of_going_back(&self, before: u64, reach: Option<Reach>) -> Result<Vec<Returning>, ChatError> {
    self.all_saved().await;
    self.state().can_go_back()?;
    self.said(before).await?;
    Ok(returning::plan(self, before, reach).await?.shown().await)
  }

  async fn said(&self, number: u64) -> Result<Said, ChatError> {
    let chat = self.chat;
    let said = self.store.read(move |look| Said::find(look, chat, number));
    said.await?
  }

  /// Only for the keeper, for whom nobody else adds anything meanwhile.
  pub async fn go_back(&self, before: u64, instead: Option<Instead>, with: WithFiles) -> Result<WentBack, ChatError> {
    self.change(|state| {
      if state.can_go_back().is_ok() {
        state.withdraw_all_of(Asker::Chats);
      }
    });
    self.all_saved().await;
    let next_free = self.change(|state| {
      state.can_go_back()?;
      state.goes_back = true;
      Ok::<_, ChatError>(state.last + 1)
    })?;
    let new_goal = instead.as_ref().and_then(|instead| instead.said.new_goal());
    let next = instead
      .as_ref()
      .map(|instead| (instead.by.clone(), instead.stop.clone()));
    let done = self.take_out(before, next_free, instead, with).await;
    let went_back = self.change(|state| {
      state.goes_back = false;
      if state.gone {
        return Err(ChatError::Gone);
      }
      // What was heard of a task in the meantime, if nothing comes of this.
      state.follow();
      let TakenOut {
        message,
        left,
        begun,
        put,
      } = done?;
      state.has_only(&left);
      state.forget_plans_since(before);
      state.news_go_back(left.undone_time, left.untold);
      state.goal_goes_back(before);
      state.suggestion_goes();
      if let (Some(begun), Some((by, stop))) = (begun, next) {
        (state.last, state.saved, state.newest) = (begun, begun, begun);
        state.this_turn = Turn::begun(begun);
        if let Some(condition) = new_goal {
          state.goal_begins(condition, begun - 1);
        }
        state.begins(Reason::Person);
        state.turn = Some(Running::new(begun, &by, Some(true), stop));
      }
      state.files = Arc::new(put.files);
      self.list.mark(self.chat);
      Ok(WentBack {
        message,
        stay_after_all: put.stay_after_all,
        helpers: left.helpers,
        begun,
      })
    })?;
    if went_back.begun.is_some() {
      self.list.between.hears_the_person(self.chat);
    }
    self.tell_files();
    Ok(went_back)
  }

  /// The files first. If the chat then cannot go back, they are again as they were before this.
  async fn take_out(
    &self,
    before: u64,
    next_free: u64,
    instead: Option<Instead>,
    WithFiles { files, reach }: WithFiles,
  ) -> Result<TakenOut, ChatError> {
    self.said(before).await?;
    let plan = returning::plan(self, before, reach).await?;
    let put = plan.put(self, &files).await?;
    let (chat, now, files) = (self.chat, since_1970(), put.clone());
    let taken_out = self.store.write(move |change| {
      let said = match Said::find(change, chat, before)? {
        Ok(said) => said,
        Err(refused) => return Ok(Err(refused)),
      };
      let message = said.load(change, chat)?;
      let left = back::go_back(change, chat, before, next_free, now, &files.places)?;
      database::save_files(change, chat, &files.files, &files.texts)?;
      database::remove_notes(change, chat, &files.notes)?;
      let begun = match instead {
        Some(instead) => {
          let batch = instead.after(chat, left.ends.last.max(next_free - 1), now);
          database::save(change, &batch)?;
          batch.open
        }
        None => None,
      };
      Ok(Ok((message, left, begun)))
    });
    let error = match taken_out.await {
      Ok(Ok((message, left, begun))) => {
        return Ok(TakenOut {
          message,
          left,
          begun,
          put,
        });
      }
      Ok(Err(refused)) => refused,
      Err(error) => error.into(),
    };
    put.take_back(self).await;
    Err(error)
  }

  pub fn close(&self) {
    self.change(|state| {
      state.gone = true;
      state.unsaved.clear();
      state.over.clear();
      state.session = None;
      state.unsaved_mode = None;
      state.save_at = None;
      state.questions.clear();
      state.helpers.clear();
      state.helpers_work_for.clear();
      state.left_by_helpers.clear();
      state.ends_on_their_way.clear();
      state.asking.clear();
      state.runs.clear();
      state.files = Arc::default();
      state.unsaved_files = false;
      state.queue.clear();
      state.news.clear();
      state.later.clear();
      state.goal.clear();
      state.suggestion.clear();
      state.follows = false;
      if let Some(turn) = &state.turn {
        turn.stop.cancel();
      }
    });
  }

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
    let (unsaved, over, last, session, mode, open, files, untold, planning, goal, suggestion) = {
      let mut state = self.state();
      state.save_at = None;
      if state.is_saved() {
        return;
      }
      let (unsaved, over) = (state.unsaved.clone(), state.over.clone());
      let last = unsaved.last().map_or(state.saved, |last| last.entry.number);
      let (session, mode) = (state.session.take(), state.unsaved_mode.take());
      let is_new = !state.queue.is_saved() || !state.later.is_saved();
      // One can go from the one to the other, so both are saved at once.
      let planning = is_new.then(|| (state.queue.to_save(), state.later.to_save(&state.queue)));
      let files = state.unsaved_files.then(|| state.files.clone());
      let untold = state.news.to_save();
      (
        unsaved,
        over,
        last,
        session,
        mode,
        state.open(),
        files,
        untold,
        planning,
        state.goal.to_save(),
        state.suggestion.to_save(),
      )
    };
    let (waiting, later) = planning.unzip();
    let (count, count_over) = (unsaved.len(), over.len());
    let mut batch = Batch {
      chat: self.chat,
      entries: Vec::new(),
      pictures: Vec::new(),
      session: session.clone(),
      open,
      written: waiting.as_ref().and_then(waiting::ToSave::last_of_the_person),
      files: files.clone(),
      texts: Texts::new(),
      turns: Vec::new(),
      over,
      mode,
      waiting: waiting.clone(),
      untold: untold.clone(),
      later: later.clone(),
      goal: goal.clone(),
      suggestion: suggestion.clone(),
    };
    for Unsaved {
      entry,
      images,
      texts,
      turn,
    } in unsaved
    {
      if is_written_by_the_person(&entry) {
        batch.written = batch.written.max(Some(entry.at));
      }
      pieces::join(&mut batch.entries, &entry);
      batch.pictures.extend(entry.pictures.iter().cloned().zip(images));
      if let What::Changed(_) = &entry.what {
        batch.texts.extend(texts);
        batch.turns.extend(turn);
      }
    }
    let is_told = batch.entries.iter().any(|entry| match &entry.what {
      What::Said(_) | What::Begun(_) | What::Ended(_) | What::Compacts { .. } | What::Compacted(_) => true,
      What::Runs { .. } | What::SentBy { .. } => true,
      What::Helped(helped) => matches!(helped.what, HelperNews::Ended(_)),
      _ => false,
    });
    let is_told = is_told || mode.is_some() || later.is_some();
    let written = batch.written;
    let done = self.store.write(move |change| database::save(change, &batch)).await;
    self.change(|state| {
      if state.gone {
        return;
      }
      let Err(error) = done else {
        if files.is_some_and(|saved| Arc::ptr_eq(&saved, &state.files)) {
          state.unsaved_files = false;
        }
        state.unsaved.drain(..count);
        state.over.drain(..count_over);
        waiting.iter().for_each(|waiting| state.queue.was_saved(waiting));
        untold.iter().for_each(|untold| state.news.was_saved(untold));
        later.iter().for_each(|later| state.later.was_saved(later));
        goal.iter().for_each(|goal| state.goal.was_saved(goal));
        suggestion.iter().for_each(|new| state.suggestion.was_saved(new));
        state.saved = last;
        state.trouble = None;
        let is_written_anew = written > state.written;
        state.written = state.written.max(written);
        if is_told || is_written_anew {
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
      state.trouble = Some(error.told());
      state.session = state.session.take().or(session);
      state.save_at = Some(Instant::now() + NEXT_TRY);
      // What it does now, nobody would find again.
      if let Some(turn) = &mut state.turn {
        turn.trouble = Some(error.told());
        turn.stop.cancel();
      }
    });
  }

  pub async fn past_helpers<P>(&self, hear: fn(&mut P, &Helped)) -> Result<P, ChatError>
  where
    P: Default + Send + 'static,
  {
    let (saved, unsaved) = {
      let state = self.state();
      if state.gone {
        return Err(ChatError::Gone);
      }
      let unsaved = state.unsaved.iter().map(|unsaved| unsaved.entry.clone());
      (state.saved, unsaved.collect::<Vec<_>>())
    };
    let chat = self.chat;
    let read = self.store.read(move |look| {
      let mut past = P::default();
      let mut tell = |entry: &Entry| {
        if let What::Helped(helped) = &entry.what {
          hear(&mut past, helped);
        }
      };
      database::raw(look, chat, 0, |number, entry| {
        // Whatever is saved from now on we have already.
        let is_old = number <= saved;
        if is_old
          && let Kind::Helped(..) = Kind::of(entry)
          && let Ok(entry) = serde_json::from_str(entry)
        {
          tell(&entry);
        }
        is_old
      })?;
      unsaved.iter().for_each(|entry| tell(entry));
      Ok(past)
    });
    Ok(read.await?)
  }

  pub async fn picture(&self, name: &str) -> Result<Option<Image>, ChatError> {
    if let Some(image) = self.state().picture(name) {
      return Ok(Some(image));
    }
    let (chat, name) = (self.chat, name.to_owned());
    let found = self.store.read(move |look| database::picture(look, chat, &name));
    Ok(found.await?)
  }

  pub async fn file_change(&self, path: &str) -> Result<Option<FileChange>, ChatError> {
    let files = || {
      let state = self.state();
      if state.gone {
        Err(ChatError::Gone)
      } else {
        Ok(state.files.clone())
      }
    };
    let mut looked = files()?;
    loop {
      let Some(file) = looked.find(path) else { return Ok(None) };
      let wanted = file.texts();
      let texts = self.texts(wanted).await?;
      // The file may have changed or disappeared while its texts were being read.
      let now = files()?;
      if Arc::ptr_eq(&looked, &now) || now.find(path) == Some(file) {
        return Ok(Some(file.compared(&texts)));
      }
      looked = now;
    }
  }

  pub async fn texts(&self, mut hashes: Vec<String>) -> Result<Texts, ChatError> {
    let mut texts = Texts::new();
    for unsaved in &self.state().unsaved {
      let wanted = unsaved.texts.iter().filter(|(hash, _)| hashes.contains(hash));
      texts.extend(wanted.map(|(hash, text)| (hash.clone(), text.clone())));
    }
    hashes.retain(|hash| !texts.contains_key(hash));
    if !hashes.is_empty() {
      let chat = self.chat;
      let saved = self.store.read(move |look| database::texts(look, chat, hashes));
      texts.extend(saved.await?);
    }
    Ok(texts)
  }
}

impl State {
  pub fn has_begun_here(&self, number: u64) -> bool {
    number > self.base
  }

  pub fn append(&mut self, new: New) -> u64 {
    let mut entries = self.masks.with_ends_before(new.what, new.planned_by.is_some());
    let Some(what) = entries.pop() else {
      return self.last;
    };
    for before in entries {
      self.put(before.into());
    }
    self.put(New { what, ..new })
  }

  fn put(&mut self, new: New) -> u64 {
    let New {
      at,
      what,
      pictures,
      images,
      planned_by,
      was_planned,
      command,
      device,
      thinking_since,
    } = new;
    let length = pieces::length(&what);
    if self.gone || length == 0 {
      return self.last;
    }
    self.save_in(match pieces::is_piece(&what) {
      true => LONGEST_UNSAVED,
      false => Duration::ZERO,
    });
    self.last += length;
    self.newest = self.last;
    if let What::Begun(_) = &what {
      self.this_turn = Turn::begun(self.last);
      self.messages_of_turn.clear();
    }
    if let What::Step(Step::ToolCall(call)) = &what
      && call.tool == send_message::NAME
    {
      self.messages_of_turn.insert(call.id.clone(), self.last);
    }
    if let What::Helped(Helped { helper, what }) = &what {
      match what {
        HelperNews::Begun { call, terms, .. } => {
          self.helpers.insert(*helper, self.last);
          self.helper_begins_with(*helper, call, terms.message);
        }
        HelperNews::Woken(all) => self.helper_has_news(*helper, all),
        HelperNews::Read(all) => self.helper_has_read(*helper, all),
        HelperNews::Ended(ended) => {
          self.helpers.remove(helper);
          self.ends_on_their_way.remove(helper);
          self.helper_is_done(*helper, ended);
          self.hears_what_is_left_by(*helper);
          self.follow();
        }
        HelperNews::Step(_) | HelperNews::Stage(_) | HelperNews::StoppedBy(_) => {}
      }
    }
    match &what {
      What::Runs { .. } => _ = self.runs.insert(self.last),
      What::OfScript {
        run,
        what: ScriptNews::Ended(_),
      } => _ = self.runs.remove(run),
      _ => {}
    }
    self.suggestion_hears(&what);
    if command == Some(Command::Goal)
      && planned_by.is_none()
      && let What::Said(message) = &what
    {
      self.goal_begins(condition(message), self.last);
    }
    let entry = Arc::new(Entry {
      thinking_since,
      number: self.last,
      at: at.unwrap_or_else(since_1970),
      what,
      pictures,
      planned_by,
      was_planned,
      command,
      device,
    });
    self.unsaved.push(Unsaved {
      entry,
      images,
      texts: Texts::new(),
      turn: None,
    });
    self.last
  }

  fn save_in(&mut self, time: Duration) {
    let now = Instant::now();
    let save_at = now + time;
    self.save_at = Some(self.save_at.map_or(save_at, |at| at.min(save_at)));
    self.stay_until = now + LONGEST_STAY;
    self.given_up = false;
  }

  pub fn told_of_queue(&self, told: Option<&ToldOfQueue>) -> Option<ToldOfQueue> {
    let turn = self.turn.as_ref();
    let versions = [
      self.queue.version(),
      self.news.version(),
      self.later.version(),
      self.goal.version(),
      self.suggestion.version(),
    ];
    let quiet = [self.follows, self.is_quiet_for_suggestion()];
    let at = (versions, turn.map(|turn| turn.begun), quiet);
    if told.is_some_and(|told| told.at == at) {
      return None;
    }
    Some(ToldOfQueue {
      at,
      waiting: self.queue.shown(turn, self.is_enough_by_itself()),
      takes_messages: turn.is_some_and(|turn| turn.takes_messages),
      untold: self.untold(),
      planned: self.later.shown(),
      goal: self.goal.shown().cloned(),
      suggestion: self.suggestion(),
    })
  }

  /// For whoever knows the entries only up to this one: the rest of what has changed comes with the others.
  pub fn without_entered(&self, told: &ToldOfQueue, up_to: u64) -> ToldOfQueue {
    let stays = |number| !self.queue.has_entered(number, up_to);
    let waiting = told.waiting.iter().filter(|waiting| stays(waiting.number));
    let planned = told.planned.iter().filter(|planned| stays(planned.number));
    ToldOfQueue {
      at: told.at,
      takes_messages: told.takes_messages,
      waiting: waiting.cloned().collect(),
      untold: self.news.without_entered(&told.untold, up_to),
      planned: planned.cloned().collect(),
      goal: told.goal.clone(),
      suggestion: told.suggestion.clone(),
    }
  }

  pub fn save_queue(&mut self) {
    if !self.gone {
      self.save_in(Duration::ZERO);
    }
  }

  fn is_saved(&self) -> bool {
    let is_queue_saved = self.queue.is_saved() && self.news.is_saved() && self.later.is_saved();
    let are_entries_saved = self.unsaved.is_empty() && self.over.is_empty();
    are_entries_saved && !self.unsaved_files && is_queue_saved && self.goal.is_saved() && self.suggestion.is_saved()
  }

  fn forget(&mut self, note: u64) {
    if !self.gone {
      self.over.push(note);
      self.save_in(Duration::ZERO);
    }
  }

  fn open(&self) -> Option<u64> {
    let turn = self.turn.as_ref().map(|turn| turn.begun);
    let helpers = self.helpers.values().copied();
    let asked = self.questions.iter();
    let asked = asked.filter(|(_, question)| question.asker == Asker::Chats);
    let asked = asked.map(|(number, _)| *number);
    helpers.chain(self.runs.iter().copied()).chain(turn).chain(asked).min()
  }

  fn go_on_after_the_turn(&self) -> Vec<u64> {
    let helpers = self.helpers.values().copied();
    helpers.filter(|begun| *begun < self.ended).collect()
  }

  pub fn turn_of(&self, helper: Option<u32>) -> Option<u64> {
    match helper {
      Some(helper) => self.helpers.get(&helper).copied(),
      None => self.turn.as_ref().map(|turn| turn.begun),
    }
  }

  pub fn has_helpers(&self) -> bool {
    !self.helpers.is_empty()
  }

  pub fn has_helper(&self, helper: u32) -> bool {
    self.helpers.contains_key(&helper)
  }

  /// A helper can go on after the turn in which it was given its task.
  pub fn is_at_work(&self, asker: Asker) -> bool {
    match asker {
      Asker::Agent => self.turn.is_some() || self.goal.is_being_checked(),
      Asker::Helper(helper) => self.has_helper(helper) || self.turn.is_some(),
      Asker::Run(run) => self.runs.contains(&run),
      Asker::Chats => !self.gone,
    }
  }

  pub fn is_asking(&self, helper: u32) -> bool {
    self.questions.values().any(|question| question.helper == Some(helper))
  }

  pub fn asked_on_the_screen(&self) -> impl Iterator<Item = AskedOnTheScreen> {
    self.questions.iter().filter_map(|(question, open)| {
      Some(AskedOnTheScreen {
        question: *question,
        helper: open.helper,
        asks: open.on_the_screen?,
      })
    })
  }

  pub fn asks_the_person(&self) -> bool {
    !self.questions.is_empty()
  }

  pub fn is_answering(&self) -> bool {
    self.turn.is_some() || self.follows
  }

  pub fn can_begin(&self) -> Result<(), ChatError> {
    match self.is_answering() || self.goes_back {
      true if !self.gone => Err(ChatError::Working),
      _ => self.can_be_saved(),
    }
  }

  pub fn can_be_saved(&self) -> Result<(), ChatError> {
    match &self.trouble {
      _ if self.gone => Err(ChatError::Gone),
      Some(trouble) => Err(ChatError::NotSaved(trouble.clone())),
      None => Ok(()),
    }
  }

  fn can_go_back(&self) -> Result<(), ChatError> {
    self.can_begin()?;
    match self.helpers.is_empty() {
      true if self.runs.is_empty() => Ok(()),
      true => Err(ChatError::Runs),
      false => Err(ChatError::Working),
    }
  }

  fn has_only(&mut self, left: &Left) {
    self.went_back += 1;
    // Whoever has to go back behind one of these goes back further now.
    self.backs.retain(|back| back.to < left.back_to);
    self.backs.push(Back {
      nth: self.went_back,
      to: left.back_to,
      last_given: self.last,
    });
    let Ends { last, newest } = left.ends;
    self.last = self.last.max(last);
    (self.saved, self.newest) = (last, newest);
    self.ended = self.ended.min(last);
    self.outcome = left.outcome;
    self.this_turn = Turn::begun(last);
    self.masks.forget_what_is_written();
    self.messages_of_turn.clear();
  }

  pub fn back_since(&self, heard: u64) -> Option<u64> {
    let back = self.backs.iter().find(|back| back.nth > heard)?;
    Some(back.to)
  }

  /// Knows only of what this runner has taken out.
  fn still(&self, at: u64) -> u64 {
    let back = self.backs.iter().find(|back| back.to < at && at <= back.last_given);
    back.map_or(at, |back| back.to)
  }

  pub fn point(&self, at: u64) -> Option<u64> {
    let at = self.still(at);
    if at < self.saved {
      return None;
    }
    Some(match at {
      // It is from a runner before this one, which could not save it.
      _ if at <= self.base => self.saved,
      _ => at.min(self.newest),
    })
  }

  fn unsaved_containing(&self, number: u64) -> Option<Arc<Entry>> {
    let mut unsaved = self.unsaved.iter();
    let found = unsaved.find(|unsaved| pieces::contains(&unsaved.entry, number));
    found.map(|unsaved| unsaved.entry.clone())
  }

  pub fn has_open(&self, question: u64) -> bool {
    self.questions.contains_key(&question)
  }

  /// `None` if some of it is only in the database.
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
    let found = images.find(|(picture, _)| picture.name == name);
    let found = found.map(|(_, image)| image.clone());
    let found = found.or_else(|| self.queue.picture(name));
    found.or_else(|| self.later.picture(name))
  }

  fn now(&self) -> Now {
    match self.open() {
      _ if self.gone => Now::Idle,
      _ if !self.questions.is_empty() => Now::Waiting,
      None if !self.follows => Now::Idle,
      _ => Now::Working,
    }
  }

  fn what_is_open(&self) -> Open {
    let now = self.now();
    Open {
      now,
      agent: self.agent_at_work().filter(|_| now != Now::Idle).map(str::to_owned),
      outcome: self.outcome,
      last_end: self.ended,
      still_open: self.go_on_after_the_turn(),
    }
  }

  fn agent_at_work(&self) -> Option<&str> {
    let of_the_newest_helper = || {
      let (helper, _) = self.helpers.iter().max_by_key(|(_, begun)| **begun)?;
      self.helpers_work_for.get(helper)
    };
    let by = self.turn.as_ref().map(|turn| &turn.by).or_else(of_the_newest_helper);
    by.map(|by| by.agent.as_str())
  }

  pub fn works(&self) -> bool {
    let to_save = !self.is_saved() && !self.given_up;
    !self.gone
      && (self.open().is_some() || self.follows || to_save || self.goes_back || self.news.has_mail_for_helpers())
  }

  pub fn remember(&mut self, session: Session) {
    self.session = Some(session);
  }

  pub fn ask(&mut self, who: Who, question: Question, waiting: Waiting) -> u64 {
    let open = OpenQuestion {
      asker: Asker::of(&who, &question),
      helper: who.helper,
      on_the_screen: asks_on_the_screen(&who, &question),
      waiting,
    };
    let question = self.append(What::Asked { who, question }.into());
    self.questions.insert(question, open);
    question
  }

  pub fn withdraw_all_of(&mut self, asker: Asker) {
    let open = self.questions.iter().filter(|(_, question)| question.asker == asker);
    let open: Vec<_> = open.map(|(number, _)| *number).collect();
    for question in open {
      self.withdraw(question);
    }
  }

  pub fn withdraw(&mut self, question: u64) {
    if self.questions.remove(&question).is_some() {
      self.append(What::Withdrawn { question }.into());
    }
  }

  pub fn answer(&mut self, question: u64, reply: Reply) -> Result<TellAgent, ChatError> {
    let asked = self.questions.get(&question).ok_or(ChatError::Answered)?;
    let decision = match (&asked.waiting, &reply) {
      (_, Reply::Dropped) => None,
      (Waiting::Approval(request, _), Reply::Decision(decision)) => {
        Some(request.decided(decision.clone()).ok_or(ChatError::WrongAnswer)?)
      }
      (Waiting::Choices(choices, _), Reply::Picked(picked)) if fits(picked, choices) => None,
      (Waiting::Plan(_), Reply::Plan(PlanReply::SendBack { different })) if different.trim().is_empty() => {
        return Err(ChatError::WrongAnswer);
      }
      (Waiting::Plan(_), Reply::Plan(_)) | (Waiting::InPage(_), Reply::InPage { .. }) => None,
      (Waiting::ToRun(_), Reply::ToRun(_)) => None,
      (Waiting::OfScript(asks, _), Reply::OfScript(answer)) if answers(asks, answer) => None,
      (Waiting::GoesOn(_), Reply::GoesOn(_)) | (Waiting::NewChat(..), Reply::NewChat(Some(_))) => None,
      _ => return Err(ChatError::WrongAnswer),
    };
    let waiting = self.questions.remove(&question).map(|asked| asked.waiting);
    self.hears_the_person();
    self.append(
      What::Answered {
        question,
        reply: reply.clone(),
      }
      .into(),
    );
    // If it was withdrawn at this moment, nobody hears it. Without an answer the sender is dropped, which means no.
    Ok(match (waiting, decision, reply) {
      (Some(Waiting::Approval(_, answer)), Some(decision), _) => Box::new(|| drop(answer.send(decision))),
      (Some(Waiting::Choices(_, answer)), _, Reply::Picked(picked)) => Box::new(|| drop(answer.send(picked))),
      (Some(Waiting::Plan(answer)), _, Reply::Plan(reply)) => Box::new(|| drop(answer.send(reply))),
      (Some(Waiting::InPage(answer)), _, Reply::InPage { done }) => Box::new(move || _ = answer.send(done)),
      (Some(Waiting::ToRun(answer)), _, Reply::ToRun(allows)) => Box::new(move || _ = answer.send(allows)),
      (Some(Waiting::OfScript(_, answer)), _, Reply::OfScript(said)) => Box::new(|| drop(answer.send(said))),
      (Some(Waiting::GoesOn(answer)), _, Reply::GoesOn(yes)) => Box::new(move || _ = answer.send(yes)),
      (Some(Waiting::NewChat(_, answer)), _, Reply::NewChat(Some(chat))) => Box::new(move || _ = answer.send(chat)),
      _ => Box::new(|| {}),
    })
  }

  pub fn suggested(&self, question: u64) -> Option<&SuggestedChat> {
    match &self.questions.get(&question)?.waiting {
      Waiting::NewChat(suggested, _) => Some(suggested),
      _ => None,
    }
  }

  pub fn save_mode(&mut self, mode: Option<Mode>) {
    self.unsaved_mode = mode;
  }

  pub fn has_just_heard_the_person(&self) -> bool {
    let newest = self.unsaved.last().map(|new| &*new.entry);
    newest.is_some_and(|entry| entry.planned_by.is_none() && matches!(entry.what, What::Said(_)))
  }

  pub fn end(&mut self, ended: Ended) {
    let turn = self.turn.take();
    let was_stopped = turn.as_ref().is_some_and(|turn| turn.stop.is_cancelled());
    let goes_on = ended == Ended::Done && !was_stopped;
    let by = turn.as_ref().map(|turn| turn.by.clone());
    let ended = match turn.and_then(|turn| turn.trouble) {
      Some(trouble) if ended == Ended::Stopped => Ended::Failed(Failure {
        kind: FailureKind::Other,
        told: told!("chat.stopped_unsaved", why = trouble),
      }),
      _ => ended,
    };
    let gone: BTreeSet<_> = self.questions.values().map(|question| question.asker).collect();
    for asker in gone
      .into_iter()
      .filter(|asker| !self.is_at_work(*asker))
      .collect::<Vec<_>>()
    {
      self.withdraw_all_of(asker);
    }
    self.goal_hears_of_end(by.as_ref(), &ended);
    self.outcome = Some((&ended).into());
    self.ended = self.append(What::Ended(ended).into());
    if let Some(by) = by {
      self.ends_without_an_answer(&by.agent);
      if goes_on {
        self.suggestion_hears_of_reply(by);
      }
    }
    self.goes_on_after(goes_on, was_stopped);
  }

  /// What the last turn has come to stays as it is.
  pub fn end_compacting(&mut self, compacted: Compacted, alone: bool) -> u64 {
    let turn = self.turn.take();
    let was_stopped = turn.as_ref().is_some_and(|turn| turn.stop.is_cancelled());
    let is_done = matches!(compacted, Compacted::Memory(_));
    // What waits was not written for a memory that nobody had asked for.
    let goes_on = (is_done || alone) && !was_stopped;
    let compacted = match turn.and_then(|turn| turn.trouble) {
      Some(trouble) if compacted == Compacted::Stopped => Compacted::Failed(Failure {
        kind: FailureKind::Other,
        told: told!("chat.stopped_unsaved", why = trouble),
      }),
      _ => compacted,
    };
    if is_done {
      self.goal_is_summed_up();
    }
    self.ended = self.append(What::Compacted(compacted).into());
    self.goes_on_after(goes_on, was_stopped);
    self.ended
  }

  fn goes_on_after(&mut self, goes_on: bool, was_stopped: bool) {
    self.nobody_has();
    if !goes_on {
      self.hold_back();
    }
    match was_stopped {
      true => self.is_stopped(),
      false => self.follow(),
    }
    self.let_go_on_alone();
  }
}

pub(crate) fn since_1970() -> u64 {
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
    let chat = Shared::new(1, Arc::new(List::of_a_test(store)), 0, Found::default());
    let said = || What::Said("Hello.".into());
    let append = || chat.change(|state| state.append(said().into()));
    append();
    chat.save().await;
    assert!(chat.state().trouble.is_some());
    assert!(chat.state().works());
    let stays = chat.state().stay_until - Instant::now();
    assert!(stays > LONGEST_STAY - Duration::from_secs(60), "{stays:?}");

    chat.change(|state| state.stay_until = Instant::now());
    assert!(chat.state().works());
    chat.save().await;
    assert!(!chat.state().works());
    append();
    chat.save().await;
    assert!(chat.state().works());
  }
}
