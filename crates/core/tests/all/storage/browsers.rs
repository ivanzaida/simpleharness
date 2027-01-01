use std::cell::Cell;
use std::env::{current_exe, var_os};
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::{scope, sleep};
use std::time::{Duration, Instant};

use simpleharness_core::storage::{Step, Stopped};
use tempfile::TempDir;

use super::{Pc, junction, seen};

const HOLDS: &str = "SIMPLEHARNESS_TEST_HOLDS";
const UNTIL: &str = "SIMPLEHARNESS_TEST_UNTIL";
const COOKIES: &str = "Default/Network/Cookies";
const PATIENCE: Duration = Duration::from_secs(60);

fn is_held(file: &Path) -> bool {
  fs::read(file).is_err()
}

/// A program with the name of the engine that, like it, holds a file that nobody else can read.
struct Browser {
  process: Child,
  cookies: PathBuf,
  goes: PathBuf,
  _program: TempDir,
}

impl Browser {
  fn starts(folder: &Path) -> Self {
    Self::named("msedgewebview2.exe", folder)
  }

  fn named(name: &str, folder: &Path) -> Self {
    // Beside the tests, for a hard link does not reach another disk.
    let program = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let engine = program.path().join(name);
    fs::hard_link(current_exe().unwrap(), &engine).unwrap();
    let (cookies, goes) = (folder.join(COOKIES), program.path().join("goes"));
    fs::create_dir_all(cookies.parent().unwrap()).unwrap();
    fs::write(&cookies, "a sign-in to a page").unwrap();
    let process = Command::new(engine)
      .args(["--exact", "storage::browsers::is_a_browser", "--ignored", "--"])
      .arg(format!("--user-data-dir={}", folder.display()))
      .env(HOLDS, &cookies)
      .env(UNTIL, &goes)
      .stdin(Stdio::null())
      .stdout(Stdio::null())
      .spawn()
      .unwrap();
    let begun = Instant::now();
    while !is_held(&cookies) {
      assert!(begun.elapsed() < PATIENCE, "nobody holds the file");
      sleep(Duration::from_millis(10));
    }
    Self {
      process,
      cookies,
      goes,
      _program: program,
    }
  }

  fn goes(&self) {
    fs::write(&self.goes, "").unwrap();
  }

  fn still_runs(&mut self) -> bool {
    self.process.try_wait().unwrap().is_none()
  }
}

impl Drop for Browser {
  fn drop(&mut self) {
    drop(self.process.kill());
    drop(self.process.wait());
  }
}

#[test]
#[ignore = "only the tests of this file start it, as the browser"]
fn is_a_browser() {
  let (Some(file), Some(until)) = (var_os(HOLDS), var_os(UNTIL)) else {
    return;
  };
  let begun = Instant::now();
  // Whoever looks whether it is held has it open for a moment.
  let _held = loop {
    match OpenOptions::new().read(true).share_mode(0).open(&file) {
      Ok(held) => break held,
      Err(error) => assert!(begun.elapsed() < PATIENCE, "{error}"),
    }
    sleep(Duration::from_millis(1));
  };
  while !Path::new(&until).exists() && begun.elapsed() < 3 * PATIENCE {
    sleep(Duration::from_millis(10));
  }
}

#[test]
fn storage_waits_until_the_browser_has_gone_and_copies_nothing_before() {
  let pc = Pc::new();
  let mut browser = Browser::starts(&pc.old.join("web/EB Web View"));
  let waited = Cell::new(0);
  let goes_on = |step: Step| {
    if step == Step::Waits {
      let place = pc.home().read().unwrap().unwrap();
      assert!(!pc.new.exists() && place.filled.is_none());
      waited.set(waited.get() + 1);
      if waited.get() == 3 {
        browser.goes();
      }
    } else {
      assert!(!is_held(&browser.cookies));
    }
    true
  };
  pc.moves(&goes_on).unwrap();
  assert!(waited.get() >= 3);
  assert!(browser.process.wait().unwrap().success(), "it was ended by force");
  let before = seen(&pc.old);
  assert_eq!(pc.starts(), pc.new);
  pc.only_the_new_one_is_there(&before);
}

#[test]
fn storage_ends_only_its_own_browser_if_that_does_not_go() {
  let pc = Pc::new();
  let mut own = Browser::starts(&pc.old.join("web/EBWebView"));
  // The name of its folder begins like that of ours.
  let mut of_the_person = Browser::starts(&pc.all.path().join("old of the person"));
  pc.moves(&|_| true).unwrap();
  assert!(!own.still_runs());
  assert!(of_the_person.still_runs() && is_held(&of_the_person.cookies));
  let before = seen(&pc.old);
  assert_eq!(pc.starts(), pc.new);
  pc.only_the_new_one_is_there(&before);
}

#[test]
fn storage_stays_where_a_browser_of_somebody_else_works_in_it() {
  let is_in_use = |name: &str, profile: &dyn Fn(&Pc) -> PathBuf| {
    let pc = Pc::new();
    let mut another = Browser::named(name, &profile(&pc));
    is_said_and_left_alone(&pc, &mut [&mut another]);
    drop(another);
    pc.only_the_old_one_is_there(&seen(&pc.old));
  };
  scope(|all| {
    all.spawn(|| is_in_use("msedge.exe", &|pc| pc.old.join("profile of a test")));
    all.spawn(|| is_in_use("chrome.exe", &|pc| pc.old.join("web/EBWebView")));
    all.spawn(|| is_in_use("chrome.exe", &|pc| pc.old.join("to the project/profile")));
    all.spawn(|| {
      is_in_use("brave.exe", &|pc| {
        let link = pc.all.path().join("link");
        junction(&link, &pc.old);
        link.join("nothing in it")
      });
    });
  });
}

fn is_said_and_left_alone(pc: &Pc, browsers: &mut [&mut Browser]) {
  let Err(Stopped::Failed(why)) = pc.moves(&|_| true) else {
    panic!("it moved")
  };
  assert_eq!(why.key, "storage.in_use");
  assert!(browsers.iter_mut().all(|browser| browser.still_runs()));
  assert_eq!(pc.home().read().unwrap().unwrap().not_moved, Some(why));
}

#[test]
fn storage_does_not_even_end_its_own_browser_beside_one_of_somebody_else() {
  let pc = Pc::new();
  let mut own = Browser::starts(&pc.old.join("web/EBWebView"));
  let mut another = Browser::starts(&pc.old.join("web/EBWebView/of a test"));
  is_said_and_left_alone(&pc, &mut [&mut own, &mut another]);
}

#[test]
fn storage_can_be_cancelled_while_the_browser_is_waited_for() {
  let pc = Pc::new();
  let mut browser = Browser::starts(&pc.old.join("web/EBWebView"));
  let ended = pc.moves(&|step| step != Step::Waits);
  assert!(matches!(ended, Err(Stopped::Cancelled)));
  assert!(browser.still_runs());
  browser.goes();
  browser.process.wait().unwrap();
  let before = seen(&pc.old);
  pc.only_the_old_one_is_there(&before);
  assert_eq!(fs::read_to_string(&browser.cookies).unwrap(), "a sign-in to a page");
}
