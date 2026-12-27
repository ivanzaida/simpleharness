use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::{Child, Command};
use std::ptr::{from_ref, null};

use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Console::GetConsoleWindow;
use windows_sys::Win32::System::JobObjects::{
  AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
  JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
  OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};

use super::SOON;

/// A job. Dropping it ends all that is in it.
pub struct Around(#[expect(dead_code, reason = "it is only dropped")] OwnedHandle);

pub fn started(mut window: Command, lets_go: bool) -> (Child, Around) {
  let window = window.spawn().unwrap();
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
  (window, Around(job))
}

pub struct Process(OwnedHandle);

impl Process {
  pub fn of(number: u32) -> Option<Self> {
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, number) };
    (!process.is_null()).then(|| Self(unsafe { OwnedHandle::from_raw_handle(process) }))
  }

  pub fn ends(&self) -> bool {
    unsafe { WaitForSingleObject(self.0.as_raw_handle(), SOON.as_millis() as u32) == WAIT_OBJECT_0 }
  }

  pub fn kill(&self) {
    unsafe { TerminateProcess(self.0.as_raw_handle(), 1) };
  }
}

pub fn has_console_window() -> bool {
  unsafe { !GetConsoleWindow().is_null() }
}
