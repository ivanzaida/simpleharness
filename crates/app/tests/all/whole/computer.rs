use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use simpleharness_link::data_folder::{HOME, Home, Place};
use simpleharness_link::local::Local;
use simpleharness_link::runner::{Runner, RunnerError, Way};
use tempfile::TempDir;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::Mutex;

use system::{NO_FILE, Running, quiet, tidy_up, who_answers};

#[cfg_attr(windows, path = "computer/windows.rs")]
#[cfg_attr(target_os = "macos", path = "computer/mac.rs")]
mod system;

/// `Local` waits half a minute for a runner, which is not enough on a computer that builds as well.
const STARTS: usize = 6;
const TO_LET_GO: Duration = Duration::from_secs(120);
const BRIEF: Duration = Duration::from_millis(10);

pub struct Computer {
  door: Arc<Door>,
  project: PathBuf,
  folder: Option<TempDir>,
  runtime: Option<Runtime>,
  #[cfg(windows)]
  openings: AtomicUsize,
}

impl Computer {
  pub fn new() -> Self {
    // The runner is given another folder for its data, so that this one is as empty as on the first day.
    Self::with("beside")
  }

  pub fn with_the_project() -> Self {
    Self::with("data")
  }

  fn with(data: &str) -> Self {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path().join("ferry-times");
    writes_the_project(&project, &folder.path().join(data));
    let data = folder.path().join("data");
    let home = Home::new(folder.path().join("home"), None);
    if cfg!(windows) {
      let place = Place {
        folder: data.clone(),
        ..Place::default()
      };
      home.write(&place).unwrap();
    }
    let runtime = Builder::new_multi_thread()
      .worker_threads(1)
      .enable_all()
      .build()
      .unwrap();
    let door = Door {
      home,
      data,
      running: Arc::default(),
      dooms: AtomicUsize::new(0),
      runtime: runtime.handle().clone(),
    };
    Self {
      door: Arc::new(door),
      project,
      folder: Some(folder),
      runtime: Some(runtime),
      #[cfg(windows)]
      openings: AtomicUsize::new(0),
    }
  }

  pub fn runner(&self) -> Arc<dyn Runner> {
    Arc::new(Doorway(self.door.clone()))
  }

  pub fn project(&self) -> &Path {
    &self.project
  }

  pub fn data(&self) -> &Path {
    &self.door.data
  }

  #[cfg(windows)]
  pub fn folder(&self) -> PathBuf {
    self.door.folder()
  }

  #[cfg(windows)]
  pub fn awaits_that_the_runner_opens_the_app(&self) {
    let openings = self.openings.fetch_add(1, Ordering::SeqCst) + 1;
    let (opened, began) = (self.door.home.folder().join("opened"), Instant::now());
    while fs::read(&opened).map_or(0, |opened| opened.len()) < openings {
      assert!(began.elapsed() < TO_LET_GO, "the app is not opened again");
      thread::sleep(BRIEF);
    }
  }

  pub fn has_written(&self, text: &str) -> bool {
    let mut folders = vec![self.door.data.clone()];
    while let Some(folder) = folders.pop() {
      for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
          folders.push(path);
        } else if fs::read(&path).is_ok_and(|bytes| bytes.windows(text.len()).any(|part| part == text.as_bytes())) {
          return true;
        }
      }
    }
    false
  }

  /// Of every runner from now on. What was said before no longer counts.
  pub fn clock_is_ahead(&self, minutes: u64) {
    let own = self.data().join("practice");
    // In one go, for the runner looks at it at any moment.
    fs::write(own.join("clock.new"), minutes.to_string()).unwrap();
    fs::rename(own.join("clock.new"), own.join("clock")).unwrap();
  }

  /// Of every runner from now on, and its words are in `tests/all/support/shell.rs` of the core.
  #[cfg_attr(not(windows), expect(dead_code, reason = "no terminal starts a shell on a Mac yet"))]
  pub fn plays_the_shell(&self) {
    fs::write(self.data().join("practice").join("played-shell"), "").unwrap();
  }

  /// Another one can only be started once what this gives is dropped.
  pub fn kills_the_runner(&self) -> impl Drop + use<> {
    let running = self.door.runtime.block_on(self.door.running.clone().lock_owned());
    running.last().expect("a window has started it").kill();
    running
  }

  pub fn kills_the_next_runner_at_its_start(&self) {
    self.door.dooms.store(1, Ordering::SeqCst);
  }

  pub fn comes_to_rest(&self) {
    let running = self.door.runtime.block_on(self.door.running.lock());
    let began = Instant::now();
    while running.iter().any(Running::is_at_work) {
      assert!(began.elapsed() < TO_LET_GO, "something still runs");
      thread::sleep(BRIEF);
    }
  }

  pub fn runners_so_far(&self) -> usize {
    self.door.runtime.block_on(self.door.running.lock()).len()
  }
}

