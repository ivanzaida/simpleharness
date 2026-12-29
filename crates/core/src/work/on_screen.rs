use std::collections::{BTreeMap, HashSet};
use std::future::pending;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use simpleharness_link::chat::{ChatId, Question, What};
use simpleharness_link::on_screen::{ALIVE_EVERY, Act, Asks, AtWork, Order, Said, Who};
use simpleharness_link::settings::Project;
use simpleharness_link::turn::{Ended, Helped, HelperNews};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until, timeout};
use tokio_util::task::AbortOnDropHandle;

use crate::conversation::{Chats, Happened};
use crate::process::{ProcessError, Running};
use crate::settings::SettingsStore;
use crate::tools::computer::Start;

mod stand_in;

pub use stand_in::stand_in;

const MOST_FAILURES: usize = 3;
/// It ends by itself two seconds after its input at the latest, and whoever closes the runner waits for it.
const FAREWELL: Duration = Duration::from_secs(3);
/// Those that an agent has used last. The program itself forgets each that is closed.
const MOST_WINDOWS: usize = 16;

const NOT_YET: &str = "What shows the user on their screen where you work is not there yet, and nobody works in a program unseen. So \
                       nothing was done. Try it once more in a moment.";
const GIVEN_UP: &str = "What shows the user on their screen where you work has broken off again and again, and nobody works in a \
                        program unseen. So none can be used until the next message of the user. Tell them, and go on without.";

#[derive(Clone, Copy, Debug)]
pub struct Pace {
  pub a_call_waits: Duration,
  /// Windows looks through a program that is new to it, and to begin that anew would only take longer.
  pub starts_within: Duration,
  pub silent_for: Duration,
  pub failures_within: Duration,
  pub stays_after_a_call: Duration,
  pub unused_for: Duration,
}

