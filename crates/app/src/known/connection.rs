use std::collections::BTreeMap;
use std::future::pending;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Messages, News, Refusal, Reply};
use simpleharness_link::pages::WhyNot;
use simpleharness_link::runner::{Runner, RunnerError};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::turn::FailureKind;
use simpleharness_link::update::{Stands, Update};
use simpleharness_link::window::{Heard, Link};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::signals::set;
use tokio::sync::{Notify, watch};
use tokio::task::unconstrained;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::known::chats::{OfList, OfLook};
use crate::known::remembered::{Kept, Saver};
use crate::known::{
  Connection, Inner, KeptWith, Known, accounts, chats, coming_back, for_all, lock, notices, remembered, terminals,
};
use crate::other_version;
use crate::web::agent::{InPage, Wanted};

const PATIENCE: Duration = Duration::from_secs(1);
const LOOKS_AGAIN: Duration = Duration::from_secs(3);
const AFTER_BREAKS: Duration = Duration::from_secs(60);
/// Longer than the runner needs to end.
const GIVES_WAY: Duration = Duration::from_secs(20);
const TOO_OFTEN: usize = 3;
const WITHIN: u64 = 10_000;
/// A runner that never pauses must not keep the window from showing what it has said so far.
const MOST_AT_ONCE: usize = 50_000;

#[derive(Default)]
pub struct Line {
  here: Mutex<Option<Here>>,
  last_there: watch::Sender<u64>,
  times_not_reached: watch::Sender<u64>,
  stops: AtomicU64,
  lost_at: AtomicU64,
  is_updated: AtomicBool,
  is_one_of_several: AtomicBool,
  again: Arc<Notify>,
  over: CancellationToken,
  carrying: Mutex<Option<AbortOnDropHandle<()>>>,
  comparing: Mutex<Option<AbortOnDropHandle<()>>>,
  pub saver: Saver,
}

struct Here {
  number: u64,
  link: Link<Messages>,
  knows_the_chats: bool,
}

impl Drop for Line {
  fn drop(&mut self) {
    self.over.cancel();
  }
}

pub enum No {
  Refused(Refusal),
  /// The runner is there, but nobody knows whether it has done it.
  Unclear(Refusal),
  /// Nobody knows it here either, and the next runner is another one.
  Lost(Refusal),
}

impl No {
  pub fn refusal(self) -> Refusal {
    match self {
      Self::Refused(refusal) | Self::Unclear(refusal) | Self::Lost(refusal) => refusal,
    }
  }
}

pub fn begin(known: &Known, runner: Arc<dyn Runner>) {
  lock(&known.0.rules).extend(chats::rules(known));
  let carrying = known.0.runtime.spawn(carry(Arc::downgrade(&known.0), runner));
  *lock(&known.0.line.carrying) = Some(AbortOnDropHandle::new(carrying));
}

pub fn try_again(known: &Known) {
  known.0.line.again.notify_one();
}

pub async fn ask(known: &Known, ask: Ask) -> Result<Reply, Refusal> {
  asking(known, ask).await.map_err(No::refusal)
}

/// It is on its way when this returns, so what is asked after it begins after it. What waits for the answer holds nothing of
/// the window, and ends with it.
pub fn asking(known: &Known, mut ask: Ask) -> impl Future<Output = Result<Reply, No>> + Send + use<> {
  is_written_here(known, &mut ask);
  let line = &known.0.line;
  let link = lock(&line.here).as_ref().map(|here| here.link.clone());
  let over = line.over.clone();
  let mut asking = Box::pin(async move {
    let Some(link) = link else {
      return Err(No::Lost(not_there()));
    };
    let answer = tokio::select! {
      answer = link.ask(ask) => answer,
      () = over.cancelled() => return Err(No::Lost(not_there())),
    };
    match answer {
      Ok(answer) => answer.map_err(No::Refused),
      Err(error) => {
        let refusal = refusal(why(&error));
        Err(match error {
          RunnerError::NotSent { .. } => No::Refused(refusal),
          RunnerError::Unanswered { .. } => No::Unclear(refusal),
          _ => No::Lost(refusal),
        })
      }
    }
  });
  let at_once = asking.as_mut().now_or_never();
  async move {
    match at_once {
      Some(answer) => answer,
      None => asking.await,
    }
  }
}

