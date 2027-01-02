use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime};
use rusqlite::Transaction;
use simpleharness_link::approval::{FileChange, Mode};
use simpleharness_link::changes::{Edited, Returning};
use simpleharness_link::chat::{Begun, ChatId, Listed, MOST_PICTURES, Message, Outcome, Reply, What};
use simpleharness_link::later::{Planned, Times, When};
use simpleharness_link::mail::SuggestedChat;
use simpleharness_link::messages::{Refusal, Until};
use simpleharness_link::question::Who;
use simpleharness_link::server::Switches;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::tools::OfProgram;
use simpleharness_link::turn::Helped;
use tokio::sync::{mpsc, oneshot, watch as latest};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::agent::Agent;
use crate::clock::{Clock, SystemClock};
use crate::commands::Commands;
use crate::question::Questions;
use crate::secrets::Covers;
use crate::store::{Store, StoreError};
use crate::times::Wrong;
use crate::tools::change::Changes;
use crate::tools::steered::Steered;
use crate::tools::{Image, Toolbox};
use crate::worktrees::table::{self, Row};
use changes::notes::{self, SETTLING};
use database::Found;
use keeper::{Begin, GoBack, Keeper, Order};
use list::{List, to_its_end};
pub use shared::AskedOnTheScreen;
pub(crate) use shared::asks_on_the_screen;
pub(crate) use shared::since_1970;
use shared::{New, Running, Shared, State, WithFiles};

mod alone;
mod back;
mod between;
mod changes;
mod compacting;
mod copy;
mod database;
mod fill;
mod goal;
mod helpers;
mod history;
mod keeper;
mod kind;
mod later;
mod list;
mod look_back;
mod masks;
mod memory;
mod pieces;
mod plan_first;
mod scripts;
mod servers;
mod shared;
mod suggestion;
mod turns;
mod waiting;
mod watch;
mod woken;

pub use alone::Reason;
pub use back::Forgotten;
pub(crate) use back::{forget, session};
pub(crate) use between::TABLES as BETWEEN;
pub use between::{Between, Gate, MOST_WITHOUT_A_WORD, ToHold};
pub(crate) use changes::WithMark;
pub use changes::returning::Reach;
pub use copy::BegunFrom;
pub(crate) use database::beginning;
pub(crate) use database::{TABLES, WRITTEN};
pub(crate) use fill::TABLES as WINDOWS;
pub use goal::Due;
pub(crate) use goal::TABLES as GOALS;
pub(crate) use goal::why_of;
pub(crate) use helpers::{Again, LABELS, MailOfHelpers, PastOfHelper};
pub(crate) use history::Unfinished;
pub(crate) use later::TABLES as LATER;
pub use later::{MOST as MOST_PLANNED, Plans, TakenBack, ToPlan, Upcoming, stopped};
pub use list::{Happened, ListNews, ListWatch, Listener};
pub(crate) use look_back::{LookBack, Said as SaidBefore, Search as SearchBack, Words};
pub(crate) use memory::cover_or_why;
pub use memory::{Around, Cover};
pub(crate) use scripts::Author;
pub use scripts::{NotAnswered, Sent, TurnReply};
pub(crate) use servers::{Moved, TABLES as SERVERS};
pub(crate) use suggestion::TABLES as SUGGESTIONS;
pub use suggestion::{Spent, SuggestionDue};
pub(crate) use turns::TABLES as TURNS;
pub(crate) use waiting::{ENTERED, TABLES as WAITING, size};
pub use watch::Watch;
pub(crate) use woken::TABLES as UNTOLD;
pub(crate) use woken::asking::Answered;
pub(crate) use woken::chats::{LastOf, Taken};
pub(crate) use woken::main_agent;

/// Longer than the lines of a change may be counted, for the chat hears of no helper meanwhile. Shorter than the runner
/// is given to close, or it would be cut off here.
const LATE_HELPER: Duration = Duration::from_secs(7);

