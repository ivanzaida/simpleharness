use std::io;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use rusqlite::Connection;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use simpleharness_core::agent::{self, Agent, ClaudeCode, Codex};
use simpleharness_core::remote::{GivesWay, Phones, UpdatesHere};
use simpleharness_core::settings::{SettingsError, SettingsStore};
use simpleharness_core::update::{ERRANDS, Installer, Ready, Updates};
use simpleharness_core::work::Means;
use simpleharness_core::work::room::Agents;
use simpleharness_devices::{Updates as _, Wanted};
use simpleharness_link::agent::{Installed as Program, Trial};
use simpleharness_link::devices::Updating;
use simpleharness_link::install::{Install, Program as ToInstall};
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::phone::{self, Phone};
use simpleharness_link::runner::{Runner, RunnerError};
use simpleharness_link::serve::Service;
use simpleharness_link::settings::{Change, General, Settings};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::update::{Stands, Update};
use simpleharness_link::window::Link;
use tokio::runtime::Runtime;
use tokio::time::sleep;

#[cfg(target_os = "macos")]
mod on_a_mac;

use super::later::{MORNING, plan};
use super::means;
use super::near::{Installer as OfAgents, Near, asks, near_in, until};
use super::screen::{Screen, is_a_sentence, say, soon};
use super::waiting::{Desk, NOT_SENT, Seats, Set, set, until_rows};
use crate::support::clock::Played;
use crate::support::program::{self, here, types};
use crate::support::shipmap::{Is, Shipmap};

pub(super) fn install(version: &str) -> Ask {
  Ask::Update {
    version: version.into(),
    stops_everything: false,
  }
}

const DAY: i64 = 24 * 60;

#[derive(Default)]
struct Shop {
  let_go: Mutex<usize>,
  opened: Mutex<usize>,
  fails: Mutex<Option<Told>>,
}

impl Installer for Shop {
  fn program(&self) -> io::Result<PathBuf> {
    Ok(env!("CARGO_BIN_EXE_simpleharness-practice").into())
  }

  fn program_beside(&self, _: &Path) -> io::Result<PathBuf> {
    self.program()
  }

  fn prepares(&self) -> Result<(), Told> {
    Ok(())
  }

  fn lets_go(&self) -> Result<(), Told> {
    *self.let_go.lock().unwrap() += 1;
    self.fails.lock().unwrap().clone().map_or(Ok(()), Err)
  }

  fn window(&self) -> PathBuf {
    "nothing-opens-in-a-test".into()
  }

  fn opens_window(&self) -> io::Result<()> {
    *self.opened.lock().unwrap() += 1;
    Ok(())
  }
}

async fn installs(ready: Ready, near: &Near) {
  let data = near.data();
  soon(tokio::task::spawn_blocking(move || ready.installs(&data)))
    .await
    .unwrap();
}

pub(super) struct World {
  folder: tempfile::TempDir,
  server: Runtime,
  shipmap: Shipmap,
  shop: Arc<Shop>,
  clock: Arc<Played>,
  desk: Arc<Desk>,
}

impl World {
  pub(super) fn with(newest: Option<&'static str>) -> Self {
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

  pub(super) fn updates(&self, version: &str) -> Updates {
    Updates {
      source: self.shipmap.source(version),
      installer: self.shop.clone(),
    }
  }

  fn runs(&self, version: &str, test: impl AsyncFnOnce(&Near)) {
    self.runs_with(Arc::new(Seats(self.desk.clone())), version, test);
  }

  fn runs_with(&self, agents: Arc<dyn Agents>, version: &str, test: impl AsyncFnOnce(&Near)) {
    let means = Means {
      clock: self.clock.clone(),
      updates: Some(self.updates(version)),
      ..means(agents)
    };
    near_in(self.folder.path(), means, test);
  }
}

fn now(screen: &Screen) -> &Update {
  screen.update.as_ref().unwrap()
}

pub(super) fn offered(screen: &Screen) -> Option<&str> {
  now(screen).offer.as_ref().map(|offer| &*offer.version)
}

pub(super) async fn until_stands(screen: &mut Screen, is_so: impl Fn(&Stands) -> bool) {
  screen.until(|screen| is_so(&now(screen).stands)).await;
}

/// It has all the time it needs to do what it must not do.
pub(super) async fn nothing_comes() {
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
  assert_eq!(*world.shop.let_go.lock().unwrap(), 0);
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
      is_a_sentence(&one.refused(install("1.0.2")).await);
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
    until(|| !world.shipmap.asked().is_empty()).await;
    one.change(Change::LooksForUpdates(false)).await;
    one
      .until(|one| !one.settings.as_ref().unwrap().general.looks_for_updates)
      .await;
  });
  nothing_from_now_on(&world);
}

