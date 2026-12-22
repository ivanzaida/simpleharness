//! Signing in to ChatGPT through `codex app-server`, the program behind OpenAI's own extensions for editors.
//!
//! `codex login` would not do: it opens the browser as a child of its own, which ends with everything else that belongs
//! to it, so the person's browser would close when they are done. It also signs the old account out before the new one
//! is there. The app server gives us the address and waits, on a port of this computer, for the browser to come back.
//! Checked against Codex 0.164.0.

use std::io;

use serde::Deserialize;
use serde_json::json;
use tokio::time::timeout;

use super::{PATIENCE, because, shortened};
use crate::agent::{AgentError, ToolAccess};
use crate::process::Launch;

/// The numbers of our two requests.
const GREETING: u64 = 1;
const SIGN_IN: u64 = 2;

/// `launch` starts the app server. `open` shows an address in the browser and may block.
pub async fn sign_in(
  launch: Launch,
  open: impl FnOnce(&str) -> io::Result<()> + Send + 'static,
) -> Result<(), AgentError> {
  // OpenAI hears this name.
  let client = json!({"name": ToolAccess::SERVER, "version": env!("CARGO_PKG_VERSION")});
  let requests = [
    json!({"id": GREETING, "method": "initialize", "params": {"clientInfo": client}}),
    json!({"method": "initialized"}),
    json!({"id": SIGN_IN, "method": "account/login/start", "params": {"type": "chatgpt"}}),
  ];
  let requests: String = requests.iter().map(|request| format!("{request}\n")).collect();
  let mut running = launch.input(requests).keep_input_open().start()?;

  let mut open = Some(open);
  loop {
    let line = match open {
      Some(_) => timeout(PATIENCE, running.next_line())
        .await
        .map_err(|_| AgentError::Failed("Codex did not begin to sign in. Try again.".into()))?,
      // Now it waits for a person. Codex gives up by itself after ten minutes.
      None => running.next_line().await,
    };
    let Some(line) = line? else {
      let exit = running.finish().await;
      return Err(failed(because(&exit, None)));
    };
    let Ok(message) = serde_json::from_str::<Message>(&line) else {
      // Not the line itself: it can hold an address that is good for signing in.
      tracing::debug!(length = line.len(), "skipped a message of Codex");
      continue;
    };
    match message {
      Message {
        id: Some(_),
        error: Some(error),
        ..
      } => return Err(failed(format!(": {}", shortened(&error.message)))),
      Message {
        id: Some(SIGN_IN),
        result: Some(Started {
          auth_url: Some(address),
        }),
        ..
      } => {
        // An address of any other kind could start a program.
        if !address.starts_with("https://") {
          return Err(failed(": it named no address to sign in at.".into()));
        }
        if let Some(open) = open.take() {
          tokio::task::spawn_blocking(move || open(&address))
            .await
            .expect("opening an address neither panics nor is cancelled")
            .map_err(|error| failed(format!(": the browser did not open ({error}).")))?;
        }
      }
      // The account is saved by now, and the browser has its last page. The app server would go on for ever, and ends
      // here with everything else.
      Message {
        method: Some(method),
        params: Some(outcome),
        ..
      } if method == "account/login/completed" => {
        return match outcome {
          Outcome { success: true, .. } => Ok(()),
          Outcome { error, .. } => Err(failed(
            error.map_or_else(|| ".".into(), |why| format!(": {}", shortened(&why))),
          )),
        };
      }
      _ => {}
    }
  }
}

fn failed(why: String) -> AgentError {
  AgentError::Failed(format!("Codex could not sign in{why}"))
}

/// An answer or a notice, as far as it matters here.
#[derive(Deserialize)]
struct Message {
  id: Option<u64>,
  #[serde(default)]
  result: Option<Started>,
  #[serde(default)]
  error: Option<Refusal>,
  method: Option<String>,
  #[serde(default)]
  params: Option<Outcome>,
}

#[derive(Deserialize)]
struct Started {
  #[serde(rename = "authUrl")]
  auth_url: Option<String>,
}

#[derive(Deserialize)]
struct Refusal {
  message: String,
}

/// How it went. A notice of another kind has none of this.
#[derive(Deserialize)]
struct Outcome {
  #[serde(default)]
  success: bool,
  #[serde(default)]
  error: Option<String>,
}

/// Shows an address in the person's browser, which does not belong to us and stays open.
pub fn open_in_browser(address: &str) -> io::Result<()> {
  use std::ptr::null;
  use windows_sys::Win32::UI::Shell::ShellExecuteW;
  use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

  let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
  let (verb, address) = (wide("open"), wide(address));
  // SAFETY: both texts end with a zero and live until the call is over. The others may be null.
  let done = unsafe {
    ShellExecuteW(
      std::ptr::null_mut(),
      verb.as_ptr(),
      address.as_ptr(),
      null(),
      null(),
      SW_SHOWNORMAL,
    )
  };
  // More than 32 means that it went well, and anything else names an error.
  match done as usize {
    33.. => Ok(()),
    _ => Err(io::Error::last_os_error()),
  }
}
