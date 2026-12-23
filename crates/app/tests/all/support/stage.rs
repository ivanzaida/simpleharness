use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use lurq::app::Tree;
use lurq::app::window::WindowHandle;
use lurq::files::DroppedFile;
use simpleharness_ui::clock::Clock;
use simpleharness::desk::Desk;
use simpleharness::known::{SignInTo, WindowPlace};
use simpleharness::outside::Outside;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Messages, News};
use simpleharness_link::window::{Heard, Link};
use tokio::runtime::{Builder, Handle, Runtime};
use tokio::sync::watch;
use url::Url;

use super::conversation::Conversation;
use super::runner::{Door, Here, Rule};
use super::scene;
use super::world::{Answer, World, refusal};

pub const PATIENCE: Duration = Duration::from_secs(20);

pub const SIGN_IN_PAGE: &str = "https://example.com/sign-in";

/// `Clock::gather` takes 16 ms, and nothing else in the window takes real time.
const LONGER_THAN_GATHERING: Duration = Duration::from_millis(18);

/// The thread of the runtime wakes up for a task that waits, for its timer and when that is over, and sleeps again each time.
const FOR_ONE_WAIT: u64 = 6;

pub struct Stage {
  here: Arc<Here>,
  pub clock: Clock,
  outside: Arc<System>,
  moment: Mutex<Instant>,
  runtime: Option<Runtime>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reach {
  Works,
  Waits,
  Fails(String),
}

impl Stage {
  pub fn new() -> Self {
    Self::with(World::first())
  }

  pub fn drawn() -> Self {
    Self::with(scene::world())
  }

  pub fn with(world: World) -> Self {
    // With one thread for the tasks it can be seen whether all of them rest, and the order in `runner.rs` is certain. With one
    // for what blocks, that comes in order.
    let runtime = Builder::new_multi_thread()
      .worker_threads(1)
      .max_blocking_threads(1)
      .enable_all()
      .build()
      .expect("a runtime can be made");
    let clock = Clock::standing(scene::now(), scene::zone());
    let here = Arc::new(Here::new(world, clock.clone()));
    runtime.spawn(here.clone().tells());
    Self {
      here,
      clock,
      outside: Arc::default(),
      moment: Mutex::new(Instant::now()),
      runtime: Some(runtime),
    }
  }

  pub fn asked<T>(&self, take: impl Fn(&Ask) -> Option<T>) -> Vec<T> {
    lock(&self.here.asked).iter().filter_map(take).collect()
  }

  pub fn forget_asked(&self) {
    lock(&self.here.asked).clear();
  }

  pub fn answers(&self, answer: impl Fn(&Ask) -> Option<Answer> + Send + Sync + 'static) {
    lock(&self.here.rules).push(Rule::Answer(Arc::new(answer)));
  }

  pub fn refuses(&self, which: impl Fn(&Ask) -> bool + Send + Sync + 'static, sentence: &str) {
    let refusal = refusal(sentence);
    self.answers(move |ask| which(ask).then(|| Err(refusal.clone())));
  }

  pub fn obeys(&self) {
    lock(&self.here.rules).retain(|rule| !matches!(rule, Rule::Answer(_)));
  }

  pub fn holds(&self, which: impl Fn(&Ask) -> bool + Send + Sync + 'static) -> Held {
    let (held, wait) = Held::new();
    lock(&self.here.rules).push(Rule::Hold(Arc::new(which), wait));
    held
  }

  pub fn holds_replies(&self, which: impl Fn(&Ask) -> bool + Send + Sync + 'static) -> Held {
    let (held, wait) = Held::new();
    lock(&self.here.rules).push(Rule::HoldReply(Arc::new(which), wait));
    held
  }

  pub fn holds_news(&self) -> Held {
    self.here.silent.send_modify(|by| *by += 1);
    let here = self.here.clone();
    Held(Some(Box::new(move || here.silent.send_modify(|by| *by -= 1))))
  }

  pub fn tells(&self, news: &News) {
    self.here.acts(|inside| inside.tell_all(news));
  }

  pub fn world<T>(&self, look: impl FnOnce(&World) -> T) -> T {
    look(&self.here.inside().world)
  }

  pub fn change<T>(&self, change: impl FnOnce(&mut World) -> T) -> T {
    self.here.acts(|inside| inside.change(change))
  }

