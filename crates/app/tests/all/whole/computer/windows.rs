use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::ptr::{from_mut, from_ref, null, null_mut};
use std::thread;

use simpleharness_link::local::address;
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

use super::BRIEF;

pub const NO_FILE: &str = "nul";
/// Windows leaves it to whoever uses the browser. It is a link that nobody may look into, and `remove_dir_all` would.
const LOCKED: &str = r"data\practice\home\AppData\Local\Microsoft\Windows\INetCache\Content.IE5";

/// Before the whole folder goes.
pub fn tidy_up(folder: &Path) {
  let _ = fs::remove_dir(folder.join(LOCKED));
}

pub fn quiet(command: &mut Command) -> &mut Command {
  command.creation_flags(CREATE_NO_WINDOW)
}

pub async fn who_answers(data: &Path) -> Option<u32> {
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

pub struct Running {
  pub number: u32,
  process: OwnedHandle,
  /// Windows closes it when the program of the tests ends, however that ends, and then ends all that is in it.
  job: OwnedHandle,
}

impl Running {
  pub fn of(number: u32) -> Self {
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

  pub fn kill(&self) {
    unsafe {
      TerminateProcess(self.process.as_raw_handle(), 1);
      assert_eq!(
        WaitForSingleObject(self.process.as_raw_handle(), INFINITE),
        WAIT_OBJECT_0
      );
    }
  }

  pub fn end(&self) {
    unsafe { TerminateJobObject(self.job.as_raw_handle(), 1) };
    while self.is_at_work() {
      thread::sleep(BRIEF);
    }
  }

  pub fn is_at_work(&self) -> bool {
    let mut counts = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    let size = size_of_val(&counts) as u32;
    let (kind, place) = (JobObjectBasicAccountingInformation, from_mut(&mut counts).cast());
    let is_told = unsafe { QueryInformationJobObject(self.job.as_raw_handle(), kind, place, size, null_mut()) };
    is_told != 0 && counts.ActiveProcesses > 0
  }
}
