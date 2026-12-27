use std::ffi::c_int;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::os::unix::thread::JoinHandleExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use std::{fs, process, ptr};

use process_wrap::tokio::{ChildWrapper, CommandWrap, CommandWrapper, KillOnDrop};
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;

use super::{Limit, ProcessError};

/// How long memory can grow past its limit until somebody sees it: a Mac holds no program to one.
const LOOK_AT_MEMORY: Duration = Duration::from_millis(50);

pub fn file_of(folder: &Path, program: &str) -> Option<PathBuf> {
  program_at(&folder.join(program))
}

/// Here a program is called as its file is.
pub(crate) fn names_a_file(_: &Path) -> bool {
  false
}

pub(crate) fn program_at(file: &Path) -> Option<PathBuf> {
  let found = fs::metadata(file).ok()?;
  let can_be_run = found.is_file() && found.permissions().mode() & 0o111 != 0;
  can_be_run.then(|| file.to_owned())
}

pub(crate) fn allow_to_run(script: &Path) -> io::Result<()> {
  fs::set_permissions(script, fs::Permissions::from_mode(0o700))
}

pub(crate) fn too_deep(_: &Path, _: &io::Error) -> Option<ProcessError> {
  None
}

pub(crate) fn end_as_one(command: &mut CommandWrap, memory_of_each: Option<usize>) {
  command.wrap(KillOnDrop).wrap(AsOne { memory_of_each });
}

/// Not `ProcessGroup` of process-wrap: that waits only for what we have started, and not for what they have.
#[derive(Debug)]
struct AsOne {
  memory_of_each: Option<usize>,
}

impl CommandWrapper for AsOne {
  fn pre_spawn(&mut self, command: &mut tokio::process::Command, _: &CommandWrap) -> io::Result<()> {
    command.process_group(0);
    Ok(())
  }

  fn wrap_child(&mut self, child: Box<dyn ChildWrapper>, _: &CommandWrap) -> io::Result<Box<dyn ChildWrapper>> {
    let number = child.id().and_then(|number| c_int::try_from(number).ok());
    let number = number.ok_or(io::ErrorKind::NotFound)?;
    if let Err(error) = watcher::add(number) {
      tracing::warn!(%error, "a program will not end if we crash");
    }
    Ok(Box::new(Family {
      number,
      is_gone: AtomicBool::new(false),
      _memory: self.memory_of_each.map(|most| watch_memory(number, most)),
      first: Some(child),
    }))
  }
}

/// A program with everything it has started. [`ChildWrapper::inner_mut`] is the program alone.
#[derive(Debug)]
struct Family {
  /// Of the first program and of the group of all. One that begins a group of its own leaves this one, but stays the child
  /// of whoever has started it.
  number: c_int,
  is_gone: AtomicBool,
  _memory: Option<AbortOnDropHandle<()>>,
  first: Option<Box<dyn ChildWrapper>>,
}

const HAS_IT: &str = "only `into_inner` takes it";

impl Family {
  fn is_there(&self) -> bool {
    if self.is_gone.load(Ordering::Relaxed) {
      return false;
    }
    // Once its end was taken, the system can give its number again, but not as long as our group has it.
    let was_taken = self.first.as_ref().is_none_or(|first| first.id().is_none());
    let is_anothers = was_taken && signal(self.number, 0).is_ok();
    // It is refused if there are only programs that have ended, or that belong to somebody else.
    let is_there = !is_anothers && signal(-self.number, 0).is_ok();
    if !is_there {
      self.is_gone.store(true, Ordering::Relaxed);
      watcher::remove(self.number);
    }
    is_there
  }

  fn end(&self) -> io::Result<()> {
    if !self.is_there() {
      return Ok(());
    }
    // Most of them are in the group.
    let all = all_below(self.number);
    let done = signal(-self.number, libc::SIGKILL);
    for number in all {
      let _ = signal(number, libc::SIGKILL);
    }
    done.or_else(|error| if self.is_there() { Err(error) } else { Ok(()) })
  }
}

