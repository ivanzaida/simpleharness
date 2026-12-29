use std::path::Path;
use std::pin::pin;
use std::time::Duration;

use crate::process::{Launch, ProcessError};
use futures_util::future::{Either, select};
use serde::Deserialize;
use simpleharness_link::agent::LoginMethod;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::time::{MissedTickBehavior, interval, timeout};

use super::{ClaudeCode, PATIENCE, last_words, unwritten, write};
use crate::agent::{AgentError, Standing};
use crate::process::allow_to_run;

pub(super) const VERSION_WAIT: Duration = Duration::from_secs(1);

/// It writes down the address that it is given, with a line end.
const BROWSER: (&str, &str) = if cfg!(windows) {
  ("browser.cmd", "@echo off\r\necho %*>\"%~dp0address\"\r\n")
} else {
  ("browser", "#!/bin/sh\nprintf '%s\\n' \"$*\" >\"${0%/*}/address\"\n")
};

pub(super) fn signed_out() -> AgentError {
  AgentError::SignedOut {
    agent: "Claude Code",
    command: "claude auth login",
  }
}

const METHODS: [(LoginMethod, &str); 3] = [
  (LoginMethod::Subscription, "--claudeai"),
  (LoginMethod::Console, "--console"),
  (LoginMethod::Sso, "--sso"),
];

impl ClaudeCode {
  async fn switches(&self, args: &[&str]) -> Vec<String> {
    let read = async {
      let mut running = self.program(None)?.args(args.iter().copied()).arg("--help").start()?;
      let mut switches = Vec::new();
      while let Some(line) = running.next_line().await? {
        let mut words = line.split_whitespace();
        let mut first = words.next().unwrap_or_default();
        if first.starts_with('-') && first.ends_with(',') {
          first = words.next().unwrap_or_default();
        }
        if first.starts_with("--") {
          switches.push(first.to_owned());
        }
      }
      let exit = running.finish().await;
      Ok::<_, ProcessError>(if exit.code == Some(0) { switches } else { Vec::new() })
    };
    timeout(PATIENCE, read)
      .await
      .ok()
      .and_then(Result::ok)
      .unwrap_or_default()
  }

  pub(super) async fn printing(&self, folder: Option<&Path>) -> Result<Launch, ProcessError> {
    let (print, general) = tokio::join!(self.switches(&["-p"]), self.switches(&[]));
    let launch = self.program(folder)?;
    let off = print
      .iter()
      .chain(&general)
      .find(|flag| matches!(flag.as_str(), "--no-bare" | "--bare=false"));
    Ok(match off {
      Some(flag) => launch.arg(flag),
      None => launch,
    })
  }

  pub async fn methods(&self) -> Vec<LoginMethod> {
    let flags = self.switches(&["auth", "login"]).await;
    METHODS
      .into_iter()
      .filter_map(|(method, flag)| flags.iter().any(|s| s == flag).then_some(method))
      .collect()
  }

  pub(super) async fn status(&self) -> Result<Standing, AgentError> {
    let (standing, version) = match select(pin!(self.account()), pin!(self.version())).await {
      Either::Left((standing, version)) => (standing?, timeout(self.version_wait, version).await.unwrap_or_default()),
      Either::Right((version, standing)) => (standing.await?, version),
    };
    Ok(Standing { version, ..standing })
  }

  async fn version(&self) -> Option<String> {
    let mut running = self.program(None).ok()?.arg("--version").start().ok()?;
    let said = running.next_line().await.ok()??;
    let version = said.split_whitespace().next()?;
    version
      .starts_with(|first: char| first.is_ascii_digit())
      .then(|| version.into())
  }

  pub(super) async fn account(&self) -> Result<Standing, AgentError> {
    let unknown = |why: Told| AgentError::Failed(told!("claude_code.unknown_account", why));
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
      .map_err(|_| unknown(told!("claude_code.no_answer")))??;
    let status: Status = serde_json::from_str(&said).map_err(|_| unknown(last_words(&exit.errors)))?;
    if !status.logged_in {
      return Err(signed_out());
    }
    Ok(Standing {
      name: status.email,
      plan: status.subscription_type.map(|plan| capitalized(&plan)),
      ..Standing::default()
    })
  }

  pub(super) async fn login(&self, method: Option<LoginMethod>) -> Result<(), AgentError> {
    let flag = if let Some(method) = method {
      if !self.methods().await.contains(&method) {
        return Err(AgentError::Failed(told!("claude_code.login_changed")));
      }
      METHODS
        .into_iter()
        .find(|(choice, _)| *choice == method)
        .map(|(_, flag)| flag)
    } else {
      None
    };
    // A browser that Claude Code opens itself belongs to its job, and would be closed as soon as the person has signed
    // in. So it is given a "browser" that only writes the address down, and the window opens it.
    let folder = self.turns.begin().map_err(unwritten)?;
    let (name, script) = BROWSER;
    let browser = folder.path().join(name);
    let address = folder.path().join("address");
    write(&browser, script).await?;
    allow_to_run(&browser).map_err(unwritten)?;
    let mut running = self
      .program(None)?
      .args(["auth", "login"])
      .args(flag)
      .env("BROWSER", browser)
      .start()?;

    // Showing it may take as long as it likes: the program can end all the same.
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
    let words = last_words(&exit.errors);
    Err(AgentError::Failed(told!("claude_code.nobody_signed_in", words)))
  }

  async fn show(&self, written: &Path) -> Result<(), AgentError> {
    let mut look = interval(Duration::from_millis(100));
    look.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let address = loop {
      look.tick().await;
      let written = tokio::fs::read_to_string(written).await.unwrap_or_default();
      if let Some(address) = written.strip_suffix('\n') {
        break address.trim_end_matches('\r').trim_matches('"').to_owned();
      }
    };
    let shown = self.browser.show(address).await;
    shown.map_err(|error| AgentError::Failed(told!("claude_code.no_browser", why = &error)))
  }
}

fn capitalized(word: &str) -> String {
  let mut letters = word.chars();
  letters
    .next()
    .map(|first| first.to_uppercase().chain(letters).collect())
    .unwrap_or_default()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
  logged_in: bool,
  email: Option<String>,
  subscription_type: Option<String>,
}