  pub fn chat<T>(&self, id: ChatId, change: impl FnOnce(&mut Conversation) -> T) -> T {
    let now = self.clock.now();
    self.change(|world| {
      let chat = world.chat_mut(id).unwrap_or_else(|_| panic!("there is no chat {id}"));
      chat.at = now;
      change(chat)
    })
  }

  pub fn signs_in(&self, to: &SignInTo) {
    self.rests();
    self.here.acts(|inside| inside.signs_in(to));
  }

  pub fn sign_in_fails(&self, to: &SignInTo, sentence: &str) {
    self.rests();
    self.here.acts(|inside| {
      let _ = inside.waiting(to).send(Err(refusal(sentence)));
    });
  }

  /// The servers stay as they are, while a real runner would connect them anew.
  pub fn crash(&self) {
    self.here.crash(|_| {});
  }

  pub fn crash_losing(&self, id: ChatId, after: u64) {
    self.here.crash(|world| {
      let chat = world.chat_mut(id).unwrap_or_else(|_| panic!("there is no chat {id}"));
      chat.forget_after(after);
    });
  }

  pub fn cut(&self) {
    self.here.cut();
  }

  pub fn reach(&self, how: Reach) {
    self.here.reach.send_replace(how);
  }

  pub fn is_reached(&self) -> bool {
    *self.here.reach.borrow() == Reach::Works
  }

  pub fn line(&self) -> (Link<Messages>, Heard<Messages>) {
    let door = Door(self.here.clone());
    self
      .block_on(Link::open(&door))
      .unwrap_or_else(|error| panic!("the runner cannot be reached: {error}"))
  }

  pub fn at(&self, time: &str) {
    self.clock.set(scene::time(time), scene::zone());
  }

  pub fn wait(&self, time: Duration) {
    self.clock.pass(time);
    *lock(&self.moment) += time;
  }

  pub fn moment(&self) -> Instant {
    *lock(&self.moment)
  }

  pub fn picks(&self, folder: &str) {
    lock(&self.outside.folders).push_back(PathBuf::from(folder));
  }

  pub fn picks_pictures(&self, pictures: impl IntoIterator<Item = PathBuf>) {
    lock(&self.outside.pictures).push_back(pictures.into_iter().collect());
  }

  pub fn shown(&self) -> Vec<String> {
    lock(&self.outside.shown).clone()
  }

  pub fn browser(&self) -> impl Fn(&str) + Send + Sync + 'static {
    let outside = self.outside.clone();
    move |url| lock(&outside.shown).push(url.to_owned())
  }

  pub fn desk(&self) -> Desk {
    let desk = self.desk_of(Tree::new().window().handle());
    if self.is_reached() {
      self.until("the runner has told what there is", || {
        desk.known.has_begun().get_untracked() && desk.known.remembered().is_read.get_untracked()
      });
    }
    desk
  }

  pub fn desk_of(&self, window: WindowHandle) -> Desk {
    let door = Arc::new(Door(self.here.clone()));
    Desk::new(door, self.clock.clone(), self.outside.clone(), window, self.runtime())
  }

  pub fn runtime(&self) -> Handle {
    let runtime = self.runtime.as_ref().expect("it is there until the stage is dropped");
    runtime.handle().clone()
  }

  pub fn block_on<T>(&self, what: impl Future<Output = T>) -> T {
    let done = self
      .runtime()
      .block_on(async { tokio::time::timeout(PATIENCE, what).await });
    done.unwrap_or_else(|_| {
      let asked = self.last_asked();
      panic!("it has not ended after {PATIENCE:?}\nThe runner was asked: {asked}")
    })
  }

  pub fn until(&self, what: &str, mut holds: impl FnMut() -> bool) {
    let began = Instant::now();
    while !holds() {
      self.is_patient(began, what);
      thread::sleep(Duration::from_millis(1));
    }
    self.catches_up();
  }

  pub fn settle(&self) {
    let began = Instant::now();
    loop {
      let before = self.quiet();
      // What is being gathered at this moment is shown after this. If it has brought something else, it takes another round.
      self.passes(async { tokio::time::sleep(LONGER_THAN_GATHERING).await });
      let after = self.quiet();
      if after.moves == before.moves && after.pulse - before.pulse <= FOR_ONE_WAIT {
        return;
      }
      self.is_patient(began, "nothing goes on any more");
    }
  }

