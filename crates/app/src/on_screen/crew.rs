use std::sync::Arc;
use std::time::{Duration, Instant};

use simpleharness_link::chat::ChatId;
use simpleharness_link::on_screen::{Act, Asks, AtWork, Order, Point, Who};
use simpleharness_ui::marks::{Does, Says};

use super::hand::{Hand, Moment};

const SAID_TO_BE_STOPPED: Duration = Duration::from_secs(3);
const WHOLE: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Crew {
  pub all: Vec<Worker>,
}

pub struct Worker {
  pub who: Who,
  pub agent: Arc<str>,
  pub chat: ChatId,
  pub chat_name: Arc<str>,
  least_recently_used_first: Vec<Used>,
  /// Also once its window is closed, for it is at work until it ends, and that has to be seen.
  last_app: Option<Arc<str>>,
  hand: Option<Hand>,
  starts: Option<Arc<str>>,
  has_the_mouse: bool,
  waits_for_the_person: bool,
  agent_with_the_mouse: Option<Arc<str>>,
  asks: Option<Asks>,
  stopped: Option<Instant>,
  /// With no window in sight it is the one where the last was.
  monitors: Vec<isize>,
  says: Option<(Says, Instant)>,
}

struct Used {
  window: i64,
  process: Option<u32>,
}

impl Crew {
  pub fn hears(&mut self, order: Order, moment: &Moment) {
    match order {
      Order::Begins(worker) => self.begins(worker),
      Order::Ends { who } => self.all.retain(|worker| worker.who != who),
      Order::Does { who, act } => self.with(who, |worker| worker.does(act, moment)),
      Order::WaitsForTheMouse { who, has } => {
        self.with(who, |worker| worker.agent_with_the_mouse = Some(has.into()));
      }
      Order::Asks { who, what } => self.with(who, |worker| worker.asks = what),
      Order::Stopped { who } => self.with(who, |worker| worker.is_stopped(moment.now)),
      Order::Theme(_) => {}
    }
  }

  fn begins(&mut self, new: AtWork) {
    let known = self.all.iter_mut().find(|worker| worker.who == new.who);
    match known {
      Some(worker) if worker.stopped.is_none() => {
        worker.agent = new.agent.into();
        worker.chat = new.chat;
        worker.chat_name = new.chat_name.into();
      }
      Some(worker) => *worker = Worker::new(new),
      None => self.all.push(Worker::new(new)),
    }
  }

  /// What the hands still say of one that was stopped changes nothing any more.
  fn with(&mut self, who: Who, does: impl FnOnce(&mut Worker)) {
    let worker = self.all.iter_mut().find(|worker| worker.who == who);
    if let Some(worker) = worker.filter(|worker| worker.stopped.is_none()) {
      does(worker);
    }
  }

  pub fn windows(&self) -> Vec<i64> {
    let hands = self.all.iter().filter_map(|worker| worker.hand.as_ref());
    let used = self.all.iter().flat_map(|worker| &worker.least_recently_used_first);
    let mut windows: Vec<i64> = used.map(|used| used.window).chain(hands.map(Hand::window)).collect();
    windows.sort_unstable();
    windows.dedup();
    windows
  }

  pub fn settle(&mut self, moment: &Moment) {
    self.all.retain(|worker| {
      let is_over = |since: Instant| moment.now.saturating_duration_since(since) >= SAID_TO_BE_STOPPED;
      !worker.stopped.is_some_and(is_over)
    });
    for worker in &mut self.all {
      worker.settles(moment);
    }
  }

  pub fn is_on_its_way(&self, now: Instant) -> bool {
    let mut hands = self.all.iter().filter_map(|worker| worker.hand.as_ref());
    hands.any(|hand| hand.is_on_its_way(now) || hand.is_new(now))
  }

  pub fn has_the_mouse(&self) -> bool {
    self.all.iter().any(|worker| worker.has_the_mouse)
  }
}

impl Worker {
  fn new(worker: AtWork) -> Self {
    Self {
      who: worker.who,
      agent: worker.agent.into(),
      chat: worker.chat,
      chat_name: worker.chat_name.into(),
      least_recently_used_first: Vec::new(),
      last_app: None,
      hand: None,
      starts: None,
      has_the_mouse: false,
      waits_for_the_person: false,
      agent_with_the_mouse: None,
      asks: None,
      stopped: None,
      monitors: Vec::new(),
      says: None,
    }
  }

  fn does(&mut self, act: Act, moment: &Moment) {
    self.agent_with_the_mouse = None;
    match act {
      Act::Starts { app } => self.starts = Some(app.into()),
      Act::Uses { window, app } => {
        self.starts = None;
        self.last_app = Some(app.into());
        self.least_recently_used_first.retain(|used| used.window != window);
        self.least_recently_used_first.push(Used {
          window,
          process: moment.view.windows.get(&window).map(|seen| seen.process),
        });
      }
      Act::Goes { window, to } => {
        let hand = self.hand.get_or_insert_with(|| Hand::appears(moment, window, to));
        hand.does = Does::Moves;
        hand.goes(moment, window, to);
      }
      Act::Presses { window, at, number } => {
        let hand = self.hand.get_or_insert_with(|| Hand::appears(moment, window, at));
        hand.does = Does::Presses(number);
        hand.is_at(moment, window, at);
      }
      Act::Types { window, at } => self.stays(moment, window, at, Does::Types),
      Act::Scrolls { window, at } => self.stays(moment, window, at, Does::Scrolls),
      Act::Drags { window, way, lasts } => {
        let Some(first) = way.first() else { return };
        let hand = self.hand.get_or_insert_with(|| Hand::appears(moment, window, *first));
        hand.drags(moment, window, &way, lasts);
      }
      Act::Rests => {
        self.starts = None;
        if let Some(hand) = &mut self.hand {
          hand.does = Does::Moves;
        }
      }
      Act::HasTheMouse(has) => self.has_the_mouse = has,
      Act::WaitsForThePerson(waits) => self.waits_for_the_person = waits,
    }
  }