/// `None` if it may have gone to the runner of another connection than that in which the caller has heard something.
pub fn asking_in(
  known: &Known,
  connection: u64,
  ask: Ask,
) -> Option<impl Future<Output = Result<Reply, No>> + Send + use<>> {
  let asked = asking(known, ask);
  (number(known) == Some(connection)).then_some(asked)
}

/// If the runner goes meanwhile the next one is asked, so it must do no harm twice. `done` is not called if one refuses it.
/// What is written for another computer shows there from where it came.
fn is_written_here(known: &Known, ask: &mut Ask) {
  if let Ask::Say { message, .. }
  | Ask::Steer { message, .. }
  | Ask::SayInstead { message, .. }
  | Ask::Plan { message, .. } = ask
    && message.device.is_none()
  {
    message.device = known.name_here().map(|name| name.to_string());
  }
}

pub fn surely(known: &Known, ask: Ask, done: impl FnOnce(&Known) + Send + 'static) {
  let when_lost = || {};
  until_answered(known, ask, when_lost, |known, answer| {
    if answer.is_ok() {
      done(known);
    }
  });
}

pub fn until_answered(
  known: &Known,
  ask: Ask,
  when_lost: impl FnOnce() + Send + 'static,
  done: impl FnOnce(&Known, Result<Reply, No>) + Send + 'static,
) {
  let window = Arc::downgrade(&known.0);
  let (another, asked) = (another(known), asking(known, ask.clone()));
  known.spawn(async move {
    let answer = asked.await;
    let Some(known) = window.upgrade().map(Known) else {
      return;
    };
    match answer {
      Err(No::Lost(_)) => {
        when_lost();
        // A closing window does not wait for this: there may never be another runner.
        known.0.runtime.spawn(ask_another(window, another, ask, done));
      }
      answer => done(&known, answer),
    }
  });
}

/// `false` if it is not wanted any more by the end, and then all goes on.
pub async fn stop_all(known: &Known, is_wanted: impl Fn() -> bool + Sync) -> Result<bool, Refusal> {
  let stops = &known.0.line.stops;
  let own = stops.fetch_add(1, Ordering::Relaxed) + 1;
  let stops_all = || async {
    asking(known, Ask::StopAll).await?;
    match is_wanted() {
      true => terminals::end_all(known).await,
      false => Ok(()),
    }
  };
  let Some(stopped) = also_in_the_next_runner(known, &is_wanted, stops_all).await else {
    return Ok(false);
  };
  let is_wanted = is_wanted();
  // Whoever has pressed once more meanwhile decides for both.
  let is_the_last = stops.load(Ordering::Relaxed) == own;
  if is_the_last && (stopped.is_err() || !is_wanted) {
    let _ = ask(known, Ask::KeepWorking).await;
  }
  stopped.map(|()| is_wanted)
}

/// Without a runner nothing goes on, so there is nothing to ask. `None` if it is not wanted any more before one could be asked.
pub(super) async fn also_in_the_next_runner<F: Future<Output = Result<(), No>> + Send>(
  known: &Known,
  is_wanted: impl Fn() -> bool,
  asks: impl Fn() -> F,
) -> Option<Result<(), Refusal>> {
  loop {
    let mut not_reached = known.0.line.times_not_reached.subscribe();
    let another = another(known);
    let is_gone = |connection: &Connection| matches!(connection, Connection::Gone { .. });
    match asks().await {
      Ok(()) => return Some(Ok(())),
      Err(No::Lost(_)) if known.connection().with_untracked(is_gone) => return Some(Ok(())),
      Err(No::Lost(_)) => tokio::select! {
        () = another => {}
        _ = not_reached.changed() => return Some(Ok(())),
      },
      Err(no) => return Some(Err(no.refusal())),
    }
    if !is_wanted() {
      return None;
    }
  }
}

