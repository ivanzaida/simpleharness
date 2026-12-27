use std::fs::OpenOptions;
use std::io;
use std::os::windows::io::{AsRawHandle, OwnedHandle};

use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};

use crate::process::{Launch, ProcessError, Running};

pub struct Ours {
  pub to: NamedPipeServer,
  pub from: NamedPipeServer,
}

pub struct Theirs([OwnedHandle; 2]);

pub async fn pipes() -> io::Result<(Ours, Theirs)> {
  let (to, reads) = pipe(true).await?;
  let (from, writes) = pipe(false).await?;
  Ok((Ours { to, from }, Theirs([reads, writes])))
}

/// Nobody else comes in by the name: there is one place, taken at once, and if somebody was quicker this fails.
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
  /// Chromium's devtools_agent_host_impl.cc wants first the handle that the browser reads from, then its other one.
  fn arguments(&self) -> [String; 2] {
    let [reads, writes] = self.0.each_ref().map(|handle| handle.as_raw_handle() as usize);
    [
      "--remote-debugging-pipe".into(),
      format!("--remote-debugging-io-pipes={reads},{writes}"),
    ]
  }

  /// Another program that is started in the same moment inherits the ends too, and can keep the pipes open.
  pub fn start(self, launch: Launch) -> io::Result<Result<Running, ProcessError>> {
    for handle in &self.0 {
      // SAFETY: the handle is open for as long as `self` is.
      let done = unsafe { SetHandleInformation(handle.as_raw_handle(), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
      if done == 0 {
        return Err(io::Error::last_os_error());
      }
    }
    Ok(launch.args(self.arguments()).start())
  }
}
