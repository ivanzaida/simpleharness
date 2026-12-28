use simpleharness_link::told;
use simpleharness_link::told::Told;

use super::edit::Edit;
use super::{KeptSecret, NewSecret, SHORTEST_SECRET, SettingsError, Typed, refused};
use crate::keys::unique;

const LONGEST_NAME: usize = 100;
/// In units of UTF-16. Windows gives no program a variable of more than 32,767, its name counted with it.
const LONGEST_VALUE: usize = 32_000;
const LONGEST_PURPOSE: usize = 200;

/// They say which program runs, or what it loads or runs before its own work. In capital letters.
const CHANGE_PROGRAMS: [&str; 98] = [
  "PATH",
  "PATHEXT",
  "COMSPEC",
  "SHELL",
  "SYSTEMROOT",
  "SYSTEMDRIVE",
  "WINDIR",
  "HOME",
  "HOMEDRIVE",
  "HOMEPATH",
  "USERPROFILE",
  "APPDATA",
  "LOCALAPPDATA",
  "PROGRAMDATA",
  "PROGRAMFILES",
  "XDG_CONFIG_HOME",
  "TEMP",
  "TMP",
  "TMPDIR",
  "TERM",
  "NO_COLOR",
  "NODEFAULTCURRENTDIRECTORYINEXEPATH",
  "ENV",
  "IFS",
  "PS4",
  "PWD",
  "SHELLOPTS",
  "BASHOPTS",
  "PROMPT_COMMAND",
  "ZDOTDIR",
  "PSMODULEPATH",
  "PSEXECUTIONPOLICYPREFERENCE",
  "EDITOR",
  "VISUAL",
  "PAGER",
  "MANPAGER",
  "LESSOPEN",
  "LESSCLOSE",
  "BROWSER",
  "NODE_OPTIONS",
  "NODE_PATH",
  "ELECTRON_RUN_AS_NODE",
  "NPM_CONFIG_SCRIPT_SHELL",
  "NPM_CONFIG_SHELL",
  "NPM_CONFIG_NODE_OPTIONS",
  "NPM_CONFIG_USERCONFIG",
  "NPM_CONFIG_GLOBALCONFIG",
  "PERL5LIB",
  "PERL5OPT",
  "PERL5DB",
  "PERLLIB",
  "RUBYLIB",
  "RUBYOPT",
  "GEM_HOME",
  "GEM_PATH",
  "BUNDLE_GEMFILE",
  "PHPRC",
  "PHP_INI_SCAN_DIR",
  "CLASSPATH",
  "JAVA_HOME",
  "JAVA_OPTS",
  "JAVA_TOOL_OPTIONS",
  "_JAVA_OPTIONS",
  "JDK_JAVA_OPTIONS",
  "MAVEN_OPTS",
  "GRADLE_OPTS",
  "DOTNET_ROOT",
  "DOTNET_STARTUP_HOOKS",
  "DOTNET_ADDITIONAL_DEPS",
  "RUSTC",
  "RUSTDOC",
  "RUSTC_WRAPPER",
  "RUSTC_WORKSPACE_WRAPPER",
  "RUSTFLAGS",
  "CARGO",
  "CARGO_HOME",
  "CARGO_ENCODED_RUSTFLAGS",
  "RUSTUP_HOME",
  "RUSTUP_TOOLCHAIN",
  "CC",
  "CXX",
  "AR",
  "LD",
  "MAKEFLAGS",
  "GOROOT",
  "GOFLAGS",
  "GOTOOLCHAIN",
  "GIT_EXEC_PATH",
  "GIT_EDITOR",
  "GIT_SEQUENCE_EDITOR",
  "GIT_PAGER",
  "GIT_ASKPASS",
  "GIT_EXTERNAL_DIFF",
  "GIT_PROXY_COMMAND",
  "GIT_TEMPLATE_DIR",
  "GIT_DIR",
  "GIT_WORK_TREE",
  "GIT_TERMINAL_PROMPT",
];
const BEGIN_SO: [&str; 15] = [
  "LD_",
  "DYLD_",
  "BASH_",
  "GIT_CONFIG",
  "GIT_SSH",
  "SSH_ASKPASS",
  "PYTHON",
  "LUA_",
  "COR_",
  "CORECLR_",
  "COMPLUS_",
  "__COMPAT",
  "CARGO_TARGET_",
  "CARGO_BUILD_",
  "SIMPLEHARNESS_",
];

pub(crate) fn is_same_name(one: &str, other: &str) -> bool {
  match cfg!(windows) {
    true => one.eq_ignore_ascii_case(other),
    false => one == other,
  }
}

