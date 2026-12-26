use jiff::Timestamp;
use jiff::civil::{DateTime, Weekday};
use simpleharness_link::chat::{Begun, What};
use simpleharness_link::later::{Every, First, Planned, Times, When};
use simpleharness_link::messages::{Refusal, TakenOut, With};
use simpleharness_link::told;
use simpleharness_link::turn::FailureKind;

use super::conversation::Conversation;
use super::scene::zone;

/// As far away as those of the real runner, so that none is taken for another.
const PLANS: u64 = 3 << 30;
const MOST: usize = 20;

#[derive(Clone)]
pub(super) struct Plan {
  shown: Planned,
  taken: TakenOut,
  newest_entry: u64,
  held_by_window: Option<usize>,
}

fn refused<T>(told: told::Told) -> Result<T, Refusal> {
  Err(Refusal {
    kind: FailureKind::Other,
    told: told.whole(),
  })
}

fn stamp(millis: u64) -> Timestamp {
  Timestamp::from_millisecond(millis.try_into().unwrap()).unwrap()
}

fn millis(at: Timestamp) -> u64 {
  at.as_millisecond().try_into().unwrap()
}

fn at(clock: DateTime) -> u64 {
  millis(clock.to_zoned_datetime(zone()).unwrap().timestamp())
}

fn clock(at: u64) -> DateTime {
  stamp(at).to_zoned_datetime(zone()).datetime()
}

fn is_weekend(clock: DateTime) -> bool {
  matches!(clock.weekday(), Weekday::Saturday | Weekday::Sunday)
}

fn next_day(clock: DateTime) -> DateTime {
  clock.date().tomorrow().unwrap().to_datetime(clock.time())
}

fn times(when: &When, now: u64) -> Result<Times, Refusal> {
  let first = match &when.first {
    First::InMinutes(minutes) => now - now % 60_000 + u64::from(*minutes) * 60_000,
    First::At(said) => {
      let mut clock = DateTime::strptime("%Y-%m-%dT%H:%M", said).expect("the window writes it so");
      while when.every == Some(Every::Weekday) && is_weekend(clock) {
        clock = next_day(clock);
      }
      at(clock)
    }
  };
  if first <= now {
    return refused(told!("later.over"));
  }
  Ok(Times {
    next: first,
    every: when.every,
    clock: clock(first).strftime("%H:%M").to_string(),
    end: None,
  })
}

fn after(times: &Times) -> Option<Times> {
  let before = clock(times.next);
  let next = match times.every? {
    Every::Minutes(minutes) => times.next + u64::from(minutes) * 60_000,
    Every::Day => at(next_day(before)),
    Every::Weekday => {
      let mut next = next_day(before);
      while is_weekend(next) {
        next = next_day(next);
      }
      at(next)
    }
  };
  Some(Times { next, ..times.clone() })
}

impl Conversation {
  pub(super) fn planned(&self) -> Vec<Planned> {
    let free = self.plans.iter().filter(|plan| plan.held_by_window.is_none());
    let mut planned: Vec<_> = free.map(|plan| plan.shown.clone()).collect();
    planned.sort_by_key(|planned| (planned.times.next, planned.number));
    planned
  }

  pub(super) fn plans(&mut self, taken: TakenOut, by: Begun, when: &When, now: u64) -> Result<(), Refusal> {
    if self.plans.len() >= MOST {
      return refused(told!("later.too_many", count = MOST));
    }
    let times = times(when, now)?;
    self.is_planned(taken, by, times, None);
    Ok(())
  }

  pub fn is_planned(&mut self, taken: TakenOut, by: Begun, times: Times, planned_by: Option<&str>) -> u64 {
    self.last_plan += 1;
    let (number, newest_entry) = (PLANS + self.last_plan, self.last());
    self.plans.push(Plan {
      shown: Planned {
        number,
        words: taken.message.text.chars().take(1000).collect(),
        pictures: pictures(number, &taken),
        by,
        times,
        planned_by: planned_by.map(str::to_owned),
        command: taken.message.command.clone(),
      },
      taken,
      newest_entry,
      held_by_window: None,
    });
    self.counts_the_planned();
    number
  }

  fn counts_the_planned(&mut self) {
    self.listed.next_planned = self.plans.iter().map(|plan| plan.shown.times.next).min();
    self.listed.agent_has_planned = self.plans.iter().any(|plan| plan.shown.planned_by.is_some());
  }

  fn plan(&mut self, number: u64) -> Option<&mut Plan> {
    let mut plans = self.plans.iter_mut();
    plans.find(|plan| plan.shown.number == number && plan.held_by_window.is_none())
  }

  pub(super) fn holds_planned(&mut self, number: u64, window: usize) -> Option<TakenOut> {
    let mut plans = self.plans.iter_mut();
    let plan = plans.find(|plan| plan.shown.number == number && plan.held_by_window.is_none_or(|by| by == window))?;
    plan.held_by_window = Some(window);
    Some(taken_out(plan))
  }

  pub(super) fn forgets_plans_since(&mut self, before: u64) {
    let stays = |plan: &Plan| plan.shown.planned_by.is_none() || plan.newest_entry < before;
    self.plans.retain(stays);
    self.counts_the_planned();
  }