fn nothing_from_now_on(world: &World) {
  world.shipmap.becomes(|shelf| shelf.is = Is::Well);
  let before = world.shipmap.asked().len();
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    world.clock.passes(3 * DAY);
    for ask in [Ask::LookForUpdate, install("1.0.2")] {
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
    one.done(install("1.0.3")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
    assert!(near.work.ends_with_its_windows() && !near.work.works());
    drop(one);
    installs(near.work.take_update().unwrap(), near).await;
  });
  assert_eq!(*world.shop.let_go.lock().unwrap(), 1);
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
    assert_eq!(notes, [("1.0.3", "What is new in 1.0.3."), history[1], history[2]]);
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
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
    drop(one);
    installs(near.work.take_update().unwrap(), near).await;
  });
  assert_eq!(*world.shop.opened.lock().unwrap(), 1);
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    assert_eq!(why(&one), "update.other_windows");
    assert_eq!(offered(&one), Some("1.0.2"));
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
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
      one.done(install("1.0.2")).await;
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
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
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
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
    one.done(Ask::DoNotUpdate).await;
    until_stands(&mut one, |stands| *stands == Stands::AtRest).await;
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
    nothing_comes().await;
    assert!(near.work.works() && near.work.take_update().is_none());
  });
  assert_eq!(world.desk.prompts(), ["Work"]);
}

fn for_another_computer(version: &str, stops_everything: bool, by_itself: bool) -> Wanted {
  Wanted {
    version: version.into(),
    stops_everything,
    by_itself,
  }
}

async fn stand(updates: &UpdatesHere, is_so: impl FnMut(&Updating) -> bool) -> Updating {
  soon(updates.stands().wait_for(is_so)).await.unwrap().clone()
}

#[test]
fn update_for_another_computer_waits_as_any_other_and_phones_give_way_to_it() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.open(chat).await;
    one.done(say(chat, &account, "Work")).await;
    let runner = GivesWay::new(Arc::new(Near {
      work: near.work.clone(),
      folder: near.folder.clone(),
    }));
    let phones = Phones::new(runner.clone(), "Pocket");
    let (phone, mut heard) = soon(Link::<Phone>::open(&phones)).await.unwrap();
    soon(phone.ask(phone::Ask::Follow)).await.unwrap().unwrap();

    let updates = UpdatesHere::new(runner.clone());
    updates.to(for_another_computer("1.0.2", false, true));
    stand(&updates, |stands| *stands == Updating::Waits).await;
    assert!(near.work.works());
    updates.to(for_another_computer("1.0.2", true, false));
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
    assert_eq!(
      stand(&updates, |stands| *stands != Updating::Waits).await,
      Updating::Goes
    );

    soon(async { while heard.next().await.is_ok() {} }).await;
    let refused = soon(runner.reach()).await.err();
    assert!(
      matches!(&refused, Some(RunnerError::NotStarted { why, .. }) if why.key == "update.goes_on"),
      "{refused:?}"
    );
    assert!(near.work.ends_with_its_windows() && !near.work.works());
    assert!(near.work.take_update().is_some());
  });
}

#[test]
fn update_for_another_computer_says_why_it_fails_and_is_tried_again_only_by_a_person() {
  let world = World::with(None);
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    let updates = UpdatesHere::new(GivesWay::new(Arc::new(Near {
      work: near.work.clone(),
      folder: near.folder.clone(),
    })));
    updates.to(for_another_computer("1.0.2", false, true));
    let failed = stand(&updates, |stands| matches!(stands, Updating::Failed { .. })).await;
    let why = told!("update.not_offered", version = "1.0.2").sentence;
    assert_eq!(failed, Updating::Failed { why });
    assert_eq!(now(&one).stands, Stands::AtRest);

    world.shipmap.becomes(|shelf| shelf.newest = Some("1.0.2"));
    let before = world.shipmap.checks();
    updates.to(for_another_computer("1.0.2", false, true));
    nothing_comes().await;
    assert_eq!((world.shipmap.checks(), &*updates.stands().borrow()), (before, &failed));
    updates.to(for_another_computer("1.0.2", false, false));
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
  });
}

#[test]
fn update_for_another_computer_that_has_failed_says_nothing_of_a_later_version() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    let updates = UpdatesHere::new(GivesWay::new(Arc::new(Near {
      work: near.work.clone(),
      folder: near.folder.clone(),
    })));
    updates.to(for_another_computer("1.0.1", false, true));
    stand(&updates, |stands| matches!(stands, Updating::Failed { .. })).await;
    updates.to(for_another_computer("1.0.2", false, true));
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
  });
}

