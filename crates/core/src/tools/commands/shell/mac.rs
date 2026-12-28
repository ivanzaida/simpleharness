use std::env::var_os;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::where_nobody_answers;
use crate::process::Launch;

pub const SYSTEM: &str = "macOS";
pub const COMPUTER: &str = "Mac";
/// macOS takes 1,048,576 bytes for all arguments and the environment together.
pub const LONGEST_COMMAND: usize = 250_000;
pub const MISSING: &str = "This shell is not on this Mac. Leave out `shell`.";
pub const ABOUT: &str = "\
- In zsh a variable without quotes stays one word: for several take an array, or `${=flags}`. The settings of the user are \
not read.
- The tools are those of macOS and not of GNU: `sed -i ''`, `stat -f`, `date -v`, and there is no `timeout`.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shell {
  #[default]
  Zsh,
  Bash,
}

impl Shell {
  pub fn name(self) -> &'static str {
    match self {
      Self::Zsh => "zsh",
      Self::Bash => "Bash",
    }
  }

  pub fn length_of(self, command: &str) -> usize {
    command.len()
  }
}

#[derive(Clone, Debug)]
pub struct Shells {
  pub zsh: PathBuf,
  pub bash: Option<PathBuf>,
}

impl Shells {
  pub fn find() -> Self {
    Self {
      zsh: "/bin/zsh".into(),
      bash: Some(PathBuf::from("/bin/bash")).filter(|bash| bash.is_file()),
    }
  }

  pub fn names(&self) -> Vec<(&'static str, &'static str)> {
    let mut names = vec![("zsh", "zsh")];
    if self.bash.is_some() {
      names.push(("bash", "Bash 3.2"));
    }
    names
  }

  pub fn launch(&self, shell: Shell, command: &str, folder: &Path, _typing: bool) -> Option<Launch> {
    let launch = match shell {
      // `git show HEAD^`, `--include=*.rs` and `echo ===` are errors for it otherwise, and mean themselves in other shells.
      Shell::Zsh => Launch::new(self.zsh.clone(), folder).args(["-f", "+o", "nomatch", "+o", "equals"]),
      Shell::Bash => Launch::new(self.bash.clone()?, folder),
    };
    let launch = launch.args(["-c", "--", command]);
    // Without a language each byte of an umlaut is a character. An app that Finder starts has none.
    let has_language = ["LANG", "LC_ALL", "LC_CTYPE"].iter().any(|name| var_os(name).is_some());
    let launch = match has_language {
      true => launch,
      false => launch.env("LANG", "en_US.UTF-8"),
    };
    Some(where_nobody_answers(launch))
  }
}
