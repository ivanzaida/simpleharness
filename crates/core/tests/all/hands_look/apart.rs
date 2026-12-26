use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{process, ptr};

use windows::Win32::Foundation::{CloseHandle, GENERIC_ALL, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, DESKTOP_CONTROL_FLAGS};
use windows::Win32::System::Threading::{
  CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, GetExitCodeProcess,
  PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOW, WaitForSingleObject,
};
use windows::core::{HSTRING, PWSTR};
use windows_sys::Win32::System::JobObjects::{
  AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
  JobObjectExtendedLimitInformation, SetInformationJobObject,
};

const IS_APART: &str = "SIMPLEHARNESS_TEST_IS_APART";
const LIMIT: u32 = 100_000;

/// `false` in the process that runs all tests, and then this one is over: another process has done it. There the windows are on
/// a desktop to which nobody switches, so the person sees nothing of them and nothing takes their focus.
pub fn on_a_desktop_of_its_own(test: &str) -> bool {
  static COUNT: AtomicU32 = AtomicU32::new(0);
  if env::var_os(IS_APART).is_some() {
    return true;
  }
  let count = COUNT.fetch_add(1, Ordering::Relaxed);
  let name = format!("simpleharness-test-{}-{count}", process::id());
  let how = DESKTOP_CONTROL_FLAGS(0);
  // SAFETY: the desktop is closed after its last use.
  let ended = unsafe {
    let desktop = CreateDesktopW(&HSTRING::from(&*name), None, None, how, GENERIC_ALL.0, None).unwrap();
    let ended = run(test, Some(&format!("winsta0\\{name}")));
    let _ = CloseDesktop(desktop);
    ended
  };
  check(test, ended);
  false
}

/// As above, but on the desktop of the person. How a process sees the monitors can be set only once for it, before it has
/// asked anything of Windows.
pub fn in_a_process_of_its_own(test: &str) -> bool {
  let is_apart = env::var_os(IS_APART).is_some();
  if !is_apart {
    check(test, run(test, None));
  }
  is_apart
}

fn check(test: &str, (code, said): (u32, String)) {
  assert!(
    code == 0 && said.contains("1 passed"),
    "{test} has ended with {code}:\n{said}"
  );
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
  text.as_ref().encode_wide().chain([0]).collect()
}

fn run(test: &str, desktop: Option<&str>) -> (u32, String) {
  let folder = tempfile::tempdir().unwrap();
  let path = folder.path().join("said.txt");
  let out = File::create(&path).unwrap();
  let handle = HANDLE(out.as_raw_handle());
  let program = env::current_exe().unwrap();
  let mut line = wide(format!(
    "\"{}\" --exact {test} --include-ignored --nocapture",
    program.display()
  ));
  let mut desktop = desktop.map(wide);
  let mut variables = Vec::new();
  for (name, value) in env::vars_os().chain([(IS_APART.into(), "1".into())]) {
    variables.extend(name.encode_wide().chain([b'='.into()]).chain(wide(value)));
  }
  variables.push(0);
  let mut code = 1;
  // SAFETY: all that is pointed to lives until the calls are over, and every handle is closed once.
  unsafe {
    SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).unwrap();
    let about = STARTUPINFOW {
      cb: size_of::<STARTUPINFOW>() as u32,
      lpDesktop: desktop
        .as_mut()
        .map_or(PWSTR::null(), |desktop| PWSTR(desktop.as_mut_ptr())),
      dwFlags: STARTF_USESTDHANDLES,
      hStdOutput: handle,
      hStdError: handle,
      ..Default::default()
    };
    // With the job ends all that the test has started, also when this process is ended.
    let job = CreateJobObjectW(ptr::null(), ptr::null());
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let size = size_of_val(&limits) as u32;
    let limits = (&raw const limits).cast();
    assert_ne!(
      SetInformationJobObject(job, JobObjectExtendedLimitInformation, limits, size),
      0
    );
    let mut made = PROCESS_INFORMATION::default();
    let how = CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT;
    let line = Some(PWSTR(line.as_mut_ptr()));
    let variables = Some(variables.as_ptr().cast());
    CreateProcessW(None, line, None, None, true, how, variables, None, &about, &mut made).unwrap();
    assert_ne!(AssignProcessToJobObject(job, made.hProcess.0), 0);
    ResumeThread(made.hThread);
    WaitForSingleObject(made.hProcess, LIMIT);
    GetExitCodeProcess(made.hProcess, &mut code).unwrap();
    CloseHandle(HANDLE(job)).unwrap();
    CloseHandle(made.hThread).unwrap();
    CloseHandle(made.hProcess).unwrap();
  }
  (code, String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned())
}