async fn ask_another(
  window: Weak<Inner>,
  mut another: BoxFuture<'static, ()>,
  ask: Ask,
  done: impl FnOnce(&Known, Result<Reply, No>) + Send,
) {
  let answer = loop {
    another.await;
    let Some(known) = window.upgrade().map(Known) else {
      return;
    };
    another = self::another(&known);
    let asked = asking(&known, ask.clone());
    drop(known);
    let answer = asked.await;
    if !matches!(answer, Err(No::Lost(_))) {
      break answer;
    }
  };
  if let Some(known) = window.upgrade().map(Known) {
    done(&known, answer);
  }
}

/// Ends when the next runner has told which chats there are, or with the window.
pub fn another(known: &Known) -> BoxFuture<'static, ()> {
  let mut there = known.0.line.last_there.subscribe();
  let before = *there.borrow();
  Box::pin(async move {
    let _ = there.wait_for(|there| *there > before).await;
  })
}

/// `None` until the runner has told which chats there are.
pub fn number(known: &Known) -> Option<u64> {
  let here = lock(&known.0.line.here);
  here
    .as_ref()
    .filter(|here| here.knows_the_chats)
    .map(|here| here.number)
}

pub fn lost_at(known: &Known) -> Option<u64> {
  known.is_away().then(|| known.0.line.lost_at.load(Ordering::Relaxed))
}

/// Until when it is known what goes on there. This computer's own runner takes along what it did.
pub fn last_seen(known: &Known) -> Option<u64> {
  let at = lost_at(known).filter(|at| *at > 0);
  at.filter(|_| known.elsewhere().is_some())
}

pub fn not_there() -> Refusal {
  refusal(told!("runner.not_there"))
}

pub fn refusal(told: Told) -> Refusal {
  Refusal {
    kind: FailureKind::Other,
    told,
  }
}

fn why(error: &RunnerError) -> Told {
  match error {
    RunnerError::NotStarted { why, .. } => told!("runner.cannot_start", why),
    RunnerError::NoData { why } => why.clone(),
    RunnerError::Lost { .. } => told!("runner.has_stopped"),
    RunnerError::OtherVersion { version, .. } => told!("runner.waits_for_older", version),
    other => other.told().whole(),
  }
}

fn why_elsewhere(error: &RunnerError) -> Told {
  match error {
    RunnerError::OtherVersion { name, version } => other_version::older(name, version),
    RunnerError::NewerVersion { name, version } => other_version::newer(name, version),
    RunnerError::NotStarted { why, .. } => why.clone(),
    other => why(other),
  }
}

/// The task ends with its window. Whoever finds none any more only waits for that.
async fn window(known: &Weak<Inner>) -> Known {
  match known.upgrade() {
    Some(inner) => Known(inner),
    None => pending().await,
  }
}

#[derive(Default)]
struct Runs {
  last: u64,
  ends: Vec<u64>,
}

impl Runs {
  fn end(&mut self, now: u64) {
    self.ends.push(now);
    let many = self.ends.len();
    self.ends.drain(..many.saturating_sub(TOO_OFTEN));
  }

  fn are_too_many(&self) -> bool {
    let (Some(first), Some(last)) = (self.ends.first(), self.ends.last()) else {
      return false;
    };
    self.ends.len() == TOO_OFTEN && last - first <= WITHIN
  }

  /// One more end at once is then again one too many.
  fn allow_one(&mut self, now: u64) {
    self.ends = vec![now; TOO_OFTEN - 1];
  }
}

struct NotReached {
  why: Told,
  looks_again: Option<Duration>,
}

impl From<Told> for NotReached {
  fn from(why: Told) -> Self {
    Self { why, looks_again: None }
  }
}