impl Drop for Computer {
  fn drop(&mut self) {
    // Whoever is about to start one has to be done with it first.
    for runner in self.door.runtime.block_on(self.door.running.lock()).drain(..) {
      runner.end();
    }
    let runtime = self.runtime.take();
    runtime.into_iter().for_each(Runtime::shutdown_background);
    let folder = self.folder.take().map(TempDir::keep);
    let is_gone = folder.is_none_or(|folder| {
      tidy_up(&folder);
      let began = Instant::now();
      // Windows lets go of the files of a program a moment after it has ended.
      while fs::remove_dir_all(&folder).is_err() && folder.exists() {
        if began.elapsed() > TO_LET_GO {
          return false;
        }
        thread::sleep(BRIEF);
      }
      true
    });
    assert!(is_gone || thread::panicking(), "something still holds on to the folder");
  }
}

struct Door {
  /// What says where the data are, once they have moved.
  home: Home,
  data: PathBuf,
  running: Arc<Mutex<Vec<Running>>>,
  dooms: AtomicUsize,
  runtime: tokio::runtime::Handle,
}

struct Doorway(Arc<Door>);

impl Runner for Doorway {
  fn name(&self) -> &str {
    Local::NAME
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let door = self.0.clone();
    // It goes on without the window that asked, or a runner would be started that nobody knows of.
    let reached = self.0.runtime.spawn(async move { door.reach().await });
    Box::pin(async { reached.await.expect("the computer is still there") })
  }
}

impl Door {
  fn folder(&self) -> PathBuf {
    match cfg!(windows) {
      true => self.home.find().unwrap(),
      false => self.data.clone(),
    }
  }

  async fn reach(&self) -> Result<Way, RunnerError> {
    let mut running = self.running.lock().await;
    let local = |folder: &Path| match cfg!(windows) {
      true => Local::new(practice(), folder).arg(HOME).arg(self.home.folder()),
      false => Local::new(practice(), folder),
    };
    let mut folder = self.folder();
    let mut starts = 1;
    let way = loop {
      match local(&folder).reach().await {
        Err(RunnerError::NotStarted { why, .. }) if why.key == "runner.not_ready" && starts < STARTS => starts += 1,
        // As `OnThisComputer` does it.
        Err(RunnerError::NotStarted { .. }) if self.folder() != folder => folder = self.folder(),
        reached => break reached?,
      }
    };
    let number = who_answers(&folder).await;
    if let Some(number) = number
      && running.last().is_none_or(|last| last.number != number)
    {
      running.push(Running::of(number));
    }
    if self.dooms.swap(0, Ordering::SeqCst) > 0 {
      running.last().expect("it was just put there").kill();
    }
    Ok(way)
  }
}

pub fn practice() -> PathBuf {
  let tests = env::current_exe().unwrap();
  let built = tests
    .ancestors()
    .nth(2)
    .unwrap()
    .join(format!("simpleharness-practice{}", env::consts::EXE_SUFFIX));
  assert!(
    built.exists(),
    "`python scripts/dev.py test` has not built {}",
    built.display()
  );
  built
}

fn writes_the_project(project: &Path, data: &Path) {
  let mut practice = Command::new(practice());
  runs(practice.arg("--project").args([project, data]));
  let who = [
    "user.name=Practice",
    "user.email=practice@example.invalid",
    "core.autocrlf=false",
  ];
  for command in [
    &["init", "--initial-branch", "main"][..],
    &["add", "."],
    &["commit", "--message", "Read the timetables of the ferries"],
  ] {
    let mut git = Command::new("git");
    for (name, _) in env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("GIT_")) {
      git.env_remove(name);
    }
    git.env("GIT_CONFIG_GLOBAL", NO_FILE).env("GIT_CONFIG_NOSYSTEM", "1");
    git
      .current_dir(project)
      .args(who.iter().flat_map(|who| ["-c", who]))
      .args(command);
    runs(&mut git);
  }
}

fn runs(command: &mut Command) {
  let done = quiet(command).stdin(Stdio::null()).output().unwrap();
  assert!(
    done.status.success(),
    "{command:?}: {}",
    String::from_utf8_lossy(&done.stderr)
  );
}