#[derive(Debug, thiserror::Error)]
pub enum ChatError {
  #[error("{}", self.told())]
  Gone,
  #[error("{}", self.told())]
  Working,
  #[error("{}", self.told())]
  NothingToTry,
  #[error("{}", self.told())]
  NothingSaid,
  #[error("{}", self.told())]
  Answered,
  #[error("{}", self.told())]
  WrongAnswer,
  #[error("{}", self.told())]
  MessageGone,
  #[error("{}", self.told())]
  SaidMeanwhile,
  #[error("{}", self.told())]
  ReplyGone,
  #[error("{}", self.told())]
  ReplyGoesOn,
  #[error("{}", self.told())]
  TooManyWait,
  #[error("{}", self.told())]
  TooManyPictures,
  #[error("{}", self.told())]
  TooManyPlanned,
  #[error("{}", self.told())]
  TooManyRuns,
  #[error("{}", self.told())]
  Runs,
  #[error("{}", self.told())]
  NotPlanned,
  #[error("{}", self.told())]
  PlanHeld,
  #[error("{}", self.told())]
  Later(Wrong),
  #[error("{}", self.told())]
  NoGoal,
  #[error("{}", self.told())]
  Alone,
  #[error("{}", self.told())]
  NothingToCompact,
  #[error("{}", self.told())]
  CompactedAlready(String),
  #[error("{0}")]
  CannotBeUsed(Told),
  #[error("{}", self.told())]
  NotSaved(Told),
  #[error(transparent)]
  Store(#[from] StoreError),
}

impl ChatError {
  pub fn told(&self) -> Told {
    match self {
      Self::Gone => told!("chat.gone"),
      Self::Working => told!("chat.working"),
      Self::NothingToTry => told!("chat.nothing_to_try"),
      Self::NothingSaid => told!("chat.nothing_said"),
      Self::Answered => told!("chat.answered"),
      Self::WrongAnswer => told!("chat.wrong_answer"),
      Self::MessageGone => told!("chat.message_gone"),
      Self::SaidMeanwhile => told!("chat.said_meanwhile"),
      Self::ReplyGone => told!("chat.reply_gone"),
      Self::ReplyGoesOn => told!("chat.reply_goes_on"),
      Self::TooManyWait => told!("chat.too_many_wait", count = waiting::MOST),
      Self::TooManyPictures => told!("chat.too_many_pictures", count = MOST_PICTURES),
      Self::TooManyPlanned => told!("later.too_many", count = later::MOST),
      Self::TooManyRuns => told!("chat.too_many_runs", count = scripts::MOST),
      Self::Runs => told!("chat.runs"),
      Self::NotPlanned => told!("later.gone"),
      Self::PlanHeld => told!("later.held"),
      Self::Later(wrong) => wrong.told(),
      Self::NoGoal => told!("goal.none"),
      Self::Alone => told!("chat.alone", count = alone::MOST),
      Self::NothingToCompact => told!("compact.nothing"),
      Self::CompactedAlready(agent) => told!("compact.already", agent),
      Self::CannotBeUsed(why) => why.clone(),
      Self::NotSaved(why) => told!("chat.not_saved", why),
      Self::Store(error) => error.told(),
    }
  }
}

#[derive(Clone)]
pub struct Answerer {
  pub agent: Arc<dyn Agent>,
  pub name: String,
  /// Its id, for the person can give the account another name.
  pub account: String,
  pub model: Option<String>,
  pub effort: Option<String>,
  pub instructions: String,
  pub workspace: PathBuf,
  pub tools: Arc<dyn Toolbox>,
  pub commands: Arc<dyn Commands>,
  pub around: Arc<dyn Around>,
}

impl Answerer {
  pub(crate) fn begun(&self) -> Begun {
    Begun {
      agent: self.name.clone(),
      account: self.account.clone(),
      model: self.model.clone(),
      effort: self.effort.clone(),
    }
  }
}

pub fn title(message: &Message) -> String {
  database::title(&message.text, message.command.as_ref())
}

/// There may be only one for a database: opening it ends every turn that is open there.
pub struct Chats {
  store: Arc<Store>,
  list: Arc<List>,
  base: u64,
  /// A deleted one stays, so that nobody opens it again.
  open: Mutex<HashMap<ChatId, Arc<Chat>>>,
}

impl Chats {
  /// Also ends what the last runner has left open, which can take a few seconds.
  pub async fn open(store: Arc<Store>) -> Result<Self, ChatError> {
    Self::open_with(store, Arc::new(SystemClock::default())).await
  }

