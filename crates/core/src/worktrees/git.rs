//! A repository can come from a stranger, and git runs a lot of what is written in one. So nothing here asks git about a
//! folder that [`Repository::at`] has not looked through before, and each call takes away what git would run by itself.

use std::io;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::time::Duration;

use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::worktree::Obstacle;
use tokio_util::sync::CancellationToken;

use super::repository::Repository;
use crate::process::{Exit, Launch, ProcessError, find};
use crate::tools::path::shortened;

const LINGER: Duration = Duration::from_secs(60);
/// Those that our commands would run. By this name git 2.56 turns off all that the settings have for one, and by
/// `core.hooksPath` those that are files.
const HOOKS: [&str; 3] = ["post-checkout", "post-index-change", "reference-transaction"];

#[derive(Debug, thiserror::Error)]
pub enum GitError {
  #[error("{}", self.told())]
  NotInstalled,
  #[error("{}", self.told())]
  NoRepository,
  #[error("{}", self.told())]
  Bare,
  #[error("{}", self.told())]
  OfSomebodyElse { folder: String },
  #[error("{}", self.told())]
  OnTheNetwork { file: String },
  #[error("{}", self.told())]
  ImpossibleName { name: String },
  #[error("{}", self.told())]
  PathTooLong { path: String },
  #[error("{}", self.told())]
  DiskFull,
  #[error("{}", self.told())]
  NotAllHere,
  #[error("{}", self.told())]
  Fault { said: String },
  /// It ended without a word, which is how git answers a question with no.
  #[error("{}", self.told())]
  Nothing,
  #[error("{}", self.told())]
  Stopped,
}

impl GitError {
  pub fn told(&self) -> Told {
    match self {
      Self::NotInstalled => told!("worktree.no_git"),
      Self::NoRepository => told!("worktree.no_repository"),
      Self::Bare => told!("worktree.bare"),
      Self::OfSomebodyElse { folder } => told!("worktree.of_somebody_else", folder),
      Self::OnTheNetwork { file } => told!("worktree.on_the_network", file),
      Self::ImpossibleName { name } => told!("worktree.impossible_name", name),
      Self::PathTooLong { path } => told!("worktree.path_too_long", path),
      Self::DiskFull => told!("worktree.disk_full"),
      Self::NotAllHere => told!("worktree.not_all_here"),
      Self::Fault { said } => told!("worktree.git_says", said),
      Self::Nothing => told!("worktree.git_ended"),
      Self::Stopped => told!("worktree.stopped"),
    }
  }

  pub fn fault(said: impl ToString) -> Self {
    Self::Fault { said: said.to_string() }
  }

  /// The texts are in English, whatever language git has: see `LC_ALL` below.
  fn of(said: &str, code: Option<i32>) -> Self {
    // It can still have warned of something that it passes over.
    let mut words = said.lines().filter(|line| !line.trim().is_empty());
    if code == Some(1) && words.all(|line| line.starts_with("warning: ")) {
      return Self::Nothing;
    }
    let has = |words: &str| said.contains(words);
    let quoted = |line: &str| Some(line.split_once('\'')?.1.split_once('\'')?.0.to_owned());
    if has("detected dubious ownership") {
      let folder = said.lines().find_map(quoted).unwrap_or_default();
      return Self::OfSomebodyElse { folder };
    }
    let is_none = [
      "not a git repository",
      "gitfile does not point to a valid repository",
      "cannot use bare repository",
    ];
    if is_none.into_iter().any(has) {
      return Self::NoRepository;
    }
    if has("must be run in a work tree") {
      return Self::Bare;
    }
    if has("No space left on device") {
      return Self::DiskFull;
    }
    // As git has it for Windows, and as macOS has it.
    let too_long = said.lines().find_map(|line| {
      let ends = [": Filename too long", ": File name too long"];
      ends.into_iter().find_map(|end| line.strip_suffix(end))
    });
    if let Some(line) = too_long {
      let path = line
        .rsplit_once("unable to create file ")
        .map_or(line, |(_, path)| path);
      return Self::PathTooLong { path: shortened(path) };
    }
    if has("lazy fetching disabled") || has("promisor remote") {
      return Self::NotAllHere;
    }
    let mut lines = said.lines().map(str::trim).filter(|line| !line.is_empty());
    // The first says what is wrong, and the other one only that something is.
    let first = |kind: &str| lines.clone().find(|line| line.starts_with(kind));
    let line = first("error: ").or_else(|| first("fatal: "));
    let Some(line) = line.or_else(|| lines.next_back()) else {
      return Self::Nothing;
    };
    let line = line
      .strip_prefix("fatal: ")
      .or(line.strip_prefix("error: "))
      .unwrap_or(line);
    Self::fault(shortened(line.trim_end_matches('.')))
  }
}

