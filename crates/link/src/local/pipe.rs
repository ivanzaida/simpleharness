//! The named pipe: its name, who may open it, and whom we talk to through it.

use std::io;
use std::mem;
use std::os::windows::io::AsHandle;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions};
use tokio::time::{Instant, sleep};
use windows_sys::Win32::Foundation::{
  ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, LocalFree, WIN32_ERROR,
};
use windows_sys::Win32::Security::Authorization::{
  ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;

use super::person::{check, me, owns};
use super::{PAUSE, aside};

/// How long the runner stays when no window is there and nothing works, so that a window that crashed finds it.
const LINGER: Duration = Duration::from_secs(5);
/// How long the name may be taken by something that is just going: the windows of a runner that has crashed close their
/// ends one after the other.
const PATIENCE: Duration = Duration::from_secs(3);

/// The place of the one runner for a data folder. Only one program can have it.
pub struct Pipe {
  address: String,
  /// The next window comes in here. While it is there, nobody else can take the name.
  open: NamedPipeServer,
  pub(super) linger: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum PipeError {
  /// Another runner is there for this folder, so this one is not needed and ends, without an error.
  #[error("another runner already works for {}", folder.display())]
  Taken { folder: PathBuf },
  #[error("no window can reach the runner for {}: {source}", folder.display())]
  Failed { folder: PathBuf, source: io::Error },
}

impl Pipe {
  /// Takes the place of the runner for this folder. From then on windows can come; they wait until they are served.
  pub async fn claim(folder: &Path) -> Result<Self, PipeError> {
    let failed = |source| PipeError::Failed {
      folder: folder.into(),
      source,
    };
    let wanted = folder.to_owned();
    let address = aside(move || address(&wanted)).await.map_err(failed)?;
    let deadline = Instant::now() + PATIENCE;
    loop {
      // As the first one: if somebody else has put the name there, then with their rights and not with ours.
      match instance(&address, true) {
        Ok(open) => {
          return Ok(Self {
            address,
            open,
            linger: LINGER,
          });
        }
        Err(error) if !is(&error, ERROR_ACCESS_DENIED) => return Err(failed(error)),
        Err(_) if Instant::now() > deadline => return Err(PipeError::Taken { folder: folder.into() }),
        Err(_) => sleep(PAUSE).await,
      }
    }
  }

  /// How long the runner stays without a window and without work. Five seconds unless set.
  pub fn linger(mut self, linger: Duration) -> Self {
    self.linger = linger;
    self
  }

  /// The next window. It can be dropped and called again without losing one.
  pub(super) async fn next(&mut self) -> NamedPipeServer {
    loop {
      let came = self.open.connect().await;
      match instance(&self.address, false) {
        // The new one is there before the old one is handed on, so the name stays ours.
        Ok(open) => {
          let window = mem::replace(&mut self.open, open);
          if came.is_ok() {
            return window;
          }
        }
        Err(error) => {
          tracing::warn!(%error, "no further window can come in for now");
          sleep(10 * PAUSE).await;
        }
      }
    }
  }

  /// Lets nobody in any more, and keeps the name until this is dropped.
  pub(super) fn close(&self) {
    // If it fails, a window can still come in. It is cut off when we end, and tries again.
    let _ = self.open.disconnect();
  }
}

/// The name of the pipe for a data folder, which is made if it is not there. The same folder in another spelling has the
/// same name, and another person has another one.
pub fn address(folder: &Path) -> io::Result<String> {
  std::fs::create_dir_all(folder)?;
  let folder = std::fs::canonicalize(folder)?;
  let mut name = Sha256::new();
  name.update(me()?);
  name.update([0]);
  name.update(folder.as_os_str().as_encoded_bytes());
  let name: String = name.finalize()[..16].iter().map(|byte| format!("{byte:02x}")).collect();
  Ok(format!(r"\\.\pipe\simpleharness-{name}"))
}

/// One end for one window. It is open to this person only, and to no other computer.
fn instance(address: &str, first: bool) -> io::Result<NamedPipeServer> {
  let me = me()?;
  // Owned by the person, all rights for the person, nothing inherited, nobody else.
  let rights: Vec<u16> = format!("O:{me}D:P(A;;FA;;;{me})\0").encode_utf16().collect();
  let mut descriptor = null_mut();
  // SAFETY: the text ends with a zero. The descriptor is ours to free, after the last use of what points to it.
  unsafe {
    check(ConvertStringSecurityDescriptorToSecurityDescriptorW(
      rights.as_ptr(),
      SDDL_REVISION_1,
      &mut descriptor,
      null_mut(),
    ))?;
    let mut attributes = SECURITY_ATTRIBUTES {
      nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
      lpSecurityDescriptor: descriptor,
      bInheritHandle: 0,
    };
    let made = ServerOptions::new()
      .first_pipe_instance(first)
      .reject_remote_clients(true)
      .create_with_security_attributes_raw(address, (&raw mut attributes).cast());
    LocalFree(descriptor);
    made
  }
}

pub enum Reached {
  Runner(NamedPipeClient),
  /// The name is there and nobody can come in at this moment.
  Busy,
  Nobody,
}

/// Opens the window's end, and makes sure whose the other one is before anything is said.
pub fn reach(address: &str) -> Result<Reached, String> {
  let pipe = match ClientOptions::new().open(address) {
    Ok(pipe) => pipe,
    Err(error) if is(&error, ERROR_PIPE_BUSY) => return Ok(Reached::Busy),
    Err(error) if is(&error, ERROR_FILE_NOT_FOUND) => return Ok(Reached::Nobody),
    Err(error) if is(&error, ERROR_ACCESS_DENIED) => return Err(FOREIGN.into()),
    Err(error) => return Err(error.to_string()),
  };
  match owns(pipe.as_handle()) {
    Ok(owner) if owner == me().map_err(|error| error.to_string())? => Ok(Reached::Runner(pipe)),
    Ok(_) => Err(FOREIGN.into()),
    // It ended in this moment.
    Err(_) => Ok(Reached::Busy),
  }
}

const FOREIGN: &str = "a program of somebody else has taken its place on this computer";

fn is(error: &io::Error, code: WIN32_ERROR) -> bool {
  error.raw_os_error() == Some(code as i32)
}

#[cfg(test)]
mod tests {
  use std::os::windows::io::AsRawHandle;

  use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SE_KERNEL_OBJECT,
  };
  use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION};

  use super::*;

  /// The owner and the rights of a pipe, as Windows writes them.
  fn rights(pipe: &NamedPipeClient) -> String {
    let asked = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let (mut descriptor, mut text, mut length) = (null_mut(), null_mut(), 0);
    let (none, no_list) = (null_mut(), null_mut());
    unsafe {
      let pipe = pipe.as_raw_handle();
      let done = GetSecurityInfo(
        pipe,
        SE_KERNEL_OBJECT,
        asked,
        none,
        none,
        no_list,
        no_list,
        &mut descriptor,
      );
      assert_eq!(done, 0);
      let to_text = ConvertSecurityDescriptorToStringSecurityDescriptorW;
      check(to_text(descriptor, SDDL_REVISION_1, asked, &mut text, &mut length)).unwrap();
      let read = String::from_utf16_lossy(std::slice::from_raw_parts(text, length as usize));
      LocalFree(text.cast());
      LocalFree(descriptor);
      read.trim_end_matches('\0').to_owned()
    }
  }

  fn opened(address: &str) -> NamedPipeClient {
    match reach(address) {
      Ok(Reached::Runner(pipe)) => pipe,
      Ok(_) => panic!("nobody lets us in"),
      Err(why) => panic!("{why}"),
    }
  }

  #[tokio::test]
  async fn runner_is_open_to_the_same_person_only() {
    let folder = tempfile::tempdir().unwrap();
    let mut pipe = Pipe::claim(folder.path()).await.unwrap();
    let me = me().unwrap();
    let expected = format!("O:{me}D:P(A;;FA;;;{me})");
    assert_eq!(rights(&opened(&pipe.address)), expected);
    // The next instance has the same rights as the first one.
    let _first = pipe.next().await;
    assert_eq!(rights(&opened(&pipe.address)), expected);
  }

  #[tokio::test]
  async fn runner_is_out_of_reach_for_other_computers() {
    let folder = tempfile::tempdir().unwrap();
    let pipe = Pipe::claim(folder.path()).await.unwrap();
    // Over the network to this computer, which counts as another one. Without that service of Windows not even a pipe
    // that lets everybody in can be reached so, and there is nothing to see.
    let open = |address: &str| ClientOptions::new().open(address.replacen(r"\\.\", r"\\127.0.0.1\", 1));
    let control = format!("{}-control", pipe.address);
    let mut lenient = ServerOptions::new();
    let _lenient = lenient.reject_remote_clients(false).create(&control).unwrap();
    if open(&control).is_ok() {
      assert!(open(&pipe.address).is_err());
    }
    assert!(matches!(reach(&pipe.address), Ok(Reached::Runner(_))));
  }

  #[tokio::test]
  async fn runner_of_somebody_else_is_told_nothing() {
    // Windows owns this one, and lets everybody open it.
    let why = reach(r"\\.\pipe\lsass").err();
    assert_eq!(why.as_deref(), Some(FOREIGN));
  }

  #[tokio::test]
  async fn runner_has_one_place_for_each_folder() {
    let folder = tempfile::tempdir().unwrap();
    let inner = folder.path().join("Data");
    let first = address(&inner).unwrap();
    assert_eq!(first, address(&folder.path().join("dATA")).unwrap());
    assert_eq!(first, address(&inner.join("..").join("Data")).unwrap());
    assert_ne!(first, address(folder.path()).unwrap());

    let pipe = Pipe::claim(&inner).await.unwrap();
    assert!(matches!(Pipe::claim(&inner).await, Err(PipeError::Taken { .. })));
    // It ends: nobody gets in, and nobody takes its place before it is gone.
    pipe.close();
    assert!(matches!(reach(&first), Ok(Reached::Busy)));
    drop(pipe);
    assert!(matches!(reach(&first), Ok(Reached::Nobody)));
    Pipe::claim(&inner).await.unwrap();
  }

  #[tokio::test]
  async fn runner_waits_for_the_place_of_one_that_has_crashed() {
    let folder = tempfile::tempdir().unwrap();
    let mut pipe = Pipe::claim(folder.path()).await.unwrap();
    // A window that has not noticed yet that its runner is gone.
    let window = opened(&pipe.address);
    let served = pipe.next().await;
    let address = pipe.address.clone();
    drop((served, pipe));
    // Windows keeps the name for as long as one end is open.
    assert!(instance(&address, true).is_err());
    let next = tokio::spawn({
      let folder = folder.path().to_owned();
      async move { Pipe::claim(&folder).await }
    });
    tokio::task::yield_now().await;
    drop(window);
    assert!(next.await.unwrap().is_ok());
  }
}