  /// The times of the entries come from the system all the same.
  pub async fn open_with(store: Arc<Store>, clock: Arc<dyn Clock>) -> Result<Self, ChatError> {
    let settled = notes::settle(&store, &SETTLING).await?;
    let now = since_1970();
    let base = store.write(move |change| database::start(change, now, settled)).await?;
    let between = Arc::new(Between::open(store.clone()).await?);
    let list = List::new(store.clone(), clock, between);
    list.timetable.is(store.read(later::timetable).await?);
    Ok(Self {
      list: Arc::new(list),
      store,
      base,
      open: Mutex::default(),
    })
  }

  /// Each hears of what happens after this.
  pub fn tell(&self, listener: Listener) {
    self.list.tell(listener);
  }

  pub async fn begin(&self, project: &str, mode: Mode) -> Result<Arc<Chat>, ChatError> {
    self.begin_in(project, mode, None, Switches::new()).await
  }

  pub async fn begin_in(
    &self,
    project: &str,
    mode: Mode,
    worktree: Option<Row>,
    servers: Switches,
  ) -> Result<Arc<Chat>, ChatError> {
    let (project, now) = (project.to_owned(), since_1970());
    let found = Found {
      project: project.clone(),
      ..Found::default()
    };
    let begin = move |change: &Transaction| {
      let worktree = worktree.map(|worktree| table::add(change, &worktree)).transpose()?;
      let chat = database::begin(change, &project, mode, worktree, now)?;
      servers::put(change, chat, &servers)
    };
    let id = self.list.write(begin).await?;
    Ok(self.enter(id, || Shared::new(id, self.list.clone(), 0, found)))
  }

  pub async fn begin_from(&self, id: ChatId, until: Until) -> Result<BegunFrom, ChatError> {
    let (chat, list) = (self.chat(id).await?, self.list.clone());
    let begin = async move {
      chat.shared.saved_for_copy(until).await?;
      let now = since_1970();
      let begin = move |change: &Transaction| copy::begin_from(change, id, until, now);
      let begun = list.store.write(begin).await??;
      list.mark(begun.chat.id);
      Ok(begun)
    };
    to_its_end(begin).await
  }

  pub async fn list(&self, project: &str) -> Result<Vec<Listed>, ChatError> {
    self.list.read(Some(project.to_owned())).await
  }

  pub async fn all(&self) -> Result<Vec<Listed>, ChatError> {
    self.list.read(None).await
  }

  pub async fn watch(&self) -> Result<(Vec<Listed>, ListWatch), ChatError> {
    self.list.watch().await
  }

  pub(crate) fn refresh_open_changes(&self, ids: &[ChatId]) {
    let open = self.chats();
    for chat in ids.iter().filter_map(|id| open.get(id)) {
      chat.refresh_changes();
    }
  }

  pub async fn chat(&self, id: ChatId) -> Result<Arc<Chat>, ChatError> {
    let open = self.chats().get(&id).cloned();
    let chat = match open {
      Some(chat) => chat,
      None => {
        let found = self.store.read(move |look| database::find(look, id)).await?;
        let found = found.ok_or(ChatError::Gone)?;
        let base = self.base.max(found.ends.last);
        // Somebody else may have opened it, or even deleted it, in the meantime. Then we get that one.
        self.enter(id, || Shared::new(id, self.list.clone(), base, found))
      }
    };
    let gone = chat.shared.state().gone;
    if gone { Err(ChatError::Gone) } else { Ok(chat) }
  }

  pub async fn rename(&self, id: ChatId, title: &str) -> Result<(), ChatError> {
    let title = title.to_owned();
    let rename = self.list.write(move |change| database::rename(change, id, &title));
    rename.await.map(drop)
  }

  pub async fn put_away(&self, id: ChatId, away: bool) -> Result<(), ChatError> {
    let put_away = self.list.write(move |change| database::put_away(change, id, away));
    put_away.await.map(drop)
  }

  pub fn mark(&self, id: ChatId) {
    self.list.mark(id);
  }

  pub async fn listed(&self, id: ChatId) -> Result<Listed, ChatError> {
    self.list.listed(id).await
  }

  pub async fn mode(&self, id: ChatId) -> Result<Mode, ChatError> {
    let found = self.store.read(move |look| database::listed(look, id)).await?;
    found.map(|listed| listed.mode).ok_or(ChatError::Gone)
  }

