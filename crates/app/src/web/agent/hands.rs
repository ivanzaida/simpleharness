use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::Duration;

use lurq::core::Signal;
use simpleharness_link::pages::{PersonHas, Refused, WhyNot};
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

pub struct Hands {
  clock: Clock,
  runtime: Handle,
  own: Weak<Hands>,
  truth: Truth<Kept, View>,
  shown: Shown,
  touches: AtomicU64,
  last_touch: Mutex<Option<Duration>>,
  is_watched: AtomicBool,
  were_an_agents_last: AtomicBool,
  an_agent_has_led_the_focus_away: AtomicBool,
  acting: Mutex<Option<(Free, Arc<Way>)>>,
  led: Mutex<Option<Led>>,
  trace: Mutex<Trace>,
  pub secrets: Secrets,
  pub one_agent_at_a_time: tokio::sync::Mutex<()>,
  changes: watch::Sender<u64>,
  has_marks: AtomicBool,
  is_still: AtomicBool,
  tells: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

/// Each is by itself, so that nobody renders for what they do not show.
#[derive(Clone)]
pub struct Shown {
  pub is_shared: Signal<bool>,
  /// Also between two calls, as long as the turn runs.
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
  OnlyAt(String),
  Not,
}

struct Kept {
  shared: Shared,
  users: Vec<User>,
  over: Over,
  is_taken_over: bool,
  is_touched: bool,
  asks: Option<Asks>,
  because: Vec<Because>,
  mark: Option<(Does, (f32, f32))>,
  presses: u64,
  is_closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Because {
  AsksThePerson,
  HasSomethingOpen,
  /// Only what would take it from them waits then, and all else goes on.
  HasTheirFocus,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Over {
  pub before: u64,
  /// Helpers go on after their turn.
  pub but_for: Vec<u64>,
}

impl Over {
  fn has(&self, turn: u64) -> bool {
    turn < self.before && !self.but_for.contains(&turn)
  }
}

/// Of one call, and gone with it: what was refused on its way no other one hears.
#[derive(Default)]
pub struct Way(OnceLock<Option<String>>);

impl Way {
  /// The other site, or `None` within if the person had the page since: where it led then is not for the agent.
  pub fn refused(&self) -> Option<&Option<String>> {
    self.0.get()
  }
}

/// By an agent. A redirect can come long after the act was given up, and nothing says that it is one.
struct Led {
  /// Of a page of the person: the site that it may not leave on this way.
  within: Option<String>,
  way: Arc<Way>,
}

impl Led {
  fn may_not_go_to(&self, site: &str) -> bool {
    self.within.as_ref().is_some_and(|own| own != site)
  }
}

struct User {
  who: Who,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Free(u64);

pub struct UserNow {
  pub who: Who,
  pub is_at_it: bool,
}

impl Kept {
  fn is_the_persons(&self) -> bool {
    self.is_taken_over || self.is_touched || self.asks.is_some() || self.shared == Shared::Not
  }

  fn is_kept_out(&self) -> bool {
    self.because.iter().any(|because| *because != Because::HasTheirFocus)
  }

  fn agent(&self) -> Option<Arc<str>> {
    self.users.last().map(|user| user.who.agent.as_str().into())
  }

  fn view(&self) -> View {
    let agent = self.agent();
    let at = match self {
      _ if self.is_taken_over => At::Out,
      _ if self.because.contains(&Because::AsksThePerson) => At::WaitsForAnswer,
      _ if self.is_touched || !self.because.is_empty() => At::Waits,
      _ => At::Works,
    };
    let waits = matches!(at, At::Waits | At::WaitsForAnswer);
    let is_marked = !self.is_taken_over && self.asks.is_none();
    let mark = self.mark.filter(|_| is_marked);
    let cursor = agent.clone().zip(mark).map(|(agent, (does, at))| Cursor {
      agent,
      does: if waits { Does::Waits } else { does },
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
    let over = &self.over;
    let is_running = |turn: Option<u64>| turn.is_some_and(|turn| !over.has(turn));
    self
      .users
      .retain(|user| is_running(user.turn) || !user.calls.is_empty());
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
      over: Over::default(),
      is_taken_over: false,
      is_touched: false,
      asks: None,
      because: Vec::new(),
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
      were_an_agents_last: AtomicBool::new(false),
      an_agent_has_led_the_focus_away: AtomicBool::new(false),
      acting: Mutex::default(),
      led: Mutex::default(),
      trace: Mutex::new(trace),
      secrets: Secrets::default(),
      one_agent_at_a_time: tokio::sync::Mutex::default(),
      changes: watch::Sender::new(0),
      has_marks: AtomicBool::new(false),
      is_still: AtomicBool::new(false),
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
    self.wakes_who_waits();
    if let Some(tells) = self.tells.get() {
      tells();
    }
    answer
  }

  fn wakes_who_waits(&self) {
    self.changes.send_modify(|changes| *changes += 1);
  }

  /// Only the first one that asks for it is told.
  pub fn tells(&self, changed: impl Fn() + Send + Sync + 'static) {
    let _ = self.tells.set(Box::new(changed));
  }

  pub fn users_by_last_use(&self) -> Vec<UserNow> {
    self.truth.look(|kept| {
      let users = kept.users.iter().map(|user| UserNow {
        who: user.who.clone(),
        is_at_it: !user.calls.is_empty(),
      });
      users.collect()
    })
  }

  pub fn is_asking(&self) -> bool {
    self.truth.look(|kept| kept.asks.is_some())
  }

  /// Where they have taken it over, nothing in the chat asks them for it.
  pub fn waits_for_the_person(&self) -> bool {
    let is_asked = |kept: &Kept| kept.asks.is_some() || !(kept.is_taken_over || kept.because.is_empty());
    self.truth.look(is_asked)
  }

  fn trace(&self) -> MutexGuard<'_, Trace> {
    lock(&self.trace)
  }

  /// On the thread that hands a key to the page, so it must not wait.
  pub fn is_touched(&self) {
    self.is_used(|own| own.were_an_agents_last.store(false, Ordering::Relaxed));
  }

  pub fn is_pressed_or_written_in(&self) {
    self.is_used(|own| {
      own.were_an_agents_last.store(false, Ordering::Relaxed);
      own.an_agent_has_led_the_focus_away.store(false, Ordering::Relaxed);
    });
  }

  /// What a press of an agent opens is still not for the person then.
  pub fn is_come_to_with_the_keyboard(&self, leads_the_focus_back: impl FnOnce()) {
    if self.is_used(|own| own.an_agent_has_led_the_focus_away.swap(false, Ordering::Relaxed)) {
      leads_the_focus_back();
    }
  }

  fn is_used<T>(&self, notes: impl FnOnce(&Self) -> T) -> T {
    let (is_watched, noted) = {
      let mut last = lock(&self.last_touch);
      *last = Some(self.clock.passed());
      self.touches.fetch_add(1, Ordering::Relaxed);
      (self.is_watched.swap(true, Ordering::Relaxed), notes(self))
    };
    if !is_watched {
      self.change(|kept| kept.is_touched = true);
      if let Some(own) = self.own.upgrade() {
        self.runtime.spawn(rests(Arc::downgrade(&own), self.clock.clone()));
      }
    }
    noted
  }

  pub fn is_left_by_the_keyboard(&self) {
    self.wakes_who_waits();
  }

  pub fn has_the_focus_where_the_person_left_it(&self) -> bool {
    !self.an_agent_has_led_the_focus_away.load(Ordering::Relaxed)
  }

  pub fn takes_the_focus_if_still_free(&self, free: Free) -> bool {
    let _no_touch_meanwhile = lock(&self.last_touch);
    let is_free = self.is_still_free(free);
    if is_free {
      self.an_agent_has_led_the_focus_away.store(true, Ordering::Relaxed);
    }
    is_free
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

  /// Where the page goes meanwhile the person has not led it.
  pub fn keeps_agents_out(self: &Arc<Self>, because: Because) -> KeptOut {
    if because != Because::HasTheirFocus {
      self.touches.fetch_add(1, Ordering::Relaxed);
    }
    self.change(|kept| kept.because.push(because));
    KeptOut {
      hands: self.clone(),
      because,
    }
  }

  /// `None` where the person knows of it: they have taken the page over, are at it or are asked in the chat already.
  pub fn waits_until(&self) -> Option<PersonHas> {
    self.truth.look(|kept| match kept {
      _ if kept.is_the_persons() => None,
      _ if kept.because.contains(&Because::AsksThePerson) => Some(PersonHas::AnsweredThePage),
      _ if kept.is_kept_out() => Some(PersonHas::LeftThePage),
      _ => None,
    })
  }

  /// What the chat asks for stays there over a touch, but not once something else has to be done for it.
  pub fn still_waits_until(&self, has: PersonHas) -> bool {
    self.truth.look(|kept| {
      let is_for_this = !kept.is_taken_over && kept.asks.is_none();
      is_for_this && (has == PersonHas::LeftThePage || kept.because.contains(&Because::AsksThePerson))
    })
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

  /// Where the person sends a page of theirs its address says at once, before the page itself has gone.
  pub fn is_shared_at(&self, address: &str) -> bool {
    self.truth.look(|kept| match &kept.shared {
      Shared::With => true,
      Shared::OnlyAt(own) => site_of(address).as_ref() == Some(own),
      Shared::Not => false,
    })
  }

  pub fn is_let_in(&self) -> bool {
    self.truth.look(|kept| matches!(kept.shared, Shared::OnlyAt(_)))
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

  pub fn may_go_to(&self, address: &str, is_led_by_the_person: bool) -> bool {
    let Some(site) = site_of(address) else { return true };
    let is_acting = self.is_acting();
    let led_elsewhere = lock(&self.led).take_if(|led| led.may_not_go_to(&site));
    let is_kept = self.truth.look(|kept| match &kept.shared {
      Shared::OnlyAt(own) => *own != site,
      _ => false,
    });
    if is_kept || led_elsewhere.is_some() {
      let way = led_elsewhere.map(|led| led.way);
      if let Some(way) = way.or_else(|| self.way().filter(|_| is_acting)) {
        // One way is refused once, and what came first says why.
        let _ = way.0.set(is_acting.then_some(site));
        return false;
      }
      // Before it is there: nothing of that site is for an agent.
      self.shares(Shared::Not);
    }
    if is_acting {
      self.leads_the_page();
    }
    // Who only scrolls has not led it there. Of a page that is theirs altogether nothing is told.
    let is_theirs = self
      .truth
      .look(|kept| kept.is_taken_over || kept.asks.is_some() || kept.shared == Shared::Not);
    self.trace().goes_to(address, is_led_by_the_person || is_theirs);
    true
  }

  pub fn leads_the_page(&self) {
    let within = self.truth.look(|kept| match &kept.shared {
      Shared::OnlyAt(own) => Some(own.clone()),
      _ => None,
    });
    let way = self.way().unwrap_or_default();
    *lock(&self.led) = Some(Led { within, way });
  }

  fn way(&self) -> Option<Arc<Way>> {
    lock(&self.acting).as_ref().map(|(_, way)| way.clone())
  }

  /// Where it was sent nothing has come yet.
  pub fn is_led(&self) -> bool {
    lock(&self.led).is_some()
  }

  pub fn leads_the_page_no_more(&self) {
    *lock(&self.led) = None;
  }

  pub fn is_at(&self, address: &str) {
    self.trace().is_at(address);
  }

  pub fn complains(&self, text: &str) {
    let text = self.secrets.hide_while_it_is_typed(text);
    self.trace().complains(&text);
  }

  pub fn is_acting(&self) -> bool {
    let since = lock(&self.acting).as_ref().map(|(free, _)| *free);
    since.is_some_and(|free| self.is_still_free(free))
  }

  pub fn were_an_agents_last(&self) -> bool {
    self.were_an_agents_last.load(Ordering::Relaxed)
  }

  pub fn refuses(&self, what: Refused) {
    self.trace().refuses(what);
  }

  pub fn is_free(&self) -> Option<Free> {
    let (touches, is_touched) = {
      let last = lock(&self.last_touch);
      (self.touches.load(Ordering::Relaxed), last.is_some())
    };
    let is_free = self
      .truth
      .look(|kept| !kept.is_the_persons() && !kept.is_kept_out() && !kept.is_closed);
    (is_free && !is_touched).then_some(Free(touches))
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

  pub fn may_be_used_by(self: &Arc<Self>, who: &Who, call: u64, turn: Option<u64>) -> Option<Using> {
    let is_let_in = self.change(|kept| {
      if kept.shared == Shared::Not || kept.is_closed {
        return false;
      }
      // This can come before the end of the turn before is in the list of chats. A helper can go on after that.
      if who.helper.is_none() {
        kept
          .users
          .retain(|user| user.who.helper.is_some() || user.turn >= turn || !user.calls.is_empty());
      }
      kept.forgets_who_is_done();
      let at = kept.users.iter().position(|user| user.who == *who);
      let mut user = at.map(|at| kept.users.remove(at)).unwrap_or_else(|| User {
        who: who.clone(),
        turn,
        calls: Vec::new(),
      });
      user.turn = turn;
      user.calls.push(call);
      kept.users.push(user);
      true
    });
    is_let_in.then(|| Using {
      hands: self.clone(),
      call,
    })
  }

  pub fn are_over(&self, over: &Over) {
    if self.truth.look(|kept| kept.over == *over) {
      return;
    }
    self.change(|kept| {
      kept.over = over.clone();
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

  /// Only what is done counts as a change, or whoever waits for one would wake itself.
  pub fn asks_unless_another_does(&self, asks: Asks) -> bool {
    if self.is_asking() {
      return false;
    }
    self.touches.fetch_add(1, Ordering::Relaxed);
    self.change(|kept| {
      let is_free = kept.asks.is_none();
      if is_free {
        kept.asks = Some(asks);
      }
      is_free
    })
  }

  pub fn begins_to_act(self: &Arc<Self>, free: Free, way: &Arc<Way>) -> Acting {
    *lock(&self.acting) = Some((free, way.clone()));
    let last_touch = lock(&self.last_touch);
    self
      .were_an_agents_last
      .store(self.is_still_free(free), Ordering::Relaxed);
    drop(last_touch);
    Acting(self.clone())
  }

  pub fn glides_to(&self, at: (f32, f32)) -> Duration {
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

#[must_use = "the call is over once this is dropped"]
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

#[must_use = "agents go on once this is dropped"]
pub struct KeptOut {
  hands: Arc<Hands>,
  because: Because,
}

impl Drop for KeptOut {
  fn drop(&mut self) {
    self.hands.change(|kept| {
      let own = kept.because.iter().position(|because| *because == self.because);
      own.map(|own| kept.because.swap_remove(own));
    });
  }
}

#[must_use = "the act is over once this is dropped"]
pub struct Acting(Arc<Hands>);

impl Drop for Acting {
  fn drop(&mut self) {
    *lock(&self.0.acting) = None;
    // Of an act that nobody has waited for to its end the next one does not tell.
    self.0.trace().forgets_what_happened();
  }
}