impl From<ProcessError> for GitError {
  fn from(error: ProcessError) -> Self {
    match error {
      ProcessError::NotFound { .. } => Self::NotInstalled,
      error => Self::fault(error),
    }
  }
}

impl From<io::Error> for GitError {
  fn from(error: io::Error) -> Self {
    match error.kind() {
      io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::DiskFull,
      _ => Self::fault(told::without_number(&error.to_string())),
    }
  }
}

impl From<GitError> for Obstacle {
  fn from(error: GitError) -> Self {
    match error {
      GitError::NotInstalled => Self::GitNotInstalled,
      GitError::NoRepository => Self::NoRepository,
      GitError::Bare => Self::Bare,
      GitError::OfSomebodyElse { folder } => Self::OfSomebodyElse { folder },
      GitError::OnTheNetwork { file } => Self::OnTheNetwork { file },
      GitError::ImpossibleName { name } => Self::ImpossibleName { name },
      GitError::Fault { said } => Self::Fault { said },
      other => Self::Fault {
        said: other.told().sentence,
      },
    }
  }
}

#[derive(Clone)]
pub struct Git {
  program: Option<PathBuf>,
  /// The runner's own folder, in which there is no repository.
  data: PathBuf,
  given_up: CancellationToken,
}

impl Git {
  pub fn new(program: Option<PathBuf>, data: PathBuf) -> Self {
    Self {
      program,
      data,
      given_up: CancellationToken::new(),
    }
  }

  pub fn until(&self, given_up: &CancellationToken) -> Self {
    Self {
      given_up: given_up.clone(),
      ..self.clone()
    }
  }

  pub async fn each(
    &self,
    repository: &Repository,
    arguments: &[&str],
    input: &str,
    mut line: impl FnMut(&str),
  ) -> Result<(), GitError> {
    let above = repository.top.parent().unwrap_or(&repository.top);
    let mut launch = self.launch(&repository.top, above)?;
    let own = self.own_settings();
    let settings = own.iter().chain(&repository.taken_away);
    let mut count = 0;
    for (number, (name, value)) in settings.enumerate() {
      launch = launch
        .env(format!("GIT_CONFIG_KEY_{number}"), name)
        .env(format!("GIT_CONFIG_VALUE_{number}"), value);
      count += 1;
    }
    let common = repository.common.to_string_lossy().replace(MAIN_SEPARATOR, "/");
    let launch = launch
      .env("GIT_CONFIG_COUNT", count.to_string())
      // Otherwise git asks each folder with a `.git` in it for its own, and that can be on a share.
      .env("GIT_COMMON_DIR", common)
      // The settings of a repository can name any folder of the person as this.
      .env("GIT_WORK_TREE", &repository.top);
    let exit = self.ran(launch.args(arguments).input(input), &mut line).await?;
    match exit.code {
      Some(0) => Ok(()),
      _ => Err(GitError::of(&exit.errors, exit.code)),
    }
  }