  /// Only saves it. Whoever runs the tools of this chat has to be told too.
  pub async fn set_mode(&self, id: ChatId, mode: Mode) -> Result<(), ChatError> {
    let set = self.list.write(move |change| database::set_mode(change, id, mode));
    set.await.map(drop)
  }

  pub async fn delete(&self, id: ChatId) -> Result<(), ChatError> {
    let (chat, list) = (self.chat(id).await?, self.list.clone());
    let delete = async move {
      chat.stop().await;
      list.write(move |change| database::delete(change, id)).await?;
      chat.shared.close();
      list.between.is_gone(id);
      list.tells(id, Happened::Deleted);
      Ok(())
    };
    to_its_end(delete).await
  }

  pub fn between(&self) -> &Arc<Between> {
    &self.list.between
  }

  pub fn timetable(&self) -> latest::Receiver<BTreeMap<ChatId, Upcoming>> {
    self.list.timetable.follow()
  }

  pub fn break_off_goals(&self) {
    let chats: Vec<_> = self.chats().values().cloned().collect();
    chats.iter().for_each(|chat| chat.goal_is_broken_off());
  }

  pub async fn forget_suggestions(&self) -> Result<(), ChatError> {
    let chats: Vec<_> = self.chats().values().cloned().collect();
    chats.iter().for_each(|chat| chat.forgets_suggestion());
    Ok(self.store.write(suggestion::forget_words).await?)
  }

  /// Each chat is locked meanwhile, so a listener that is there already hears of every answer after this.
  pub fn asked_on_the_screen(&self, hear: impl Fn(ChatId, AskedOnTheScreen)) {
    for (id, chat) in &*self.chats() {
      chat
        .shared
        .state()
        .asked_on_the_screen()
        .for_each(|asked| hear(*id, asked));
    }
  }

  pub fn working(&self) -> Vec<Arc<Chat>> {
    let chats = self.chats();
    let working = chats.values().filter(|chat| chat.shared.state().works());
    working.cloned().collect()
  }

  pub fn window_is_gone(&self, window: u64) {
    let all: Vec<_> = self.chats().values().cloned().collect();
    all.iter().for_each(|chat| chat.shared.let_go_all_of(window));
  }

  fn enter(&self, id: ChatId, make: impl FnOnce() -> Shared) -> Arc<Chat> {
    let mut chats = self.chats();
    chats.entry(id).or_insert_with(|| Arc::new(Chat::new(make()))).clone()
  }

  fn chats(&self) -> MutexGuard<'_, HashMap<ChatId, Arc<Chat>>> {
    self.open.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

#[derive(Clone)]
pub struct Programs(Weak<Shared>);

impl Programs {
  pub fn tell(&self, of: OfProgram) {
    if let Some(shared) = self.0.upgrade() {
      shared.append_program(of);
    }
  }
}

/// Dropping the last handle is like a crash: the agent is stopped, and its turn gets its end only at the next start.
pub struct Chat {
  shared: Arc<Shared>,
  orders: mpsc::UnboundedSender<Order>,
  questions: Questions,
  changes: Changes,
  helped: mpsc::Sender<Helped>,
  _tasks: [AbortOnDropHandle<()>; 2],
}

impl Chat {
  fn new(shared: Shared) -> Self {
    let shared = Arc::new(shared);
    let (orders, given) = mpsc::unbounded_channel();
    let (questions, asked) = Questions::new();
    let (changes, made) = Changes::new();
    let (helped, news) = mpsc::channel(64);
    let keeper = Keeper::new(shared.clone(), given, news, asked, made, changes.refresh.clone());
    let saver = shared.clone();
    let tasks = [
      tokio::spawn(keeper.run()),
      tokio::spawn(async move { saver.keep_saving().await }),
    ];
    Self {
      shared,
      orders,
      questions,
      changes,
      helped,
      _tasks: tasks.map(AbortOnDropHandle::new),
    }
  }

  pub fn id(&self) -> ChatId {
    self.shared.chat
  }

  pub fn newest(&self) -> u64 {
    self.shared.state().newest
  }

  pub fn is_answering(&self) -> bool {
    self.shared.state().is_answering()
  }

  pub(crate) fn turn(&self) -> Option<u64> {
    self.shared.state().turn.as_ref().map(|turn| turn.begun)
  }

  /// Does not keep the chat.
  pub fn steered(&self) -> Steered {
    self.shared.steered()
  }

