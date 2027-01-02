use std::collections::BTreeMap;
use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_ui::signals::{Truth, set};

use crate::place::{Leads, Place};

const TRAIL: usize = 100;

/// One of the computers whose chats a window shows. The number holds only within this window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Computer(pub u32);

impl Computer {
  pub const THIS: Self = Self(0);
}

/// Where a window is and where it was, over all its computers. Each of them keeps its own place while another one is in front.
#[derive(Clone)]
pub struct Way(Arc<Inner>);

struct Inner {
  stop: Signal<Stop>,
  front: Signal<Computer>,
  now: Signal<Place>,
  leads: Signal<Leads>,
  trail: Truth<Trail, Stands>,
  is_window_in_front: Signal<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
  pub at: Computer,
  pub place: Place,
}

struct Trail {
  front: Computer,
  own: BTreeMap<Computer, (Signal<Place>, Place)>,
  back: Vec<Stop>,
  forward: Vec<Stop>,
}

struct Stands {
  now: Stop,
  leads: Leads,
  own: Vec<(Signal<Place>, Place)>,
}

fn nowhere() -> Place {
  Place::NewChat { project: None }
}

impl Way {
  pub fn new(at: Place) -> Self {
    let (front, now) = (Signal::new(Computer::THIS), Signal::new(at.clone()));
    let stop = Signal::new(Stop {
      at: Computer::THIS,
      place: at.clone(),
    });
    let leads = Signal::new(Leads::default());
    let trail = Trail {
      front: Computer::THIS,
      own: [(Computer::THIS, (Signal::new(at.clone()), at))].into(),
      back: Vec::new(),
      forward: Vec::new(),
    };
    let show = {
      let (stop, front, now, leads) = (stop.clone(), front.clone(), now.clone(), leads.clone());
      move |stands: Stands| {
        for (signal, place) in stands.own {
          set(&signal, place);
        }
        set(&stop, stands.now.clone());
        set(&now, stands.now.place);
        set(&leads, stands.leads);
        set(&front, stands.now.at);
      }
    };
    Self(Arc::new(Inner {
      stop,
      front,
      now,
      leads,
      trail: Truth::new(trail, Trail::stands, show),
      is_window_in_front: Signal::new(true),
    }))
  }

  /// Both at once. `front` and `now` change one after the other.
  pub fn stop(&self) -> &Signal<Stop> {
    &self.0.stop
  }

  pub fn front(&self) -> &Signal<Computer> {
    &self.0.front
  }

  /// That of the computer in front.
  pub fn now(&self) -> &Signal<Place> {
    &self.0.now
  }

  pub fn leads(&self) -> &Signal<Leads> {
    &self.0.leads
  }

  pub fn is_window_in_front(&self) -> &Signal<bool> {
    &self.0.is_window_in_front
  }

  pub(crate) fn place_of(&self, computer: Computer) -> Signal<Place> {
    self.0.trail.change(|trail| {
      let begins = || (Signal::new(nowhere()), nowhere());
      trail.own.entry(computer).or_insert_with(begins).0.clone()
    })
  }

  pub(crate) fn goes_without(&self, computer: Computer) {
    self.0.trail.change(|trail| {
      trail.forget(computer, |_| true);
      if trail.front == computer {
        trail.front = Computer::THIS;
      }
      trail.own.remove(&computer);
    });
  }

  pub(crate) fn go(&self, computer: Computer, to: Place) {
    self.0.trail.change(|trail| {
      trail.go(Stop {
        at: computer,
        place: to,
      })
    });
  }

  /// Where the window was before it came to the settings.
  pub(crate) fn before_the_settings(&self) -> Option<Stop> {
    self.0.trail.look(|trail| {
      let is_outside = |stop: &&Stop| !matches!(stop.place, Place::Settings(_));
      trail.back.iter().rev().find(is_outside).cloned()
    })
  }

  pub(crate) fn back(&self) {
    self.0.trail.change(|trail| {
      if let Some(next) = trail.back.pop() {
        let now = trail.turns_to(next);
        trail.forward.push(now);
      }
    });
  }

  pub(crate) fn forward(&self) {
    self.0.trail.change(|trail| {
      if let Some(next) = trail.forward.pop() {
        let now = trail.turns_to(next);
        trail.back.push(now);
      }
    });
  }

  /// Whether the window had to go elsewhere.
  pub(crate) fn forget(&self, computer: Computer, gone: impl Fn(&Place) -> bool) -> bool {
    self.0.trail.change(|trail| trail.forget(computer, gone))
  }

