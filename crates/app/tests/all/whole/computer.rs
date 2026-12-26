use std::env;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{from_mut, from_ref, null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use simpleharness_link::local::{Local, address};
use simpleharness_link::runner::{Runner, RunnerError, Way};
use tempfile::TempDir;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::Mutex;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, WAIT_OBJECT_0};
use windows_sys::Win32::System::JobObjects::{
  AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
  JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
  JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::System::Threading::{
  CREATE_NO_WINDOW, INFINITE, OpenProcess, PROCESS_SET_QUOTA, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
  WaitForSingleObject,
};

/// `Local` waits half a minute for a runner, which is not enough on a computer that builds as well.
const STARTS: usize = 6;
const TO_LET_GO: Duration = Duration::from_secs(120);
const BRIEF: Duration = Duration::from_millis(10);
/// Windows leaves it to whoever uses the browser. It is a link that nobody may look into, and `remove_dir_all` would.
const LOCKED: &str = r"data\practice\home\AppData\Local\Microsoft\Windows\INetCache\Content.IE5";

pub struct Computer {
  door: Arc<Door>,
  project: PathBuf,
  folder: Option<TempDir>,
  runtime: Option<Runtime>,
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
    let runtime = Builder::new_multi_thread()
      .worker_threads(1)
      .enable_all()
      .build()
      .unwrap();
    let door = Door {
      local: Local::new(practice(), &data),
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
      let _ = fs::remove_dir(folder.join(LOCKED));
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
  local: Local,
  data: PathBuf,
  running: Arc<Mutex<Vec<Running>>>,
  dooms: AtomicUsize,
  runtime: tokio::runtime::Handle,
}

struct Doorway(Arc<Door>);

impl Runner for Doorway {
  fn name(&self) -> &str {
    self.0.local.name()
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let door = self.0.clone();
    // It goes on without the window that asked, or a runner would be started that nobody knows of.
    let reached = self.0.runtime.spawn(async move { door.reach().await });
    Box::pin(async { reached.await.expect("the computer is still there") })
  }
}

impl Door {
  async fn reach(&self) -> Result<Way, RunnerError> {
    let mut running = self.running.lock().await;
    let mut starts = 1;
    let way = loop {
      match self.local.reach().await {
        Err(RunnerError::NotStarted { why, .. }) if why.key == "runner.not_ready" && starts < STARTS => starts += 1,
        reached => break reached?,
      }
    };
    let number = who_answers(&self.data).await;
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

async fn who_answers(data: &Path) -> Option<u32> {
  let address = address(data).unwrap();
  loop {
    match OpenOptions::new().read(true).write(true).open(&address) {
      Ok(pipe) => {
        let mut number = 0;
        assert_ne!(
          unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut number) },
          0
        );
        return Some(number);
      }
      Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => tokio::time::sleep(BRIEF).await,
      // It was about to end when it answered. The window notices that, and comes again.
      Err(error) if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) => return None,
      Err(error) => panic!("the runner has only just answered: {error}"),
    }
  }
}

struct Running {
  number: u32,
  process: OwnedHandle,
  /// Windows closes it when the program of the tests ends, however that ends, and then ends all that is in it.
  job: OwnedHandle,
}

impl Running {
  fn of(number: u32) -> Self {
    let rights = PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_SET_QUOTA;
    unsafe {
      let process = OpenProcess(rights, 0, number);
      assert!(!process.is_null(), "{}", io::Error::last_os_error());
      let process = OwnedHandle::from_raw_handle(process);
      let job = OwnedHandle::from_raw_handle(CreateJobObjectW(null(), null()));
      let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
      limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
      let (kind, size) = (JobObjectExtendedLimitInformation, size_of_val(&limits) as u32);
      let limited = SetInformationJobObject(job.as_raw_handle(), kind, from_ref(&limits).cast(), size);
      assert_ne!(limited, 0, "{}", io::Error::last_os_error());
      let is_in = AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle());
      assert_ne!(is_in, 0, "{}", io::Error::last_os_error());
      Self { number, process, job }
    }
  }

  fn kill(&self) {
    unsafe {
      TerminateProcess(self.process.as_raw_handle(), 1);
      assert_eq!(
        WaitForSingleObject(self.process.as_raw_handle(), INFINITE),
        WAIT_OBJECT_0
      );
    }
  }

  fn end(&self) {
    unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) };
    while self.is_at_work() {
      thread::sleep(BRIEF);
    }
  }

  fn is_at_work(&self) -> bool {
    let mut counts = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    let size = size_of_val(&counts) as u32;
    let (kind, place) = (JobObjectBasicAccountingInformation, from_mut(&mut counts).cast());
    let is_told = unsafe { QueryInformationJobObject(self.job.as_raw_handle(), kind, place, size, null_mut()) };
    is_told != 0 && counts.ActiveProcesses > 0
  }
}

fn practice() -> PathBuf {
  let tests = env::current_exe().unwrap();
  let built = tests.ancestors().nth(2).unwrap().join("simpleharness-practice.exe");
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
    git.env("GIT_CONFIG_GLOBAL", "nul").env("GIT_CONFIG_NOSYSTEM", "1");
    git
      .current_dir(project)
      .args(who.iter().flat_map(|who| ["-c", who]))
      .args(command);
    runs(&mut git);
  }
}

fn runs(command: &mut Command) {
  let done = command
    .creation_flags(CREATE_NO_WINDOW)
    .stdin(Stdio::null())
    .output()
    .unwrap();
  assert!(
    done.status.success(),
    "{command:?}: {}",
    String::from_utf8_lossy(&done.stderr)
  );
}