#[test]
fn update_waits_for_an_agent_that_is_being_installed() {
  let installer = Arc::new(OfAgents::default());
  let world = World::with(Some("1.0.2"));
  world.runs_with(installer.clone(), "1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    one.until(|one| offered(one).is_some()).await;
    let codex = Install {
      program: ToInstall::Codex,
      is_update: false,
    };
    let installs = asks(&one, Ask::Install(codex));
    until(|| near.work.works()).await;
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
    installer.goes.notify_one();
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
    drop(installs);
  });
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
      one.done(install("1.0.2")).await;
      until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
      match stops_everything {
        true => {
          let version = "1.0.2".into();
          one
            .done(Ask::Update {
              version,
              stops_everything,
            })
            .await;
        }
        false => world.desk.ends(1),
      }
      until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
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
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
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
    let says = match cfg!(target_os = "macos") {
      true => "update.not_installed_on_a_mac",
      false => "update.not_installed",
    };
    assert_eq!(one.refused(Ask::LookForUpdate).await.told.key, says);
  });
}

#[test]
fn update_is_looked_for_in_the_settings_of_an_earlier_version() {
  let before = r#"{"general": {"theme": "light"}}"#;
  let settings: Settings = serde_json::from_str(before).unwrap();
  assert!(settings.general.looks_for_updates && General::default().looks_for_updates);
}

/// Leaves a runner of 1.0.2 with its package behind, to which 1.0.3 is offered.
fn updated_once() -> World {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    one.until(|one| offered(one).is_some()).await;
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
    drop(one);
    installs(near.work.take_update().unwrap(), near).await;
  });
  world.shipmap.becomes(|shelf| shelf.newest = Some("1.0.3"));
  world.clock.passes(DAY + 1);
  world
}

fn package_of(version: &str, near: &Near) -> PathBuf {
  let ends = match (cfg!(target_os = "macos"), cfg!(target_arch = "aarch64")) {
    (false, _) => "-x64.msi",
    (true, true) => "-arm64.zip",
    (true, false) => "-x86_64.zip",
  };
  let previous = near.data().join("updates/previous");
  previous.join(format!("simpleharness-{version}{ends}"))
}

#[test]
fn update_has_the_package_of_the_version_before_for_the_way_back() {
  let world = updated_once();
  world.runs("1.0.2", async |near| {
    let mut one = Screen::following(near).await;
    one.until(|one| offered(one) == Some("1.0.3")).await;
    let kept = package_of("1.0.2", near);
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "the package of 1.0.2");
    one.done(install("1.0.3")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
    drop(one);
    installs(near.work.take_update().unwrap(), near).await;
    assert!(kept.exists());
    std::fs::write(kept.with_file_name("notes.txt"), "Mine.").unwrap();
    std::fs::write(package_of("0.9.0", near), "somebody has put it there").unwrap();
  });
  world.runs("1.0.3", async |near| {
    assert!(package_of("1.0.2", near).exists() && package_of("1.0.3", near).exists());
  });
  world.shipmap.becomes(|shelf| shelf.newest = Some("1.0.4"));
  world.clock.passes(DAY + 1);
  world.runs("1.0.3", async |near| {
    let mut one = Screen::following(near).await;
    one.until(|one| offered(one) == Some("1.0.4")).await;
    one.done(install("1.0.4")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
    drop(one);
    installs(near.work.take_update().unwrap(), near).await;
  });
  world.runs("1.0.4", async |near| {
    let is_there = |version| package_of(version, near).exists();
    assert!(!is_there("1.0.2"), "two are enough");
    assert!(is_there("1.0.3") && is_there("1.0.4"));
    // Only what the app has put there is its own to throw away.
    assert!(is_there("0.9.0") && package_of("1.0.4", near).with_file_name("notes.txt").exists());
  });
}

#[test]
fn update_goes_on_as_any_other_without_a_whole_package_of_the_version_before() {
  type Loses = fn(&Near);
  let loses: [Loses; 4] = [
    |near| std::fs::remove_file(package_of("1.0.2", near)).unwrap(),
    |near| std::fs::write(package_of("1.0.2", near), "the pakkage of 1.0.2").unwrap(),
    |near| std::fs::write(package_of("1.0.2", near), "the package of 1.0.1").unwrap(),
    |near| {
      let (package, holds) = (package_of("1.0.2", near), "the package of 1.0.1");
      std::fs::write(&package, holds).unwrap();
      let digest: String = Sha256::digest(holds).iter().map(|byte| format!("{byte:02x}")).collect();
      std::fs::write(package.with_added_extension("sha256"), digest).unwrap();
    },
  ];
  for loses in loses {
    let world = updated_once();
    world.runs("1.0.2", async |near| {
      let mut one = Screen::following(near).await;
      one.until(|one| offered(one) == Some("1.0.3")).await;
      loses(near);
      one.done(install("1.0.3")).await;
      until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
      assert!(!package_of("1.0.2", near).exists(), "nobody is to open a damaged one");
      assert_eq!(world.shipmap.asks_for("package"), 2, "one of each new version");
      drop(one);
      installs(near.work.take_update().unwrap(), near).await;
    });
    world.runs("1.0.3", async |near| {
      let changed = now(&Screen::following(near).await).changed.clone().unwrap();
      assert_eq!((&*changed.from, &*changed.to), ("1.0.2", "1.0.3"));
      assert!(package_of("1.0.3", near).exists());
    });
  }
}

#[test]
fn update_installs_no_version_but_the_one_that_was_said_yes_to() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.until(|one| offered(one).is_some()).await;
    assert_eq!(one.refused(install("1.0.1")).await.told.key, "update.other_version");

    // Before it is downloaded.
    world.shipmap.becomes(|shelf| shelf.newest = Some("1.0.3"));
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::NotInstalled { .. })).await;
    assert_eq!((&*why(&one), offered(&one)), ("update.newer_came", Some("1.0.3")));
    assert_eq!(world.shipmap.asks_for("authorize"), 0);
    assert_eq!(one.refused(install("1.0.2")).await.told.key, "update.other_version");

    // And while a chat works.
    one.done(say(chat, &account, "Work")).await;
    one.done(install("1.0.3")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
    world.shipmap.becomes(|shelf| shelf.newest = Some("1.0.4"));
    world.desk.ends(1);
    until_stands(&mut one, |stands| matches!(stands, Stands::NotInstalled { .. })).await;
    assert_eq!((&*why(&one), offered(&one)), ("update.newer_came", Some("1.0.4")));
    assert_eq!(world.shipmap.asks_for("package"), 1);
    assert!(near.work.take_update().is_none());
  });
}