  pub async fn lines(&self, repository: &Repository, arguments: &[&str]) -> Result<Vec<String>, GitError> {
    let mut lines = Vec::new();
    self
      .each(repository, arguments, "", |line| lines.push(line.to_owned()))
      .await?;
    Ok(lines)
  }

  pub async fn line(&self, repository: &Repository, arguments: &[&str]) -> Result<String, GitError> {
    let lines = self.lines(repository, arguments).await?;
    Ok(lines.into_iter().next().unwrap_or_default())
  }

  pub async fn found(&self, repository: &Repository, arguments: &[&str]) -> Result<Option<String>, GitError> {
    match self.line(repository, arguments).await {
      Ok(line) => Ok(Some(line)),
      Err(GitError::Nothing) => Ok(None),
      Err(error) => Err(error),
    }
  }

  pub async fn count(&self, repository: &Repository, arguments: &[&str]) -> Result<u64, GitError> {
    let line = self.line(repository, arguments).await?;
    line.parse().map_err(|_| GitError::fault(shortened(&line)))
  }

  pub async fn branch(&self, repository: &Repository) -> Result<Option<String>, GitError> {
    let at = self.found(repository, &["symbolic-ref", "--quiet", "HEAD"]).await?;
    Ok(at.and_then(|name| Some(name.strip_prefix("refs/heads/")?.to_owned())))
  }

  pub async fn commit(&self, repository: &Repository, of: &str) -> Result<Option<String>, GitError> {
    let of = format!("{of}^{{commit}}");
    let arguments = ["rev-parse", "--verify", "--quiet", "--end-of-options", &of];
    self.found(repository, &arguments).await
  }

  /// Follows no `include`, and does not know of any repository. A setting without a value has none here.
  pub(super) async fn settings_in(&self, file: &Path) -> Result<Vec<(String, Option<String>)>, GitError> {
    let above = self.data.parent().unwrap_or(&self.data);
    let launch = self.launch(&self.data, above)?;
    let launch = launch
      .args(["config", "--no-includes", "--null", "--list", "--file"])
      .arg(file);
    self.settings_from(launch).await
  }

  /// As [`Git::settings_in`], of what was read already. So git opens no file of a repository at all.
  pub(super) async fn settings_written(&self, text: &str) -> Result<Vec<(String, Option<String>)>, GitError> {
    let above = self.data.parent().unwrap_or(&self.data);
    let launch = self.launch(&self.data, above)?;
    let arguments = ["config", "--no-includes", "--null", "--list", "--file", "-"];
    self.settings_from(launch.args(arguments).input(text)).await
  }

  async fn settings_from(&self, launch: Launch) -> Result<Vec<(String, Option<String>)>, GitError> {
    let mut said = String::new();
    let mut add = |line: &str| {
      said.push_str(line);
      said.push('\n');
    };
    let exit = self.ran(launch, &mut add).await?;
    if exit.code != Some(0) {
      return Err(GitError::of(&exit.errors, exit.code));
    }
    let settings = said
      .split('\0')
      .map(|setting| setting.strip_prefix('\n').unwrap_or(setting));
    let settings = settings.filter(|setting| !setting.trim().is_empty());
    let settings = settings.map(|setting| match setting.split_once('\n') {
      Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
      None => (setting.to_owned(), None),
    });
    Ok(settings.collect())
  }

