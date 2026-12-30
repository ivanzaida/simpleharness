use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use simpleharness_link::approval::FarReaching;

use crate::hands::{App, Program, SYSTEM};
use crate::tools::path::plain;

#[cfg_attr(windows, path = "refused/windows.rs")]
#[cfg_attr(target_os = "macos", path = "refused/mac.rs")]
mod system;

use system::{FAR_REACHING, FILES, is_ours, kind_of_package, names_in, names_of};

const SIGNERS_OF_ONLY_PASSWORD_MANAGERS: [&str; 10] = [
  "1password",
  "8bit solutions",
  "agilebits",
  "bitwarden",
  "dashlane",
  "dominik reichl",
  "droidmonkey apps",
  "keeper security",
  "lastpass",
  "sinew software",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
  Ourselves,
  Terminal,
  Passwords,
  SystemAsks,
}

/// Why nobody may use this app, whatever the person has allowed. The disk is asked for the program, so it may block.
pub fn always_refused(app: &App) -> Option<String> {
  let name = &app.name;
  Some(match kind(app)? {
    Kind::Ourselves => {
      "simpleharness itself cannot be used, for an agent could allow itself something in it. Ask the user \
                        to do it there."
        .into()
    }
    Kind::Terminal => {
      format!("{name} is a terminal, and none can be used from here. Commands have a tool of their own, `run_command`.")
    }
    Kind::Passwords => {
      format!("{name} keeps passwords, and those are for the user alone. Ask them to do in it what has to be done.")
    }
    Kind::SystemAsks => format!(
      "In {name} {SYSTEM} asks about rights, accounts or safety, and only the user may answer. Ask them to do it."
    ),
  })
}

/// The disk is asked for the program, so it may block.
pub fn far_reaching(app: &App) -> Option<FarReaching> {
  let names = match &app.program {
    Program::AppId(id) => names_in(&id.to_lowercase()).collect(),
    Program::File(path) => names_of(Path::new(path), &real(Path::new(path))),
  };
  find(&FAR_REACHING, |known| names.iter().any(|name| name == known))
}

fn kind(app: &App) -> Option<Kind> {
  let signer = app.signer.as_deref().unwrap_or_default().to_lowercase();
  if SIGNERS_OF_ONLY_PASSWORD_MANAGERS
    .iter()
    .any(|known| signer.contains(known))
  {
    return Some(Kind::Passwords);
  }
  let path = match &app.program {
    Program::AppId(id) => return kind_of_package(&id.to_lowercase()),
    Program::File(path) => Path::new(path),
  };
  let real = real(path);
  if env::current_exe().is_ok_and(|own| is_ours(&self::real(&own), &real)) {
    return Some(Kind::Ourselves);
  }
  let names = names_of(path, &real);
  find(&FILES, |known| names.iter().any(|name| name == known))
}

fn find<K: Copy>(all: &[(K, &str)], is_it: impl Fn(&str) -> bool) -> Option<K> {
  let mut all = all.iter();
  all
    .find(|(_, known)| known.split_whitespace().any(&is_it))
    .map(|(kind, _)| *kind)
}

pub fn is_same(one: &Program, other: &Program) -> bool {
  match (one, other) {
    (Program::File(one), Program::File(other)) => is_one(&real(one.as_ref()), &real(other.as_ref())),
    (Program::AppId(one), Program::AppId(other)) => one.eq_ignore_ascii_case(other),
    _ => false,
  }
}

fn is_one(one: &Path, other: &Path) -> bool {
  plain(one).to_lowercase() == plain(other).to_lowercase()
}

/// Behind links and in long names. As it is given if it is not there.
fn real(path: &Path) -> PathBuf {
  fs::canonicalize(path).unwrap_or_else(|_| path.into())
}

pub fn name(program: &Program) -> String {
  match program {
    Program::File(path) => {
      let name = Path::new(path).file_name();
      name.map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned())
    }
    Program::AppId(id) => id.clone(),
  }
}