impl Default for Pace {
  fn default() -> Self {
    Self {
      a_call_waits: Duration::from_secs(10),
      starts_within: Duration::from_secs(30),
      silent_for: ALIVE_EVERY * 3,
      failures_within: Duration::from_secs(60),
      stays_after_a_call: Duration::from_secs(30),
      unused_for: Duration::from_secs(5 * 60),
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped {
  pub chat: ChatId,
  /// Then only this one is to end.
  pub helper: Option<u32>,
}

pub struct OnScreen {
  news: mpsc::UnboundedSender<News>,
  is_there: watch::Receiver<bool>,
  chats: Arc<Chats>,
  pace: Pace,
  last_call: AtomicU64,
  /// Until the first call: whoever lets no agent use programs has nothing of all this running.
  first: Mutex<Option<First>>,
  directs: Mutex<Option<AbortOnDropHandle<()>>>,
  beside: Mutex<Option<AbortOnDropHandle<()>>>,
}

struct First {
  director: Director,
  heard: mpsc::UnboundedReceiver<News>,
  beside: Option<Box<dyn FnOnce() -> JoinHandle<()> + Send>>,
}

enum News {
  Begins(Begins),
  Does { call: u64, act: Act },
  WaitsForTheMouse { call: u64, has: String },
  Ends { call: u64, by_esc: bool },
  OfChat(ChatId, OfChat),
  Close,
}

struct Begins {
  chat: ChatId,
  helper: Option<u32>,
  agent: String,
  chat_name: String,
  call: Call,
}

struct Call {
  number: u64,
  is_over: watch::Sender<Option<Over>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
  /// By the person, on the sign.
  Stopped,
  Unseen,
}

enum OfChat {
  TurnBegins,
  Asked {
    question: u64,
    helper: Option<u32>,
    asks: Asks,
  },
  Settled(u64),
  Ends {
    helper: Option<u32>,
    was_stopped: bool,
  },
  Deleted,
}

impl OfChat {
  fn of(happened: &Happened) -> Option<Self> {
    let entry = match happened {
      Happened::Begins { .. } => return Some(Self::TurnBegins),
      Happened::Deleted => return Some(Self::Deleted),
      Happened::Now(_) | Happened::Goal(_) => return None,
      Happened::Entry(entry) => entry,
    };
    Self::of_entry(entry.number, &entry.what)
  }

  fn of_entry(number: u64, what: &What) -> Option<Self> {
    let ends = |helper, ended: &Ended| Self::Ends {
      helper,
      was_stopped: *ended == Ended::Stopped,
    };
    Some(match what {
      // A command that the person has started asks for itself, and no agent waits for that.
      What::Asked { who, .. } if who.agent.starts_with('/') => return None,
      What::Asked {
        question: Question::GoesOn(asked),
        ..
      } if !asked.is_asked_here => return None,
      What::Asked { who, question } => Self::Asked {
        question: number,
        helper: who.helper,
        asks: match question {
          Question::Approval(_) => Asks::Yes,
          Question::Plan(_) => Asks::Plan,
          Question::Choices(_)
          | Question::InPage(_)
          | Question::ToRun(_)
          | Question::OfScript(_)
          | Question::GoesOn(_)
          | Question::NewChat(_) => Asks::Question,
        },
      },
      What::Answered { question, .. } | What::Withdrawn { question } => Self::Settled(*question),
      What::Ended(ended) => ends(None, ended),
      What::Helped(Helped {
        helper,
        what: HelperNews::Ended(ended),
      }) => ends(Some(*helper), ended),
      _ => return None,
    })
  }
}

impl OnScreen {
  /// What comes back tells whom the person has stopped.
  pub fn new(
    chats: Arc<Chats>,
    settings: Arc<SettingsStore>,
    program: Start,
    pace: Pace,
  ) -> (Arc<Self>, mpsc::UnboundedReceiver<Stopped>) {
    let (news, heard) = mpsc::unbounded_channel();
    let (is_there, sees) = watch::channel(false);
    let (stops, stopped) = mpsc::unbounded_channel();
    let director = Director {
      program,
      pace,
      settings,
      stops,
      is_there,
      drawing: None,
      failures: Vec::new(),
      workers: Vec::new(),
      gave_up_in: HashSet::new(),
      stopped: HashSet::new(),
      questions: BTreeMap::new(),
      unused_since: Instant::now(),
      last_who: 0,
    };
    let on_screen = Arc::new(Self {
      news,
      is_there: sees,
      chats,
      pace,
      last_call: AtomicU64::new(0),
      first: Mutex::new(Some(First {
        director,
        heard,
        beside: None,
      })),
      directs: Mutex::default(),
      beside: Mutex::default(),
    });
    (on_screen, stopped)
  }

  pub fn at_the_first_call(&self, begins: impl FnOnce() -> JoinHandle<()> + Send + 'static) {
    if let Some(first) = &mut *held(&self.first) {
      first.beside = Some(Box::new(begins));
    }
  }

  fn starts(&self) {
    let mut first = held(&self.first);
    let Some(First {
      director,
      heard,
      beside,
    }) = first.take()
    else {
      return;
    };
    let news = self.news.clone();
    self.chats.tell(Box::new(move |chat, happened| {
      if let Some(of) = OfChat::of(&happened) {
        let _ = news.send(News::OfChat(chat, of));
      }
    }));
    // An agent can have asked something beside its first call.
    self.chats.open_questions(|chat, number, asked| {
      if let Some(of) = OfChat::of_entry(number, asked) {
        self.tell(News::OfChat(chat, of));
      }
    });
    *held(&self.directs) = Some(AbortOnDropHandle::new(tokio::spawn(director.direct(heard))));
    *held(&self.beside) = beside.map(|begins| AbortOnDropHandle::new(begins()));
  }

  pub async fn begins(self: &Arc<Self>, chat: ChatId, helper: Option<u32>, agent: &str) -> Showing {
    let chat_name = match self.chats.listed(chat).await {
      Ok(listed) if listed.title.is_empty() => {
        let project = Project {
          folder: listed.project,
          ..Project::default()
        };
        project.name().to_owned()
      }
      Ok(listed) => listed.title,
      Err(_) => String::new(),
    };
    self.starts();
    let number = self.last_call.fetch_add(1, Ordering::Relaxed) + 1;
    let (is_over, over) = watch::channel(None);
    self.tell(News::Begins(Begins {
      chat,
      helper,
      agent: agent.into(),
      chat_name,
      call: Call { number, is_over },
    }));
    Showing {
      call: number,
      over,
      screen: self.clone(),
    }
  }

  pub async fn close(&self) {
    self.tell(News::Close);
    let directs = held(&self.directs).take();
    if let Some(directs) = directs {
      // If it broke, that is in the log already.
      let _ = directs.await;
    }
  }

  fn tell(&self, news: News) {
    let _ = self.news.send(news);
  }
}

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// For one call. Once it is dropped the call is over.
pub struct Showing {
  call: u64,
  over: watch::Receiver<Option<Over>>,
  screen: Arc<OnScreen>,
}

impl Showing {
  /// It never waits, for the hands stand still until somebody has read what they say.
  pub fn does(&self, act: Act) {
    let call = self.call;
    self.screen.tell(News::Does { call, act });
  }

  pub fn waits_for_the_mouse(&self, has: &str) {
    let (call, has) = (self.call, has.to_owned());
    self.screen.tell(News::WaitsForTheMouse { call, has });
  }

  pub fn is_there(&self) -> watch::Receiver<bool> {
    self.screen.is_there.clone()
  }

  /// The refusal is for the model.
  pub async fn can_be_seen(&self) -> Result<(), String> {
    let mut is_there = self.is_there();
    let comes = timeout(self.screen.pace.a_call_waits, is_there.wait_for(|is_there| *is_there));
    match comes.await {
      Ok(Ok(_)) => Ok(()),
      _ => Err(NOT_YET.into()),
    }
  }

  pub async fn over(&self) -> Over {
    let mut over = self.over.clone();
    let told = over.wait_for(Option::is_some).await.map(|over| *over);
    // Without a sender nobody draws any more.
    told.ok().flatten().unwrap_or(Over::Unseen)
  }

  pub fn ends_by_esc(self) {
    let (call, by_esc) = (self.call, true);
    self.screen.tell(News::Ends { call, by_esc });
  }
}

impl Drop for Showing {
  fn drop(&mut self) {
    let (call, by_esc) = (self.call, false);
    self.screen.tell(News::Ends { call, by_esc });
  }
}

impl Over {
  pub fn told(self) -> &'static str {
    match self {
      Self::Stopped => "The user has pressed Stop, and that ends the call. Ask them before you go on.",
      Self::Unseen => GIVEN_UP,
    }
  }
}

struct Director {
  program: Start,
  pace: Pace,
  settings: Arc<SettingsStore>,
  stops: mpsc::UnboundedSender<Stopped>,
  is_there: watch::Sender<bool>,
  drawing: Option<Drawing>,
  failures: Vec<Instant>,
  workers: Vec<Worker>,
  /// Until their next message.
  gave_up_in: HashSet<ChatId>,
  /// Until what the person has stopped is over. An agent can have asked for more than one call at once.
  stopped: HashSet<(ChatId, Option<u32>)>,
  questions: BTreeMap<(ChatId, u64), (Option<u32>, Asks)>,
  unused_since: Instant,
  last_who: Who,
}

struct Drawing {
  running: Running,
  is_ready: bool,
  /// Since it was started, until it has said something.
  silent_since: Instant,
}

struct Worker {
  helper: Option<u32>,
  at_work: AtWork,
  call: Option<Call>,
  last_call: Instant,
  used_last: Vec<Act>,
  has_the_mouse: bool,
  waits_for_the_person: bool,
  waits_for_the_mouse_of: Option<String>,
}

impl Worker {
  fn is_of(&self, chat: ChatId, helper: Option<u32>) -> bool {
    (self.at_work.chat, self.helper) == (chat, helper)
  }

  fn has(&self, call: u64) -> bool {
    self.call.as_ref().is_some_and(|own| own.number == call)
  }

  fn does(&mut self, act: &Act) {
    self.waits_for_the_mouse_of = None;
    match act {
      Act::Uses { window, .. } => {
        self
          .used_last
          .retain(|used| !matches!(used, Act::Uses { window: other, .. } if other == window));
        if self.used_last.len() == MOST_WINDOWS {
          self.used_last.remove(0);
        }
        self.used_last.push(act.clone());
      }
      Act::HasTheMouse(has) => self.has_the_mouse = *has,
      Act::WaitsForThePerson(waits) => self.waits_for_the_person = *waits,
      _ => {}
    }
  }

  /// For a program that knows nothing of it yet.
  fn so_far(&self) -> Vec<Order> {
    let who = self.at_work.who;
    let does = |act| Order::Does { who, act };
    let mut orders = vec![Order::Begins(self.at_work.clone())];
    orders.extend(self.used_last.iter().cloned().map(does));
    orders.extend(self.has_the_mouse.then(|| does(Act::HasTheMouse(true))));
    orders.extend(self.waits_for_the_person.then(|| does(Act::WaitsForThePerson(true))));
    let has = self.waits_for_the_mouse_of.clone();
    orders.extend(has.map(|has| Order::WaitsForTheMouse { who, has }));
    orders
  }
}

async fn next_line(drawing: &mut Option<Drawing>) -> Result<Option<String>, ProcessError> {
  match drawing {
    Some(drawing) => drawing.running.next_line().await,
    None => pending().await,
  }
}

impl Director {
  async fn direct(mut self, mut news: mpsc::UnboundedReceiver<News>) {
    let mut settings = self.settings.follow();
    loop {
      let next_look = self.next_look();
      tokio::select! {
        // First what it says, for after a busy moment here it is not silent if that only lies there.
        biased;
        line = next_line(&mut self.drawing) => self.reads(line),
        heard = news.recv() => match heard {
          Some(News::Close) | None => break,
          Some(news) => self.hears(news),
        },
        Ok(()) = settings.changed() => {
          let theme = settings.borrow_and_update().general.theme;
          self.tell(Order::Theme(theme));
        }
        () = sleep_until(next_look.unwrap_or_else(Instant::now)), if next_look.is_some() => self.looks_at_the_time(),
      }
    }
    if let Some(Drawing { mut running, .. }) = self.drawing.take() {
      running.close_input();
      running.finish().await;
    }
  }

  fn next_look(&self) -> Option<Instant> {
    let drawing = self.drawing.as_ref().map(|drawing| self.ends_its_silence(drawing));
    let over = self.workers.iter().filter(|worker| worker.call.is_none());
    let over = over.map(|worker| worker.last_call + self.pace.stays_after_a_call).min();
    [drawing, over, self.is_unused_at()].into_iter().flatten().min()
  }

  fn ends_its_silence(&self, drawing: &Drawing) -> Instant {
    let longest = match drawing.is_ready {
      true => self.pace.silent_for,
      false => self.pace.starts_within,
    };
    drawing.silent_since + longest
  }

  fn is_unused_at(&self) -> Option<Instant> {
    let is_unused = self.drawing.is_some() && self.workers.is_empty();
    is_unused.then(|| self.unused_since + self.pace.unused_for)
  }

  fn looks_at_the_time(&mut self) {
    let now = Instant::now();
    let is_silent = |drawing: &Drawing| self.ends_its_silence(drawing) <= now;
    if self.drawing.as_ref().is_some_and(is_silent) {
      self.fails("says nothing");
    }
    let over = |worker: &Worker| worker.call.is_none() && worker.last_call + self.pace.stays_after_a_call <= now;
    let over: Vec<_> = self.workers.iter().filter(|worker| over(worker)).collect();
    for who in over.into_iter().map(|worker| worker.at_work.who).collect::<Vec<_>>() {
      self.takes_out(who);
      self.tell(Order::Ends { who });
    }
    if self.is_unused_at().is_some_and(|at| at <= now)
      && let Some(Drawing { mut running, .. }) = self.drawing.take()
    {
      self.is_there.send_replace(false);
      running.close_input();
      tokio::spawn(async move { running.finish().await });
    }
  }

  fn hears(&mut self, news: News) {
    match news {
      News::Begins(begins) => self.begins(begins),
      News::Does { call, act } => {
        if let Some(worker) = self.with(call) {
          worker.does(&act);
          let who = worker.at_work.who;
          self.tell(Order::Does { who, act });
        }
      }
      News::WaitsForTheMouse { call, has } => {
        if let Some(worker) = self.with(call) {
          worker.waits_for_the_mouse_of = Some(has.clone());
          let who = worker.at_work.who;
          self.tell(Order::WaitsForTheMouse { who, has });
        }
      }
      News::Ends { call, by_esc } => self.ends(call, by_esc),
      News::OfChat(chat, of) => self.hears_of(chat, of),
      News::Close => {}
    }
  }

  fn with(&mut self, call: u64) -> Option<&mut Worker> {
    self.workers.iter_mut().find(|worker| worker.has(call))
  }

  fn begins(&mut self, begins: Begins) {
    let Begins {
      chat,
      helper,
      agent,
      chat_name,
      call,
    } = begins;
    let why_not = if self.stopped.contains(&(chat, helper)) {
      Some(Over::Stopped)
    } else {
      self.gave_up_in.contains(&chat).then_some(Over::Unseen)
    };
    if why_not.is_some() {
      call.is_over.send_replace(why_not);
      return;
    }
    let known = self.workers.iter().position(|worker| worker.is_of(chat, helper));
    let at = known.unwrap_or_else(|| {
      self.last_who += 1;
      self.workers.push(Worker {
        helper,
        at_work: AtWork {
          who: self.last_who,
          agent: String::new(),
          chat,
          chat_name: String::new(),
        },
        call: None,
        last_call: Instant::now(),
        used_last: Vec::new(),
        has_the_mouse: false,
        waits_for_the_person: false,
        waits_for_the_mouse_of: None,
      });
      self.workers.len() - 1
    });
    let worker = &mut self.workers[at];
    (worker.at_work.agent, worker.at_work.chat_name) = (agent, chat_name);
    worker.call = Some(call);
    if self.drawing.is_some() {
      self.tell(Order::Begins(self.workers[at].at_work.clone()));
      self.tells_what_it_asks(at);
    } else {
      self.starts();
    }
  }

  fn ends(&mut self, call: u64, by_esc: bool) {
    let Some(worker) = self.with(call) else { return };
    let who = worker.at_work.who;
    if by_esc {
      self.is_stopped(who);
      return;
    }
    (worker.call, worker.last_call) = (None, Instant::now());
    // Hands that broke off have not said it.
    let mut last = Vec::new();
    last.extend(std::mem::take(&mut worker.has_the_mouse).then_some(Act::HasTheMouse(false)));
    last.extend(std::mem::take(&mut worker.waits_for_the_person).then_some(Act::WaitsForThePerson(false)));
    last.push(Act::Rests);
    worker.waits_for_the_mouse_of = None;
    for act in last {
      self.tell(Order::Does { who, act });
    }
  }

  fn hears_of(&mut self, chat: ChatId, of: OfChat) {
    match of {
      OfChat::TurnBegins => {
        self.gave_up_in.remove(&chat);
        self.stopped.remove(&(chat, None));
      }
      OfChat::Asked { question, helper, asks } => {
        self.questions.insert((chat, question), (helper, asks));
        self.tells_what_is_asked_by(chat, helper);
      }
      OfChat::Settled(question) => {
        if let Some((helper, _)) = self.questions.remove(&(chat, question)) {
          self.tells_what_is_asked_by(chat, helper);
        }
      }
      OfChat::Ends { helper, was_stopped } => {
        self.stopped.remove(&(chat, helper));
        let of = self.workers.iter().find(|worker| worker.is_of(chat, helper));
        if let Some(who) = of.map(|worker| worker.at_work.who) {
          self.takes_out(who);
          self.tell(match was_stopped {
            true => Order::Stopped { who },
            false => Order::Ends { who },
          });
        }
      }
      OfChat::Deleted => {
        self.gave_up_in.remove(&chat);
        self.stopped.retain(|(of, _)| *of != chat);
        self.questions.retain(|(of, _), _| *of != chat);
        let all = self.workers.iter().filter(|worker| worker.at_work.chat == chat);
        for who in all.map(|worker| worker.at_work.who).collect::<Vec<_>>() {
          self.takes_out(who);
          self.tell(Order::Ends { who });
        }
      }
    }
  }

  fn tells_what_is_asked_by(&mut self, chat: ChatId, helper: Option<u32>) {
    if let Some(at) = self.workers.iter().position(|worker| worker.is_of(chat, helper)) {
      let who = self.workers[at].at_work.who;
      let what = self.asks(&self.workers[at]);
      self.tell(Order::Asks { who, what });
    }
  }

  fn tells_what_it_asks(&self, at: usize) {
    let who = self.workers[at].at_work.who;
    if let what @ Some(_) = self.asks(&self.workers[at]) {
      self.tell(Order::Asks { who, what });
    }
  }

  /// The newest, as a notice of Windows does.
  fn asks(&self, worker: &Worker) -> Option<Asks> {
    let chat = worker.at_work.chat;
    let of_chat = self.questions.range((chat, 0)..=(chat, u64::MAX));
    let mut own = of_chat.filter(|(_, (helper, _))| *helper == worker.helper);
    own.next_back().map(|(_, (_, asks))| *asks)
  }

  fn is_stopped(&mut self, who: Who) {
    if let Some(Worker {
      helper, at_work, call, ..
    }) = self.takes_out(who)
    {
      if let Some(call) = call {
        call.is_over.send_replace(Some(Over::Stopped));
      }
      self.tell(Order::Stopped { who });
      let chat = at_work.chat;
      self.stopped.insert((chat, helper));
      let _ = self.stops.send(Stopped { chat, helper });
    }
  }

  fn takes_out(&mut self, who: Who) -> Option<Worker> {
    let at = self.workers.iter().position(|worker| worker.at_work.who == who)?;
    self.unused_since = Instant::now();
    Some(self.workers.remove(at))
  }

  fn starts(&mut self) {
    match self.program.launch().keep_input_open().linger(FAREWELL).start() {
      Ok(running) => {
        self.drawing = Some(Drawing {
          running,
          is_ready: false,
          silent_since: Instant::now(),
        });
        self.tell(Order::Theme(self.settings.now().general.theme));
        for at in 0..self.workers.len() {
          self.workers[at].so_far().into_iter().for_each(|order| self.tell(order));
          self.tells_what_it_asks(at);
        }
      }
      Err(error) => {
        tracing::warn!(%error, "what shows the agents on the screen cannot be started");
        self.has_failed();
      }
    }
  }

  fn tell(&self, order: Order) {
    if let Some(drawing) = &self.drawing {
      // Whether it reads that is seen by its silence.
      drawing.running.write(order.line(), oneshot::channel().0);
    }
  }

  fn reads(&mut self, line: Result<Option<String>, ProcessError>) {
    let Ok(Some(line)) = line else {
      self.fails("has ended");
      return;
    };
    let (Some(drawing), Some(said)) = (&mut self.drawing, Said::read(line.as_bytes())) else {
      return;
    };
    match said {
      Said::Ready => {
        drawing.is_ready = true;
        drawing.silent_since = Instant::now();
        self.is_there.send_replace(true);
      }
      Said::Alive if drawing.is_ready => drawing.silent_since = Instant::now(),
      Said::Alive => {}
      Said::Stop { who } => self.is_stopped(who),
    }
  }

  fn fails(&mut self, how: &str) {
    let Some(Drawing { mut running, .. }) = self.drawing.take() else {
      return;
    };
    self.is_there.send_replace(false);
    // At once: a picture that stands still would say what is no longer true.
    running.end();
    let how = how.to_owned();
    tokio::spawn(async move {
      let exit = running.finish().await;
      tracing::warn!(
        how,
        code = exit.code,
        errors = exit.errors,
        "what shows the agents on the screen broke off"
      );
    });
    self.has_failed();
  }

  fn has_failed(&mut self) {
    let now = Instant::now();
    let within = self.pace.failures_within;
    self.failures.retain(|at| now.saturating_duration_since(*at) < within);
    self.failures.push(now);
    if self.failures.len() < MOST_FAILURES {
      if !self.workers.is_empty() {
        self.starts();
      }
      return;
    }
    self.failures.clear();
    self.unused_since = now;
    for worker in std::mem::take(&mut self.workers) {
      self.gave_up_in.insert(worker.at_work.chat);
      if let Some(call) = worker.call {
        call.is_over.send_replace(Some(Over::Unseen));
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use std::io;
  use std::path::PathBuf;
  use std::sync::atomic::AtomicBool;

  use simpleharness_link::approval::Mode;
  use tokio::runtime::Runtime;

  use super::*;
  use crate::keys::Keys;
  use crate::secret::Secret;
  use crate::store::Store;

  struct NoKeys;

  impl Keys for NoKeys {
    fn read(&self, _: &str) -> io::Result<Option<Secret>> {
      Ok(None)
    }

    fn write(&self, _: &str, _: &Secret) -> io::Result<()> {
      Ok(())
    }

    fn remove(&self, _: &str) -> io::Result<()> {
      Ok(())
    }
  }

  #[test]
  fn on_screen_nothing_runs_or_listens_before_the_first_call() {
    let (runtime, folder) = (Runtime::new().unwrap(), tempfile::tempdir().unwrap());
    let (chats, settings) = runtime.block_on(async {
      let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
      let settings = SettingsStore::open(store.clone(), Arc::new(NoKeys), folder.path()).await;
      (Arc::new(Chats::open(store).await.unwrap()), Arc::new(settings.unwrap()))
    });
    let program = Start {
      program: PathBuf::from("is-not-there.exe"),
      arguments: Vec::new(),
    };
    // Out here nothing could be spawned, for there is no runtime.
    let (on_screen, _stopped) = OnScreen::new(chats.clone(), settings, program, Pace::default());
    let begins = Arc::new(AtomicBool::new(false));
    let has_begun = begins.clone();
    on_screen.at_the_first_call(move || {
      begins.store(true, Ordering::Relaxed);
      tokio::spawn(async {})
    });
    runtime.block_on(async {
      let chat = chats.begin("app", Mode::Write).await.unwrap();
      let runs = || held(&on_screen.directs).is_some() || has_begun.load(Ordering::Relaxed);
      assert!(!runs());
      assert_eq!(on_screen.news.strong_count(), 1, "somebody listens to the chats");
      drop(on_screen.begins(chat.id(), None, "Codex").await);
      assert!(runs() && has_begun.load(Ordering::Relaxed));
      assert_eq!(on_screen.news.strong_count(), 2);
      on_screen.close().await;
    });
  }
}
