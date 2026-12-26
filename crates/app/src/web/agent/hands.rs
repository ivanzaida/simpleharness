use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::pages::{Refused, WhyNot};
use simpleharness_link::question::Who;
use simpleharness_ui::browser::At;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::marks::{Cursor, Does};
use simpleharness_ui::signals::{Truth, set};
use tokio::runtime::Handle;
use tokio::sync::watch;

use super::secrets::Secrets;
use super::trace::{Trace, site_of};
use crate::known::lock;

/// Whoever types looks at the keys in between.
pub const REST: Duration = Duration::from_secs(2);
/// The cursor sets out with the next frame, and arrives with one.
const TWO_FRAMES: Duration = Duration::from_millis(40);

/// Where both the person and an agent could be in the page, the person is.
pub struct Hands {
  clock: Clock,
  runtime: Handle,
  own: Weak<Hands>,
  truth: Truth<Kept, View>,
  shown: Shown,
  touches: AtomicU64,
  last_touch: Mutex<Option<Duration>>,
  is_watched: AtomicBool,
  acting: Mutex<Option<u64>>,
  trace: Mutex<Trace>,
  pub secrets: Secrets,
  /// One agent after the other.
  pub turn: tokio::sync::Mutex<()>,
  changes: watch::Sender<u64>,
  has_marks: AtomicBool,
  is_still: AtomicBool,
  is_signed_in: AtomicBool,
  tells: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

/// Each is by itself, so that nobody renders for what they do not show.
#[derive(Clone)]
pub struct Shown {
  pub is_shared: Signal<bool>,
  /// The name of the agent that has worked in the page last, as long as its turn runs.
  pub agent: Signal<Option<Arc<str>>>,
  pub at: Signal<At>,
  pub asks: Signal<Option<Asks>>,
  pub cursor: Signal<Option<Cursor>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asks {
  pub call: u64,
  pub agent: Arc<str>,
  pub words: Arc<str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shared {
  With,
  /// One of the person, for the site where it was when they let agents in.
  WithAt(String),
  Not,
}

struct Kept {
  shared: Shared,
  users: Vec<User>,
  /// Of the chat, as it was last told.
  turn: Option<u64>,
  is_taken_over: bool,
  is_touched: bool,
  asks: Option<Asks>,
  mark: Option<(Does, (f32, f32))>,
  presses: u64,
  is_closed: bool,
}

struct User {
  who: Who,
  /// `None` until the window has heard that its turn has begun.
  turn: Option<u64>,
  calls: Vec<u64>,
}

struct View {
  is_shared: bool,
  agent: Option<Arc<str>>,
  at: At,
  asks: Option<Asks>,
  cursor: Option<Cursor>,
}

/// Nobody but the agent was in the page when it was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Free(u64);

impl Kept {
  fn is_the_persons(&self) -> bool {
    self.is_taken_over || self.is_touched || self.asks.is_some() || self.shared == Shared::Not
  }

  fn agent(&self) -> Option<Arc<str>> {
    self.users.last().map(|user| user.who.agent.as_str().into())
  }

  fn view(&self) -> View {
    let agent = self.agent();
    let at = match (self.is_taken_over, self.is_touched) {
      (true, _) => At::Out,
      (_, true) => At::Waits,
      _ => At::Works,
    };
    let is_marked = !self.is_taken_over && self.asks.is_none();
    let mark = self.mark.filter(|_| is_marked);
    let cursor = agent.clone().zip(mark).map(|(agent, (does, at))| Cursor {
      agent,
      does: if self.is_touched { Does::Waits } else { does },
      at,
    });
    View {
      is_shared: self.shared != Shared::Not,
      agent,
      at,
      asks: self.asks.clone(),
      cursor,
    }
  }

  fn forgets_who_is_done(&mut self) {
    let now = self.turn;
    self.users.retain(|user| match user.turn {
      Some(own) => now == Some(own) || !user.calls.is_empty(),
      None => true,
    });
    if self.users.is_empty() {
      self.is_taken_over = false;
      self.mark = None;
    }
  }
}

impl Hands {
  pub fn new(clock: Clock, runtime: Handle, shared: Shared) -> Arc<Self> {
    let shown = Shown {
      is_shared: Signal::new(shared != Shared::Not),
      agent: Signal::new(None),
      at: Signal::new(At::Works),
      asks: Signal::new(None),
      cursor: Signal::new(None),
    };
    let kept = Kept {
      shared,
      users: Vec::new(),
      turn: None,
      is_taken_over: false,
      is_touched: false,
      asks: None,
      mark: None,
      presses: 0,
      is_closed: false,
    };
    let show = {
      let shown = shown.clone();
      move |view: View| {
        set(&shown.is_shared, view.is_shared);
        set(&shown.agent, view.agent);
        set(&shown.at, view.at);
        set(&shown.asks, view.asks);
        set(&shown.cursor, view.cursor);
      }
    };
    let mut trace = Trace::default();
    trace.is_heard(kept.shared != Shared::Not);
    Arc::new_cyclic(|own| Self {
      clock,
      runtime,
      own: own.clone(),
      truth: Truth::new(kept, Kept::view, show),
      shown,
      touches: AtomicU64::new(0),
      last_touch: Mutex::default(),
      is_watched: AtomicBool::new(false),
      acting: Mutex::default(),
      trace: Mutex::new(trace),
      secrets: Secrets::default(),
      turn: tokio::sync::Mutex::default(),
      changes: watch::Sender::new(0),
      has_marks: AtomicBool::new(false),
      is_still: AtomicBool::new(false),
      is_signed_in: AtomicBool::new(false),
      tells: OnceLock::new(),
    })
  }

  pub fn shown(&self) -> &Shown {
    &self.shown
  }

  fn change<R>(&self, change: impl FnOnce(&mut Kept) -> R) -> R {
    let answer = self.truth.change(|kept| {
      let answer = change(kept);
      self.trace().is_heard(!kept.is_the_persons());
      answer
    });
    self.changes.send_modify(|changes| *changes += 1);
    if let Some(tells) = self.tells.get() {
      tells();
    }
    answer
  }

  /// Only the first one that asks for it is told.
  pub fn tells(&self, changed: impl Fn() + Send + Sync + 'static) {
    let _ = self.tells.set(Box::new(changed));
  }

  /// The one that has worked there last is the last, each with whether it is in the middle of something.
  pub fn users(&self) -> Vec<(Who, bool)> {
    self.truth.look(|kept| {
      let users = kept.users.iter().map(|user| (user.who.clone(), !user.calls.is_empty()));
      users.collect()
    })
  }

  pub fn is_asking(&self) -> bool {
    self.truth.look(|kept| kept.asks.is_some())
  }

  fn trace(&self) -> MutexGuard<'_, Trace> {
    lock(&self.trace)
  }

  /// With each press, key and turn of the wheel, on the thread that hands it to the page.
  pub fn is_touched(&self) {
    let is_watched = {
      let mut last = lock(&self.last_touch);
      *last = Some(self.clock.passed());
      self.touches.fetch_add(1, Ordering::Relaxed);
      self.is_watched.swap(true, Ordering::Relaxed)
    };
    if !is_watched {
      self.change(|kept| kept.is_touched = true);
      if let Some(own) = self.own.upgrade() {
        self.runtime.spawn(rests(Arc::downgrade(&own), self.clock.clone()));
      }
    }
  }

  fn rest_left(&self) -> Option<Duration> {
    let mut last = lock(&self.last_touch);
    let left = REST.saturating_sub(self.clock.passed().saturating_sub((*last)?));
    if left.is_zero() {
      *last = None;
      self.is_watched.store(false, Ordering::Relaxed);
      return None;
    }
    Some(left)
  }

  pub fn is_in_hand(&self) -> bool {
    self
      .truth
      .look(|kept| kept.is_taken_over || kept.is_touched || kept.asks.is_some())
  }

  pub fn takes_over(&self, takes: bool) {
    self.touches.fetch_add(1, Ordering::Relaxed);
    self.change(|kept| kept.is_taken_over = takes && !kept.users.is_empty());
  }

  pub fn is_taken_over(&self) -> bool {
    self.truth.look(|kept| kept.is_taken_over)
  }

  pub fn shares(&self, shared: Shared) {
    self.touches.fetch_add(1, Ordering::Relaxed);
    self.change(|kept| {
      if shared == Shared::Not {
        kept.users.clear();
        kept.asks = None;
        kept.forgets_who_is_done();
      }
      kept.shared = shared;
    });
  }

  pub fn is_shared(&self) -> bool {
    self.truth.look(|kept| kept.shared != Shared::Not)
  }

  pub fn is_let_in(&self) -> bool {
    self.truth.look(|kept| matches!(kept.shared, Shared::WithAt(_)))
  }

  pub fn is_closed(&self) {
    self.touches.fetch_add(1, Ordering::Relaxed);
    self.change(|kept| {
      kept.is_closed = true;
      kept.users.clear();
      kept.asks = None;
      kept.forgets_who_is_done();
    });
  }

  /// Says whether it may.
  pub fn goes_to(&self, address: &str) -> bool {
    let Some(site) = site_of(address) else { return true };
    let is_kept = self.truth.look(|kept| match &kept.shared {
      Shared::WithAt(own) => *own != site,
      _ => false,
    });
    if is_kept {
      if self.is_acting() {
        self.trace().refuses(Refused::Site(site));
        return false;
      }
      // Before it is there: nothing of that site is for an agent.
      self.shares(Shared::Not);
    }
    self.trace().goes_to(address);
    true
  }

  pub fn is_at(&self, address: &str) {
    self.trace().is_at(address);
  }

  /// By the dialog of HTTP.
  pub fn has_signed_in(&self) {
    self.is_signed_in.store(true, Ordering::Relaxed);
  }

  pub fn is_signed_in(&self) -> bool {
    self.is_signed_in.load(Ordering::Relaxed)
  }

  pub fn complains(&self, text: &str) {
    let text = self.secrets.hide_while_it_is_typed(text);
    self.trace().complains(&text);
  }

  /// What an agent has set off, as long as the person has not come in since.
  pub fn is_acting(&self) -> bool {
    let since = *lock(&self.acting);
    since.is_some_and(|touches| touches == self.touches.load(Ordering::Relaxed))
  }

  pub fn refuses(&self, what: Refused) {
    self.trace().refuses(what);
  }

  /// `None` while the person has it. `asks` is whether the page itself waits for them.
  pub fn is_free(&self, asks: bool) -> Option<Free> {
    let (touches, is_touched) = {
      let last = lock(&self.last_touch);
      (self.touches.load(Ordering::Relaxed), last.is_some())
    };
    let is_free = self.truth.look(|kept| !kept.is_the_persons() && !kept.is_closed);
    (is_free && !is_touched && !asks).then_some(Free(touches))
  }

  pub fn is_still_free(&self, free: Free) -> bool {
    self.touches.load(Ordering::Relaxed) == free.0
  }

  pub async fn is_free_no_more(&self, free: Free) {
    let mut changes = self.changes.subscribe();
    while self.is_still_free(free) {
      // The sender is in here, so it cannot be gone.
      let _ = changes.changed().await;
    }
  }

  pub fn changes(&self) -> watch::Receiver<u64> {
    self.changes.subscribe()
  }

  /// Ends once no agent may be there any more.
  pub async fn is_over(&self) -> WhyNot {
    let mut changes = self.changes.subscribe();
    loop {
      let why = self.truth.look(|kept| match (kept.is_closed, &kept.shared) {
        (true, _) => Some(WhyNot::Closed),
        (_, Shared::Not) => Some(WhyNot::OnlyTheirs),
        _ => None,
      });
      if let Some(why) = why {
        return why;
      }
      // The sender is in here, so it cannot be gone.
      let _ = changes.changed().await;
    }
  }

  /// `None` if no agent may be there.
  pub fn is_used_by(self: &Arc<Self>, who: &Who, call: u64, turn: Option<u64>) -> Option<Using> {
    let is_let_in = self.change(|kept| {
      if kept.shared == Shared::Not || kept.is_closed {
        return false;
      }
      kept.turn = turn.or(kept.turn);
      let at = kept.users.iter().position(|user| user.who == *who);
      let mut user = at.map(|at| kept.users.remove(at)).unwrap_or_else(|| User {
        who: who.clone(),
        turn,
        calls: Vec::new(),
      });
      user.turn = turn.or(user.turn);
      user.calls.push(call);
      kept.users.push(user);
      true
    });
    is_let_in.then(|| Using {
      hands: self.clone(),
      call,
    })
  }

  /// Which turn runs now, if one does. What was done in one before is over.
  pub fn turn_is(&self, now: Option<u64>) {
    let is_known = self.truth.look(|kept| {
      let is_awaited = kept.users.iter().any(|user| user.turn.is_none());
      kept.turn == now && !is_awaited
    });
    if is_known {
      return;
    }
    self.change(|kept| {
      kept.turn = now;
      match now {
        Some(_) => kept.users.iter_mut().for_each(|user| user.turn = user.turn.or(now)),
        None => kept.users.retain(|user| user.turn.is_some() || !user.calls.is_empty()),
      }
      kept.forgets_who_is_done();
    });
  }

  pub fn is_lost_by_all(&self) {
    self.change(|kept| {
      kept.users.clear();
      kept.asks = None;
      kept.forgets_who_is_done();
    });
  }

  /// `false` while another one asks there.
  pub fn asks(&self, asks: Asks) -> bool {
    self.touches.fetch_add(1, Ordering::Relaxed);
    self.change(|kept| {
      let is_free = kept.asks.is_none();
      if is_free {
        kept.asks = Some(asks);
      }
      is_free
    })
  }

  pub fn begins_to_act(self: &Arc<Self>, free: Free) -> Acting {
    *lock(&self.acting) = Some(free.0);
    Acting(self.clone())
  }

  /// How long the cursor takes to get there.
  pub fn moves_to(&self, at: (f32, f32)) -> Duration {
    let from = self.change(|kept| kept.mark.replace((Does::Moves, at)).map(|(_, from)| from));
    let is_still = self.is_still.load(Ordering::Relaxed);
    match from {
      _ if !self.has_marks.load(Ordering::Relaxed) => Duration::ZERO,
      // It has to have been there before it presses, or its rings do not play.
      None => TWO_FRAMES,
      Some(from) if from != at && !is_still => Cursor::glide(from, at) + TWO_FRAMES,
      Some(_) => Duration::ZERO,
    }
  }

  pub fn presses(&self, at: (f32, f32)) {
    self.change(|kept| {
      kept.presses += 1;
      kept.mark = Some((Does::Presses(kept.presses), at));
    });
  }

  pub fn does(&self, does: Does, at: (f32, f32)) {
    self.change(|kept| kept.mark = Some((does, at)));
  }

  pub fn mark_is_at(&self) -> Option<(f32, f32)> {
    self.truth.look(|kept| kept.mark.map(|(_, at)| at))
  }

  /// Without marks on the screen nobody has to wait for them.
  pub fn has_marks(&self, has: bool, is_still: bool) {
    self.has_marks.store(has, Ordering::Relaxed);
    self.is_still.store(is_still, Ordering::Relaxed);
  }

  pub fn with_trace<T>(&self, look: impl FnOnce(&mut Trace) -> T) -> T {
    look(&mut self.trace())
  }
}

async fn rests(hands: Weak<Hands>, clock: Clock) {
  loop {
    let left = match hands.upgrade() {
      Some(hands) => hands.rest_left(),
      None => return,
    };
    match left {
      Some(left) => clock.after(left).await,
      None => break,
    }
  }
  if let Some(hands) = hands.upgrade() {
    // The next touch can have come since, and has its own watcher then.
    hands.change(|kept| kept.is_touched = hands.is_watched.load(Ordering::Relaxed));
  }
}

/// As long as it is there, the agent is in the middle of something there.
pub struct Using {
  hands: Arc<Hands>,
  call: u64,
}

impl Drop for Using {
  fn drop(&mut self) {
    let call = self.call;
    self.hands.change(|kept| {
      kept
        .users
        .iter_mut()
        .for_each(|user| user.calls.retain(|own| *own != call));
      kept.asks = kept.asks.take().filter(|asks| asks.call != call);
      kept.forgets_who_is_done();
    });
  }
}

/// What the page wants meanwhile is refused, and told to the agent.
pub struct Acting(Arc<Hands>);

impl Drop for Acting {
  fn drop(&mut self) {
    *lock(&self.0.acting) = None;
  }
}