  pub fn works(&self) -> bool {
    self.shared.state().works()
  }

  pub fn has_helpers_at_work(&self) -> bool {
    self.shared.state().has_helpers()
  }

  pub fn is_asking(&self, helper: u32) -> bool {
    self.shared.state().is_asking(helper)
  }

  pub fn hears_the_person(&self) {
    self.shared.change(State::hears_the_person);
  }

  /// `None` for a helper of a turn that was stopped, which can ask later.
  pub fn turn_of(&self, who: &Who) -> Option<u64> {
    self.shared.state().turn_of(who.helper)
  }

  /// What is asked while no turn runs is dropped, which means no.
  pub fn questions(&self) -> Questions {
    self.questions.clone()
  }

  pub fn changes(&self) -> Changes {
    self.changes.clone()
  }

  pub(crate) fn hides(&self, covers: Arc<Covers>) {
    self.shared.hides(covers);
  }

  /// Once all is saved.
  pub(crate) async fn names_with_mark(&self) -> Result<WithMark, ChatError> {
    self.shared.names_with_mark().await
  }

  pub fn refresh_changes(&self) {
    self.changes.refresh.notify_one();
  }

  pub fn programs(&self) -> Programs {
    Programs(Arc::downgrade(&self.shared))
  }

  pub fn changed_files(&self) -> latest::Receiver<Arc<Vec<Edited>>> {
    self.shared.edited()
  }

  /// `None` if the file is as it was.
  pub async fn file_change(&self, path: &str) -> Result<Option<FileChange>, ChatError> {
    self.shared.file_change(path).await
  }

  pub fn helped(&self) -> mpsc::Sender<Helped> {
    self.helped.clone()
  }

  pub async fn past_helpers<P>(&self, hear: fn(&mut P, &Helped)) -> Result<P, ChatError>
  where
    P: Default + Send + 'static,
  {
    self.shared.past_helpers(hear).await
  }

  /// Comes back when the message is saved, and the turn goes on by itself. If only saving it fails, that is no error
  /// here: the turn then fails, and can be tried again.
  pub async fn say(&self, message: Message, by: Answerer) -> Result<(), ChatError> {
    self.say_at(message, by, None, None).await
  }

  /// `place` is of a message that somebody has taken out and sends with this one.
  pub async fn say_at(
    &self,
    message: Message,
    by: Answerer,
    thinking_since: Option<u64>,
    place: Option<u64>,
  ) -> Result<(), ChatError> {
    self
      .begin(Some(New::said(message, thinking_since)), place, by, Reason::Person)
      .await
      .map(drop)
  }

  pub async fn try_again(&self, by: Answerer) -> Result<(), ChatError> {
    self.begin(None, None, by, Reason::TryAgain).await.map(drop)
  }

  async fn begin(&self, said: Option<New>, place: Option<u64>, by: Answerer, reason: Reason) -> Result<u64, ChatError> {
    let begun = self.shared.change(|state| {
      state.can_begin()?;
      match (&said, state.outcome) {
        (Some(_), _) if state.alone.lets(reason) => {}
        (Some(_), _) => return Err(ChatError::Alone),
        (None, None) => return Err(ChatError::NothingSaid),
        (None, Some(Outcome::Done)) => return Err(ChatError::NothingToTry),
        (None, Some(_)) => {}
      }
      state.tell_first(&by.name);
      let thinking_since = said.and_then(|mut said| {
        let since = said.thinking_since.take();
        let entry = state.append(said);
        if let Some(place) = place {
          state.is_sent_as(place, entry);
        }
        since
      });
      Ok(self.begin_turn(state, by, reason, thinking_since))
    })?;
    // Whatever becomes of it now, the chat has it and shows it.
    let _ = self.shared.saved(begun).await;
    Ok(begun)
  }

  fn begin_turn(&self, state: &mut State, by: Answerer, reason: Reason, thinking_since: Option<u64>) -> u64 {
    let by_a_message_of_the_person = (reason != Reason::TryAgain).then(|| state.has_just_heard_the_person());
    state.begins(reason);
    let mut entry = New::from(What::Begun(by.begun()));
    entry.thinking_since = thinking_since;
    let begun = state.append(entry);
    let stop = CancellationToken::new();
    state.turn = Some(Running::new(begun, &by, by_a_message_of_the_person, stop.clone()));
    // The keeper is there as long as the chat is not gone.
    let begin = Begin {
      begun,
      by,
      reason,
      stop,
      since: begun,
    };
    let _ = self.orders.send(Order::Begin(begin.into()));
    begun
  }