/// Also of a name in a manifest.
pub(crate) fn can_be_name(name: &str) -> Result<(), Told> {
  let is_letter = |letter: char| letter.is_ascii_alphabetic() || letter == '_';
  if !name.starts_with(is_letter) || !name.chars().all(|letter| is_letter(letter) || letter.is_ascii_digit()) {
    return Err(told!("secret.no_name"));
  }
  if name.len() > LONGEST_NAME {
    return Err(told!("secret.long_name", count = LONGEST_NAME));
  }
  let upper = name.to_ascii_uppercase();
  if CHANGE_PROGRAMS.contains(&&*upper) || BEGIN_SO.iter().any(|beginning| upper.starts_with(beginning)) {
    return Err(told!("secret.changes_programs", name));
  }
  Ok(())
}

fn can_be_value(value: &str) -> Result<(), Told> {
  if value.trim().chars().count() < SHORTEST_SECRET {
    return Err(told!("secret.too_short", count = SHORTEST_SECRET));
  }
  if value.encode_utf16().count() > LONGEST_VALUE {
    return Err(told!("secret.too_long", count = LONGEST_VALUE));
  }
  match value.contains('\0') {
    true => Err(told!("secret.no_text")),
    false => Ok(()),
  }
}

fn in_one_line(purpose: &str) -> String {
  let words: Vec<_> = purpose.split_whitespace().collect();
  let words = words.join(" ");
  words.chars().take(LONGEST_PURPOSE).collect()
}

impl Edit {
  pub(super) fn add_secret(&mut self, new: NewSecret) -> Result<String, SettingsError> {
    let NewSecret {
      name,
      value,
      purpose,
      project,
    } = new;
    let name = name.trim().to_owned();
    can_be_name(&name).or_else(refused)?;
    can_be_value(value.reveal()).or_else(refused)?;
    if let Some(folder) = &project {
      self.project(folder)?;
    }
    let mut others = self.settings.secrets.iter();
    if others.any(|other| other.project == project && is_same_name(&other.name, &name)) {
      return refused(told!("secret.is_there", name));
    }
    let id = unique().map_err(SettingsError::Keys)?;
    let key = self.lock("secret", value.reveal())?;
    self.settings.secrets.push(KeptSecret {
      id: id.clone(),
      key,
      name,
      purpose: in_one_line(&purpose),
      project,
      used: None,
    });
    Ok(id)
  }

  pub(super) fn replace_secret(&mut self, id: &str, value: &Typed) -> Result<(), SettingsError> {
    let at = self.secret(id)?;
    can_be_value(value.reveal()).or_else(refused)?;
    self.settings.secrets[at].key = self.lock("secret", value.reveal())?;
    Ok(())
  }

  pub(super) fn remove_secret(&mut self, id: &str) -> Result<(), SettingsError> {
    let at = self.secret(id)?;
    self.settings.secrets.remove(at);
    Ok(())
  }

  fn secret(&self, id: &str) -> Result<usize, SettingsError> {
    let at = self.settings.secrets.iter().position(|secret| secret.id == id);
    at.map_or_else(|| refused(told!("secret.gone")), Ok)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn secrets_have_names_of_variables_that_change_no_program() {
    for name in [
      "GITHUB_TOKEN",
      "_a",
      "npm_config__authToken",
      "a1",
      "GIT_TOKEN",
      "PATH_KEY",
    ] {
      assert_eq!(can_be_name(name), Ok(()), "{name}");
    }
    for name in ["", "1A", "A-B", "A B", "A=B", "\u{dc}BER", "A\n", "A\0", " A", "${A}"] {
      assert_eq!(can_be_name(name).unwrap_err().key, "secret.no_name", "{name:?}");
    }
    for name in [
      "PATH",
      "Path",
      "comspec",
      "NODE_OPTIONS",
      "LD_PRELOAD",
      "DYLD_INSERT_LIBRARIES",
      "GIT_SSH_COMMAND",
      "GIT_CONFIG_COUNT",
      "PYTHONSTARTUP",
      "BASH_ENV",
      "SIMPLEHARNESS_DRIVEN",
    ] {
      assert_eq!(can_be_name(name).unwrap_err().key, "secret.changes_programs", "{name}");
    }
    assert_eq!(can_be_name(&"A".repeat(101)).unwrap_err().key, "secret.long_name");
  }

  #[test]
  fn secrets_have_values_that_can_be_hidden_and_handed_over() {
    assert_eq!(can_be_value("123456"), Ok(()));
    assert_eq!(can_be_value(&"a".repeat(32_000)), Ok(()));
    for (value, why) in [
      ("", "secret.too_short"),
      ("12345", "secret.too_short"),
      ("  12345\n", "secret.too_short"),
      ("123\0x456", "secret.no_text"),
      (&"a".repeat(32_001), "secret.too_long"),
    ] {
      let told = can_be_value(value).unwrap_err();
      assert_eq!(told.key, why);
      assert!(value.is_empty() || !told.sentence.contains(value));
    }
  }
}
