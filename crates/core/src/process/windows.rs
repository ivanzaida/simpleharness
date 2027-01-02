use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::{io, ptr};

use process_wrap::tokio::{ChildWrapper, CommandWrap, CommandWrapper, CreationFlags, JobObject, KillOnDrop};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_DIRECTORY, HANDLE};
use windows_sys::Win32::System::JobObjects::{
  AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
  JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
  SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetThreadPriority, THREAD_PRIORITY_IDLE};

use super::{LONGEST_FOLDER, Limit, ProcessError};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn file_of(folder: &Path, program: &str) -> Option<PathBuf> {
  let mut files = ["exe", "cmd"]
    .map(|ending| folder.join(format!("{program}.{ending}")))
    .into_iter();
  files.find(|file| file.is_file())
}

/// With its ending, and not only by the name that a person types.
pub(crate) fn names_a_file(program: &Path) -> bool {
  let ending = program.extension().unwrap_or_default();
  ["exe", "cmd", "bat", "com"]
    .iter()
    .any(|known| ending.eq_ignore_ascii_case(known))
}

/// With or without its ending.
pub(crate) fn program_at(file: &Path) -> Option<PathBuf> {
  let endings = ["exe", "cmd"].map(|ending| format!("{}.{ending}", file.display()).into());
  let mut files = [file.to_owned()].into_iter().chain(endings);
  files.find(|file| names_a_file(file) && file.is_file())
}

/// The job ends the whole tree when its last handle closes, so also when we crash.
pub(crate) fn end_as_one(command: &mut CommandWrap, memory_of_each: Option<usize>) {
  command.wrap(CreationFlags(CREATE_NO_WINDOW)).wrap(KillOnDrop);
  if let Some(most) = memory_of_each {
    // Before the job below, which lets the program run.
    command.wrap(MemoryOfEach(most));
  }
  command.wrap(JobObject);
}

pub(crate) fn allow_to_run(_: &Path) -> io::Result<()> {
  Ok(())
}

pub(crate) fn too_deep(folder: &Path, error: &io::Error) -> Option<ProcessError> {
  let length = folder.as_os_str().encode_wide().count();
  let is_it = error.raw_os_error() == Some(ERROR_DIRECTORY as i32) && length > LONGEST_FOLDER;
  is_it.then_some(ProcessError::FolderTooDeep { length })
}

pub(crate) fn limit_this_program(by: Limit) -> io::Result<()> {
  let is_for_children = matches!(by, Limit::ChildrenEndWithUs);
  // SAFETY: it only gives the number that stands for this program, which is no handle that could be closed.
  let job = limit(unsafe { GetCurrentProcess() }, by)?;
  if is_for_children {
    ENDS_WITH_US.store(job, Ordering::Relaxed);
  }
  Ok(())
}

/// Nobody closes it before we end.
static ENDS_WITH_US: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

/// Held while somebody changes what the job of [`ENDS_WITH_US`] does.
static CHANGES_OUR_JOB: Mutex<()> = Mutex::new(());

/// Those that run by now too.
pub fn let_children_outlive_this_program() -> io::Result<()> {
  let _alone = CHANGES_OUR_JOB.lock().unwrap_or_else(PoisonError::into_inner);
  // Nobody is to bring its limits back.
  let job = ENDS_WITH_US.swap(ptr::null_mut(), Ordering::Relaxed);
  if job.is_null() {
    return Ok(());
  }
  set_limits(job, &JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default())
}

/// What is started in `start` does not end with us. What another thread starts meanwhile would not either, but each program of an
/// agent gets a job of its own right after that.
pub(crate) fn outside_our_job<T>(start: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
  let _alone = CHANGES_OUR_JOB.lock().unwrap_or_else(PoisonError::into_inner);
  let job = ENDS_WITH_US.load(Ordering::Relaxed);
  if job.is_null() {
    return start();
  }
  let with = |flags| {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = flags;
    set_limits(job, &limits)
  };
  with(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK)?;
  let started = start();
  if let Err(error) = with(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE) {
    tracing::error!(%error, "what the runner starts may not end with it any more");
  }
  started
}

