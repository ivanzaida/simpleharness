//! The clock of a window, as a test can set and move it.

use std::time::Duration;

use simpleharness_ui::clock::Clock;
use tokio::time::timeout;

use crate::support::scene::{self, time};
use crate::support::stage::Stage;

const MINUTE: Duration = Duration::from_secs(60);

#[test]
fn clock_stands_until_it_is_moved() {
  let stage = Stage::new();
  assert_eq!(stage.clock.now(), scene::now());
  stage.wait(MINUTE);
  assert_eq!(stage.clock.now(), scene::now() + 60_000);
  stage.at("2026-03-13 00:01");
  assert_eq!(stage.clock.now(), time("2026-03-13 00:01"));
}

#[test]
fn clock_wakes_who_waits() {
  let stage = Stage::new();
  let clock = stage.clock.clone();
  let waiting = stage.runtime().spawn(async move { clock.after(MINUTE).await });
  stage.block_on(async {
    // It has to have begun to wait before the clock moves.
    tokio::time::sleep(Duration::from_millis(30)).await;
    stage.wait(MINUTE - Duration::from_secs(1));
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!waiting.is_finished());
    stage.wait(Duration::from_secs(1));
    waiting.await.unwrap();
  });
}

#[test]
fn clock_tells_every_minute() {
  let stage = Stage::new();
  let desk = stage.desk();
  let before = desk.clock.by_the_minute();
  stage.wait(Duration::from_secs(150));
  stage.until("the minute has changed", || desk.clock.by_the_minute() > before);
  assert_eq!(desk.clock.by_the_minute(), stage.clock.now());
}

#[test]
fn clock_of_a_window_goes_by_itself() {
  let stage = Stage::new();
  let clock = Clock::real();
  let before = clock.now();
  stage.block_on(async {
    timeout(MINUTE, clock.after(Duration::from_millis(20))).await.unwrap();
  });
  assert!(clock.now() >= before + 20);
}