async fn carry(known: Weak<Inner>, runner: Arc<dyn Runner>) {
  let (clock, again, beside) = {
    let known = window(&known).await;
    let Known(inner) = &known;
    (
      inner.clock.clone(),
      inner.line.again.clone(),
      remembered::read_beside(&known),
    )
  };
  if let Some(reading) = beside {
    let mut reading = Box::pin(reading);
    tokio::select! {
      kept = &mut reading => remembered::is_read_beside(&window(&known).await, kept),
      () = clock.after(remembered::PATIENCE) => remembered::is_read_late(&window(&known).await, reading),
    }
  }
  let mut runs = Runs::default();
  let mut by_itself = false;
  loop {
    let shows = async |connection| set(&window(&known).await.0.connection, connection);
    let reached = {
      let reaching = reach(&known, &*runner, &clock, &mut runs);
      let shown = async {
        // Nobody has asked for this look, so what is shown stays until somebody presses.
        if by_itself {
          again.notified().await;
          shows(Connection::Starting).await;
        }
        clock.after(PATIENCE).await;
        shows(Connection::Again).await;
        pending().await
      };
      tokio::select! {
        biased;
        reached = reaching => reached,
        never = shown => never,
      }
    };
    match reached {
      Ok(heard) => {
        listen(&known, heard, &clock).await;
        runs.end(clock.now());
        let known = window(&known).await;
        known.0.line.lost_at.store(clock.now(), Ordering::Relaxed);
        lose(&known);
        set(&known.0.connection, Connection::Starting);
        by_itself = false;
        if gives_way(&known) {
          set(&known.0.connection, Connection::Again);
          drop(known);
          clock.after(GIVES_WAY).await;
        }
      }
      Err(NotReached { why, looks_again }) => {
        // From a press that came before anybody could see that it is gone.
        let _ = again.notified().now_or_never();
        shows(Connection::Gone { why }).await;
        // Whoever waits for a runner sees one or the other.
        window(&known)
          .await
          .0
          .line
          .times_not_reached
          .send_modify(|times| *times += 1);
        by_itself = tokio::select! {
          () = again.notified() => false,
          () = clock.after(looks_again.unwrap_or_default()), if looks_again.is_some() => true,
        };
        if by_itself && runs.are_too_many() {
          runs.allow_one(clock.now());
        } else if !by_itself {
          runs.ends.clear();
          shows(Connection::Starting).await;
        }
      }
    }
  }
}

async fn reach(
  known: &Weak<Inner>,
  runner: &dyn Runner,
  clock: &Clock,
  runs: &mut Runs,
) -> Result<Heard<Messages>, NotReached> {
  loop {
    if runs.are_too_many() {
      return Err(match runner.is_on_this_computer() {
        true => told!("runner.keeps_stopping").into(),
        false => NotReached {
          why: other_version::breaks_off(runner.name()),
          looks_again: Some(AFTER_BREAKS),
        },
      });
    }
    let reached = Link::<Messages>::open(runner).await;
    let (link, mut heard) = reached.map_err(|error| match runner.is_on_this_computer() {
      true => NotReached {
        why: why(&error),
        looks_again: matches!(error, RunnerError::OtherVersion { .. }).then_some(LOOKS_AGAIN),
      },
      // It comes back by itself, as does the relay between the two.
      false => NotReached {
        why: why_elsewhere(&error),
        looks_again: Some(LOOKS_AGAIN),
      },
    })?;
    runs.last += 1;
    let here = Here {
      number: runs.last,
      link,
      knows_the_chats: false,
    };
    *lock(&window(known).await.0.line.here) = Some(here);
    match meet(known, &mut heard).await {
      Ok(()) => return Ok(heard),
      Err(Some(no)) => {
        lose(&window(known).await);
        return Err(no.refusal().told.into());
      }
      Err(None) => {
        lose(&window(known).await);
        runs.end(clock.now());
      }
    }
  }
}

/// How the connection stands is up to `carry`: the second after which it is `Again` counts over all attempts.
fn lose(known: &Known) {
  *lock(&known.0.line.here) = None;
  if let Some(hears) = known.0.in_pages.get() {
    hears(Wanted::LeavesAll);
  }
}

/// `None` if the runner has gone once more.
async fn meet(known: &Weak<Inner>, heard: &mut Heard<Messages>) -> Result<(), Option<No>> {
  let mut kept = read(known).await?;
  let follow = asking(&window(known).await, Ask::Follow);
  let mut follow = pin!(follow.fuse());
  loop {
    tokio::select! {
      biased;
      news = together(heard) => {
        let news = news.ok_or(None)?;
        let known = window(known).await;
        let knows_the_chats = news.iter().any(|news| matches!(news, News::Chats(_)));
        hear(&known, news);
        if knows_the_chats {
          is_there(&known, kept.take());
          return Ok(());
        }
      }
      followed = &mut follow => match followed {
        Ok(_) => {}
        Err(No::Lost(_)) => return Err(None),
        Err(no) => return Err(Some(no)),
      }
    }
  }
}