#[test]
fn update_sends_nothing_more_once_it_is_switched_off() {
  for (holds, comes_after) in [
    ("installations", "check"),
    ("check", "authorize"),
    ("authorize", "package"),
  ] {
    let world = World::with(Some("1.0.2"));
    world.shipmap.becomes(|shelf| shelf.holds = Some(holds));
    world.runs("1.0.0", async |near| {
      let mut one = Screen::following(near).await;
      if holds == "authorize" {
        one.until(|one| offered(one).is_some()).await;
        one.done(install("1.0.2")).await;
      }
      until(|| world.shipmap.asks_for(holds) > 0).await;
      one.change(Change::LooksForUpdates(false)).await;
      world.shipmap.becomes(|shelf| shelf.holds = None);
      nothing_comes().await;
      assert_eq!(world.shipmap.asks_for(comes_after), 0, "after {holds}");
      one
        .until(|one| now(one).stands == Stands::AtRest && offered(one).is_none())
        .await;
    });
  }
}

#[test]
fn update_that_is_taken_back_downloads_nothing_more() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    one.until(|one| offered(one).is_some()).await;
    world.shipmap.becomes(|shelf| shelf.holds = Some("authorize"));
    one.done(install("1.0.2")).await;
    until(|| world.shipmap.asks_for("authorize") > 0).await;
    one.done(Ask::DoNotUpdate).await;
    nothing_comes().await;
    world.shipmap.becomes(|shelf| shelf.holds = None);
    nothing_comes().await;
    assert_eq!(world.shipmap.asks_for("package"), 0);
    let packages = near.data().join("updates/packages");
    until(|| std::fs::read_dir(&packages).unwrap().next().is_none()).await;
    // Nothing of the first stands in the way of the second.
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
  });
}

#[test]
fn update_stays_wanted_whatever_the_daily_look_hears() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.until(|one| offered(one).is_some()).await;
    one.done(say(chat, &account, "Work")).await;
    // It is on its way when the person says yes.
    world.shipmap.becomes(|shelf| {
      shelf.holds = Some("check");
      shelf.newest = None;
    });
    let before = world.shipmap.checks();
    world.clock.passes(DAY + 1);
    until(|| world.shipmap.checks() > before).await;
    one.done(install("1.0.2")).await;
    world.shipmap.becomes(|shelf| shelf.holds = None);
    until_stands(&mut one, |stands| matches!(stands, Stands::NotInstalled { .. })).await;
    assert_eq!(why(&one), "update.withdrawn");

    // It is back, and is told of like any other.
    world.shipmap.becomes(|shelf| shelf.newest = Some("1.0.2"));
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
    assert_eq!((now(&one).wanted(), offered(&one)), (Some("1.0.2"), Some("1.0.2")));
    world.shipmap.becomes(|shelf| shelf.newest = None);
    world.clock.passes(DAY + 1);
    nothing_comes().await;
    assert!(matches!(now(&one).stands, Stands::WhenDone { .. }));
    one.done(Ask::DoNotUpdate).await;
    until_stands(&mut one, |stands| *stands == Stands::AtRest).await;
  });
}

#[test]
fn update_does_not_go_on_if_the_last_window_goes_during_the_last_look() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.until(|one| offered(one).is_some()).await;
    one.done(say(chat, &account, "Work")).await;
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
    let before = world.shipmap.checks();
    world.shipmap.becomes(|shelf| shelf.holds = Some("check"));
    world.desk.ends(1);
    until(|| world.shipmap.checks() > before).await;
    drop(one);
    nothing_comes().await;
    world.shipmap.becomes(|shelf| shelf.holds = None);
    nothing_comes().await;
    assert!(!near.work.ends_with_its_windows() && near.work.take_update().is_none());
    assert_eq!(now(&Screen::following(near).await).stands, Stands::AtRest);
  });
}

