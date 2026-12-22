//! Two pipes to a browser that nobody else can find: one to it, one from it.
//!
//! The browser gets its ends as handles that it inherits, and their numbers on its command line. A port on this computer
//! would be open to every account that is signed in here, and with it the files of this person.

use std::fs::OpenOptions;
use std::io;
use std::os::windows::io::{AsRawHandle, OwnedHandle};

use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};

/// Our ends: what is written into the first, the browser reads, and the second is what it says.
pub struct Ours {
  pub to: NamedPipeServer,
  pub from: NamedPipeServer,
}

/// The browser's ends, in the same order.
pub struct Theirs([OwnedHandle; 2]);

/// Has to be called inside tokio.
pub async fn pipes() -> io::Result<(Ours, Theirs)> {
  let (to, reads) = pipe(true).await?;
  let (from, writes) = pipe(false).await?;
  Ok((Ours { to, from }, Theirs([reads, writes])))
}

/// Only a pipe with a name can be waited for without a thread. Nobody comes in by the name: there is one place, which is
/// taken at once. If somebody else was quicker, this fails and nothing was said yet.
async fn pipe(to_browser: bool) -> io::Result<(NamedPipeServer, OwnedHandle)> {
  let mut code = [0; 16];
  getrandom::fill(&mut code).map_err(io::Error::other)?;
  let name = format!(r"\\.\pipe\simpleharness-browser-{:032x}", u128::from_ne_bytes(code));
  let ours = ServerOptions::new()
    .first_pipe_instance(true)
    .max_instances(1)
    .access_outbound(to_browser)
    .access_inbound(!to_browser)
    .create(&name)?;
  let theirs = OpenOptions::new().read(to_browser).write(!to_browser).open(&name)?;
  ours.connect().await?;
  Ok((ours, theirs.into()))
}

impl Theirs {
  /// For the command line. In content/browser/devtools/devtools_agent_host_impl.cc of Chromium, read on 2026-12-22: first
  /// the handle that the browser reads from, then the one it writes to, each as a decimal number.
  pub fn arguments(&self) -> [String; 2] {
    let [reads, writes] = self.0.each_ref().map(|handle| handle.as_raw_handle() as usize);
    [
      "--remote-debugging-pipe".into(),
      format!("--remote-debugging-io-pipes={reads},{writes}"),
    ]
  }

  /// What `start` starts inherits the two ends. We have them no longer after that.
  ///
  /// Any other program that we start in the same moment gets them too. That is one of an agent or a tool, so it runs as the
  /// same person and could do everything with this browser anyway. But the pipes then stay open when the browser dies, so
  /// that is not only learned from them: see [`Devtools::end`](super::devtools::Devtools::end).
  pub fn lend<T>(self, start: impl FnOnce() -> T) -> io::Result<T> {
    for handle in &self.0 {
      // SAFETY: the handle is open for as long as `self` is.
      let done = unsafe { SetHandleInformation(handle.as_raw_handle(), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
      if done == 0 {
        return Err(io::Error::last_os_error());
      }
    }
    Ok(start())
  }
}