async fn read(known: &Weak<Inner>) -> Result<Option<Kept>, Option<No>> {
  let reading = {
    let known = window(known).await;
    if known.remembered().is_read.get_untracked() {
      return Ok(None);
    }
    match known.0.kept_with {
      KeptWith::ItsRunner => Ok(asking(&known, Ask::Remembered)),
      KeptWith::RunnerHere { .. } => Err(known.0.line.saver.beside()),
      KeptWith::Nobody => return Ok(Some(Kept::default())),
    }
  };
  let kept = match reading {
    Ok(reading) => match reading.await {
      Ok(Reply::Remembered(Some(value))) => Kept::read(value),
      Err(No::Lost(_)) => return Err(None),
      _ => Kept::default(),
    },
    Err(kept) => kept,
  };
  let known = window(known).await;
  accounts::were_tried(&known, kept.tried());
  chats::were_taken_back(&known, kept.taken_back());
  Ok(Some(kept))
}

fn is_there(known: &Known, kept: Option<Kept>) {
  let Known(inner) = known;
  if let Some(kept) = kept {
    remembered::begin(known, kept);
    accounts::remove_the_tried(known);
    chats::delete_the_taken_back(known);
  }
  let number = {
    let mut here = lock(&inner.line.here);
    here.as_mut().map(|here| {
      here.knows_the_chats = true;
      here.number
    })
  };
  // Before anybody hears of it: a page that they open then would otherwise be shown by this thread, a little later.
  chats::show_again(known);
  set(&inner.connection, Connection::There);
  set(&inner.has_begun, true);
  if let Some(number) = number {
    inner.line.last_there.send_replace(number);
  }
  if known.elsewhere().is_some() || inner.line.is_one_of_several.load(Ordering::Relaxed) {
    known.tells(Ask::FollowOrigins);
  }
  *lock(&inner.line.comparing) = notices::compares(known);
  accounts::ask_what_was_lost(known);
  for_all::tell(known);
  remembered::changed(known);
}

pub fn is_one_of_several(known: &Known) {
  let was_one = known.0.line.is_one_of_several.swap(true, Ordering::Relaxed);
  if !was_one && known.is_there() {
    known.tells(Ask::FollowOrigins);
  }
}

async fn listen(known: &Weak<Inner>, mut heard: Heard<Messages>, clock: &Clock) {
  // The news of the update can have been among the first.
  if gives_way(&window(known).await) {
    return;
  }
  loop {
    clock.gather().await;
    let Some(news) = together(&mut heard).await else {
      return;
    };
    let known = window(known).await;
    hear(&known, news);
    if gives_way(&known) {
      return;
    }
  }
}

/// A runner that is updated ends only once nobody is there, and a window that came back at once would start it again. One on this
/// computer closes its window for that.
fn gives_way(known: &Known) -> bool {
  known.elsewhere().is_some() && known.0.line.is_updated.load(Ordering::Relaxed)
}

async fn together(heard: &mut Heard<Messages>) -> Option<Vec<News>> {
  let mut news = vec![heard.next().await.ok()?];
  // Tokio lets a task take only so many before it has to pause, which would cut in pieces what is there.
  while news.len() < MOST_AT_ONCE
    && let Some(Ok(next)) = unconstrained(heard.next()).now_or_never()
  {
    news.push(next);
  }
  Some(news)
}