  /// There is one new chat for all computers, so a step back leads to where it is now.
  pub(crate) fn new_chat_moves(&self, from: Computer, to: Computer, project: &str) {
    self.0.trail.change(|trail| trail.new_chat_moves(from, to, project));
  }

  pub(crate) fn becomes(&self, computer: Computer, from: &Place, to: &Place) {
    self.0.trail.change(|trail| trail.becomes(computer, from, to));
  }
}

impl Trail {
  fn stands(&self) -> Stands {
    Stands {
      now: self.now(),
      leads: Leads {
        back: !self.back.is_empty(),
        forward: !self.forward.is_empty(),
      },
      own: self.own.values().cloned().collect(),
    }
  }

  fn place(&self, computer: Computer) -> Option<&Place> {
    self.own.get(&computer).map(|(_, place)| place)
  }

  fn now(&self) -> Stop {
    Stop {
      at: self.front,
      place: self.place(self.front).cloned().unwrap_or_else(nowhere),
    }
  }

  fn turns_to(&mut self, next: Stop) -> Stop {
    let before = self.now();
    self.front = next.at;
    self.stands_at(next);
    before
  }

  fn stands_at(&mut self, stop: Stop) {
    if let Some((_, place)) = self.own.get_mut(&stop.at) {
      *place = stop.place;
    }
  }

  fn go(&mut self, to: Stop) {
    if self.now() == to || !self.own.contains_key(&to.at) {
      return;
    }
    self.forward.clear();
    let before = self.turns_to(to);
    self.back.push(before);
    let many = self.back.len();
    self.back.drain(..many.saturating_sub(TRAIL));
  }

  fn forget(&mut self, of: Computer, gone: impl Fn(&Place) -> bool) -> bool {
    let is_gone = |stop: &Stop| stop.at == of && gone(&stop.place);
    for side in [&mut self.back, &mut self.forward] {
      side.retain(|stop| !is_gone(stop));
      side.dedup();
    }
    let now = self.now();
    let has_to_leave = is_gone(&now);
    if self.place(of).is_some_and(&gone) {
      self.stands_at(Stop {
        at: of,
        place: nowhere(),
      });
    }
    if has_to_leave && let Some(before) = self.last_before(&now.place) {
      self.turns_to(before);
    }
    // What stood on both sides of a place that is gone is one page now.
    self.leads_nowhere_twice();
    has_to_leave
  }

  /// After a chat its last chat or new chat. Only a page of the settings that is gone itself leads to another one of them.
  fn last_before(&mut self, left: &Place) -> Option<Stop> {
    let stays_in_settings = matches!(left, Place::Settings(_));
    while let Some(before) = self.back.pop() {
      if stays_in_settings || !matches!(before.place, Place::Settings(_)) {
        return Some(before);
      }
    }
    None
  }

  fn leads_nowhere_twice(&mut self) {
    let now = self.now();
    for side in [&mut self.back, &mut self.forward] {
      side.dedup();
      while side.last() == Some(&now) {
        side.pop();
      }
    }
  }

  fn new_chat_moves(&mut self, from: Computer, to: Computer, project: &str) {
    if from == to || !self.own.contains_key(&to) {
      return;
    }
    let is_it = |stop: &Stop| stop.at == from && matches!(stop.place, Place::NewChat { .. });
    let there = Stop {
      at: to,
      place: Place::NewChat {
        project: Some(project.to_owned()),
      },
    };
    let stops = self.back.iter_mut().chain(&mut self.forward);
    stops.filter(|stop| is_it(stop)).for_each(|stop| *stop = there.clone());
    if is_it(&self.now()) {
      self.turns_to(there);
    }
    self.leads_nowhere_twice();
  }

  fn becomes(&mut self, of: Computer, from: &Place, to: &Place) {
    let is_it = |stop: &Stop| stop.at == of && stop.place == *from;
    let is_shown = is_it(&self.now());
    let many = match from {
      Place::Chat(_) => usize::MAX,
      _ => usize::from(!is_shown),
    };
    let stops = self.back.iter_mut().rev().chain(self.forward.iter_mut().rev());
    for stop in stops.filter(|stop| is_it(stop)).take(many) {
      stop.place = to.clone();
    }
    if let Some((_, place)) = self.own.get_mut(&of)
      && place == from
    {
      *place = to.clone();
    }
  }
}
