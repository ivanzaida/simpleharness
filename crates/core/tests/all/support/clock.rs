use std::sync::{Arc, Mutex};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use simpleharness_core::clock::Clock;
use simpleharness_core::times::clock;
use tokio::sync::watch;

/// It stands still until a test moves it, and tells what that of Windows would tell.
pub struct Played {
  hands: Mutex<Hands>,
  tells: watch::Sender<()>,
}

struct Hands {
  now: ZonedDateTime,
  wakes_at: Option<Timestamp>,
}

impl Played {
  pub fn at(said: &str, zone: &str) -> Arc<Self> {
    let hands = Hands {
      now: in_zone(said, zone),
      wakes_at: None,
    };
    Arc::new(Self {
      hands: Mutex::new(hands),
      tells: watch::Sender::new(()),
    })
  }

  pub fn anywhere() -> Arc<Self> {
    Self::at("2026-12-09T14:20", "Europe/Berlin")
  }

  pub fn passes(&self, minutes: i64) {
    let later = self.now().checked_add(SignedDuration::from_mins(minutes));
    self.moves(later.unwrap(), false);
  }

  /// What was due meanwhile is told as soon as the computer is awake.
  pub fn sleeps_until(&self, said: &str) {
    let zone = self.now().time_zone().clone();
    self.moves(clock(said).unwrap().to_zoned_datetime(zone).unwrap(), true);
  }

  pub fn is_set_to(&self, said: &str) {
    self.sleeps_until(said);
  }

  pub fn is_in(&self, zone: &str) {
    let zone = TimeZone::get(zone).unwrap();
    self.moves(self.now().with_time_zone(zone), true);
  }

  fn moves(&self, now: ZonedDateTime, is_told: bool) {
    let mut hands = self.hands.lock().unwrap();
    hands.now = now;
    self.tell(&mut hands, is_told);
  }

  fn tell(&self, hands: &mut Hands, is_told: bool) {
    let now = hands.now.timestamp();
    let is_time = hands.wakes_at.take_if(|wakes| *wakes <= now).is_some();
    if is_time || is_told {
      self.tells.send_replace(());
    }
  }
}

fn in_zone(said: &str, zone: &str) -> ZonedDateTime {
  let zone = TimeZone::get(zone).unwrap();
  clock(said).unwrap().to_zoned_datetime(zone).unwrap()
}

impl Clock for Played {
  fn now(&self) -> ZonedDateTime {
    self.hands.lock().unwrap().now.clone()
  }

  fn follow(&self) -> watch::Receiver<()> {
    self.tells.subscribe()
  }

  fn wakes_at(&self, time: Timestamp) {
    let mut hands = self.hands.lock().unwrap();
    hands.wakes_at = Some(time);
    self.tell(&mut hands, false);
  }
}