fn set_limits(job: HANDLE, limits: &JOBOBJECT_EXTENDED_LIMIT_INFORMATION) -> io::Result<()> {
  // SAFETY: `limits` lives until the call is over and has the size that is given. For what is no job the call only fails.
  let done = unsafe {
    SetInformationJobObject(
      job,
      JobObjectExtendedLimitInformation,
      ptr::from_ref(limits).cast(),
      size_of_val(limits) as u32,
    )
  };
  if done == 0 {
    return Err(io::Error::last_os_error());
  }
  Ok(())
}

#[derive(Debug)]
struct MemoryOfEach(usize);

impl CommandWrapper for MemoryOfEach {
  fn wrap_child(&mut self, child: Box<dyn ChildWrapper>, _: &CommandWrap) -> io::Result<Box<dyn ChildWrapper>> {
    let process = child.process_handle().ok_or(io::ErrorKind::Unsupported)?;
    let job = limit(process.as_raw_handle(), Limit::Memory(self.0))?;
    // SAFETY: the job is ours and is not used after this. Its limit holds until the last program in it has ended.
    unsafe { CloseHandle(job) };
    Ok(child)
  }
}

fn limit(process: HANDLE, by: Limit) -> io::Result<HANDLE> {
  let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
  match by {
    Limit::ChildrenEndWithUs => limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    Limit::Memory(most) => {
      limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
      limits.ProcessMemoryLimit = most;
    }
  }
  // SAFETY: it is asked for a job without a name.
  let job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
  set_limits(job, &limits)?;
  // SAFETY: `process` stays open meanwhile. If nobody closes the job, it holds as long as we run, and Windows closes it when we
  // end.
  match unsafe { AssignProcessToJobObject(job, process) } {
    0 => Err(io::Error::last_os_error()),
    _ => Ok(job),
  }
}

/// By itself Windows keeps a program that has crashed until it has written a report with what was in the memory. That can
/// take most of a minute, and whoever waits for the end of the program waits too.
pub fn leave_no_crash_report() {
  const SEM_NOGPFAULTERRORBOX: u32 = 2;
  add_to_the_error_mode(SEM_NOGPFAULTERRORBOX);
}

/// If the file of a program is none, or a library of it is missing, Windows shows a box in its own name, and the start waits
/// until somebody has closed it. With this it fails at once. What this program starts from now on inherits it.
pub fn show_no_box() {
  const SEM_FAILCRITICALERRORS: u32 = 1;
  add_to_the_error_mode(SEM_FAILCRITICALERRORS);
}

pub(crate) fn let_others_go_first(thread: &JoinHandle<()>) {
  // SAFETY: the handle is open for as long as `thread` is there.
  if unsafe { SetThreadPriority(thread.as_raw_handle(), THREAD_PRIORITY_IDLE) } == 0 {
    tracing::warn!(error = %io::Error::last_os_error(), "a thread that nobody waits for keeps its place");
  }
}

fn add_to_the_error_mode(flag: u32) {
  // In windows-sys they are behind a feature that nothing else here needs.
  #[link(name = "kernel32")]
  unsafe extern "system" {
    safe fn GetErrorMode() -> u32;
    safe fn SetErrorMode(mode: u32) -> u32;
  }
  SetErrorMode(GetErrorMode() | flag);
}

#[cfg(test)]
mod tests {
  use std::env;
  use std::os::windows::process::CommandExt;
  use std::process::Stdio;
  use std::thread;
  use std::time::Duration;

  use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
  use windows_sys::Win32::System::Threading::CREATE_BREAKAWAY_FROM_JOB;

  use super::super::Launch;
  use super::*;

  const WHO: &str = "WHO_ASKS_TO_LEAVE";

