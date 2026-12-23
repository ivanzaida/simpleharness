use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use jiff::civil::DateTime;
use jiff::tz::{TimeZone, offset};
use tokio::runtime::{Builder, Handle, Runtime};

use crate::clock::Clock;

pub const PATIENCE: Duration = Duration::from_secs(20);

/// `Clock::gather` takes 16 ms, and nothing else in the window takes real time.
const LONGER_THAN_GATHERING: Duration = Duration::from_millis(18);

/// The thread of the runtime wakes up for a task that waits, for its timer and when that is over, and sleeps again each time.
const FOR_ONE_WAIT: u64 = 6;

pub fn now() -> u64 {
  time("2026-03-12 14:20")
}

pub fn zone() -> TimeZone {
  TimeZone::fixed(offset(1))
}

pub fn time(time: &str) -> u64 {
  let time: DateTime = time.parse().expect("it is a day and a time");
  let time = time.to_zoned_datetime(zone()).expect("this zone has every time once");
  u64::try_from(time.timestamp().as_millisecond()).expect("it is after 1970")
}

pub struct Backstage {
  pub clock: Clock,
  moment: Mutex<Instant>,
  runtime: Option<Runtime>,
  shown: Arc<Mutex<Vec<String>>>,
  moves: Box<dyn Fn() -> u64 + Send + Sync>,
  says: Box<dyn Fn() -> String + Send + Sync>,
}

impl Default for Backstage {
  fn default() -> Self {
    Self::new()
  }
}

impl Backstage {
  pub fn new() -> Self {
    Self::with(Clock::standing(now(), zone()), || 0, String::new)
  }

  /// `moves` is another number once something has gone on that the tasks alone do not show. `says` is told with whatever has
  /// not come in time.
  pub fn with(
    clock: Clock,
    moves: impl Fn() -> u64 + Send + Sync + 'static,
    says: impl Fn() -> String + Send + Sync + 'static,
  ) -> Self {
    // With one thread for the tasks it can be seen whether all of them rest, and what one sends another comes in a certain
    // order. With one for what blocks, that comes in order.
    let runtime = Builder::new_multi_thread()
      .worker_threads(1)
      .max_blocking_threads(1)
      .enable_all()
      .build()
      .expect("a runtime can be made");
    Self {
      clock,
      moment: Mutex::new(Instant::now()),
      runtime: Some(runtime),
      shown: Arc::default(),
      moves: Box::new(moves),
      says: Box::new(says),
    }
  }

  pub fn at(&self, moment: &str) {
    self.clock.set(time(moment), zone());
  }

  pub fn wait(&self, time: Duration) {
    self.clock.pass(time);
    *lock(&self.moment) += time;
  }

  /// That of lurq's timers, which goes on with the clock.
  pub fn moment(&self) -> Instant {
    *lock(&self.moment)
  }

  pub fn shown(&self) -> Vec<String> {
    lock(&self.shown).clone()
  }

  pub fn browser(&self) -> impl Fn(&str) + Send + Sync + 'static {
    let shown = self.shown.clone();
    move |url| lock(&shown).push(url.to_owned())
  }

  pub fn runtime(&self) -> Handle {
    let runtime = self.runtime.as_ref().expect("it is there until this is dropped");
    runtime.handle().clone()
  }

  #[track_caller]
  pub fn block_on<T>(&self, what: impl Future<Output = T>) -> T {
    let done = self
      .runtime()
      .block_on(async { tokio::time::timeout(PATIENCE, what).await });
    match done {
      Ok(done) => done,
      Err(_) => panic!("it has not ended after {PATIENCE:?}{}", (self.says)()),
    }
  }

  #[track_caller]
  pub fn until(&self, what: &str, mut holds: impl FnMut() -> bool) {
    let began = Instant::now();
    while !holds() {
      self.is_patient(began, what);
      thread::sleep(Duration::from_millis(1));
    }
    self.catches_up();
  }

  #[track_caller]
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

  #[track_caller]
  pub(super) fn is_patient(&self, began: Instant, what: &str) {
    assert!(
      began.elapsed() < PATIENCE,
      "still not after {PATIENCE:?}: {what}{}",
      (self.says)()
    );
  }

  pub(super) fn says(&self) -> String {
    (self.says)()
  }

  pub(super) fn pulse(&self) -> Option<u64> {
    let metrics = self.runtime().metrics();
    // First of all: a task from elsewhere is counted here until the thread is awake.
    let is_empty = metrics.global_queue_depth() == 0;
    let pulse = metrics.worker_park_unpark_count(0);
    (is_empty && pulse % 2 == 1).then_some(pulse)
  }

  #[track_caller]
  pub fn rests(&self) -> u64 {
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

  #[track_caller]
  fn quiet(&self) -> Quiet {
    let mut pulse = self.rests();
    loop {
      let (done, wait) = mpsc::channel();
      // Behind all that blocks, which can wake a task when it is over.
      self.runtime().spawn_blocking(move || done.send(()));
      self.comes(&wait);
      let before = std::mem::replace(&mut pulse, self.rests());
      if pulse == before {
        let moves = (self.moves)();
        return Quiet { pulse, moves };
      }
    }
  }

  #[track_caller]
  fn passes(&self, what: impl Future<Output = ()> + Send + 'static) {
    let (done, wait) = mpsc::channel();
    self.runtime().spawn(async move {
      what.await;
      let _ = done.send(());
    });
    self.comes(&wait);
  }

  #[track_caller]
  fn comes(&self, wait: &mpsc::Receiver<()>) {
    let came = wait.recv_timeout(PATIENCE);
    assert!(came.is_ok(), "the runtime does nothing any more{}", (self.says)());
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

impl Drop for Backstage {
  fn drop(&mut self) {
    if let Some(runtime) = self.runtime.take() {
      runtime.shutdown_background();
    }
  }
}

pub(super) fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
