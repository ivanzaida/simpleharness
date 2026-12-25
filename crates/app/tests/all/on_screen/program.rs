//! `simpleharness.exe --on-screen` on monitors that a test has made up, past all that the person has.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;
use simpleharness::on_screen::desktop::Desktop;
use simpleharness::on_screen::place::Area;
use simpleharness_link::on_screen::{ARGUMENT, Act, AtWork, MARK, Order, Said};
use simpleharness_link::settings::Theme;
use tempfile::TempDir;
use windows_sys::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TRANSPARENT};

use super::windows::{front_first, has_property, hwnd, place, process, until};

const PATIENCE: Duration = Duration::from_secs(60);

/// Each of these programs has a graphics device and some hundred megabytes, so one test at a time has some.
pub fn turn() -> MutexGuard<'static, ()> {
  static TURN: Mutex<()> = Mutex::new(());
  TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn uses(window: i64) -> Act {
  Act::Uses {
    window,
    app: "Parcel List".into(),
  }
}

pub struct Program {
  child: Child,
  input: Option<ChildStdin>,
  said: Receiver<Said>,
  pub data: TempDir,
  monitors: Vec<(Area, Area)>,
}

impl Program {
  /// Without any it is on those that the person has.
  pub fn on(monitors: &[(Area, Area)]) -> Self {
    let data = tempfile::tempdir().unwrap();
    let side = |area: Area| [area.left, area.top, area.right, area.bottom];
    let made_up: Vec<_> = monitors
      .iter()
      .map(|(whole, work)| json!({"whole": side(*whole), "work": side(*work)}))
      .collect();
    let mut program = Command::new(env!("CARGO_BIN_EXE_simpleharness"));
    if !made_up.is_empty() {
      program.env("SIMPLEHARNESS_MONITORS", json!(made_up).to_string());
    }
    let mut child = program
      .arg(ARGUMENT)
      .env("SIMPLEHARNESS_DRIVEN", "1")
      .env("SIMPLEHARNESS_DATA", data.path())
      .stdin(Stdio::piped())
      .stdout(Stdio::piped())
      .spawn()
      .unwrap();
    let output = BufReader::new(child.stdout.take().unwrap());
    let (says, said) = mpsc::channel();
    thread::spawn(move || {
      for line in output.split(b'\n') {
        let Ok(line) = line else { return };
        let word = Said::read(&line).unwrap_or_else(|| panic!("nobody knows {:?}", String::from_utf8_lossy(&line)));
        if says.send(word).is_err() {
          return;
        }
      }
    });
    Self {
      input: child.stdin.take(),
      child,
      said,
      data,
      monitors: monitors.to_vec(),
    }
  }

  pub fn ready(monitors: &[(Area, Area)]) -> Self {
    let program = Self::on(monitors);
    assert_eq!(program.hears(), Said::Ready);
    program
  }

  /// The next word but for those that only say that it is alive.
  pub fn hears(&self) -> Said {
    let ends = Instant::now() + PATIENCE;
    loop {
      let word = self.next(ends - Instant::now());
      if word != Said::Alive {
        return word;
      }
    }
  }

  pub fn next(&self, patience: Duration) -> Said {
    match self.said.recv_timeout(patience) {
      Ok(word) => word,
      Err(RecvTimeoutError::Timeout) => panic!("it says nothing"),
      Err(RecvTimeoutError::Disconnected) => panic!("it has ended"),
    }
  }

  pub fn writes(&mut self, line: &[u8]) {
    let input = self.input.as_mut().unwrap();
    input.write_all(line).and_then(|()| input.flush()).unwrap();
  }

  pub fn tell(&mut self, order: &Order) {
    self.writes(order.line().as_bytes());
  }

  pub fn begins(&mut self, who: u64, agent: &str) {
    self.tell(&Order::Begins(AtWork {
      who,
      agent: agent.into(),
      chat: 100 + who,
      chat_name: "Last CSV row missing".into(),
    }));
  }

  pub fn does(&mut self, who: u64, act: Act) {
    self.tell(&Order::Does { who, act });
  }

  pub fn is_light(&mut self) {
    self.tell(&Order::Theme(Theme::Light));
  }

  /// All that it has on the monitors, the front one first.
  pub fn marks(&self) -> Vec<i64> {
    let ours = self.child.id();
    let real = Desktop::default().look(&[], false).monitors;
    let monitors: Vec<Area> = match self.monitors.is_empty() {
      true => real.into_iter().map(|monitor| monitor.whole).collect(),
      false => self.monitors.iter().map(|(whole, _)| *whole).collect(),
    };
    let is_shown = |window: &i64| {
      let place = place(*window);
      place.is_some_and(|place| monitors.iter().any(|whole| whole.common(place).is_some()))
    };
    let mut windows = front_first();
    windows.retain(|window| process(*window) == ours && has_property(*window, MARK) && is_shown(window));
    windows
  }

  pub fn all_windows(&self) -> Vec<i64> {
    let ours = self.child.id();
    let mut windows = front_first();
    windows.retain(|window| process(*window) == ours);
    windows
  }

  pub fn signs(&self) -> Vec<i64> {
    let mut windows = self.marks();
    windows.retain(|window| !lets_through(*window));
    windows
  }

  pub fn mark_at(&self, wanted: Area) -> Option<i64> {
    self.marks().into_iter().find(|window| place(*window) == Some(wanted))
  }

  pub fn awaits(&self, wanted: Area) -> i64 {
    until(
      &format!("something of it is at {wanted:?} and not at {:?}", self.places()),
      || self.mark_at(wanted),
    )
  }

  pub fn places(&self) -> Vec<Area> {
    self.marks().into_iter().filter_map(place).collect()
  }

  pub fn is_over(&self) -> bool {
    self.marks().is_empty()
  }

  pub fn close_input(&mut self) {
    drop(self.input.take());
  }

  pub fn ends(&mut self) -> ExitStatus {
    until("the program ends", || self.child.try_wait().unwrap())
  }

  pub fn id(&self) -> u32 {
    self.child.id()
  }
}

pub fn lets_through(window: i64) -> bool {
  // SAFETY: it only asks.
  let style = unsafe { GetWindowLongPtrW(hwnd(window), GWL_EXSTYLE) } as u32;
  style & WS_EX_TRANSPARENT != 0
}

impl Drop for Program {
  fn drop(&mut self) {
    drop(self.input.take());
    let ends = Instant::now() + Duration::from_secs(10);
    while Instant::now() < ends {
      if self.child.try_wait().is_ok_and(|status| status.is_some()) {
        return;
      }
      thread::sleep(Duration::from_millis(5));
    }
    let _ = self.child.kill();
    let _ = self.child.wait();
  }
}
