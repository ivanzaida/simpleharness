use std::collections::HashSet;
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use simpleharness_link::install::{Install, Installed, Program};
use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use super::refusal::refused;
use crate::agent::place_of;
use crate::process::{Launch, ProcessError};
use crate::tools::commands::shell::{Shell, Shells};

const PATIENCE: Duration = Duration::from_secs(15 * 60);
/// What the command leaves running can keep its output open.
const LAST_WORDS: Duration = Duration::from_secs(2);
const MOST: usize = 16 * 1024;

#[derive(Default)]
pub struct Installing(Arc<Mutex<HashSet<Program>>>);

struct AtWork {
  all: Arc<Mutex<HashSet<Program>>>,
  program: Program,
}

impl Drop for AtWork {
  fn drop(&mut self) {
    let mut all = self.all.lock().unwrap_or_else(PoisonError::into_inner);
    all.remove(&self.program);
  }
}

impl Installing {
  pub fn is_at_work(&self) -> bool {
    !self.0.lock().unwrap_or_else(PoisonError::into_inner).is_empty()
  }

  /// It goes on without the window that wanted it: half an installation helps nobody.
  pub async fn run(
    &self,
    program: Program,
    installs: impl Future<Output = Result<Installed, Refusal>> + Send + 'static,
  ) -> Result<Installed, Refusal> {
    let is_first = self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(program);
    if !is_first {
      return Err(refused(told!("install.runs")));
    }
    let at_work = AtWork {
      all: self.0.clone(),
      program,
    };
    let going = tokio::spawn(async move {
      let _at_work = at_work;
      installs.await
    });
    going
      .await
      .unwrap_or_else(|_| Err(refused(told!("runner.kept_from_it"))))
  }
}

pub async fn on_this_computer(install: Install, folder: &Path) -> Result<Installed, Refusal> {
  let launch = launch(install, folder);
  let mut installed = ends(launch, PATIENCE).await.map_err(|error| refused(error.told()))?;
  installed.has_worked &= place_of(install.program).is_ok();
  Ok(installed)
}

fn launch(install: Install, folder: &Path) -> Launch {
  let command = install.command().command;
  let command = match cfg!(windows) {
    true => command,
    // Otherwise it has worked also if nothing could be loaded.
    false => format!("set -o pipefail\n{command}"),
  };
  let launch = Shells::find().launch(Shell::default(), &command, folder, false);
  let launch = launch
    .expect("the shell of the system is there")
    .env("CODEX_NON_INTERACTIVE", "1")
    .hide_env("CLAUDE")
    .hide_env("ANTHROPIC");
  let place = place_of(install.program).ok().filter(|_| install.is_update);
  match place.as_deref().and_then(Path::parent) {
    Some(folder) => launch.env("PATH", before_all_others(folder)),
    None => launch,
  }
}

fn before_all_others(folder: &Path) -> OsString {
  let path = std::env::var_os("PATH").unwrap_or_default();
  let all = std::iter::once(folder.to_owned()).chain(std::env::split_paths(&path));
  std::env::join_paths(all).unwrap_or(path)
}

async fn ends(launch: Launch, patience: Duration) -> Result<Installed, ProcessError> {
  let (mut program, mut pipe) = launch.start_watched(false)?;
  let printed = Arc::new(Mutex::new(Vec::new()));
  let reading = spawn_blocking({
    let printed = printed.clone();
    move || {
      let mut buffer = [0; 4096];
      while let Ok(read @ 1..) = pipe.read(&mut buffer) {
        let mut printed = printed.lock().unwrap_or_else(PoisonError::into_inner);
        printed.extend_from_slice(&buffer[..read]);
        let too_many = printed.len().saturating_sub(MOST);
        printed.drain(..too_many);
      }
    }
  });
  let ended = timeout(patience, program.ended()).await;
  let is_late = ended.is_err();
  if is_late {
    program.end();
  }
  let _ = timeout(LAST_WORDS, reading).await;
  let has_worked = matches!(ended, Ok(Ok(status)) if status.success());
  let output = String::from_utf8_lossy(&printed.lock().unwrap_or_else(PoisonError::into_inner)).into_owned();
  Ok(Installed {
    has_worked,
    is_late,
    output: without_colours(&output).trim().to_owned(),
  })
}

fn without_colours(printed: &str) -> String {
  let mut plain = String::with_capacity(printed.len());
  let mut rest = printed.chars().peekable();
  while let Some(next) = rest.next() {
    match next {
      '\x1b' if rest.next_if_eq(&'[').is_some() => {
        rest.by_ref().find(|end| ('@'..='~').contains(end));
      }
      '\x1b' => {}
      '\r' if rest.peek() == Some(&'\n') => {}
      // What draws a bar begins its line again and again.
      '\r' => plain.truncate(plain.rfind('\n').map_or(0, |end| end + 1)),
      next if next.is_control() && !matches!(next, '\n' | '\t') => {}
      next => plain.push(next),
    }
  }
  plain
}

#[cfg(test)]
mod tests {
  use super::*;

  fn prints(command: &str) -> Launch {
    let folder = std::env::temp_dir();
    let launch = Shells::find().launch(Shell::default(), command, &folder, false);
    launch.unwrap()
  }

  #[tokio::test]
  async fn runner_tells_how_an_installation_has_ended() {
    let minute = Duration::from_secs(60);
    let worked = ends(prints("echo there"), minute).await.unwrap();
    assert!(worked.has_worked && !worked.is_late);
    assert_eq!(worked.output, "there");

    let failed = ends(prints("echo 'no network'; exit 3"), minute).await.unwrap();
    assert!(!failed.has_worked && !failed.is_late);
    assert_eq!(failed.output, "no network");

    let late = ends(prints("echo begun; sleep 600"), Duration::from_secs(3))
      .await
      .unwrap();
    assert!(!late.has_worked && late.is_late);
  }

  #[cfg(target_os = "macos")]
  #[tokio::test]
  async fn runner_takes_an_installer_that_was_not_loaded_for_a_failure() {
    let command = format!("set -o pipefail\n{}", "curl -fsSL http://127.0.0.1:1/ | sh");
    let failed = ends(prints(&command), Duration::from_secs(60)).await.unwrap();
    assert!(!failed.has_worked, "{failed:?}");
  }

  #[test]
  fn runner_tells_of_an_installation_without_colours_and_bars() {
    let printed = "\x1b[31;1mred\x1b[0m\r\n10%\r90%\rdone\n\x07";
    assert_eq!(without_colours(printed), "red\ndone\n");
  }
}