  fn stays(&mut self, moment: &Moment, window: i64, at: Option<Point>, does: Does) {
    let stands_there = self.hand.as_ref().is_some_and(|hand| hand.window() == window);
    let middle = || {
      let place = moment.view.windows.get(&window)?.place;
      Some(Point {
        x: place.left + place.width() / 2,
        y: place.top + place.height() / 2,
      })
    };
    // Nobody knows where in the window it types, if it has not been there before.
    let Some(at) = at.or_else(|| if stands_there { None } else { middle() }) else {
      if let Some(hand) = &mut self.hand {
        hand.does = does;
      }
      return;
    };
    let hand = self.hand.get_or_insert_with(|| Hand::appears(moment, window, at));
    hand.goes(moment, window, at);
    hand.does = does;
  }

  fn is_stopped(&mut self, now: Instant) {
    self.stopped = Some(now);
    self.least_recently_used_first.clear();
    self.hand = None;
  }

  fn settles(&mut self, moment: &Moment) {
    let view = moment.view;
    // Windows gives the number of a window that is gone to another one some day.
    let is_there = |window: i64, process: Option<u32>| {
      let seen = view.windows.get(&window);
      seen.is_some_and(|seen| process.is_none_or(|process| process == seen.process))
    };
    self
      .least_recently_used_first
      .retain(|used| is_there(used.window, used.process));
    // A menu goes with the press on it, and what it stood over is still used.
    let is_used = |window: i64| self.least_recently_used_first.iter().any(|used| used.window == window);
    self.hand.take_if(|hand| {
      if view.in_sight(hand.window()).is_some() || is_used(hand.window()) {
        return false;
      }
      let last = hand.must_stay_free(view).pop();
      let below = self
        .least_recently_used_first
        .iter()
        .rev()
        .map(|used| used.window)
        .find(|window| {
          let seen = view.in_sight(*window);
          seen.is_some_and(|seen| last.is_some_and(|last| seen.place.has(last)))
        });
      if let Some(window) = below {
        hand.goes_over_to(view, window);
      }
      below.is_none()
    });

    let in_sight = self
      .least_recently_used_first
      .iter()
      .filter_map(|used| view.in_sight(used.window));
    let on: Vec<isize> = in_sight
      .filter_map(|seen| Some(view.monitor_with_most_of(seen.place)?.id))
      .collect();
    if on.is_empty() {
      self.monitors.truncate(1);
      self.monitors.retain(|monitor| view.monitor(*monitor).is_some());
      if self.monitors.is_empty() {
        self.monitors.extend(view.monitors.first().map(|main| main.id));
      }
    } else {
      let all = view.monitors.iter().map(|monitor| monitor.id);
      self.monitors = all.filter(|monitor| on.contains(monitor)).collect();
    }

    let says = self.sentence();
    if says.as_ref() != self.says.as_ref().map(|(says, _)| says) {
      self.says = says.map(|says| (says, moment.now));
    }
  }

  fn sentence(&self) -> Option<Says> {
    if self.stopped.is_some() {
      return Some(Says::WasStopped);
    }
    match self.asks {
      Some(Asks::Yes) => return Some(Says::NeedsYourYes),
      Some(Asks::Question) => return Some(Says::Asks),
      Some(Asks::Plan) => return Some(Says::Plans),
      None => {}
    }
    if self.waits_for_the_person {
      return Some(Says::WaitsForYou);
    }
    if let Some(other) = &self.agent_with_the_mouse {
      return Some(Says::WaitsForTheMouseOf(other.clone()));
    }
    if self.has_the_mouse {
      return Some(Says::HasYourMouse);
    }
    if let Some(app) = &self.starts {
      return Some(Says::Starts(app.clone()));
    }
    match self.monitors.len() {
      0 | 1 => self.last_app.clone().map(Says::Uses),
      many => Some(Says::UsesMonitors(many)),
    }
  }

  pub fn says(&self) -> Option<&Says> {
    self.says.as_ref().map(|(says, _)| says)
  }

  pub fn is_said_long_enough(&self, now: Instant) -> bool {
    self.says.as_ref().is_some_and(|(says, since)| {
      let can_be_small = matches!(
        says,
        Says::Starts(_) | Says::Uses(_) | Says::UsesMonitors(_) | Says::WaitsForTheMouseOf(_)
      );
      can_be_small && now.saturating_duration_since(*since) >= WHOLE
    })
  }

  pub fn monitors(&self) -> &[isize] {
    &self.monitors
  }

  pub fn is_waiting(&self) -> bool {
    self.asks.is_some() || self.waits_for_the_person || self.agent_with_the_mouse.is_some()
  }

  pub fn used(&self) -> impl DoubleEndedIterator<Item = i64> {
    self.least_recently_used_first.iter().map(|used| used.window)
  }

  pub fn hand(&self) -> Option<&Hand> {
    self.hand.as_ref()
  }

  pub fn hand_does(&self, now: Instant) -> Option<Does> {
    let hand = self.hand.as_ref()?;
    Some(if self.is_waiting() {
      Does::Waits
    } else {
      hand.shown(now)
    })
  }
}