  pub fn lets_go_planned(&mut self, number: u64) {
    let mut plans = self.plans.iter_mut();
    if let Some(plan) = plans.find(|plan| plan.shown.number == number) {
      plan.held_by_window = None;
    }
  }

  pub fn numbers_of_the_planned(&self) -> Vec<u64> {
    self.plans.iter().map(|plan| plan.shown.number).collect()
  }

  pub fn is_planned_as(&self, number: u64) -> Option<String> {
    let mut plans = self.plans.iter();
    let plan = plans.find(|plan| plan.shown.number == number && plan.held_by_window.is_none())?;
    Some(plan.taken.message.text.clone())
  }

  pub fn loses_planned(&mut self, number: u64) {
    self
      .takes_planned_out(number)
      .expect("it is planned, and nobody holds it");
  }

  pub fn has_other_words(&mut self, number: u64, words: &str) {
    let plan = self.plan(number).expect("it is planned, and nobody holds it");
    words.clone_into(&mut plan.shown.words);
    words.clone_into(&mut plan.taken.message.text);
  }

  pub fn is_put_off(&mut self, number: u64, next: u64) {
    let plan = self.plan(number).expect("it is planned, and nobody holds it");
    plan.shown.times.next = next;
  }

  pub(super) fn takes_planned_out(&mut self, number: u64) -> Option<TakenOut> {
    let taken = self.plan(number).map(|plan| taken_out(plan))?;
    self.plans.retain(|plan| plan.shown.number != number);
    self.counts_the_planned();
    Some(taken)
  }

  pub(super) fn changes_planned(
    &mut self,
    number: u64,
    taken: TakenOut,
    by: Begun,
    when: Option<&When>,
    now: u64,
  ) -> Result<(), Refusal> {
    let mut plans = self.plans.iter_mut();
    let Some(plan) = plans.find(|plan| plan.shown.number == number) else {
      return refused(told!("later.gone"));
    };
    if let Some(when) = when {
      plan.shown.times = times(when, now)?;
    }
    plan.shown.words = taken.message.text.chars().take(1000).collect();
    plan.shown.pictures = pictures(number, &taken);
    (plan.shown.by, plan.shown.planned_by) = (by, None);
    (plan.taken, plan.held_by_window) = (taken, None);
    self.counts_the_planned();
    Ok(())
  }

  pub(super) fn sends_planned_now(&mut self, number: u64) {
    let Some(plan) = self.plan(number).cloned() else {
      return;
    };
    let is_series = plan.shown.times.every.is_some();
    let number = if is_series { self.next_plan() } else { number };
    if !is_series {
      self.plans.retain(|plan| plan.shown.number != number);
      self.counts_the_planned();
    }
    self.comes(number, plan.taken, plan.shown.by, None, false);
  }

  fn next_plan(&mut self) -> u64 {
    self.last_plan += 1;
    PLANS + self.last_plan
  }

  pub fn is_missed(&mut self, number: u64) {
    self.comes_at_its_time(number, true);
  }

  pub fn is_due(&mut self, number: u64) {
    self.comes_at_its_time(number, false);
  }

  fn comes_at_its_time(&mut self, number: u64, is_missed: bool) {
    let plan = self.plan(number).expect("it is planned, and nobody holds it").clone();
    let was_for = plan.shown.times.next;
    let number = match after(&plan.shown.times) {
      Some(next) => {
        self.plan(number).unwrap().shown.times = next;
        self.next_plan()
      }
      None => {
        self.plans.retain(|plan| plan.shown.number != number);
        number
      }
    };
    self.counts_the_planned();
    self.comes(number, plan.taken, plan.shown.by, Some(was_for), is_missed);
  }

  pub(super) fn tells_now(&mut self, untold: u64, with: Option<Begun>) {
    let Some(asked) = self.untold.iter().find(|own| own.number == untold).cloned() else {
      return;
    };
    let by = with.unwrap_or(asked.by.clone());
    self.untold.iter_mut().for_each(|own| own.held = None);
    if self.is_working() {
      return;
    }
    let all: Vec<_> = self
      .untold
      .extract_if(.., |own| own.by.agent == asked.by.agent)
      .collect();
    self.add(What::Woken(all.into_iter().map(|own| own.of).collect()));
    self.begins(&by);
  }
}

fn taken_out(plan: &Plan) -> TakenOut {
  TakenOut {
    times: Some(plan.shown.times.clone()),
    ..plan.taken.clone()
  }
}

fn pictures(number: u64, taken: &TakenOut) -> Vec<simpleharness_link::chat::Picture> {
  let images = taken.message.images.iter().enumerate();
  let picture = |(at, image): (usize, &simpleharness_link::turn::Image)| simpleharness_link::chat::Picture {
    name: format!("planned-{number}-{at}"),
    media_type: image.media_type.clone(),
  };
  images.map(picture).collect()
}

pub fn with(by: &Begun) -> With {
  With {
    account: by.account.clone(),
    model: by.model.clone(),
    effort: by.effort.clone(),
  }
}

pub fn at_limit(until: Option<u64>) -> Refusal {
  Refusal {
    kind: FailureKind::AtLimit { until },
    told: told!("agent.at_limit", agent = "Claude Code").whole(),
  }
}
