use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use simpleharness_core::update::{Installer, Updates, VerifiedArtifact};
use simpleharness_core::work::Means;
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::serve::Service;
use simpleharness_link::settings::{Change, General, Settings};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::update::{Stands, Update};
use tokio::runtime::Runtime;
use tokio::time::sleep;

use super::means;
use super::near::{Near, near_in, until};
use super::screen::{Screen, is_a_sentence, say, soon};
use super::waiting::{Desk, Seats, Set, set};
use crate::support::clock::Played;
use crate::support::shipmap::{Is, Shipmap};

const LATER: Ask = Ask::Update {
  stops_everything: false,
};
const DAY: i64 = 24 * 60;

#[derive(Default)]
struct Shop {
  installed: Mutex<Vec<String>>,
  opened: Mutex<usize>,
  fails: Mutex<Option<Told>>,
}

impl Installer for Shop {
  fn installs(&self, package: &VerifiedArtifact, _: &Path) -> Result<(), Told> {
    let package = std::fs::read_to_string(package.path()).unwrap();
    self.installed.lock().unwrap().push(package);
    self.fails.lock().unwrap().clone().map_or(Ok(()), Err)
  }

  fn opens_window(&self) -> io::Result<()> {
    *self.opened.lock().unwrap() += 1;
    Ok(())
  }
}

struct World {
  folder: tempfile::TempDir,
  server: Runtime,
  shipmap: Shipmap,
  shop: Arc<Shop>,
  clock: Arc<Played>,
  desk: Arc<Desk>,
}

impl World {
  fn with(newest: Option<&'static str>) -> Self {
    let server = Runtime::new().unwrap();
    Self {
      folder: tempfile::tempdir().unwrap(),
      shipmap: server.block_on(Shipmap::with(newest)),
      server,
      shop: Arc::default(),
      clock: Played::anywhere(),
      desk: Desk::new(),
    }
  }

  fn runs(&self, version: &str, test: impl AsyncFnOnce(&Near)) {
    let means = Means {
      clock: self.clock.clone(),
      updates: Some(Updates {
        source: self.shipmap.source(version),
        installer: self.shop.clone(),
      }),
      ..means(Arc::new(Seats(self.desk.clone())))
    };
    near_in(self.folder.path(), means, test);
  }
}

fn now(screen: &Screen) -> &Update {
  screen.update.as_ref().unwrap()
}

fn offered(screen: &Screen) -> Option<&str> {
  now(screen).offer.as_ref().map(|offer| &*offer.version)
}

async fn until_stands(screen: &mut Screen, is_so: impl Fn(&Stands) -> bool) {
  screen.until(|screen| is_so(&now(screen).stands)).await;
}

/// It has all the time it needs to do what it must not do.
async fn nothing_comes() {
  sleep(Duration::from_millis(300)).await;
}

fn why(screen: &Screen) -> String {
  match &now(screen).stands {
    Stands::NotInstalled { why, .. } => {
      is_a_sentence(&Refusal {
        kind: simpleharness_link::turn::FailureKind::Other,
        told: why.clone(),
      });
      why.key.clone()
    }
    other => panic!("{other:?}"),
  }
}

#[test]
fn update_is_looked_for_once_a_day_and_only_offered() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    one.until(|one| offered(one) == Some("1.0.2")).await;
    assert_eq!(now(&one).offer.as_ref().unwrap().notes, "What is new in 1.0.2.");
    assert!(now(&one).looked.is_some());
    world.clock.passes(DAY - 1);
    nothing_comes().await;
    assert_eq!(world.shipmap.checks(), 1);
    world.shipmap.becomes(|shelf| shelf.newest = Some("1.0.3"));
    world.clock.passes(2);
    one.until(|one| offered(one) == Some("1.0.3")).await;
    assert_eq!(world.shipmap.checks(), 2);
    assert!(!near.work.works() && !near.work.ends_with_its_windows());
  });
  // The next runner knows it without asking.
  world.runs("1.0.0", async |near| {
    let one = Screen::following(near).await;
    assert_eq!(offered(&one), Some("1.0.3"));
    nothing_comes().await;
    assert_eq!(world.shipmap.checks(), 2);
  });
  // Somebody has installed it by hand.
  world.runs("1.0.3", async |near| {
    assert_eq!(offered(&Screen::following(near).await), None);
  });
  let asked = world.shipmap.asked();
  assert!(
    !asked
      .iter()
      .any(|asked| asked.starts_with("package") || asked.starts_with("authorize"))
  );
  assert!(world.shop.installed.lock().unwrap().is_empty());
}