#[test]
fn update_begins_nothing_that_was_planned_and_what_waited_goes_if_it_is_not_installed() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.until(|one| offered(one).is_some()).await;
    one.done(plan(chat, &account, "Good morning", MORNING, None)).await;
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
    world.clock.is_set_to(MORNING);
    nothing_comes().await;
    assert!(world.desk.prompts().is_empty());
    assert!(!near.work.works() && near.work.ends_with_its_windows());

    one.change(Change::LooksForUpdates(false)).await;
    until(|| world.desk.prompts() == ["Good morning"]).await;
    assert!(near.work.works() && near.work.take_update().is_none());
  });
}

#[test]
fn update_begins_nothing_between_the_runner_and_its_end() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.until(|one| offered(one).is_some()).await;
    one.done(plan(chat, &account, "Good morning", MORNING, None)).await;
    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
    let _ready = near.work.take_update().unwrap();
    world.clock.is_set_to(MORNING);
    nothing_comes().await;
    assert!(world.desk.prompts().is_empty());
  });
}

struct HandedOver {
  world: World,
  courier: Child,
  input: ChildStdin,
  _output: BufReader<ChildStdout>,
  runner: Child,
  package: PathBuf,
}

fn hands_over() -> HandedOver {
  hands_over_to(World::with(Some("1.0.2")), Path::new("nothing"))
}

fn hands_over_to(world: World, window: &Path) -> HandedOver {
  let source = json!({"From": {
    "address": world.shipmap.address,
    "key": Shipmap::key(),
    "version": "1.0.0",
  }});
  let starts = || {
    Command::new(env!("CARGO_BIN_EXE_simpleharness-practice"))
      .arg(ERRANDS)
      .arg(world.folder.path())
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .spawn()
      .unwrap()
  };
  // Any program will do. This one ends when its input does.
  let (runner, mut courier) = (starts(), starts());
  let mut input = courier.stdin.take().unwrap();
  let mut output = BufReader::new(courier.stdout.take().unwrap());
  let mut does = |errand: Value| -> Value {
    writeln!(input, "{errand}").unwrap();
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    let said: Value = serde_json::from_str(&line).unwrap();
    said.get("Ok").unwrap_or_else(|| panic!("{said}")).clone()
  };
  does(source);
  let found = does(json!("Look"));
  let release = &found["release"];
  let package = does(json!({"Fetch": {"release": release, "into": world.folder.path()}}));
  let updates = world.folder.path().join("updates");
  std::fs::write(updates.join("going.json"), found["record"].to_string()).unwrap();
  does(json!({"Install": {"release": release, "runner": runner.id(), "window": window}}));
  HandedOver {
    package: package["file"].as_str().unwrap().into(),
    world,
    courier,
    input,
    _output: output,
    runner,
  }
}

#[test]
fn update_begins_the_installer_only_once_the_runner_has_ended() {
  let HandedOver {
    world,
    mut courier,
    input,
    mut runner,
    ..
  } = hands_over();
  let installed = world.folder.path().join("updates/installed");
  let mut nothing_is_installed = || {
    std::thread::sleep(Duration::from_millis(300));
    assert!(!installed.exists() && courier.try_wait().unwrap().is_none());
  };
  nothing_is_installed();
  // The files of a program that ends are closed before it has ended.
  drop(input);
  nothing_is_installed();
  drop(runner.stdin.take());
  runner.wait().unwrap();
  assert!(courier.wait().unwrap().success());
  assert_eq!(std::fs::read_to_string(installed).unwrap(), "the package of 1.0.2");
}

#[test]
fn update_that_is_damaged_while_the_runner_ends_is_not_installed() {
  let HandedOver {
    world,
    mut courier,
    input,
    mut runner,
    package,
    ..
  } = hands_over();
  drop(input);
  std::thread::sleep(Duration::from_millis(300));
  assert!(courier.try_wait().unwrap().is_none());
  std::fs::write(package, "the package of 1.0.9").unwrap();
  drop(runner.stdin.take());
  runner.wait().unwrap();
  courier.wait().unwrap();
  let updates = world.folder.path().join("updates");
  assert!(!updates.join("installed").exists());
  let record: Value = serde_json::from_slice(&std::fs::read(updates.join("going.json")).unwrap()).unwrap();
  assert_eq!(record["why"]["key"], "update.not_started");
}