  fn own_settings(&self) -> Vec<(String, String)> {
    let nowhere = self.data.join("no-hooks").to_string_lossy().into_owned();
    let hooks = HOOKS.map(|hook| (format!("hook.{hook}.enabled"), "false".to_owned()));
    let others = [
      ("core.hooksPath", &*nowhere),
      ("core.fsmonitor", "false"),
      ("core.untrackedCache", "false"),
      ("core.quotePath", "false"),
      ("core.safecrlf", "false"),
      // Without it a file that is called `.git.` in a commit takes the place of `.git`.
      ("core.protectNTFS", "true"),
      ("core.askPass", ""),
      ("core.pager", "cat"),
      ("credential.helper", ""),
      ("diff.external", ""),
      // With an empty name git says that this file is not there, and ends.
      ("diff.orderFile", "/dev/null"),
      ("gc.auto", "0"),
      ("log.showSignature", "false"),
      ("maintenance.auto", "false"),
      // Where `.git` is damaged git would take the folder around it for a repository, which nobody has looked through.
      ("safe.bareRepository", "explicit"),
      ("submodule.recurse", "false"),
    ];
    let others = others.map(|(name, value)| (name.to_owned(), value.to_owned()));
    others.into_iter().chain(hooks).collect()
  }

  fn launch(&self, folder: &Path, above: &Path) -> Result<Launch, GitError> {
    let program = match &self.program {
      Some(program) => program.clone(),
      None => find("git")?,
    };
    let launch = Launch::new(program, &self.data)
      // One that is set for us could name another repository, or programs.
      .hide_env("GIT_")
      .hide_env("SSH_ASKPASS")
      .env("LC_ALL", "C")
      .env("GIT_CEILING_DIRECTORIES", above)
      // Only what git would do beside: a look of ours must not be in the way of somebody who commits at this moment.
      .env("GIT_OPTIONAL_LOCKS", "0")
      // A repository can leave out a part of its files and fetch it when it is wanted.
      .env("GIT_NO_LAZY_FETCH", "1")
      .env("GIT_ALLOW_PROTOCOL", "none")
      .env("GIT_TERMINAL_PROMPT", "0")
      .env("GIT_ASKPASS", "")
      .env("GIT_EDITOR", ":")
      .linger(LINGER)
      .args(["--no-pager", "-C"])
      .arg(folder);
    Ok(launch)
  }

  async fn ran(&self, launch: Launch, line: &mut impl FnMut(&str)) -> Result<Exit, GitError> {
    if self.given_up.is_cancelled() {
      return Err(GitError::Stopped);
    }
    let mut running = launch.start()?;
    loop {
      tokio::select! {
        next = running.next_line() => match next? {
          Some(next) => line(&next),
          None => return Ok(running.finish().await),
        },
        () = self.given_up.cancelled() => {
          running.cut_off().await;
          return Err(GitError::Stopped);
        }
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn worktree_error_is_known_by_what_git_says() {
    let of = |said: &str| GitError::of(said, Some(128));
    let dubious =
      "fatal: detected dubious ownership in repository at 'E:/code/app'\n'E:/code/app' is owned by:\n\tBUILTIN\n";
    assert!(matches!(of(dubious), GitError::OfSomebodyElse { folder } if folder == "E:/code/app"));
    let none = "fatal: not a git repository (or any of the parent directories): .git";
    assert!(matches!(of(none), GitError::NoRepository));
    let damaged = "fatal: gitfile does not point to a valid repository: E:/code/app/.git";
    assert!(matches!(of(damaged), GitError::NoRepository));
    let full = "error: unable to write file a.rs\nfatal: sha1 file 'index.lock' write error: No space left on device";
    assert!(matches!(of(full), GitError::DiskFull));
    let long = "error: unable to create file a/b/c.rs: Filename too long\nfatal: Could not reset index file";
    assert!(matches!(of(long), GitError::PathTooLong { path } if path == "a/b/c.rs"));
    let part = "warning: lazy fetching disabled; some objects may not be available\nfatal: unable to read 0a1b";
    assert!(matches!(of(part), GitError::NotAllHere));
    let other = "hint: a hint\nfatal: something else.\nhint: another";
    assert!(matches!(of(other), GitError::Fault { said } if said == "something else"));
    assert!(matches!(of(""), GitError::Nothing));
    let no = "warning: ignoring dangling symref worktrees/one/HEAD\n";
    assert!(matches!(GitError::of(no, Some(1)), GitError::Nothing));
  }
}
