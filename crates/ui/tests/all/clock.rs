use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::core::Effect;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::screen::{self, Backstage, time};
use tokio::time::timeout;

const MINUTE: Duration = Duration::from_secs(60);

#[test]
fn clock_stands_until_it_is_moved() {
  let backstage = Backstage::new();
  assert_eq!(backstage.clock.now(), screen::now());
  backstage.wait(MINUTE);
  assert_eq!(backstage.clock.now(), screen::now() + 60_000);
  backstage.at("2026-03-13 00:01");
  assert_eq!(backstage.clock.now(), time("2026-03-13 00:01"));
}

#[test]
fn clock_wakes_who_waits() {
  let backstage = Backstage::new();
  let waiting = backstage.runtime().spawn(backstage.clock.after(MINUTE));
  backstage.block_on(async {
    backstage.wait(MINUTE - Duration::from_secs(1));
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!waiting.is_finished());
    backstage.wait(Duration::from_secs(1));
    waiting.await.unwrap();
  });
}

#[test]
fn clock_counts_from_when_it_was_asked_however_late_somebody_waits() {
  let backstage = Backstage::new();
  let minute = backstage.clock.after(MINUTE);
  backstage.wait(MINUTE);
  backstage.block_on(minute);
}

#[test]
fn clock_tells_every_minute() {
  let backstage = Backstage::new();
  let clock = backstage.clock.clone();
  let ticking = clock.clone();
  backstage.runtime().spawn(async move { ticking.tick().await });
  let told = Arc::new(Mutex::new(Vec::new()));
  let telling = told.clone();
  let _reads = Effect::new(move || telling.lock().unwrap().push(clock.by_the_minute()));
  backstage.rests();
  backstage.wait(Duration::from_secs(150));
  let now = backstage.clock.now();
  backstage.until("it has told of the minute", || {
    told.lock().unwrap().last() == Some(&now)
  });
}

#[test]
fn clock_of_a_window_goes_by_itself() {
  let backstage = Backstage::new();
  let clock = Clock::real();
  let before = clock.now();
  backstage.block_on(async {
    timeout(MINUTE, clock.after(Duration::from_millis(20))).await.unwrap();
  });
  assert!(clock.now() >= before + 20);
}