impl Drop for Family {
  fn drop(&mut self) {
    if self.first.is_none() {
      return;
    }
    if let Err(error) = self.end() {
      tracing::warn!(%error, "could not end a program with all that it had started");
    }
    if !self.is_gone.load(Ordering::Relaxed) {
      watcher::remove(self.number);
    }
  }
}

impl ChildWrapper for Family {
  fn inner(&self) -> &dyn ChildWrapper {
    self.first.as_deref().expect(HAS_IT)
  }

  fn inner_mut(&mut self) -> &mut dyn ChildWrapper {
    self.first.as_deref_mut().expect(HAS_IT)
  }

  fn into_inner(mut self: Box<Self>) -> Box<dyn ChildWrapper> {
    self.first.take().expect(HAS_IT)
  }

  fn start_kill(&mut self) -> io::Result<()> {
    self.end()
  }

  fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
    let ended = self.inner_mut().try_wait()?;
    Ok(ended.filter(|_| !self.is_there()))
  }

  fn wait(&mut self) -> Pin<Box<dyn Future<Output = io::Result<ExitStatus>> + Send + '_>> {
    Box::pin(async {
      const LONGEST_PAUSE: Duration = Duration::from_millis(50);
      let ended = self.inner_mut().wait().await?;
      let mut pause = Duration::from_millis(1);
      while self.is_there() {
        sleep(pause).await;
        pause = LONGEST_PAUSE.min(2 * pause);
      }
      Ok(ended)
    })
  }
}

/// To a group if `to` is below zero.
fn signal(to: c_int, which: c_int) -> io::Result<()> {
  // SAFETY: it takes two numbers and touches no memory of ours.
  match unsafe { libc::kill(to, which) } {
    0 => Ok(()),
    _ => Err(io::Error::last_os_error()),
  }
}

/// Without `first` itself, and without what it had started through a program that has ended since.
fn all_below(first: c_int) -> Vec<c_int> {
  const MOST: usize = 4096;
  let mut all = vec![first];
  let mut at = 0;
  while let Some(above) = all.get(at).copied()
    && all.len() < MOST
  {
    let mut found = [0 as c_int; 256];
    // SAFETY: the buffer is as long as is said.
    let count = unsafe { libc::proc_listchildpids(above, found.as_mut_ptr().cast(), size_of_val(&found) as c_int) };
    let count = usize::try_from(count).unwrap_or_default().min(found.len());
    all.extend(found[..count].iter().filter(|number| **number > 0));
    at += 1;
  }
  all.swap_remove(0);
  all
}

/// If we crash nobody drops anything, and a Mac leaves what we have started as it is. So a small program hears of each, and
/// ends them once its input is over, which is when we are gone.
mod watcher {
  use super::*;

  static ITS_INPUT: Mutex<Option<ChildStdin>> = Mutex::new(None);

  const SCRIPT: &str = r#"
all=' '
while read -r what group; do
  case $what in
    add) all="$all$group " ;;
    remove) case $all in *" $group "*) all="${all%%" $group "*} ${all#*" $group "}" ;; esac ;;
  esac
done
for group in $all; do kill -9 -- "-$group"; done
"#;

  pub fn start() -> io::Result<()> {
    let mut input = ITS_INPUT.lock().unwrap_or_else(PoisonError::into_inner);
    if input.is_none() {
      let mut watcher = Command::new("/bin/sh")
        .args(["-c", SCRIPT])
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // What ends all of our own group is to leave it alone.
        .process_group(0)
        .spawn()?;
      *input = watcher.stdin.take();
    }
    Ok(())
  }

  pub fn add(group: c_int) -> io::Result<()> {
    start()?;
    tell(&format!("add {group}\n"))
  }

  pub fn remove(group: c_int) {
    if let Err(error) = tell(&format!("remove {group}\n")) {
      tracing::warn!(%error, "a program that has ended is still watched");
    }
  }

  fn tell(line: &str) -> io::Result<()> {
    let mut input = ITS_INPUT.lock().unwrap_or_else(PoisonError::into_inner);
    let told = match &mut *input {
      Some(input) => input.write_all(line.as_bytes()),
      None => Err(io::ErrorKind::NotConnected.into()),
    };
    if told.is_err() {
      // The next program starts another one.
      *input = None;
    }
    told
  }
}

