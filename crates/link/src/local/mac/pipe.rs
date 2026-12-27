//! A socket that somebody listens at stays on the disk after a crash, and binding over it would take it from one that still
//! works. So a lock beside it tells who has the place: the system lets go of that whenever a program ends.

use std::ffi::{CStr, OsStr};
use std::fs::{self, File, TryLockError};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream as Blocking;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::net::{UnixListener, UnixStream};
use tokio::time::{Instant, sleep};

use super::{PAUSE, PipeError, aside};
use crate::told;
use crate::told::Told;

const LINGER: Duration = Duration::from_secs(5);
/// The runner before may be just about to end.
const PATIENCE: Duration = Duration::from_secs(3);
/// Only one program can listen at a socket. So each window that is open beside others has one of its own.
const PLACES: usize = 32;

pub type Came = UnixStream;
pub type Went = UnixStream;

pub struct Pipe {
  open: Option<UnixListener>,
  socket: PathBuf,
  pub(super) linger: Duration,
  _held: File,
}

impl Pipe {
  pub async fn claim(folder: &Path) -> Result<Self, PipeError> {
    let failed = |source| PipeError::Failed {
      folder: folder.into(),
      source,
    };
    let wanted = folder.to_owned();
    let address = aside(move || address(&wanted)).await.map_err(failed)?;
    let deadline = Instant::now() + PATIENCE;
    loop {
      match Self::first(&address).map_err(failed)? {
        Some(pipe) => return Ok(pipe),
        None if Instant::now() > deadline => return Err(PipeError::Taken { folder: folder.into() }),
        None => sleep(PAUSE).await,
      }
    }
  }

  /// `None` if anybody is there.
  pub(super) fn first(address: &str) -> io::Result<Option<Self>> {
    // Who looks at the others holds the first place meanwhile, so of two that come at once only one gets this far.
    let Some(first) = Self::at(address, 0)? else {
      return Ok(None);
    };
    for place in 1..PLACES {
      if is_held(address, place)? {
        return Ok(None);
      }
    }
    Ok(Some(first))
  }

  pub(super) fn beside_others(address: String) -> io::Result<Self> {
    for place in 0..PLACES {
      if let Some(pipe) = Self::at(&address, place)? {
        return Ok(pipe);
      }
    }
    Err(io::ErrorKind::AddrInUse.into())
  }

  fn at(address: &str, place: usize) -> io::Result<Option<Self>> {
    let held = File::options()
      .create(true)
      .truncate(false)
      .write(true)
      .open(lock(address, place))?;
    match held.try_lock() {
      Ok(()) => {}
      Err(TryLockError::WouldBlock) => return Ok(None),
      Err(TryLockError::Error(error)) => return Err(error),
    }
    let socket = socket(address, place);
    remove(&socket)?;
    Ok(Some(Self {
      open: Some(UnixListener::bind(&socket)?),
      socket,
      linger: LINGER,
      _held: held,
    }))
  }

  pub fn linger(mut self, linger: Duration) -> Self {
    self.linger = linger;
    self
  }

  /// It can be dropped and called again without losing a window.
  pub(super) async fn next(&mut self) -> Came {
    let Some(open) = &self.open else {
      return std::future::pending().await;
    };
    loop {
      match open.accept().await {
        Ok((window, _)) if is_ours(&window) => return window,
        // It went before it was let in, and nobody can say any more whose it was.
        Ok((window, _)) if window.peer_cred().is_err() => {}
        Ok(_) => tracing::warn!("a program of somebody else is not let in"),
        Err(error) => {
          tracing::warn!(%error, "no further window can come in for now");
          sleep(10 * PAUSE).await;
        }
      }
    }
  }

  /// Keeps the place until this is dropped.
  pub(super) fn close(&mut self) {
    if self.open.take().is_some() {
      let _ = remove(&self.socket);
    }
  }
}

impl Drop for Pipe {
  /// Before the lock is let go of, or this could remove the socket of the next one.
  fn drop(&mut self) {
    self.close();
  }
}

pub fn address(folder: &Path) -> io::Result<String> {
  fs::create_dir_all(folder)?;
  let folder = fs::canonicalize(folder)?;
  let name = Sha256::digest(folder.as_os_str().as_encoded_bytes());
  let name: String = name[..16].iter().map(|byte| format!("{byte:02x}")).collect();
  let place = own_folder()?.join(format!("sh-{name}"));
  place
    .into_os_string()
    .into_string()
    .map_err(|_| io::ErrorKind::InvalidFilename.into())
}

/// The path of a socket has to be shorter than 104 bytes, which one in the folder of the data often is not. The system makes
/// this folder for each person, lets nobody else in, and unlike the one for temporary files does not tidy it up after three days.
fn own_folder() -> io::Result<PathBuf> {
  let mut path = [0_u8; libc::PATH_MAX as usize];
  // SAFETY: the system writes no more than this many bytes.
  let length = unsafe { libc::confstr(libc::_CS_DARWIN_USER_CACHE_DIR, path.as_mut_ptr().cast(), path.len()) };
  if length == 0 || length > path.len() {
    return Err(io::Error::last_os_error());
  }
  let path = CStr::from_bytes_until_nul(&path).map_err(io::Error::other)?;
  let folder = PathBuf::from(OsStr::from_bytes(path.to_bytes()));
  let found = fs::metadata(&folder)?;
  match found.uid() == me() && found.mode() & 0o077 == 0 {
    true => Ok(folder),
    false => Err(io::Error::other(told!("runner.foreign"))),
  }
}

