//! Who is signed in to Claude Code, and its own sign-in.

use std::path::Path;
use std::pin::pin;
use std::time::Duration;

use futures_util::future::{Either, select};
use serde::Deserialize;
use tokio::time::{MissedTickBehavior, interval, timeout};

use super::{ClaudeCode, PATIENCE, last_words, unwritten, write};
use crate::agent::{AgentError, Standing};

/// How long the version may take once it is known who is signed in. It is the faster of the two, so this is for a program
/// that does not answer at all.
const GRACE: Duration = Duration::from_secs(1);

pub(super) fn signed_out() -> AgentError {
  AgentError::SignedOut {
    agent: "Claude Code",
    command: "claude auth login",
  }
}

impl ClaudeCode {
  /// Who is signed in, and the version of the program if it says one.
  pub(super) async fn status(&self) -> Result<Standing, AgentError> {
    let (standing, version) = match select(pin!(self.account()), pin!(self.version())).await {
      Either::Left((standing, version)) => (standing?, timeout(GRACE, version).await.unwrap_or_default()),
      Either::Right((version, standing)) => (standing.await?, version),
    };
    Ok(Standing { version, ..standing })
  }

  /// `2.1.312` of `2.1.312 (Claude Code)`.
  async fn version(&self) -> Option<String> {
    let mut running = self.program(None).ok()?.arg("--version").start().ok()?;
    let said = running.next_line().await.ok()??;
    let version = said.split_whitespace().next()?;
    version
      .starts_with(|first: char| first.is_ascii_digit())
      .then(|| version.into())
  }

  async fn account(&self) -> Result<Standing, AgentError> {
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
      version: None,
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

    // Beside the lines, because showing it may take as long as it likes: the program can end all the same.
    let mut show = pin!(self.show(&address));
    let mut is_shown = false;
    loop {
      tokio::select! {
        line = running.next_line() => if line?.is_none() {
          break;
        },
        shown = &mut show, if !is_shown => {
          shown?;
          is_shown = true;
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

  /// Shows the address as soon as it is written down.
  async fn show(&self, written: &Path) -> Result<(), AgentError> {
    let mut look = interval(Duration::from_millis(100));
    look.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let address = loop {
      look.tick().await;
      let written = tokio::fs::read_to_string(written).await.unwrap_or_default();
      if let Some(address) = written.strip_suffix("\r\n") {
        break address.trim_matches('"').to_owned();
      }
    };
    let shown = self.browser.show(address).await;
    shown.map_err(|error| {
      AgentError::Failed(format!(
        "Claude Code could not sign in: the browser did not open ({error})."
      ))
    })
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
