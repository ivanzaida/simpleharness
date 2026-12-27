use std::io;
use std::mem;
use std::os::windows::io::{AsHandle, AsRawHandle};
use std::path::Path;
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
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use super::person::{check, me, owns};
use super::{PAUSE, PipeError, aside};
use crate::told;
use crate::told::Told;

const LINGER: Duration = Duration::from_secs(5);
/// The windows of a runner that has crashed hold on to its name, and close their ends one after the other.
const PATIENCE: Duration = Duration::from_secs(3);

pub type Came = NamedPipeServer;
pub type Went = NamedPipeClient;

pub struct Pipe {
  address: String,
  /// While it is there, nobody else can take the name.
  open: Came,
  pub(super) linger: Duration,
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
      // As the first one: if somebody else has put the name there, then with their rights and not with ours.
      match instance(&address, true) {
        Ok(open) => return Ok(Self::at(address, open)),
        Err(error) if !is(&error, ERROR_ACCESS_DENIED) => return Err(failed(error)),
        Err(_) if Instant::now() > deadline => return Err(PipeError::Taken { folder: folder.into() }),
        Err(_) => sleep(PAUSE).await,
      }
    }
  }

  /// `None` if the name is taken.
  pub(super) fn first(address: &str) -> io::Result<Option<Self>> {
    match instance(address, true) {
      Ok(open) => Ok(Some(Self::at(address.to_owned(), open))),
      Err(error) if is(&error, ERROR_ACCESS_DENIED) => Ok(None),
      Err(error) => Err(error),
    }
  }

  /// Several programs can have the name together, and each of them lets in some of those who come.
  pub(super) fn beside_others(address: String) -> io::Result<Self> {
    if let Some(first) = Self::first(&address)? {
      return Ok(first);
    }
    let open = instance(&address, false)?;
    // The rights are those that the first one has given it.
    match owns(open.as_handle())? == me()? {
      true => Ok(Self::at(address, open)),
      false => Err(io::Error::other(told!("runner.foreign"))),
    }
  }

  fn at(address: String, open: NamedPipeServer) -> Self {
    Self {
      address,
      open,
      linger: LINGER,
    }
  }

  pub fn linger(mut self, linger: Duration) -> Self {
    self.linger = linger;
    self
  }

  /// It can be dropped and called again without losing a window.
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

  /// Keeps the name until this is dropped.
  pub(super) fn close(&mut self) {
    // If it fails, a window can still come in. It is cut off when we end, and tries again.
    let _ = self.open.disconnect();
  }
}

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

/// Closing alone would leave a window connected that does not read: a write that it has not taken holds the pipe open.
pub fn cut(window: Came) {
  let _ = window.disconnect();
}

pub enum Reached {
  Runner(Went),
  Busy,
  Nobody,
}

pub fn reach(address: &str) -> Result<Reached, Told> {
  let pipe = match ClientOptions::new().open(address) {
    Ok(pipe) => pipe,
    Err(error) if is(&error, ERROR_PIPE_BUSY) => return Ok(Reached::Busy),
    Err(error) if is(&error, ERROR_FILE_NOT_FOUND) => return Ok(Reached::Nobody),
    Err(error) if is(&error, ERROR_ACCESS_DENIED) => return Err(told!("runner.foreign")),
    Err(error) => return Err(Told::said(error.to_string())),
  };
  match owns(pipe.as_handle()) {
    Ok(owner) if owner == me().map_err(|error| Told::said(error.to_string()))? => Ok(Reached::Runner(pipe)),
    Ok(_) => Err(told!("runner.foreign")),
    // It ended in this moment.
    Err(_) => Ok(Reached::Busy),
  }
}

/// Windows lets only a program come to the front that the person has just used. That is the one they have started by their
/// press, and it can pass this on.
pub fn lets_come_to_the_front(window: &Went) {
  let mut process = 0;
  // SAFETY: the pipe is open, and Windows writes one number.
  unsafe {
    if GetNamedPipeServerProcessId(window.as_raw_handle(), &mut process) != 0 {
      AllowSetForegroundWindow(process);
    }
  }
}

fn is(error: &io::Error, code: WIN32_ERROR) -> bool {
  error.raw_os_error() == Some(code as i32)
}

#[cfg(test)]
mod tests {
  use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SE_KERNEL_OBJECT,
  };
  use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION};

  use super::*;

  fn rights(pipe: &NamedPipeClient) -> String {
    let asked = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let mut descriptor = null_mut();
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
      as_text(descriptor)
    }
  }

  unsafe fn as_text(descriptor: windows_sys::Win32::Security::PSECURITY_DESCRIPTOR) -> String {
    let asked = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let (mut text, mut length) = (null_mut(), 0);
    // SAFETY: both callers pass a descriptor allocated by Windows and give up ownership here.
    unsafe {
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
    // Windows abbreviates some SIDs, including the built-in administrator, when writing SDDL.
    let sddl: Vec<u16> = format!("O:{me}D:P(A;;FA;;;{me})\0").encode_utf16().collect();
    let mut descriptor = null_mut();
    // SAFETY: sddl is zero-terminated and as_text frees the allocated descriptor.
    let expected = unsafe {
      let convert = ConvertStringSecurityDescriptorToSecurityDescriptorW;
      check(convert(sddl.as_ptr(), SDDL_REVISION_1, &mut descriptor, null_mut())).unwrap();
      as_text(descriptor)
    };
    assert_eq!(rights(&opened(&pipe.address)), expected);
    let _first = pipe.next().await;
    assert_eq!(rights(&opened(&pipe.address)), expected);
  }

  #[tokio::test]
  async fn runner_is_out_of_reach_for_other_computers() {
    let folder = tempfile::tempdir().unwrap();
    let pipe = Pipe::claim(folder.path()).await.unwrap();
    // Over the network to this computer, which counts as another one. Without that service of Windows not even the
    // lenient pipe can be reached so, and there is nothing to see.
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
    let why = reach(r"\\.\pipe\lsass").err().map(|why| why.sentence);
    let foreign = "a program of somebody else has taken its place on this computer";
    assert_eq!(why.as_deref(), Some(foreign));
  }

  #[tokio::test]
  async fn runner_has_one_place_for_each_folder() {
    let folder = tempfile::tempdir().unwrap();
    let inner = folder.path().join("Data");
    let first = address(&inner).unwrap();
    assert_eq!(first, address(&folder.path().join("dATA")).unwrap());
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
  async fn runner_waits_for_the_place_of_one_that_has_crashed() {
    let folder = tempfile::tempdir().unwrap();
    let mut pipe = Pipe::claim(folder.path()).await.unwrap();
    let window = opened(&pipe.address);
    let served = pipe.next().await;
    let address = pipe.address.clone();
    drop((served, pipe));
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