  /// Comes back when the message is saved. `false` if nobody works in the chat: here it would wait for ever.
  pub async fn wait(&self, message: Message, by: Begun, place: Option<u64>) -> Result<bool, ChatError> {
    self.wait_for_turn(message, by, place, false).await
  }

  pub async fn wait_for_turn(
    &self,
    message: Message,
    by: Begun,
    place: Option<u64>,
    steer: bool,
  ) -> Result<bool, ChatError> {
    self.shared.hears_the_person_in_queue();
    self
      .shared
      .wait(message, by, place, None, steer)
      .await
      .map(|waits| waits.is_some())
  }

  /// Also if nobody works. Somebody has to send it then, as after [`Self::follows`].
  pub async fn wait_first(&self, message: Message, by: Begun, place: Option<u64>) -> Result<(), ChatError> {
    self.shared.hears_the_person_in_queue();
    self.shared.wait_first(message, by, place).await
  }

  /// `None` if it does not wait any more. While an agent is about to get it, this waits until that is sure. When `gone` is
  /// over, nobody is there to have it, and it stays where it waits.
  pub async fn take_out(
    &self,
    waiting: u64,
    gone: impl Future<Output = ()>,
  ) -> Result<Option<(Message, Begun)>, ChatError> {
    self.shared.take_out_of_queue(waiting, None, gone).await
  }

  /// As [`Self::take_out`], but nothing behind it goes until it is back, is sent, or [`Self::let_go`] says that it is neither.
  pub async fn take_into_box(
    &self,
    waiting: u64,
    window: u64,
    gone: impl Future<Output = ()>,
  ) -> Result<Option<(Message, Begun)>, ChatError> {
    self.shared.take_out_of_queue(waiting, Some(window), gone).await
  }

  /// `None` for whichever window has it.
  pub fn let_go(&self, waiting: u64, window: Option<u64>) {
    self.shared.let_go(waiting, window);
  }

  /// Then it has to wait at its place, also if nobody works.
  pub fn is_among_others(&self, waiting: u64) -> bool {
    self.shared.is_among_others(waiting)
  }

  pub fn has_entered(&self, waiting: u64) -> bool {
    self.shared.state().queue.has_entered(waiting, u64::MAX)
  }

  pub fn taken_out(&self, waiting: u64) -> Option<Begun> {
    self.shared.taken_out(waiting)
  }

  pub async fn put_back(&self, waiting: u64, message: Message, by: Begun) -> Result<(), ChatError> {
    self.shared.put_back(waiting, None, message, by).await
  }

  /// As [`Self::put_back`], but nothing happens if [`Self::went_back`] knows `once`.
  pub async fn put_back_once(
    &self,
    waiting: u64,
    once: Option<u64>,
    message: Message,
    by: Begun,
  ) -> Result<(), ChatError> {
    self.shared.put_back(waiting, once, message, by).await
  }

  /// What somebody was told who has put a message back with this `once`, for a connection that broke off can have kept it from them.
  pub async fn went_back(&self, once: Option<u64>) -> Option<Result<(), Refusal>> {
    self.shared.went_back(once).await
  }

  /// If the change is refused, it is back as it was, but only if this window has got it with [`Self::take_into_box`] and has not
  /// given it back.
  pub async fn put_back_changed(
    &self,
    waiting: u64,
    once: Option<u64>,
    window: u64,
    changed: Result<(Message, Begun), Refusal>,
  ) -> Result<Result<(), Refusal>, ChatError> {
    self.shared.put_back_changed(waiting, once, window, changed).await
  }

  /// `true` if nobody works in the chat, so that somebody has to begin its turn now, as after [`Self::follows`].
  pub fn send_now(&self, waiting: u64) -> Result<bool, ChatError> {
    self.shared.send_now(waiting)
  }

  pub fn has_first_to_send(&self) -> bool {
    self.shared.has_first_to_send()
  }

  /// As [`Self::send_now`], of the first one that has an arrow, and `None` if none has.
  pub fn send_first(&self) -> Result<Option<bool>, ChatError> {
    self.shared.send_first()
  }

