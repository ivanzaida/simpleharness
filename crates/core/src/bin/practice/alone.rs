//! Makes the environment of this program one in which there is nothing of the person's.

use std::env;
use std::path::{Path, PathBuf};

/// What Windows and its programs need. There is no key in it, and no folder with somebody's settings.
const KEPT: [&str; 21] = [
  "CommonProgramFiles",
  "CommonProgramFiles(x86)",
  "CommonProgramW6432",
  "ComSpec",
  "NUMBER_OF_PROCESSORS",
  "OS",
  "PATH",
  "PATHEXT",
  "PROCESSOR_ARCHITECTURE",
  "PROCESSOR_IDENTIFIER",
  "PROCESSOR_LEVEL",
  "PROCESSOR_REVISION",
  "ProgramData",
  "ProgramFiles",
  "ProgramFiles(x86)",
  "ProgramW6432",
  "SystemDrive",
  "SystemRoot",
  "TEMP",
  "TMP",
  "windir",
];

/// Where programs look for what belongs to their user, each with its place in the folder of the user.
const OF_THE_USER: [(&str, &str); 3] = [
  ("USERPROFILE", ""),
  ("APPDATA", r"AppData\Roaming"),
  ("LOCALAPPDATA", r"AppData\Local"),
];

/// The folders that programs will look for in this folder of a user. They have to be there before one is started.
pub fn folders(home: &Path) -> [PathBuf; 3] {
  // Put together from its parts, for joined with nothing it would end with a backslash.
  OF_THE_USER.map(|(_, below)| home.join(below).components().collect())
}

/// Takes every variable away that is not [`KEPT`]: keys like `DEEPSEEK_API_KEY`, folders like `CLAUDE_CONFIG_DIR` and
/// `CODEX_HOME`, a proxy. Whoever asks the environment for the folder of the user from now on gets `home`, and so does
/// every program that we start. It has to be called before there is a second thread.
pub fn forget_the_person(home: &Path) {
  for (name, _) in env::vars_os() {
    let shown = name.to_string_lossy();
    // Windows keeps the current folder of each drive under a name like `=C:`.
    let is_kept = shown.starts_with('=') || KEPT.iter().any(|kept| kept.eq_ignore_ascii_case(&shown));
    if !is_kept {
      // SAFETY: there is no other thread yet.
      unsafe { env::remove_var(&name) };
    }
  }
  for ((name, _), folder) in OF_THE_USER.iter().zip(folders(home)) {
    // SAFETY: as above.
    unsafe { env::set_var(name, folder) };
  }
}
