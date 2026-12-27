#[cfg_attr(windows, path = "shell/windows.rs")]
#[cfg_attr(target_os = "macos", path = "shell/mac.rs")]
mod system;

pub(super) use system::{ABOUT, COMPUTER, LONGEST_COMMAND, MISSING, SYSTEM};
pub use system::{Shell, Shells};

use crate::process::Launch;

const ENVIRONMENT: [(&str, &str); 9] = [
  ("NO_COLOR", "1"),
  ("TERM", "dumb"),
  ("GIT_PAGER", "cat"),
  ("GIT_TERMINAL_PROMPT", "0"),
  ("GCM_INTERACTIVE", "false"),
  ("GIT_EDITOR", "true"),
  // `sequence.editor` in the person's settings goes before `GIT_EDITOR`.
  ("GIT_SEQUENCE_EDITOR", "true"),
  // Into a pipe, Python would write in the code page of the country, and only when it has a lot.
  ("PYTHONIOENCODING", "utf-8"),
  ("PYTHONUNBUFFERED", "1"),
];

pub fn where_nobody_answers(mut launch: Launch) -> Launch {
  for (name, value) in ENVIRONMENT {
    launch = launch.env(name, value);
  }
  // `ssh` would ask at the console, which nobody sees. So it asks a program, and there is none called `false`.
  match std::env::var_os("SSH_ASKPASS") {
    Some(_) => launch,
    None => launch.env("SSH_ASKPASS", "false").env("SSH_ASKPASS_REQUIRE", "force"),
  }
}