  /// Waits until a turn is over behind which one that waits is to begin its own. `false` once the chat is gone.
  pub async fn follows(&self) -> bool {
    self.shared.follows().await
  }

  /// Only the first of those that go together. As long as their turn neither begins nor cannot, the chat counts as working.
  pub fn next_to_send(&self) -> Option<(u64, Begun, Message)> {
    self.shared.next_to_send()
  }

  /// Then it changes nothing about a plan that the person waits for.
  pub fn is_no_word_of_the_person(&self, waiting: u64) -> bool {
    let reason = self.shared.state().queue.reason(waiting);
    matches!(reason, Reason::Plan | Reason::AllowedPlan | Reason::Script)
  }

  pub fn hold_back(&self) {
    self.shared.change(|state| {
      state.hold_back();
      state.is_stopped();
    });
  }

  pub fn stands_still(&self) {
    self.shared.change(State::stands_still);
  }

  /// With all that go together with it. `false` if it is not the next one any more.
  pub async fn send(&self, waiting: u64, by: Answerer) -> Result<bool, ChatError> {
    let (reason, has_too_many_pictures) = {
      let queue = &self.shared.state().queue;
      (queue.reason(waiting), queue.has_too_many_pictures(waiting))
    };
    if has_too_many_pictures {
      return Err(ChatError::TooManyPictures);
    }
    let enters = |state: &mut State| state.enter_as_next(waiting);
    self.begin_by_itself(reason, by, enters).await
  }

  /// `false` if it is not the next one any more.
  pub fn cannot_go(&self, waiting: u64, why: Refusal) -> bool {
    self.shared.cannot_go(waiting, why)
  }

  pub fn cannot_begin(&self, why: Refusal) {
    if let Some((waiting, ..)) = self.next_to_send() {
      self.cannot_go(waiting, why);
    }
  }

  /// One of an agent counts as not allowed. What it plans with the yes of the person goes through [`Self::plans`].
  pub async fn plan(&self, to_plan: ToPlan, now: &ZonedDateTime) -> Result<Planned, ChatError> {
    self.shared.plan(to_plan, false, now).await
  }

  pub(crate) fn look_back(&self) -> LookBack {
    LookBack::of(&self.shared)
  }

  pub fn plans(&self) -> Plans {
    Plans::of(&self.shared)
  }

  /// Until [`Self::let_go_planned`] it does not go, and nobody else gets it. `None` if it is not there or another one holds it.
  pub async fn hold_planned(&self, planned: u64, holder: u64) -> Result<Option<(Message, Begun, Times)>, ChatError> {
    self.shared.hold_planned(planned, holder).await
  }

  pub fn let_go_planned(&self, planned: u64, holder: u64) {
    self.shared.let_go_planned(planned, holder);
  }

  pub async fn is_let_go(&self, planned: u64, holder: u64) {
    self.shared.is_let_go(planned, holder).await;
  }

  pub async fn change_planned(
    &self,
    planned: u64,
    holder: u64,
    message: Message,
    by: Begun,
    when: Option<&When>,
    now: &ZonedDateTime,
  ) -> Result<(), ChatError> {
    self
      .shared
      .change_planned(planned, holder, message, by, when, now)
      .await
  }

  /// `None` if it is not there or is held.
  pub async fn take_planned_out(&self, planned: u64) -> Result<Option<(Message, Begun, Times)>, ChatError> {
    self.shared.take_planned_out(planned).await
  }

  /// `true` if somebody has to begin a turn now, as after [`Self::follows`]. Without a `goes_since` nothing goes.
  pub async fn look_at_the_clock(&self, now: &ZonedDateTime, goes_since: Option<Timestamp>) -> Result<bool, ChatError> {
    self.shared.look_at_the_clock(now, goes_since).await
  }

  pub async fn files_of_going_back(&self, before: u64, reach: Option<Reach>) -> Result<Vec<Returning>, ChatError> {
    self.shared.files_of_going_back(before, reach).await
  }

  /// `forget` hears of it before anything else can begin.
  pub async fn go_back(
    &self,
    before: u64,
    files: HashSet<String>,
    reach: Option<Reach>,
    forget: impl FnOnce(&Forgotten) + Send + 'static,
  ) -> Result<(Message, Vec<Returning>), ChatError> {
    let with = WithFiles { files, reach };
    self.order_back(before, None, with, Box::new(forget)).await
  }

