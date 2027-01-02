//! A runner outlives whoever started it, so each program holds a line to its test and ends when that breaks.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio, exit};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use simpleharness_link::local::Local;
use tempfile::TempDir;

use system::Process;
pub use system::{Around, has_console_window};

#[cfg_attr(windows, path = "stage/windows.rs")]
#[cfg_attr(target_os = "macos", path = "stage/mac.rs")]
mod system;

/// Up to three builds run beside the tests.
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
  process: Arc<Process>,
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

  pub fn folder(&self) -> PathBuf {
    self.folder.path().join("Gr\u{fc}\u{df}e & more")
  }

  pub fn local(&self, version: usize) -> Local {
    runner(self.port, version, &self.folder())
  }

  pub fn started(&self) -> Vec<u32> {
    let programs = self.programs.lock().unwrap();
    programs.iter().map(|program| program.number).collect()
  }

  pub fn window(&self, lets_go: bool) -> (Child, Around) {
    let mut window = Command::new(std::env::current_exe().unwrap());
    window
      .args(helper("runner_helper_that_shows"))
      .args([self.port.to_string(), "0".into()])
      .arg(self.folder())
      .stdin(Stdio::piped())
      .stdout(Stdio::piped());
    let (mut window, around) = system::started(window, lets_go);
    // The window waits for this, so that it does nothing before there is something around it.
    window.stdin.take().unwrap().write_all(b"go\n").unwrap();
    (window, around)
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
    self.program(number).process.kill();
  }

  pub async fn ended(&self, number: u32) {
    let program = self.program(number);
    let ended = tokio::task::spawn_blocking(move || program.process.ends())
      .await
      .unwrap();
    assert!(ended, "{number} still runs");
  }
}

#[allow(dead_code, reason = "only the tests of the core need it")]
impl Stage {
  pub fn port(&self) -> u16 {
    self.port
  }

  pub fn works(&self, number: u32) -> bool {
    let program = self.program(number);
    program.line.set_nonblocking(true).unwrap();
    let said = program.line.peek(&mut [0]);
    program.line.set_nonblocking(false).unwrap();
    said.is_err_and(|error| error.kind() == std::io::ErrorKind::WouldBlock)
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
    let left: Vec<&Program> = programs.iter().filter(|program| !program.process.ends()).collect();
    left.iter().for_each(|program| program.process.kill());
    if !thread::panicking() {
      assert!(left.is_empty(), "{} programs were left over", left.len());
    }
  }
}

impl Program {
  /// The program waits for the answer, so its number is still its own here.
  fn met(mut line: TcpStream) -> Option<Self> {
    line.set_read_timeout(Some(SOON)).ok()?;
    let mut number = [0; 4];
    line.read_exact(&mut number).ok()?;
    let number = u32::from_be_bytes(number);
    let process = Process::of(number)?;
    line.write_all(&[1]).ok()?;
    Some(Self {
      number,
      process: Arc::new(process),
      line: Arc::new(line),
    })
  }
}

pub fn runner(port: u16, version: usize, folder: &Path) -> Local {
  let runner = Local::new(std::env::current_exe().unwrap(), folder);
  let told = [port.to_string(), version.to_string()];
  let arguments = helper("runner_helper_that_serves").into_iter().chain(told);
  arguments.fold(runner, Local::arg)
}

pub fn told() -> Option<(u16, usize, PathBuf)> {
  let mut arguments = std::env::args_os().rev();
  let folder = arguments.next()?;
  let version = arguments.next()?.to_str()?.parse().ok()?;
  let port = arguments.next()?.to_str()?.parse().ok()?;
  Some((port, version, Path::new(&folder).into()))
}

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

fn helper(name: &str) -> [String; 4] {
  [
    format!("runner::{name}"),
    "--exact".into(),
    "--ignored".into(),
    "--nocapture".into(),
  ]
}
