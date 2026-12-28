use std::env;
use std::path::{Path, PathBuf};

/// There is no key in it, and no folder with somebody's settings.
#[cfg(not(windows))]
const KEPT: [&str; 3] = ["LANG", "PATH", "TMPDIR"];
#[cfg(windows)]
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

#[cfg(not(windows))]
const OF_THE_USER: [(&str, &str); 1] = [("HOME", "")];
#[cfg(windows)]
const OF_THE_USER: [(&str, &str); 3] = [
  ("USERPROFILE", ""),
  ("APPDATA", r"AppData\Roaming"),
  ("LOCALAPPDATA", r"AppData\Local"),
];

/// They have to be there before a program is started.
pub fn folders(home: &Path) -> [PathBuf; OF_THE_USER.len()] {
  // Put together from its parts, for joined with nothing it would end with a backslash.
  OF_THE_USER.map(|(_, below)| home.join(below).components().collect())
}

/// Has to be called before there is a second thread. Whoever asks the system and not the environment still gets the
/// person's own folder.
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
  // If unset, Windows PowerShell searches even the person's modules and indexes them anew in every practice home.
  // SAFETY: as above.
  #[cfg(windows)]
  unsafe {
    env::set_var("PSModulePath", home.join(r"Documents\WindowsPowerShell\Modules"))
  };
}