  fn helper() -> (PathBuf, [&'static str; 4]) {
    let test = "process::system::tests::process_helper_whose_child_asks_to_leave";
    (
      env::current_exe().unwrap(),
      ["--exact", test, "--ignored", "--nocapture"],
    )
  }

  #[tokio::test]
  #[ignore = "started by another test"]
  async fn process_helper_whose_child_asks_to_leave() {
    let Ok(who) = env::var(WHO) else { return };
    if who == "runner" {
      limit_this_program(Limit::ChildrenEndWithUs).unwrap();
    }
    let left = std::process::Command::new("cmd")
      .args(["/c", "exit"])
      .creation_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB)
      .status();
    println!("\n{who}: {:?}", left.map_err(|error| error.raw_os_error()));
    if who == "runner" {
      let (program, arguments) = helper();
      let agent = Launch::new(program, &env::temp_dir()).args(arguments).env(WHO, "agent");
      let mut agent = agent.start().unwrap();
      while let Some(line) = agent.next_line().await.unwrap() {
        println!("{line}");
      }
    }
  }

  #[test]
  fn process_lets_no_child_out_of_its_job() {
    let (program, arguments) = helper();
    let said = std::process::Command::new(program)
      .args(arguments)
      .env(WHO, "runner")
      .output()
      .unwrap();
    let said = String::from_utf8(said.stdout).unwrap();
    for who in ["runner", "agent"] {
      let refused = format!("{who}: Err(Some({ERROR_ACCESS_DENIED}))");
      assert!(said.lines().any(|line| line == refused), "{who} in {said}");
    }
  }

  #[test]
  #[ignore = "started by another test"]
  fn process_helper_whose_child_outlives_it() {
    let Ok(who) = env::var(WHO) else { return };
    if who == "child" {
      // The pipe closes when the other program has ended.
      let _ = io::copy(&mut io::stdin(), &mut io::sink());
      thread::sleep(Duration::from_millis(500));
      println!("\nstill here");
      return;
    }
    limit_this_program(Limit::ChildrenEndWithUs).unwrap();
    let child = std::process::Command::new(env::current_exe().unwrap())
      .args(env::args().skip(1))
      .env(WHO, "child")
      .stdin(Stdio::piped())
      .spawn()
      .unwrap();
    if who == "lets go" {
      let_children_outlive_this_program().unwrap();
    }
    // Dropping it would close the pipe.
    std::mem::forget(child);
  }

  #[test]
  fn process_lets_its_children_live_on_only_if_it_says_so() {
    let test = "process::system::tests::process_helper_whose_child_outlives_it";
    for (who, lives_on) in [("keeps", false), ("lets go", true)] {
      let said = std::process::Command::new(env::current_exe().unwrap())
        .args(["--exact", test, "--ignored", "--nocapture"])
        .env(WHO, who)
        .output()
        .unwrap();
      let said = String::from_utf8(said.stdout).unwrap();
      assert_eq!(said.contains("still here"), lives_on, "{who}: {said}");
    }
  }

  #[test]
  #[ignore = "started by another test"]
  fn process_helper_that_takes_memory() {
    let Ok(who) = env::var(WHO) else { return };
    let taken = |megabytes: usize| Vec::<u8>::new().try_reserve_exact(megabytes << 20).is_ok();
    println!("\n{who}: {} {}", taken(8), taken(512));
    if who == "first" {
      let itself = std::process::Command::new(env::current_exe().unwrap())
        .args(env::args().skip(1))
        .env(WHO, "second")
        .output()
        .unwrap();
      println!("{}", String::from_utf8(itself.stdout).unwrap());
    }
  }

  #[tokio::test]
  async fn process_limits_the_memory_of_each_program_alone() {
    let test = "process::system::tests::process_helper_that_takes_memory";
    let launch = Launch::new(env::current_exe().unwrap(), &env::temp_dir())
      .args(["--exact", test, "--ignored", "--nocapture"])
      .env(WHO, "first")
      .memory_of_each(256 << 20);
    let mut running = launch.start().unwrap();
    let mut said = Vec::new();
    while let Some(line) = running.next_line().await.unwrap() {
      said.push(line);
    }
    for who in ["first", "second"] {
      assert!(said.contains(&format!("{who}: true false")), "{said:?}");
    }
  }
}
