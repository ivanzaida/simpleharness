use std::collections::BTreeMap;
use std::future::pending;
use std::pin::pin;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Messages, News, Refusal, Reply};
use simpleharness_link::runner::{Runner, RunnerError};
use simpleharness_link::told::Told;
use simpleharness_link::turn::FailureKind;
use simpleharness_link::window::{Heard, Link};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::signals::set;
use simpleharness_ui::words;
use tokio::sync::{Notify, watch};
use tokio::task::unconstrained;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::desk;
use crate::known::chats::{OfList, OfLook};
use crate::known::remembered::{Kept, Saver};
use crate::known::{Connection, Inner, Known, accounts, chats, lock, remembered};

const PATIENCE: Duration = Duration::from_secs(1);
const TOO_OFTEN: usize = 3;
const WITHIN: u64 = 10_000;
/// A runner that never pauses must not keep the window from showing what it has said so far.
const MOST_AT_ONCE: usize = 50_000;

#[derive(Default)]
pub struct Line {
  here: Mutex<Option<Here>>,
  last_there: watch::Sender<u64>,
  again: Arc<Notify>,
  over: CancellationToken,
  carrying: Mutex<Option<AbortOnDropHandle<()>>>,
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
    let mut refusal = self.raw();
    refusal.told.sentence = words::sentence(&refusal.told.sentence);
    refusal
  }

  fn raw(self) -> Refusal {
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
  asking(known, ask).await.map_err(No::raw)
}

/// It is on its way when this returns, so what is asked after it begins after it. What waits for the answer holds nothing of
/// the window, and ends with it.
pub fn asking(known: &Known, ask: Ask) -> impl Future<Output = Result<Reply, No>> + Send + use<> {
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
        let refusal = refusal(&sentence(&error));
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

/// If the runner goes meanwhile the next one is asked, so it must do no harm twice. `done` is not called if one refuses it.
pub fn surely(known: &Known, ask: Ask, done: impl FnOnce(&Known) + Send + 'static) {
  let window = Arc::downgrade(&known.0);
  let (another, asked) = (another(known), asking(known, ask.clone()));
  known.spawn(async move {
    let answer = asked.await;
    let Some(known) = window.upgrade().map(Known) else {
      return;
    };
    match answer {
      Ok(_) => done(&known),
      Err(No::Lost(_)) => {
        // A closing window does not wait for this: there may never be another runner.
        known.0.runtime.spawn(ask_another(window, another, ask, done));
      }
      Err(No::Refused(_) | No::Unclear(_)) => {}
    }
  });
}

async fn ask_another(
  window: Weak<Inner>,
  mut another: BoxFuture<'static, ()>,
  ask: Ask,
  done: impl FnOnce(&Known) + Send,
) {
  loop {
    another.await;
    let Some(known) = window.upgrade().map(Known) else {
      return;
    };
    another = self::another(&known);
    let asked = asking(&known, ask.clone());
    drop(known);
    match asked.await {
      Ok(_) => break,
      Err(No::Lost(_)) => {}
      Err(No::Refused(_) | No::Unclear(_)) => return,
    }
  }
  if let Some(known) = window.upgrade().map(Known) {
    done(&known);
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

pub fn not_there() -> Refusal {
  refusal("The runner, which does the work, is not there.")
}

fn refusal(sentence: &str) -> Refusal {
  Refusal {
    kind: FailureKind::Other,
    told: Told::said(sentence),
  }
}

fn sentence(error: &RunnerError) -> String {
  match error {
    RunnerError::NotStarted { why, .. } => format!("The runner, which does the work, can’t be started: {why}"),
    RunnerError::Lost { .. } => "The runner, which does the work, has stopped.".to_owned(),
    other => format!("{other}."),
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
}

async fn carry(known: Weak<Inner>, runner: Arc<dyn Runner>) {
  let clock = window(&known).await.0.clock.clone();
  let mut runs = Runs::default();
  loop {
    let reached = {
      let mut reaching = pin!(reach(&known, &*runner, &clock, &mut runs));
      tokio::select! {
        biased;
        reached = &mut reaching => reached,
        () = clock.after(PATIENCE) => {
          set(&window(&known).await.0.connection, Connection::Again);
          reaching.await
        }
      }
    };
    match reached {
      Ok(heard) => {
        listen(&known, heard, &clock).await;
        runs.end(clock.now());
        let known = window(&known).await;
        lose(&known);
        set(&known.0.connection, Connection::Starting);
      }
      Err(why) => {
        let again = window(&known).await.0.line.again.clone();
        // From a press that came before anybody could see that it is gone.
        let _ = again.notified().now_or_never();
        set(&window(&known).await.0.connection, Connection::Gone { why });
        again.notified().await;
        runs.ends.clear();
        set(&window(&known).await.0.connection, Connection::Starting);
      }
    }
  }
}

async fn reach(
  known: &Weak<Inner>,
  runner: &dyn Runner,
  clock: &Clock,
  runs: &mut Runs,
) -> Result<Heard<Messages>, String> {
  loop {
    if runs.are_too_many() {
      return Err("The runner, which does the work, has stopped three times within a few seconds.".to_owned());
    }
    let reached = Link::<Messages>::open(runner).await;
    let (link, mut heard) = reached.map_err(|error| words::sentence(&sentence(&error)))?;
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
        return Err(no.refusal().told.sentence);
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
    asking(&known, Ask::Remembered)
  };
  let kept = match reading.await {
    Ok(Reply::Remembered(Some(value))) => Kept::read(value),
    Err(No::Lost(_)) => return Err(None),
    _ => Kept::default(),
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
  accounts::ask_what_was_lost(known);
  remembered::changed(known);
}

async fn listen(known: &Weak<Inner>, mut heard: Heard<Messages>, clock: &Clock) {
  loop {
    clock.gather().await;
    let Some(news) = together(&mut heard).await else {
      return;
    };
    hear(&window(known).await, news);
  }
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
  let (mut settings, mut servers, mut limits) = (None, None, None);
  let mut list = Vec::new();
  let mut looks: BTreeMap<(ChatId, u64), Vec<OfLook>> = BTreeMap::new();
  let mut of_look = |chat, look, news| looks.entry((chat, look)).or_default().push(news);
  for news in all {
    match news {
      News::Settings(new) => settings = Some(new),
      News::Servers(new) => servers = Some(new),
      News::Limits(new) => limits = Some(new),
      News::Chats(all) => list.push(OfList::All(all)),
      News::Chat(chat) => list.push(OfList::One(chat)),
      News::Gone(chat) => list.push(OfList::Gone(chat)),
      News::Next { chat, look, next } => of_look(chat, look, OfLook::Next(next)),
      News::Tasks { chat, look, tasks } => of_look(chat, look, OfLook::Tasks(tasks)),
      News::Changes { chat, look, files } => of_look(chat, look, OfLook::Files(files)),
      News::Lost { chat, look, why } => of_look(chat, look, OfLook::Lost(why)),
      News::Show(url) => desk::show(&*inner.outside, &url),
    }
  }
  if let Some(settings) = settings {
    accounts::told(known, settings);
  }
  if let Some(servers) = servers {
    set(&inner.servers, servers.into());
  }
  if let Some(limits) = limits {
    set(&inner.limits, limits.into());
  }
  if !list.is_empty() {
    chats::told(known, list);
  }
  for ((chat, look), news) in looks {
    chats::heard(known, chat, look, news);
  }
}