/// Under numbers that no other of them is to get in the program.
pub fn out_of_the_way(files: Vec<OwnedFd>) -> io::Result<Vec<OwnedFd>> {
  const FREE_FROM: c_int = 32;
  let copies = files.iter().map(|file| {
    // SAFETY: the file is open, and the copy is ours alone. It is closed in every program that we start.
    match unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD_CLOEXEC, FREE_FROM) } {
      -1 => Err(io::Error::last_os_error()),
      copy => Ok(unsafe { OwnedFd::from_raw_fd(copy) }),
    }
  });
  copies.collect()
}

pub fn hand_over(command: &mut tokio::process::Command, files: &[OwnedFd]) {
  if files.is_empty() {
    return;
  }
  let files: Vec<_> = files.iter().map(AsRawFd::as_raw_fd).collect();
  let open = move || {
    for (file, number) in files.iter().zip(3..) {
      // SAFETY: both are numbers, and one that is not open gives an error.
      if unsafe { libc::dup2(*file, number) } == -1 {
        return Err(io::Error::last_os_error());
      }
    }
    Ok(())
  };
  // SAFETY: between the two programs it calls only `dup2`, which is allowed there, and takes no memory.
  unsafe { command.pre_exec(open) };
}

pub(crate) fn limit_this_program(by: Limit) -> io::Result<()> {
  match by {
    Limit::ChildrenEndWithUs => watcher::start(),
    Limit::Memory(most) => {
      let own = c_int::try_from(process::id()).map_err(io::Error::other)?;
      memory_of(own).ok_or(io::ErrorKind::Unsupported)?;
      let watching = thread::Builder::new().spawn(move || {
        while memory_of(own).is_none_or(|taken| taken <= most) {
          thread::sleep(LOOK_AT_MEMORY);
        }
        // Not `exit`: it would wait for what is still written, and for whoever takes the memory.
        process::abort();
      });
      watching.map(drop)
    }
  }
}

fn watch_memory(first: c_int, most: usize) -> AbortOnDropHandle<()> {
  AbortOnDropHandle::new(tokio::spawn(async move {
    // Once it is gone, its number can become that of somebody else.
    while memory_of(first).is_some() {
      sleep(LOOK_AT_MEMORY).await;
      for number in [first].into_iter().chain(all_below(first)) {
        if memory_of(number).is_some_and(|taken| taken > most) {
          tracing::warn!(number, "a program has taken too much memory and is ended");
          let _ = signal(number, libc::SIGKILL);
        }
      }
    }
  }))
}

/// `None` also for a program that has ended.
fn memory_of(program: c_int) -> Option<usize> {
  // SAFETY: it is made of numbers only, for which zero is a value.
  let mut found: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
  // SAFETY: `found` has the size that belongs to this version.
  let failed = unsafe { libc::proc_pid_rusage(program, libc::RUSAGE_INFO_V4, ptr::from_mut(&mut found).cast()) };
  (failed == 0).then_some(found.ri_phys_footprint as usize)
}

/// A Mac writes its report without holding up the program.
pub fn leave_no_crash_report() {}

pub fn show_no_box() {}

pub(crate) fn let_others_go_first(thread: &JoinHandle<()>) {
  let thread = thread.as_pthread_t();
  let mut policy = 0;
  // SAFETY: it is made of numbers only, for which zero is a value.
  let mut order: libc::sched_param = unsafe { std::mem::zeroed() };
  // SAFETY: the thread is not detached for as long as its handle is there, and the others are filled by the first call.
  let failed = unsafe {
    libc::pthread_getschedparam(thread, &mut policy, &mut order);
    order.sched_priority = libc::sched_get_priority_min(policy);
    libc::pthread_setschedparam(thread, policy, &order)
  };
  if failed != 0 {
    let error = io::Error::from_raw_os_error(failed);
    tracing::warn!(%error, "a thread that nobody waits for keeps its place");
  }
}