fn hear(known: &Known, all: Vec<News>) {
  let Known(inner) = known;
  let (mut settings, mut servers, mut held, mut limits) = (None, None, None, None);
  let (mut not_read, mut origins, mut have_worktrees_changed) = (None, None, false);
  let (mut usage, mut update, mut storage, mut crash) = (None, None, None, None);
  let (mut list, mut in_pages, mut terminals) = (Vec::new(), Vec::new(), Vec::new());
  let mut looks: BTreeMap<(ChatId, u64), Vec<OfLook>> = BTreeMap::new();
  let mut of_look = |chat, look, news| looks.entry((chat, look)).or_default().push(news);
  for news in all {
    match news {
      News::Settings(new) => settings = Some(new),
      News::Servers(new) => servers = Some(new),
      News::Held(new) => held = Some(new),
      News::NotRead(new) => not_read = Some(new),
      News::WorktreesChanged => have_worktrees_changed = true,
      News::Origins(new) => origins = Some(new),
      News::Limits(new) => limits = Some(new),
      News::Usage(new) => usage = Some(new),
      News::Update(new) => update = Some(new),
      News::Storage(new) => storage = Some(new),
      News::Crash(new) => crash = Some(new),
      News::Chats(all) => list.push(OfList::All(all)),
      News::Chat(chat) => list.push(OfList::One(Box::new(chat))),
      News::Gone(chat) => list.push(OfList::Gone(chat)),
      News::Next { chat, look, next } => of_look(chat, look, OfLook::Next(next)),
      News::Tasks { chat, look, tasks } => of_look(chat, look, OfLook::Tasks(tasks)),
      News::Changes { chat, look, files } => of_look(chat, look, OfLook::Files(files)),
      News::Lost { chat, look, why } => of_look(chat, look, OfLook::Lost(why)),
      News::Terminal { chat, said } => terminals.push((chat, said)),
      News::SignInAt { page, to } => coming_back::shows(known, page, to),
      News::BrowserCameBack { reception, visit, path } => coming_back::has_come(known, reception, visit, path),
      News::InPage {
        call,
        chat,
        who,
        turn,
        page,
        does,
      } => in_pages.push(Wanted::Does(Box::new(InPage {
        call,
        chat,
        who,
        turn,
        page,
        does,
      }))),
      News::LeavePage(call) => in_pages.push(Wanted::Leaves(call)),
      News::Notice { chat, notice, mark } => known.shows_notice(chat, notice, mark),
      News::FromScript { chat, what, .. } => chats::from_script(known, chat, what),
    }
  }
  if let Some(settings) = settings {
    accounts::told(known, settings);
  }
  if let Some(origins) = origins {
    set(&inner.origins, Arc::new(origins));
  }
  if let Some(servers) = servers {
    set(&inner.servers, servers.into());
  }
  if let Some(held) = held {
    set(&inner.held, held.into());
  }
  if let Some(not_read) = not_read {
    set(&inner.not_read, not_read.into());
  }
  if let Some(limits) = limits {
    set(&inner.limits, limits.into());
  }
  if let Some(usage) = usage {
    super::usage::told(known, usage);
  }
  // Another computer is updated, and its data are moved, in a window that is open there.
  if let Some(update) = &update {
    let is_updated = matches!(update.stands, Stands::Installing { .. });
    inner.line.is_updated.store(is_updated, Ordering::Relaxed);
  }
  let is_here = known.elsewhere().is_none();
  if let Some(update) = update {
    let update = match is_here {
      true => update,
      // The rest is said of the app in this window.
      false => Update {
        versions: update.versions,
        ..Update::default()
      },
    };
    set(&inner.update, Arc::new(update));
  }
  if let Some(storage) = storage.filter(|_| is_here) {
    set(&inner.storage, Some(Arc::new(storage)));
  }
  if let Some(crash) = crash {
    set(&inner.crash, crash.map(Arc::from));
  }
  let are_all = list.iter().any(|news| matches!(news, OfList::All(_)));
  if are_all || !terminals.is_empty() {
    inner.terminals.told(terminals, are_all);
  }
  if !list.is_empty() {
    chats::told(known, list);
  }
  if have_worktrees_changed {
    known.hears_that_worktrees_changed();
  }
  for ((chat, look), news) in looks {
    chats::heard(known, chat, look, news);
  }
  // Once it is known whose turn it is.
  for wanted in in_pages {
    match (inner.in_pages.get(), wanted) {
      (Some(hears), wanted) => hears(wanted),
      (None, Wanted::Does(wanted)) => known.tells(Ask::PageSays {
        call: wanted.call,
        answer: Err(WhyNot::NoPages),
      }),
      (None, _) => {}
    }
  }
}