#[test]
fn update_about_to_be_installed_sends_nothing_that_waits_and_suggests_nothing() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one,
      chat,
      account,
      project,
      ..
    } = set(near).await;
    one.until(|one| offered(one).is_some()).await;
    for (words, turns) in [("One", 1), ("Two", 2)] {
      one.say(chat, &account, words).await;
      world.desk.ends(1);
      one.until_ended(chat, turns).await;
    }
    let wanted = |one: &Screen| one.open[&chat].suggestion.clone();
    one.until(|one| wanted(one).is_some()).await;
    let suggests = Ask::Suggest {
      chat,
      reply: wanted(&one).unwrap().reply,
    };
    let other = one.begin(&project, None).await;
    one.open(other).await;
    one.say(other, &account, "Three").await;
    until(|| world.desk.prompts().len() == 3).await;
    one.say(other, &account, "Waits").await;
    one.done(Ask::Stop(other)).await;
    until_rows(&mut one, other, &[("Waits", NOT_SENT)]).await;
    until(|| !near.work.works()).await;
    let is_away = |one: &Screen| one.shown(other).chat.put_away;
    one
      .done(Ask::PutAway {
        chat: other,
        away: true,
      })
      .await;
    one.until(is_away).await;

    one.done(install("1.0.2")).await;
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
    let refused = one.refused(Ask::SendFirst { chat: other }).await;
    assert_eq!(refused.told.key, "update.installs");
    one.done(suggests.clone()).await;
    nothing_comes().await;
    assert!(is_away(&one), "nothing has happened to it");
    assert_eq!(world.desk.prompts().len(), 3);

    // It is not installed after all.
    one.change(Change::LooksForUpdates(false)).await;
    until_stands(&mut one, |stands| *stands == Stands::AtRest).await;
    one.done(suggests).await;
    until(|| world.desk.prompts().len() == 4).await;
    assert_eq!(
      one.ask(Ask::SendFirst { chat: other }).await,
      Ok(Reply::SentFirst(true))
    );
    until(|| world.desk.prompts().last().is_some_and(|last| last.ends_with("Waits"))).await;
    world.desk.ends(2);
    until(|| !near.work.works()).await;
  });
}

#[test]
fn update_waits_for_a_message_that_brings_back_its_chat() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.until(|one| offered(one).is_some()).await;
    one.say(chat, &account, "One").await;
    until(|| world.desk.prompts().len() == 1).await;
    one.say(chat, &account, "Waits").await;
    one.done(Ask::Stop(chat)).await;
    until_rows(&mut one, chat, &[("Waits", NOT_SENT)]).await;
    until(|| !near.work.works()).await;
    one.done(Ask::PutAway { chat, away: true }).await;
    one.until(|one| one.shown(chat).chat.put_away).await;

    // Nobody can write now, so the chat stays put away for as long as this lasts.
    let database = Connection::open(near.data().join("simpleharness.db")).unwrap();
    database.execute_batch("BEGIN IMMEDIATE").unwrap();
    let two = Screen::following(near).await;
    let sends = two.ask(Ask::SendFirst { chat });
    let meanwhile = async {
      nothing_comes().await;
      one.done(install("1.0.2")).await;
      until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
      nothing_comes().await;
      until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
      assert_eq!(world.desk.prompts().len(), 1);
      database.execute_batch("ROLLBACK").unwrap();
    };
    let (sent, ()) = tokio::join!(sends, meanwhile);
    assert_eq!(sent, Ok(Reply::SentFirst(true)));
    until(|| world.desk.prompts().last().is_some_and(|last| last.ends_with("Waits"))).await;
    one.until(|one| !one.shown(chat).chat.put_away).await;
    world.desk.ends(1);
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
  });
}

#[test]
fn update_waits_for_a_suggestion_that_is_asked_for() {
  let world = World::with(Some("1.0.2"));
  world.runs("1.0.0", async |near| {
    let Set {
      mut one, chat, account, ..
    } = set(near).await;
    one.until(|one| offered(one).is_some()).await;
    for (words, turns) in [("One", 1), ("Two", 2)] {
      one.say(chat, &account, words).await;
      world.desk.ends(1);
      one.until_ended(chat, turns).await;
    }
    let wanted = |one: &Screen| one.open[&chat].suggestion.clone();
    one.until(|one| wanted(one).is_some()).await;
    let reply = wanted(&one).unwrap().reply;
    until(|| !near.work.works()).await;

    // Both are asked at once: what has only begun counts as well as what the agent has already heard.
    one.done(Ask::Suggest { chat, reply }).await;
    one.done(install("1.0.2")).await;
    until(|| world.desk.prompts().len() == 3).await;
    nothing_comes().await;
    until_stands(&mut one, |stands| matches!(stands, Stands::WhenDone { .. })).await;
    world.desk.ends(1);
    until_stands(&mut one, |stands| matches!(stands, Stands::Installing { .. })).await;
    assert_eq!(world.desk.prompts().len(), 3);
  });
}

const VERSIONS: &str = r#"{"format": 1,
  "claude_code": {"tried": ["2.1.312"], "breaks": {}},
  "codex": {"tried": ["0.180.0"], "breaks": {"0.190.0": "Pictures don’t reach it."}}}"#;
