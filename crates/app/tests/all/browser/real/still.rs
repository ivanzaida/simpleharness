use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
  CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};

use super::system::processes_in;

#[link(name = "ntdll")]
unsafe extern "system" {
  fn NtSuspendProcess(process: HANDLE) -> i32;
}

/// The next process that a browser starts stands still as it begins, and what is to be shown in it never is. It ends with the
/// browser.
pub struct Still(Arc<AtomicU32>);

impl Still {
  pub fn next_of(folder: &Path) -> Self {
    let all = processes_in(folder);
    let browser = all.iter().find(|process| !process.contains("--type=")).unwrap();
    let browser = browser.split_once(' ').unwrap().0.parse().unwrap();
    let (still, before) = (Arc::new(AtomicU32::new(0)), children(browser));
    let stands = Arc::downgrade(&still);
    thread::spawn(move || {
      while let Some(stands) = stands.upgrade() {
        if let Some(new) = children(browser).into_iter().find(|child| !before.contains(child)) {
          suspends(new);
          return stands.store(new, Ordering::Relaxed);
        }
        drop(stands);
        thread::sleep(Duration::from_millis(1));
      }
    });
    Self(still)
  }

  pub fn is(&self, process: u32) -> bool {
    self.0.load(Ordering::Relaxed) == process
  }
}

fn suspends(process: u32) {
  // SAFETY: the handle is open until it is closed here, and nobody else has it.
  unsafe {
    let process = OpenProcess(PROCESS_SUSPEND_RESUME, false, process).unwrap();
    assert_eq!(NtSuspendProcess(process), 0);
    CloseHandle(process).unwrap();
  }
}

fn children(of: u32) -> Vec<u32> {
  let mut found = Vec::new();
  // SAFETY: the entry says its own size, as Windows asks for, and the snapshot is open until it is closed here.
  unsafe {
    let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).unwrap();
    let mut one = PROCESSENTRY32W {
      dwSize: size_of::<PROCESSENTRY32W>() as u32,
      ..Default::default()
    };
    let mut more = Process32FirstW(all, &mut one);
    while more.is_ok() {
      if one.th32ParentProcessID == of {
        found.push(one.th32ProcessID);
      }
      more = Process32NextW(all, &mut one);
    }
    CloseHandle(all).unwrap();
  }
  found
}
