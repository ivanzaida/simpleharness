use std::path::Path;
use std::process::Command;

/// Those with this folder in their command line.
pub struct Processes(Vec<u32>);

impl Processes {
  pub fn count(&self) -> usize {
    self.0.len()
  }
}

#[cfg(windows)]
mod system {
  use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

  use windows_sys::Win32::Foundation::HANDLE;
  use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};

  use super::*;

  #[link(name = "ntdll")]
  unsafe extern "system" {
    fn NtSuspendProcess(process: HANDLE) -> i32;
    fn NtResumeProcess(process: HANDLE) -> i32;
  }

  impl Processes {
    pub fn with(folder: &Path) -> Self {
      let each = "Get-CimInstance Win32_Process | \
                  ? { $_.Name -ne 'powershell.exe' -and $_.CommandLine -and $_.CommandLine.Contains($env:FOLDER) } | \
                  % { $_.ProcessId }";
      let said = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", each])
        .env("FOLDER", folder)
        .output()
        .unwrap();
      let said = String::from_utf8(said.stdout).unwrap();
      Self(said.lines().map(|id| id.trim().parse().unwrap()).collect())
    }

    fn opened(&self) -> impl Iterator<Item = OwnedHandle> {
      self.0.iter().map(|id| {
        // SAFETY: the call borrows nothing, and only a handle that is open gets an owner.
        let process = unsafe { OpenProcess(PROCESS_SUSPEND_RESUME, 0, *id) };
        assert!(!process.is_null(), "{id}");
        unsafe { OwnedHandle::from_raw_handle(process) }
      })
    }

    pub fn stand_still(&self) {
      // SAFETY: the handle is open until the end of the call.
      self
        .opened()
        .for_each(|process| assert!(unsafe { NtSuspendProcess(process.as_raw_handle()) } >= 0));
    }

    pub fn go_on(&self) {
      // SAFETY: as above.
      self
        .opened()
        .for_each(|process| assert!(unsafe { NtResumeProcess(process.as_raw_handle()) } >= 0));
    }

    pub fn end(&self) {
      for id in &self.0 {
        let _ = Command::new("taskkill").args(["/F", "/PID", &id.to_string()]).output();
      }
    }
  }
}

#[cfg(target_os = "macos")]
mod system {
  use super::*;

  impl Processes {
    pub fn with(folder: &Path) -> Self {
      let said = Command::new("ps")
        .args(["-axww", "-o", "pid=,command="])
        .output()
        .unwrap();
      let said = String::from_utf8_lossy(&said.stdout);
      let folder = folder.to_str().unwrap();
      let ids = said.lines().filter(|line| line.contains(folder));
      Self(
        ids
          .map(|line| line.split_whitespace().next().unwrap().parse().unwrap())
          .collect(),
      )
    }

    pub fn stand_still(&self) {
      self.signal(libc::SIGSTOP);
    }

    pub fn go_on(&self) {
      self.signal(libc::SIGCONT);
    }

    pub fn end(&self) {
      self.signal(libc::SIGKILL);
    }

    fn signal(&self, signal: i32) {
      for id in &self.0 {
        // SAFETY: the call takes two numbers.
        unsafe { libc::kill(id.cast_signed(), signal) };
      }
    }
  }
}
