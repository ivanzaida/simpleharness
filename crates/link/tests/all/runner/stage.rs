//! The programs of a test. A runner goes its own way, so the test holds each program on a line: when the line breaks,
//! because the test is over, failed or was ended, the program ends.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio, exit};
use std::ptr::{from_ref, null};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use simpleharness_link::local::Local;
use tempfile::TempDir;
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Console::GetConsoleWindow;
use windows_sys::Win32::System::JobObjects::{
  AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
  JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
  OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};

/// How long anything may take that does not have to wait. Up to three builds run beside the tests.
pub const SOON: Duration = Duration::from_secs(60);

pub struct Stage {
  folder: TempDir,
  port: u16,
  programs: Arc<Mutex<Vec<Program>>>,
  over: Arc<AtomicBool>,
  listening: Option<JoinHandle<()>>,
}

#[derive(Clone)]
struct Program {
  number: u32,
  process: Arc<OwnedHandle>,
  line: Arc<TcpStream>,
}

impl Stage {
  pub fn new() -> Self {
    let folder = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let programs = Arc::new(Mutex::new(Vec::new()));
    let over = Arc::new(AtomicBool::new(false));
    let (known, ending) = (programs.clone(), over.clone());
    let listening = thread::spawn(move || {
      for line in listener.incoming() {
        if ending.load(Ordering::SeqCst) {
          return;
        }
        if let Some(program) = line.ok().and_then(Program::met) {
          known.lock().unwrap().push(program);
        }
      }
    });
    Self {
      folder,
      port,
      programs,
      over,
      listening: Some(listening),
    }
  }

  /// Its name is one that has to be passed on with care.
  pub fn folder(&self) -> PathBuf {
    self.folder.path().join("Gr\u{fc}\u{df}e & more")
  }

  /// A runner of this version.
  pub fn local(&self, version: usize) -> Local {
    runner(self.port, version, &self.folder())
  }

  /// The programs that have come up so far.
  pub fn started(&self) -> Vec<u32> {
    let programs = self.programs.lock().unwrap();
    programs.iter().map(|program| program.number).collect()
  }

  /// A window that is a program of its own, in a job that ends all of it when it is dropped, as a terminal can have one.
  /// What the window starts can leave the job or not.
  pub fn window(&self, lets_go: bool) -> (Child, OwnedHandle) {
    let mut window = Command::new(std::env::current_exe().unwrap())
      .args(helper("runner_helper_that_shows"))
      .args([self.port.to_string(), "0".into()])
      .arg(self.folder())
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .spawn()
      .unwrap();
    let job = unsafe {
      let job = OwnedHandle::from_raw_handle(CreateJobObjectW(null(), null()));
      let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
      limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
      if lets_go {
        limits.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_BREAKAWAY_OK;
      }
      let (kind, size) = (JobObjectExtendedLimitInformation, size_of_val(&limits) as u32);
      assert_ne!(
        SetInformationJobObject(job.as_raw_handle(), kind, from_ref(&limits).cast(), size),
        0
      );
      assert_ne!(AssignProcessToJobObject(job.as_raw_handle(), window.as_raw_handle()), 0);
      job
    };
    // It waits for this, so that it does nothing before it is in there.
    window.stdin.take().unwrap().write_all(b"go\n").unwrap();
    (window, job)
  }

  fn program(&self, number: u32) -> Program {
    let programs = self.programs.lock().unwrap();
    programs
      .iter()
      .find(|program| program.number == number)
      .unwrap()
      .clone()
  }

  pub fn kill(&self, number: u32) {
    self.program(number).kill();
  }

  /// Waits until a program has ended by itself.
  pub async fn ended(&self, number: u32) {
    let program = self.program(number);
    let ended = tokio::task::spawn_blocking(move || program.ends()).await.unwrap();
    assert!(ended, "{number} still runs");
  }
}

impl Drop for Stage {
  fn drop(&mut self) {
    self.over.store(true, Ordering::SeqCst);
    let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    let _ = self.listening.take().map(JoinHandle::join);
    let programs = std::mem::take(&mut *self.programs.lock().unwrap());
    for program in &programs {
      let _ = program.line.shutdown(std::net::Shutdown::Both);
    }
    let left: Vec<&Program> = programs.iter().filter(|program| !program.ends()).collect();
    left.iter().for_each(|program| program.kill());
    if !thread::panicking() {
      assert!(left.is_empty(), "{} programs were left over", left.len());
    }
  }
}

impl Program {
  /// The other end of [`hold_on_to_the_test`]. The program waits for the answer, so its number is still its own here.
  fn met(mut line: TcpStream) -> Option<Self> {
    line.set_read_timeout(Some(SOON)).ok()?;
    let mut number = [0; 4];
    line.read_exact(&mut number).ok()?;
    let number = u32::from_be_bytes(number);
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, number) };
    let process = (!process.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(process) })?;
    line.write_all(&[1]).ok()?;
    Some(Self {
      number,
      process: Arc::new(process),
      line: Arc::new(line),
    })
  }

  fn ends(&self) -> bool {
    unsafe { WaitForSingleObject(self.process.as_raw_handle(), SOON.as_millis() as u32) == WAIT_OBJECT_0 }
  }

  fn kill(&self) {
    unsafe { TerminateProcess(self.process.as_raw_handle(), 1) };
  }
}

/// A runner of this version, on the line to the test at this port.
pub fn runner(port: u16, version: usize, folder: &Path) -> Local {
  let runner = Local::new(std::env::current_exe().unwrap(), folder);
  let told = [port.to_string(), version.to_string()];
  let arguments = helper("runner_helper_that_serves").into_iter().chain(told);
  arguments.fold(runner, Local::arg)
}

/// What a helper is told: the line to its test, the version and the folder. `None` if somebody runs it as a test.
pub fn told() -> Option<(u16, usize, PathBuf)> {
  let mut arguments = std::env::args_os().rev();
  let folder = arguments.next()?;
  let version = arguments.next()?.to_str()?.parse().ok()?;
  let port = arguments.next()?.to_str()?.parse().ok()?;
  Some((port, version, Path::new(&folder).into()))
}

/// In a helper: tells the test that we are there, and ends when the test does.
pub fn hold_on_to_the_test(port: u16) {
  let met = || {
    let mut line = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).ok()?;
    line.write_all(&std::process::id().to_be_bytes()).ok()?;
    line.read_exact(&mut [0]).ok()?;
    Some(line)
  };
  let Some(mut line) = met() else { exit(8) };
  thread::spawn(move || {
    let _ = line.read(&mut [0]);
    exit(9)
  });
}

pub fn has_console_window() -> bool {
  unsafe { !GetConsoleWindow().is_null() }
}

fn helper(name: &str) -> [String; 4] {
  [
    format!("runner::{name}"),
    "--exact".into(),
    "--ignored".into(),
    "--nocapture".into(),
  ]
}