  fn is_patient(&self, began: Instant, what: &str) {
    assert!(
      began.elapsed() < PATIENCE,
      "still not after {PATIENCE:?}: {what}\nThe runner was asked: {}",
      self.last_asked()
    );
  }

  pub(super) fn pulse(&self) -> Option<u64> {
    let metrics = self.runtime().metrics();
    // First of all: a task from elsewhere is counted here until the thread is awake.
    let is_empty = metrics.global_queue_depth() == 0;
    let pulse = metrics.worker_park_unpark_count(0);
    (is_empty && pulse % 2 == 1).then_some(pulse)
  }

  fn rests(&self) -> u64 {
    let began = Instant::now();
    loop {
      if let Some(pulse) = self.pulse() {
        return pulse;
      }
      self.is_patient(began, "the runtime rests");
      breathe(began);
    }
  }

  pub(super) fn catches_up(&self) {
    let began = Instant::now();
    while self.pulse().is_none() && began.elapsed() < Duration::from_secs(1) {
      breathe(began);
    }
  }

  fn quiet(&self) -> Quiet {
    let mut pulse = self.rests();
    loop {
      let (done, wait) = mpsc::channel();
      // Behind all that blocks, which can wake a task when it is over.
      self.runtime().spawn_blocking(move || done.send(()));
      self.comes(&wait);
      let before = std::mem::replace(&mut pulse, self.rests());
      if pulse == before {
        let moves = self.here.moves();
        return Quiet { pulse, moves };
      }
    }
  }

  fn passes(&self, what: impl Future<Output = ()> + Send + 'static) {
    let (done, wait) = mpsc::channel();
    self.runtime().spawn(async move {
      what.await;
      let _ = done.send(());
    });
    self.comes(&wait);
  }

  fn comes(&self, wait: &mpsc::Receiver<()>) {
    let came = wait.recv_timeout(PATIENCE);
    assert!(
      came.is_ok(),
      "the runtime does nothing any more\nThe runner was asked: {}",
      self.last_asked()
    );
  }

  pub fn last_asked(&self) -> String {
    let asked = lock(&self.here.asked);
    let last = asked.iter().skip(asked.len().saturating_sub(12));
    last
      .map(|ask| {
        let mut ask = format!("{ask:?}");
        if ask.len() > 200 {
          ask.truncate(ask.floor_char_boundary(200));
          ask.push('…');
        }
        format!("\n  {ask}")
      })
      .collect()
  }
}

struct Quiet {
  pulse: u64,
  moves: u64,
}

fn breathe(began: Instant) {
  match began.elapsed() < Duration::from_millis(1) {
    true => thread::yield_now(),
    false => thread::sleep(Duration::from_micros(500)),
  }
}

impl Drop for Stage {
  fn drop(&mut self) {
    if let Some(runtime) = self.runtime.take() {
      runtime.shutdown_background();
    }
  }
}

#[must_use = "it waits only as long as this is kept"]
pub struct Held(Option<Box<dyn FnOnce() + Send>>);

impl Held {
  fn new() -> (Self, watch::Receiver<bool>) {
    let (go, wait) = watch::channel(false);
    let held = Self(Some(Box::new(move || {
      go.send_replace(true);
    })));
    (held, wait)
  }

  pub fn go(self) {}
}

impl Drop for Held {
  fn drop(&mut self) {
    if let Some(go) = self.0.take() {
      go();
    }
  }
}

#[derive(Default)]
struct System {
  shown: Mutex<Vec<String>>,
  folders: Mutex<VecDeque<PathBuf>>,
  pictures: Mutex<VecDeque<Vec<PathBuf>>>,
}

impl Outside for System {
  fn show(&self, url: &Url) {
    lock(&self.shown).push(url.to_string());
  }

  fn folder(&self, _: &str, _: &WindowHandle) -> BoxFuture<'static, Option<PathBuf>> {
    let folder = lock(&self.folders).pop_front();
    Box::pin(async { folder })
  }

  fn pictures(&self, _: &WindowHandle) -> BoxFuture<'static, Vec<DroppedFile>> {
    let pictures = lock(&self.pictures).pop_front().unwrap_or_default();
    Box::pin(async { pictures.into_iter().map(DroppedFile::from_path).collect() })
  }

  fn is_on_a_screen(&self, place: &WindowPlace) -> bool {
    (0..2560).contains(&place.x) && (0..1440).contains(&place.y)
  }
}

pub(super) fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