#[test]
fn update_look_sends_nothing_of_the_person() {
  let world = World::with(None);
  world.runs("1.0.0", async |near| {
    let Set { mut one, project, .. } = set(near).await;
    one.until(|one| now(one).looked.is_some()).await;
    let asked = world.shipmap.asked().join("\n");
    let person = std::env::var("USERNAME")
      .or_else(|_| std::env::var("USER"))
      .unwrap_or_default();
    for own in [&*project, "ferry-times", "Scripted", "Main"] {
      assert!(!asked.contains(own), "{own} in {asked}");
    }
    assert!(
      person.is_empty() || !asked.contains(&format!("\"{person}\"")),
      "{asked}"
    );
    assert!(asked.contains("1.0.0"), "{asked}");
  });
}

#[test]
fn update_is_not_offered_where_the_version_is_no_newer_one() {
  for newest in [None, Some("1.0.2"), Some("1.0.1")] {
    let world = World::with(newest);
    world.runs("1.0.2", async |near| {
      let mut one = Screen::following(near).await;
      one.until(|one| now(one).looked.is_some()).await;
      one.done(Ask::LookForUpdate).await;
      assert_eq!(offered(&one), None, "{newest:?}");
      is_a_sentence(&one.refused(LATER).await);
    });
  }
}

#[test]
fn update_says_nothing_of_a_server_that_does_not_help_unless_somebody_asks() {
  for (is, says) in [(Is::Broken, "update.not_reached"), (Is::Nonsense, "update.nonsense")] {
    let world = World::with(Some("1.0.2"));
    world.shipmap.becomes(|shelf| shelf.is = is);
    world.runs("1.0.0", async |near| {
      let mut one = Screen::following(near).await;
      until(|| !world.shipmap.asked().is_empty()).await;
      nothing_comes().await;
      assert_eq!(now(&one).stands, Stands::AtRest);
      assert_eq!((now(&one).looked, offered(&one)), (None, None));
      let refused = one.refused(Ask::LookForUpdate).await;
      is_a_sentence(&refused);
      assert_eq!(refused.told.key, says);
      // An hour later it looks again by itself.
      world.shipmap.becomes(|shelf| shelf.is = Is::Well);
      world.clock.passes(61);
      one.until(|one| offered(one).is_some()).await;
    });
  }
  let world = World::with(Some("1.0.2"));
  drop(world.server);
  let gone = World {
    server: Runtime::new().unwrap(),
    ..world
  };
  gone.runs("1.0.0", async |near| {
    let one = Screen::following(near).await;
    assert_eq!(one.refused(Ask::LookForUpdate).await.told.key, "update.not_reached");
  });
}

#[test]
fn update_look_keeps_no_runner_from_ending() {
  let world = World::with(Some("1.0.2"));
  world.shipmap.becomes(|shelf| shelf.is = Is::Slow);
  let begun = std::time::Instant::now();
  world.runs("1.0.0", async |near| {
    let one = Screen::following(near).await;
    until(|| !world.shipmap.asked().is_empty()).await;
    assert_eq!(now(&one).stands, Stands::AtRest);
  });
  assert!(begun.elapsed() < Duration::from_secs(12), "{:?}", begun.elapsed());
}

#[test]
fn update_sends_nothing_at_all_while_it_is_switched_off() {
  let world = World::with(Some("1.0.2"));
  world.shipmap.becomes(|shelf| shelf.is = Is::Broken);
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    one.change(Change::LooksForUpdates(false)).await;
    one
      .until(|one| !one.settings.as_ref().unwrap().general.looks_for_updates)
      .await;
    until(|| !world.shipmap.asked().is_empty()).await;
  });
  nothing_from_now_on(&world);
}