  /// Unlike with [`Self::say`] it is an error if the message cannot be saved, and the chat is as it was.
  pub async fn say_instead(
    &self,
    of: u64,
    message: Message,
    by: Answerer,
    reach: Option<Reach>,
    forget: impl FnOnce(&Forgotten) + Send + 'static,
  ) -> Result<(), ChatError> {
    self.say_instead_at(of, message, by, None, reach, forget).await
  }

  pub(crate) async fn say_instead_at(
    &self,
    of: u64,
    message: Message,
    by: Answerer,
    thinking_since: Option<u64>,
    reach: Option<Reach>,
    forget: impl FnOnce(&Forgotten) + Send + 'static,
  ) -> Result<(), ChatError> {
    let said = New::said(message, thinking_since);
    let with = WithFiles {
      files: HashSet::new(),
      reach,
    };
    let went_back = self.order_back(of, Some((said, by)), with, Box::new(forget)).await;
    went_back.map(drop)
  }

  async fn order_back(
    &self,
    before: u64,
    instead: Option<(New, Answerer)>,
    with: WithFiles,
    forget: Box<dyn FnOnce(&Forgotten) + Send>,
  ) -> Result<(Message, Vec<Returning>), ChatError> {
    let (done, answer) = oneshot::channel();
    let back = GoBack {
      before,
      instead,
      with,
      forget,
      done,
    };
    let _ = self.orders.send(Order::GoBack(Box::new(back)));
    // Without a keeper the chat is gone.
    answer.await.unwrap_or(Err(ChatError::Gone))
  }

  /// Comes back when the end of the turn is saved or cannot be, also of one that has ended just before.
  pub async fn stop(&self) {
    self.shared.stop().await;
  }

  /// Without one it does nothing. A message that is about to begin a turn still does.
  pub async fn stop_turn(&self) {
    let has_turn = self.shared.state().turn.is_some();
    if has_turn {
      self.stop().await;
    }
  }

  /// For when the turn is stopped and its helper has done its last: what that one said can still be on its way here.
  pub async fn all_saved(&self) {
    let heard = async {
      // Every place is free only once the keeper has taken out all of it.
      drop(self.helped.reserve_many(self.helped.max_capacity()).await);
      // It may still have the last of it in its hands, and that is an end.
      self.shared.helpers_ended().await;
    };
    if timeout(LATE_HELPER, heard).await.is_err() {
      tracing::warn!(chat = self.id(), "the end of a helper does not come");
      self.shared.end_helpers();
    }
    self.shared.all_saved().await;
  }

  pub fn answer(&self, question: u64, reply: Reply) -> Result<(), ChatError> {
    let tell_agent = self.shared.change(|state| state.answer(question, reply))?;
    tell_agent();
    Ok(())
  }

  pub fn answer_and_set(
    &self,
    question: u64,
    reply: Reply,
    before_the_agent_hears: impl FnOnce(),
  ) -> Result<(), ChatError> {
    let tell_agent = self.shared.change(|state| state.answer(question, reply))?;
    before_the_agent_hears();
    tell_agent();
    Ok(())
  }

  /// Saves both in one go. `set` runs after that, and before the agent hears the answer.
  pub async fn answer_and_set_mode(
    &self,
    question: u64,
    reply: Reply,
    mode: Mode,
    set: impl FnOnce(),
  ) -> Result<(), ChatError> {
    let (tell_agent, answered) = self.shared.change(|state| {
      let tell_agent = state.answer(question, reply)?;
      state.save_mode(Some(mode));
      Ok::<_, ChatError>((tell_agent, state.newest))
    })?;
    let saved = self.shared.saved(answered).await;
    if saved.is_err() {
      self.shared.change(|state| state.save_mode(None));
      return saved;
    }
    set();
    tell_agent();
    Ok(())
  }

  pub fn suggested(&self, question: u64) -> Option<SuggestedChat> {
    self.shared.state().suggested(question).cloned()
  }

  pub fn watch(&self, after: u64) -> Watch {
    Watch::new(self.shared.clone(), after)
  }

  pub fn came_in_this_run(&self, number: u64) -> bool {
    self.shared.state().has_begun_here(number)
  }

  pub async fn picture(&self, name: &str) -> Result<Option<Image>, ChatError> {
    self.shared.picture(name).await
  }
}