const LATER_VERSIONS: &str = r#"{"format": 1,
  "claude_code": {"tried": ["2.1.312", "2.2.0"], "breaks": {}},
  "codex": {"tried": ["0.180.0", "0.190.0"], "breaks": {}}}"#;

struct Installed(tempfile::TempDir);

impl Installed {
  fn with(claude_code: &str, codex: &str) -> Arc<Self> {
    let installed = Self(tempfile::tempdir().unwrap());
    for (name, says) in [
      ("claude", r#"echo {"loggedIn":true}"#),
      ("codex", "echo Logged in using ChatGPT 1>&2"),
    ] {
      let version = types(&format!("{name}.txt"));
      let does = here(
        &format!("@echo off\r\nif \"%~1\"==\"--version\" goto version\r\n{says}\r\nexit /b 0\r\n:version\r\n{version}"),
        &format!(
          "if [ \"$1\" = --version ]; then {version}exit 0; fi\n{}\n",
          says.replace("{\"loggedIn\":true}", "'{\"loggedIn\":true}'")
        ),
      )
      .to_owned();
      program::install(installed.0.path(), name, &does);
    }
    installed.becomes(claude_code, codex);
    Arc::new(installed)
  }

  fn becomes(&self, claude_code: &str, codex: &str) {
    std::fs::write(
      self.0.path().join("claude.txt"),
      format!("{claude_code} (Claude Code)\n"),
    )
    .unwrap();
    std::fs::write(self.0.path().join("codex.txt"), format!("codex-cli {codex}\n")).unwrap();
  }
}

impl Agents for Installed {
  fn agent<'a>(
    &'a self,
    _: &'a SettingsStore,
    account: &'a str,
    _: agent::Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let (folder, home) = (self.0.path(), Some(self.0.path().join("home")));
    let agent: Arc<dyn Agent> = match account {
      "codex" => Arc::new(Codex::new(home, folder).with_path(folder)),
      _ => Arc::new(ClaudeCode::new(home, folder).with_path(folder)),
    };
    Box::pin(async { Ok(agent) })
  }
}

async fn program_of(screen: &Screen, account: &str) -> Program {
  let checked = screen.checked(account).await;
  checked.installed.unwrap_or_else(|| panic!("{:?}", checked.standing))
}

async fn trials(screen: &Screen) -> [Option<Trial>; 2] {
  [
    program_of(screen, "claude-code").await.trial,
    program_of(screen, "codex").await.trial,
  ]
}

async fn until_trials(screen: &Screen, are: [Option<Trial>; 2]) {
  soon(async {
    while trials(screen).await != are {
      sleep(Duration::from_millis(10)).await;
    }
  })
  .await;
}

fn breaks() -> Option<Trial> {
  Some(Trial::Breaks("Pictures don’t reach it.".into()))
}

#[test]
fn update_look_brings_the_versions_that_were_tried_once_a_day() {
  let world = World::with(None);
  let lists = || world.shipmap.asks_for("versions.json");
  world.shipmap.becomes(|shelf| shelf.versions = Some(VERSIONS.into()));
  let installed = Installed::with("2.2.0", "0.190.0");
  world.runs_with(installed.clone(), "1.0.0", async |near| {
    let one = Screen::following(near).await;
    until_trials(&one, [Some(Trial::NotTried), breaks()]).await;
    installed.becomes("2.1.312", "0.191.0");
    let claude_code = program_of(&one, "claude-code").await;
    assert_eq!((&*claude_code.version, claude_code.trial), ("2.1.312", None));
    let codex = program_of(&one, "codex").await;
    assert_eq!((&*codex.version, codex.trial), ("0.191.0", Some(Trial::NotTried)));
    installed.becomes("2.2.0", "0.190.0");
    world.clock.passes(DAY - 1);
    nothing_comes().await;
    assert_eq!(lists(), 1);

    // It cannot be fetched, and then it can no longer be read.
    let too_long = format!("{VERSIONS}{} and more", " ".repeat(3 * 1024 * 1024)).replace("Pictures", "Letters");
    for (times, versions) in [
      (2, None),
      (3, Some("<html>Welcome</html>".to_owned())),
      (4, Some(too_long)),
    ] {
      world.shipmap.becomes(|shelf| shelf.versions = versions);
      world.clock.passes(DAY + 1);
      until(|| lists() == times).await;
      nothing_comes().await;
      assert_eq!(trials(&one).await, [Some(Trial::NotTried), breaks()]);
    }
    world
      .shipmap
      .becomes(|shelf| shelf.versions = Some(LATER_VERSIONS.into()));
    world.clock.passes(DAY + 1);
    until_trials(&one, [None, None]).await;
    installed.becomes("2.2.1", "0.190.0");
  });
  // The next runner knows it without asking.
  let before = lists();
  world.runs_with(installed, "1.0.0", async |near| {
    let one = Screen::following(near).await;
    assert_eq!(trials(&one).await, [Some(Trial::NotTried), None]);
    assert_eq!(lists(), before);
  });
}