fn nothing_from_now_on(world: &World) {
  world.shipmap.becomes(|shelf| shelf.is = Is::Well);
  let before = world.shipmap.asked().len();
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    world.clock.passes(3 * DAY);
    for ask in [Ask::LookForUpdate, LATER] {
      assert_eq!(one.refused(ask).await.told.key, "update.is_off");
    }
    nothing_comes().await;
    assert_eq!(world.shipmap.asked().len(), before);
    one.change(Change::LooksForUpdates(true)).await;
    one.until(|one| offered(one) == Some("1.0.2")).await;
    one.change(Change::LooksForUpdates(false)).await;
    one
      .until(|one| offered(one).is_none() && now(one).looked.is_none())
      .await;
  });
}

#[test]
fn update_is_installed_once_the_windows_are_gone_and_says_what_has_changed() {
  let world = World::with(Some("1.0.3"));
  let history = [
    ("1.0.3", "Third."),
    ("1.0.2", "Second."),
    ("1.0.1", "First."),
    ("1.0.0", "Old."),
  ];
  world.shipmap.becomes(|shelf| shelf.history = history.into());
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    one.until(|one| offered(one).is_some()).await;
    one.done(LATER).await;
    until_stands(&mut one, |stands| *stands == Stands::Installing).await;
    assert!(near.work.ends_with_its_windows() && !near.work.works());
    drop(one);
    let ready = near.work.take_update().unwrap();
    let data = near.data();
    soon(tokio::task::spawn_blocking(move || ready.installs(&data)))
      .await
      .unwrap();
  });
  assert_eq!(*world.shop.installed.lock().unwrap(), ["the package of 1.0.3"]);
  assert_eq!(*world.shop.opened.lock().unwrap(), 0, "the installer opens it");

  world.shipmap.becomes(|shelf| shelf.is = Is::Broken);
  world.runs("1.0.3", async |near| {
    let mut one = Screen::following(near).await;
    let changed = now(&one).changed.clone().unwrap();
    assert_eq!((&*changed.from, &*changed.to), ("1.0.0", "1.0.3"));
    let notes: Vec<_> = changed
      .releases
      .iter()
      .map(|release| (&*release.version, &*release.notes))
      .collect();
    assert_eq!(notes, history[..3]);
    assert!(!changed.is_seen);
    one.done(Ask::SawWhatChanged).await;
    one.until(|one| now(one).changed.as_ref().unwrap().is_seen).await;
  });
  world.runs("1.0.3", async |near| {
    let one = Screen::following(near).await;
    assert!(now(&one).changed.as_ref().unwrap().is_seen, "it shows itself once");
    assert_eq!(now(&one).stands, Stands::AtRest);
  });
}

#[test]
fn update_that_the_installer_refuses_opens_the_window_and_says_why() {
  let world = World::with(Some("1.0.2"));
  *world.shop.fails.lock().unwrap() = Some(told!("update.other_windows"));
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    one.until(|one| offered(one).is_some()).await;
    one.done(LATER).await;
    until_stands(&mut one, |stands| *stands == Stands::Installing).await;
    drop(one);
    let ready = near.work.take_update().unwrap();
    let data = near.data();
    soon(tokio::task::spawn_blocking(move || ready.installs(&data)))
      .await
      .unwrap();
  });
  assert_eq!(*world.shop.opened.lock().unwrap(), 1);
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    assert_eq!(why(&one), "update.other_windows");
    assert_eq!(offered(&one), Some("1.0.2"));
    one.done(LATER).await;
    until_stands(&mut one, |stands| *stands == Stands::Installing).await;
  });
}

#[test]
fn update_never_starts_what_is_damaged_foreign_or_withdrawn() {
  for says in ["update.damaged", "update.not_ours", "update.withdrawn"] {
    let world = World::with(Some("1.0.2"));
    world.runs("1.0.0", async |near| {
      let mut one = Screen::following(near).await;
      one.until(|one| offered(one).is_some()).await;
      world.shipmap.becomes(|shelf| match says {
        "update.damaged" => shelf.is_damaged = true,
        "update.not_ours" => shelf.is_signed_by_us = false,
        _ => shelf.is_withdrawn = true,
      });
      one.done(LATER).await;
      until_stands(&mut one, |stands| matches!(stands, Stands::NotInstalled { .. })).await;
      assert_eq!(why(&one), says);
      assert!(near.work.take_update().is_none() && !near.work.ends_with_its_windows());
    });
  }
}