fn me() -> u32 {
  // SAFETY: it only gives a number, and cannot fail.
  unsafe { libc::geteuid() }
}

fn is_ours(other: &UnixStream) -> bool {
  other.peer_cred().is_ok_and(|other| other.uid() == me())
}

fn socket(address: &str, place: usize) -> PathBuf {
  format!("{address}.{place}").into()
}

fn lock(address: &str, place: usize) -> PathBuf {
  format!("{address}.{place}.lock").into()
}

fn is_held(address: &str, place: usize) -> io::Result<bool> {
  let lock = match File::open(lock(address, place)) {
    Ok(lock) => lock,
    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
    Err(error) => return Err(error),
  };
  // Shared, so that several can look at once.
  match lock.try_lock_shared() {
    Ok(()) => Ok(false),
    Err(TryLockError::WouldBlock) => Ok(true),
    Err(TryLockError::Error(error)) => Err(error),
  }
}

fn remove(socket: &Path) -> io::Result<()> {
  match fs::remove_file(socket) {
    Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
    _ => Ok(()),
  }
}

/// It ends as soon as nobody holds it, whatever its window has not read.
pub fn cut(window: Came) {
  drop(window);
}

pub enum Reached {
  Runner(Went),
  Busy,
  Nobody,
}

pub fn reach(address: &str) -> Result<Reached, Told> {
  let said = |error: io::Error| Told::said(error.to_string());
  let mut is_busy = false;
  for place in 0..PLACES {
    match Blocking::connect(socket(address, place)) {
      Ok(pipe) => {
        pipe.set_nonblocking(true).map_err(said)?;
        let pipe = UnixStream::from_std(pipe).map_err(said)?;
        return match pipe.peer_cred() {
          Ok(_) if is_ours(&pipe) => Ok(Reached::Runner(pipe)),
          Ok(_) => Err(told!("runner.foreign")),
          // It ended in this moment.
          Err(_) => Ok(Reached::Busy),
        };
      }
      Err(error) if is_nobody(&error) => is_busy |= is_held(address, place).map_err(said)?,
      Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Err(told!("runner.foreign")),
      Err(error) => return Err(said(error)),
    }
  }
  Ok(if is_busy { Reached::Busy } else { Reached::Nobody })
}

/// Nobody listens there. One whose line is full is told in the same way, and has its lock.
fn is_nobody(error: &io::Error) -> bool {
  matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused)
}

/// Any program may bring itself to the front here.
pub fn lets_come_to_the_front(_: &Went) {}

#[cfg(test)]
mod tests {
  use std::os::unix::fs::PermissionsExt;

  use super::*;

  #[tokio::test]
  async fn runner_is_open_to_the_same_person_only() {
    let folder = tempfile::tempdir().unwrap();
    let pipe = Pipe::claim(folder.path()).await.unwrap();
    let around = pipe.socket.parent().unwrap();
    assert_eq!(fs::metadata(around).unwrap().permissions().mode() & 0o077, 0);
    assert!(pipe.socket.as_os_str().len() < 104, "{}", pipe.socket.display());
  }

  #[tokio::test]
  async fn runner_has_one_place_for_each_folder() {
    let folder = tempfile::tempdir().unwrap();
    let inner = folder.path().join("Data");
    let first = address(&inner).unwrap();
    if folder.path().join("dATA").exists() {
      assert_eq!(first, address(&folder.path().join("dATA")).unwrap());
    }
    assert_eq!(first, address(&inner.join("..").join("Data")).unwrap());
    assert_ne!(first, address(folder.path()).unwrap());

    let mut pipe = Pipe::claim(&inner).await.unwrap();
    assert!(matches!(Pipe::claim(&inner).await, Err(PipeError::Taken { .. })));
    pipe.close();
    assert!(matches!(reach(&first), Ok(Reached::Busy)));
    drop(pipe);
    assert!(matches!(reach(&first), Ok(Reached::Nobody)));
    Pipe::claim(&inner).await.unwrap();
  }

  #[tokio::test]
  async fn runner_takes_the_place_of_one_that_has_crashed() {
    let folder = tempfile::tempdir().unwrap();
    let left_over = socket(&address(folder.path()).unwrap(), 0);
    drop(std::os::unix::net::UnixListener::bind(&left_over).unwrap());
    assert!(left_over.exists());
    let pipe = Pipe::claim(folder.path()).await.unwrap();
    assert!(matches!(
      reach(&address(folder.path()).unwrap()),
      Ok(Reached::Runner(_))
    ));
    drop(pipe);
    assert!(!left_over.exists());
  }
}
