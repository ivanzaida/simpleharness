use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use simpleharness_core::process::path_of_shell::{PathError, path_of};
use tempfile::TempDir;

use crate::support::program::{install, is_running};

const RUNNER: &str = env!("CARGO_BIN_EXE_simpleharness-runner");
const LONG: Duration = Duration::from_secs(30);

struct Person(TempDir);

impl Person {
  /// `shell` is what `sh` does in place of the shell, with the folder of the settings in `$here`.
  fn new(shell: &str) -> Self {
    let folder = tempfile::tempdir().unwrap();
    install(folder.path(), "shell", shell);
    Self(folder)
  }

  fn with(self, settings: &str, says: &str) -> Self {
    fs::write(self.file(settings), says).unwrap();
    self
  }

  fn file(&self, name: &str) -> PathBuf {
    self.0.path().join(name)
  }

  fn path(&self, patience: Duration) -> Result<String, PathError> {
    path_of(&self.file("shell"), patience).map(|path| path.into_string().unwrap())
  }

  #[track_caller]
  fn number_in(&self, name: &str) -> String {
    let begun = Instant::now();
    loop {
      let said = fs::read_to_string(self.file(name)).unwrap_or_default();
      if let Some(number) = said.strip_suffix('\n') {
        return number.to_owned();
      }
      assert!(begun.elapsed() < LONG, "{name} is not there");
      std::thread::sleep(Duration::from_millis(10));
    }
  }
}

#[test]
fn path_of_shell_has_what_only_the_settings_for_a_terminal_add() {
  let zsh = Person::new("ZDOTDIR=$here exec /bin/zsh \"$@\"\n")
    .with(".zprofile", "echo Welcome\nexport PATH=/of/profile:$PATH\n")
    .with(
      ".zshrc",
      "printf 'no line end'\nalias printenv=false\nPATH=\"/with a space/bin:$PATH\"\ntrap 'echo Bye' EXIT\n",
    );
  let path = zsh.path(LONG).unwrap();
  assert!(path.starts_with("/with a space/bin:/of/profile:/"), "{path}");
  assert!(!path.contains('\n'), "{path}");

  let bash = Person::new("HOME=$here exec /bin/bash \"$@\"\n").with(".bash_profile", "PATH=/of/bash:$PATH\n");
  let path = bash.path(LONG).unwrap();
  assert!(path.starts_with("/of/bash:/"), "{path}");
}

#[test]
fn path_of_shell_does_not_wait_for_what_the_settings_have_started() {
  let person = Person::new("ZDOTDIR=$here exec /bin/zsh \"$@\"\n");
  let number = person.file("number");
  let settings = format!("sleep 600 &\necho $! > '{}'\nPATH=/of/zsh:$PATH\n", number.display());
  let person = person.with(".zshrc", &settings);
  assert!(person.path(LONG).unwrap().starts_with("/of/zsh:"));
  let started = person.number_in("number");
  assert!(is_running(&started), "it is the person's and not ours");
  assert!(Command::new("/bin/kill").arg(&started).status().unwrap().success());
}

#[test]
fn path_of_shell_that_hangs_is_given_up_with_all_of_it() {
  let person = Person::new("sleep 600 &\necho $! > \"$here/number\"\nwait\n");
  let begun = Instant::now();
  let error = person.path(Duration::from_secs(1)).unwrap_err();
  assert!(matches!(error, PathError::TooLate { .. }), "{error}");
  assert!(begun.elapsed() < LONG);
  let started = person.number_in("number");
  while is_running(&started) {
    assert!(begun.elapsed() < LONG, "it still runs");
    std::thread::sleep(Duration::from_millis(10));
  }
}

#[test]
fn path_of_shell_that_says_none_is_an_error_and_no_empty_path() {
  for says in ["exit 1\n", "echo /usr/bin\n", "echo --simpleharness--; echo /usr/bin\n"] {
    let error = Person::new(says).path(LONG).unwrap_err();
    assert!(matches!(error, PathError::Nothing { .. }), "{says}: {error}");
  }
  let error = path_of(Path::new("/no/such/shell"), LONG).unwrap_err();
  assert!(matches!(error, PathError::Start { .. }), "{error}");
}

/// Whether the shell was asked, and what the log says.
fn begins(person: &Person, level: Option<&OsStr>) -> (bool, String) {
  let data = person.file("data");
  let mut runner = Command::new(RUNNER);
  runner.arg(&data).env("SHELL", person.file("shell")).env_remove("SHLVL");
  if let Some(level) = level {
    runner.env("SHLVL", level);
  }
  let mut runner = runner.stderr(Stdio::null()).spawn().unwrap();
  let begun = Instant::now();
  let log = loop {
    let log = fs::read_to_string(data.join("runner.log")).unwrap_or_default();
    // It is written only after all that this is about.
    if data.join("simpleharness.db").exists() {
      break log;
    }
    assert!(begun.elapsed() < LONG, "the runner does not begin: {log}");
    std::thread::sleep(Duration::from_millis(10));
  };
  runner.kill().unwrap();
  runner.wait().unwrap();
  (person.file("asked").exists(), log)
}

#[test]
fn path_of_shell_is_asked_for_only_by_a_runner_that_no_shell_has_started() {
  const WARNS: &str = "may not be found";
  let knows = "touch \"$here/asked\"\nPATH=/of/shell:$PATH exec /bin/sh -c \"$4\"\n";
  let (asked, log) = begins(&Person::new(knows), None);
  assert!(asked && !log.contains(WARNS), "{log}");
  let (asked, log) = begins(&Person::new(knows), Some("1".as_ref()));
  assert!(!asked && !log.contains(WARNS), "{log}");
  // It works without as well, and the log tells why something is missing.
  let (asked, log) = begins(&Person::new("touch \"$here/asked\"\nexit 1\n"), None);
  assert!(asked && log.contains(WARNS), "{log}");
}