#[test]
fn update_that_is_withdrawn_while_it_waits_is_not_installed() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.until(|one| offered(one).is_some()).await;
    one.done(say(chat, &account, "Work")).await;
    one.done(LATER).await;
    until_stands(&mut one, |stands| *stands == Stands::WhenDone).await;
    world.shipmap.becomes(|shelf| shelf.newest = None);
    world.desk.ends(1);
    until_stands(&mut one, |stands| matches!(stands, Stands::NotInstalled { .. })).await;
    assert_eq!(why(&one), "update.withdrawn");
    assert_eq!(offered(&one), None);
    assert!(near.work.take_update().is_none());
  });
}

#[test]
fn update_waits_until_no_agent_works_and_can_be_taken_back() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.open(chat).await;
    one.until(|one| offered(one).is_some()).await;
    one.done(say(chat, &account, "Work")).await;
    one.done(LATER).await;
    until_stands(&mut one, |stands| *stands == Stands::WhenDone).await;
    one.done(Ask::DoNotUpdate).await;
    until_stands(&mut one, |stands| *stands == Stands::AtRest).await;
    one.done(LATER).await;
    until_stands(&mut one, |stands| *stands == Stands::WhenDone).await;
    nothing_comes().await;
    assert!(near.work.works() && near.work.take_update().is_none());
  });
  assert_eq!(world.desk.prompts(), ["Work"]);
}

#[test]
fn update_goes_on_when_the_agent_is_done_or_everything_is_stopped() {
  for stops_everything in [false, true] {
    let world = World::with(Some("1.0.2"));
    world.runs("1.0.0", async |near| {
      let Set {
        mut one, chat, account, ..
      } = set(near).await;
      one.open(chat).await;
      one.until(|one| offered(one).is_some()).await;
      one.done(say(chat, &account, "Work")).await;
      one.done(LATER).await;
      until_stands(&mut one, |stands| *stands == Stands::WhenDone).await;
      match stops_everything {
        true => one.done(Ask::Update { stops_everything }).await,
        false => world.desk.ends(1),
      }
      until_stands(&mut one, |stands| *stands == Stands::Installing).await;
      assert!(!near.work.works());
      let refused = one.refused(say(chat, &account, "And this")).await;
      assert_eq!(refused.told.key, "update.installs");
      assert!(near.work.take_update().is_some());
    });
  }
}

#[test]
fn update_does_not_go_on_without_a_window() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.until(|one| offered(one).is_some()).await;
    one.done(say(chat, &account, "Work")).await;
    one.done(LATER).await;
    until_stands(&mut one, |stands| *stands == Stands::WhenDone).await;
    drop(one);
    nothing_comes().await;
    world.desk.ends(1);
    until(|| !near.work.works()).await;
    nothing_comes().await;
    assert!(!near.work.ends_with_its_windows() && near.work.take_update().is_none());
    assert_eq!(now(&Screen::following(near).await).stands, Stands::AtRest);
  });
}

#[test]
fn update_is_for_no_copy_that_the_installer_has_not_put_there() {
  let folder = tempfile::tempdir().unwrap();
  near_in(folder.path(), means(Arc::new(Seats(Desk::new()))), async |near| {
    let one = Screen::following(near).await;
    assert!(!now(&one).is_installed);
    assert_eq!(now(&one).version, env!("CARGO_PKG_VERSION"));
    assert_eq!(one.refused(Ask::LookForUpdate).await.told.key, "update.not_installed");
  });
}

#[test]
fn update_is_looked_for_in_the_settings_of_an_earlier_version() {
  let before = r#"{"general": {"theme": "light"}}"#;
  let settings: Settings = serde_json::from_str(before).unwrap();
  assert!(settings.general.looks_for_updates && General::default().looks_for_updates);
}