async fn an_hour_later(world: &World) {
  let before = world.shipmap.asked().len();
  world.clock.passes(61);
  until(|| world.shipmap.asked().len() > before).await;
  nothing_comes().await;
}

#[test]
fn update_look_that_fails_every_hour_asks_for_the_versions_only_once() {
  for versions in [Some(VERSIONS.to_owned()), None] {
    let world = World::with(None);
    let lists = || world.shipmap.asks_for("versions.json");
    let has_one = versions.is_some();
    world.shipmap.becomes(|shelf| {
      shelf.is = Is::Broken;
      shelf.versions = versions;
    });
    let installed = Installed::with("2.2.0", "0.180.0");
    world.runs_with(installed.clone(), "1.0.0", async |near| {
      let mut one = Screen::following(near).await;
      until(|| lists() == 1).await;
      until_trials(&one, [has_one.then_some(Trial::NotTried), None]).await;
      an_hour_later(&world).await;
      an_hour_later(&world).await;
      assert_eq!(lists(), 1);
      world.shipmap.becomes(|shelf| shelf.is = Is::Well);
      world.clock.passes(61);
      one.until(|one| now(one).looked.is_some()).await;
      one.done(Ask::LookForUpdate).await;
      nothing_comes().await;
      assert_eq!(lists(), 1);
    });
    world.runs_with(installed, "1.0.0", async |near| {
      let one = Screen::following(near).await;
      one.done(Ask::LookForUpdate).await;
      assert_eq!(lists(), 1, "the next runner knows that it was asked for");
      world.clock.passes(DAY + 1);
      until(|| lists() == 2).await;
    });
  }
}

#[test]
fn update_looks_at_the_same_time_ask_for_the_versions_once() {
  let world = World::with(None);
  world.shipmap.becomes(|shelf| {
    shelf.versions = Some(VERSIONS.into());
    shelf.holds = Some("versions.json");
  });
  world.runs_with(Installed::with("2.2.0", "0.190.0"), "1.0.0", async |near| {
    let mut one = Screen::following(near).await;
    until(|| world.shipmap.asks_for("versions.json") == 1).await;
    one.done(Ask::LookForUpdate).await;
    assert_eq!(trials(&one).await, [None, None]);
    assert_eq!(now(&one).versions, None);
    world.shipmap.becomes(|shelf| shelf.holds = None);
    one.until(|one| now(one).versions.is_some()).await;
    assert_eq!(trials(&one).await, [Some(Trial::NotTried), breaks()]);
    assert_eq!(world.shipmap.asks_for("versions.json"), 1);
  });
}

#[test]
fn update_look_without_a_list_says_nothing_about_versions() {
  let world = World::with(None);
  world.runs_with(Installed::with("9.0.0", "9.0.0"), "1.0.0", async |near| {
    let one = Screen::following(near).await;
    until(|| world.shipmap.asks_for("versions.json") == 1).await;
    nothing_comes().await;
    for account in ["claude-code", "codex"] {
      let installed = program_of(&one, account).await;
      assert_eq!((&*installed.version, installed.trial), ("9.0.0", None));
    }
  });
}

#[test]
fn update_or_not_the_version_and_the_account_come_in_one_answer() {
  let world = World::with(None);
  let installed = Installed::with("2.2.0", "0.163.9");
  world.runs_with(installed.clone(), "1.0.0", async |near| {
    let one = Screen::following(near).await;
    for (version, is_refused) in [("0.163.9", true), ("0.164.0", false), ("0.137.0-alpha.1", true)] {
      installed.becomes("2.2.0", version);
      let codex = one.checked("codex").await;
      assert_eq!(codex.installed.unwrap().version, version);
      let too_old = codex
        .standing
        .err()
        .is_some_and(|refusal| refusal.told.key == "codex.too_old");
      assert_eq!(too_old, is_refused, "{version}");
    }
  });
}

#[test]
fn update_look_that_is_switched_off_brings_no_versions() {
  let world = World::with(None);
  world.shipmap.becomes(|shelf| {
    shelf.versions = Some(VERSIONS.into());
    shelf.holds = Some("versions.json");
  });
  let installed = Installed::with("2.2.0", "0.190.0");
  world.runs_with(installed, "1.0.0", async |near| {
    let one = Screen::following(near).await;
    until(|| world.shipmap.asks_for("versions.json") == 1).await;
    one.change(Change::LooksForUpdates(false)).await;
    world.shipmap.becomes(|shelf| shelf.holds = None);
    let before = world.shipmap.asked().len();
    world.clock.passes(3 * DAY);
    nothing_comes().await;
    assert_eq!(trials(&one).await, [None, None]);
    assert_eq!(world.shipmap.asked().len(), before);
    one.change(Change::LooksForUpdates(true)).await;
    until_trials(&one, [Some(Trial::NotTried), breaks()]).await;
  });
}
