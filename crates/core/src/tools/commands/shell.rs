//! The shells that commands run in, and what they need to work without a person in front of them.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::process::{Launch, find};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shell {
  #[default]
  PowerShell,
  Bash,
}

impl Shell {
  /// For the person.
  pub fn name(self) -> &'static str {
    match self {
      Self::PowerShell => "PowerShell",
      Self::Bash => "Git Bash",
    }
  }
}

/// The shells of this computer.
#[derive(Clone, Debug)]
pub struct Shells {
  /// Windows PowerShell 5.1, which every Windows has.
  pub powershell: PathBuf,
  /// The one that comes with Git.
  pub bash: Option<PathBuf>,
}

/// The console of a new process has the code page of the country. This makes it UTF-8 for PowerShell and for what it
/// starts, in both directions, and `$OutputEncoding` does so for what it pipes into a program. No byte order mark: it
/// would arrive as input. The bar that shows the progress of a download slows that down many times. And there is an exit
/// code from the start: in strict mode a variable that is not set is an error.
///
/// It also goes to the folder once more. PowerShell 5.1 takes the one that it is started in for a pattern: in `[slug]` it
/// would go to the `s` beside it, or to its own folder in System32 if nothing fits. If it cannot go there, the command does
/// not run, for it would run somewhere else.
///
/// It is a line of its own, so that PowerShell does not repeat it when it says where an error is.
const BEFORE_POWERSHELL: &str = "[Console]::OutputEncoding=[Console]::InputEncoding=$OutputEncoding=\
                                 New-Object Text.UTF8Encoding $false;$ProgressPreference='SilentlyContinue';\
                                 Set-Location -LiteralPath ([Environment]::CurrentDirectory) -ErrorAction Stop;\
                                 $LASTEXITCODE=0\n";
/// Without this PowerShell makes 1 of every other exit code. A failure of its own commands has none, and is a 1. Whether
/// there was one, `$?` says, but where stderr is redirected, as in `cargo build 2>&1`, version 5.1 also takes each line
/// that a program writes there for a failure. Then only the exit code of the program counts.
///
/// It only says which code the shell is to end with. `exit` would end it at once, and what PowerShell still holds back would
/// be lost: of a table it waits for more rows before it prints the first ones, and that is what `pwd` gives too.
///
/// It is lost all the same, and all text after it, where the command ends with `exit`, `throw` or `-ErrorAction Stop`: then
/// this never runs. A `try` around the command would help, but it also ends commands at errors after which they go on now.
/// So the models are told what to do instead.
///
/// Two line ends, since the command may end with a comment or with "`", which goes on in the next line.
const AFTER_POWERSHELL: &str = "\n\nif($? -or $LASTEXITCODE -or ($Error.Count -and \
                                $Error[0].FullyQualifiedErrorId -like 'NativeCommandError*'))\
                                {$Host.SetShouldExit($LASTEXITCODE)}else{$Host.SetShouldExit(1)}";
/// Bash gets its command in this variable. Of an argument its runtime takes only the first 8,190 bytes or so without a
/// word, and makes one backslash of two, unlike all other programs of Windows (measured with Git 2.56.0.windows.3).
const BASH_COMMAND: &str = "SIMPLEHARNESS_COMMAND";
/// The variable is gone before the command begins. Bash itself is in UTF-8, but the programs of Windows that it starts
/// ask the console. All of it is in one line, so that the lines in its errors are those of the command.
const RUN_BASH_COMMAND: &str =
  r#"eval "unset SIMPLEHARNESS_COMMAND; chcp.com 65001 >/dev/null 2>&1; $SIMPLEHARNESS_COMMAND""#;

/// What keeps programs from waiting for somebody, and makes their output fit for a file.
const ENVIRONMENT: [(&str, &str); 9] = [
  ("NO_COLOR", "1"),
  ("TERM", "dumb"),
  ("GIT_PAGER", "cat"),
  // Git asks for no name and password, opens no window for them, and takes the message it proposes itself.
  ("GIT_TERMINAL_PROMPT", "0"),
  ("GCM_INTERACTIVE", "false"),
  ("GIT_EDITOR", "true"),
  // For `git rebase -i`: `sequence.editor` in the person's settings goes before the one above.
  ("GIT_SEQUENCE_EDITOR", "true"),
  // Into a pipe, Python would write in the code page of the country, and only when it has a lot.
  ("PYTHONIOENCODING", "utf-8"),
  ("PYTHONUNBUFFERED", "1"),
];

impl Shells {
  /// Looks for them. It reads the disk for a moment.
  pub fn find() -> Self {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    Self {
      powershell: Path::new(&windows).join("System32\\WindowsPowerShell\\v1.0\\powershell.exe"),
      bash: find_bash(),
    }
  }

  /// The names that `run_command` takes for them, each with what it is.
  pub fn names(&self) -> Vec<(&'static str, &'static str)> {
    let mut names = vec![("powershell", "Windows PowerShell 5.1")];
    if self.bash.is_some() {
      names.push(("bash", "Git Bash"));
    }
    names
  }

  /// `None` if there is no such shell. `typing` is for a command that somebody can type into; every other one that asks
  /// something gets no answer, instead of waiting for one.
  pub fn launch(&self, shell: Shell, command: &str, folder: &Path, typing: bool) -> Option<Launch> {
    let mut launch = match shell {
      Shell::PowerShell => {
        let mut launch = Launch::new(self.powershell.clone(), folder)
          .arg("-NoLogo")
          .arg("-NoProfile");
        if !typing {
          launch = launch.arg("-NonInteractive");
        }
        launch
          .arg("-Command")
          .arg(format!("{BEFORE_POWERSHELL}{command}{AFTER_POWERSHELL}"))
      }
      Shell::Bash => {
        let launch = Launch::new(self.bash.clone()?, folder)
          .args(["-c", RUN_BASH_COMMAND])
          .env(BASH_COMMAND, command);
        // Without a language it would take each byte of an umlaut for a character.
        match ["LANG", "LC_ALL"].iter().any(|name| std::env::var_os(name).is_some()) {
          true => launch,
          false => launch.env("LANG", "C.UTF-8"),
        }
      }
    };
    for (name, value) in ENVIRONMENT {
      launch = launch.env(name, value);
    }
    // The `ssh` of Windows asks at the console, which nobody sees. It asks a program instead if it is told to, and
    // there is none of this name. The person may have a real one.
    if std::env::var_os("SSH_ASKPASS").is_none() {
      launch = launch.env("SSH_ASKPASS", "false").env("SSH_ASKPASS_REQUIRE", "force");
    }
    Some(launch)
  }
}

/// From where `git.exe` is: `bash` in the PATH may be only the one that starts Linux.
fn find_bash() -> Option<PathBuf> {
  let git = find("git").ok();
  let around_git = git.iter().flat_map(|git| git.ancestors().skip(1)).map(Path::to_owned);
  let usual = [("ProgramFiles", "Git"), ("LocalAppData", "Programs\\Git")]
    .into_iter()
    .filter_map(|(variable, folder)| Some(PathBuf::from(std::env::var_os(variable)?).join(folder)));
  around_git
    .chain(usual)
    .map(|folder| folder.join("bin\\bash.exe"))
    .find(|bash| bash.is_file())
}
