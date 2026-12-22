//! Who is signed in to Claude Code, and its own sign-in.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Deserialize;
use tokio::time::{MissedTickBehavior, interval, timeout};

use super::{ClaudeCode, PATIENCE, last_words, unwritten, write};
use crate::agent::{AgentError, Standing};

pub(super) fn signed_out() -> AgentError {
  AgentError::SignedOut {
    agent: "Claude Code",
    command: "claude auth login",
  }
}

impl ClaudeCode {
  pub(super) async fn status(&self) -> Result<Standing, AgentError> {
    let unknown = |why: &str| AgentError::Failed(format!("Claude Code did not say who is signed in: {why}"));
    let ask = async {
      let mut running = self
        .program(None)?
        // A turn does not see the person's settings, so a key in them does not count.
        .args(["--setting-sources", "", "auth", "status", "--json"])
        .start()?;
      let mut said = String::new();
      while let Some(line) = running.next_line().await? {
        said += &line;
      }
      Ok::<_, AgentError>((said, running.finish().await))
    };
    let (said, exit) = timeout(PATIENCE, ask)
      .await
      .map_err(|_| unknown("it did not answer in time."))??;
    let status: Status = serde_json::from_str(&said).map_err(|_| unknown(&last_words(&exit.errors)))?;
    if !status.logged_in {
      return Err(signed_out());
    }
    Ok(Standing {
      name: status.email,
      plan: status.subscription_type.map(|plan| capitalized(&plan)),
    })
  }

  pub(super) async fn login(&self) -> Result<(), AgentError> {
    // What Claude Code opens belongs to the job that ends with it. A browser that was not running yet would be closed as
    // soon as the person has signed in. So it is given a "browser" that only writes the address down, and we open it. If a
    // later version no longer asks for `BROWSER`, it opens the person's own as it always did.
    let folder = tempfile::tempdir().map_err(unwritten)?;
    let browser = folder.path().join("browser.cmd");
    let address = folder.path().join("address");
    write(&browser, "@echo off\r\necho %*>\"%~dp0address\"\r\n").await?;
    let mut running = self
      .program(None)?
      .args(["auth", "login"])
      .env("BROWSER", browser)
      .start()?;

    let mut look = interval(Duration::from_millis(100));
    look.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut is_shown = false;
    loop {
      tokio::select! {
        line = running.next_line() => if line?.is_none() {
          break;
        },
        _ = look.tick(), if !is_shown => {
          let written = tokio::fs::read_to_string(&address).await.unwrap_or_default();
          if let Some(address) = written.strip_suffix("\r\n") {
            is_shown = true;
            show(self, address.trim_matches('"'));
          }
        }
      }
    }
    let exit = running.finish().await;
    if exit.code == Some(0) {
      return Ok(());
    }
    Err(AgentError::Failed(format!(
      "Nobody was signed in to Claude Code. The last it wrote about it: {}",
      last_words(&exit.errors)
    )))
  }
}

fn show(agent: &ClaudeCode, address: &str) {
  // Windows would open anything it is given, a program as well.
  if address.starts_with("https://") {
    (agent.show)(address);
  } else {
    tracing::warn!("Claude Code wanted to open something that is not a page on the web");
  }
}

/// Opens an address in the person's browser, the way Claude Code 2.1.312 does it itself.
pub(super) fn open_browser(address: &str) {
  let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
  let opened = Command::new(windows.join("System32\\rundll32.exe"))
    .args(["url,OpenURL", address])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .spawn();
  if let Err(error) = opened {
    tracing::warn!(%error, "the browser could not be opened");
  }
}

/// `max` is what it writes, "Max" what its maker calls it.
fn capitalized(word: &str) -> String {
  let mut letters = word.chars();
  letters
    .next()
    .map(|first| first.to_uppercase().chain(letters).collect())
    .unwrap_or_default()
}

/// What `claude auth status` writes, as far as we need it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
  logged_in: bool,
  email: Option<String>,
  subscription_type: Option<String>,
}
