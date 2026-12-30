use std::fs;
use std::path::{Path, PathBuf};

use super::Listed;
use crate::hands::Program;
use crate::hands::look::whose::real_path;
use crate::hands::mac::bundle;
use crate::tools::path::home;

/// Folders of apps in there hold more of them, such as those of Adobe.
const DEEPEST: usize = 2;

pub fn listed() -> Vec<Listed> {
  let mut places: Vec<PathBuf> = [
    "/Applications",
    "/System/Applications",
    "/System/Library/CoreServices/Applications",
  ]
  .map(PathBuf::from)
  .into();
  places.extend(home().map(|home| home.join("Applications")));
  let mut found = vec![bundle::finder()];
  for place in places {
    add_those_in(&place, DEEPEST, &mut found);
  }
  let listed = found.into_iter().filter_map(|app| {
    let name = bundle::shown_name(&app)?;
    Some(Listed {
      name,
      program: Some(Program::File(real_path(&app))),
      has_arguments: false,
    })
  });
  listed.collect()
}

fn add_those_in(folder: &Path, deep: usize, found: &mut Vec<PathBuf>) {
  let Ok(entries) = fs::read_dir(folder) else { return };
  for path in entries.flatten().map(|entry| entry.path()) {
    if bundle::is_one(&path) {
      found.push(path);
    } else if deep > 1 && path.is_dir() && !path.is_symlink() {
      add_those_in(&path, deep - 1, found);
    }
  }
}

pub fn description(file: &str) -> Option<String> {
  let path = Path::new(file);
  bundle::shown_name(app_of(path)?)
}

fn app_of(file: &Path) -> Option<&Path> {
  match bundle::is_one(file) {
    true => Some(file).filter(|file| file.is_dir()),
    false => bundle::around(file),
  }
}

pub fn own_name(program: &Program) -> Option<String> {
  let Program::File(file) = program else { return None };
  description(file)
}

/// The names that everybody knows, whatever the language of the person is.
pub fn other_names(program: &Program) -> Vec<String> {
  let Program::File(file) = program else {
    return Vec::new();
  };
  let Some(app) = app_of(Path::new(file)) else {
    return Vec::new();
  };
  let keys = [
    "CFBundleName",
    "CFBundleDisplayName",
    "CFBundleExecutable",
    "CFBundleIdentifier",
  ];
  let said = keys.iter().filter_map(|key| bundle::says(app, key));
  stem(file).into_iter().chain(said).collect()
}

/// Of the app, for the program in it can be called like those of a hundred others.
pub fn stem(file: &str) -> Option<String> {
  let path = Path::new(file);
  let stem = bundle::around(path).unwrap_or(path).file_stem()?.to_string_lossy();
  (!stem.is_empty()).then(|| stem.into_owned())
}

pub fn is_a_program(file: &Path) -> bool {
  bundle::is_one(file) && bundle::file_in(file).is_some_and(|program| program.is_file())
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn look_lists_the_apps_of_a_mac() {
    let listed = listed();
    let is_there = |name: &str| {
      let is_it =
        |app: &Listed| matches!(&app.program, Some(Program::File(file)) if stem(file).as_deref() == Some(name));
      listed.iter().any(is_it)
    };
    assert!(is_there("Finder") && is_there("Calculator") && is_there("Safari"));
    assert!(!is_there("Dock"));
  }

  #[test]
  fn look_reads_what_an_app_says_of_itself() {
    let finder = bundle::finder().to_string_lossy().into_owned();
    let inside = format!("{finder}/Contents/MacOS/Finder");
    assert_eq!(description(&finder), description(&inside));
    assert_eq!(stem(&inside).as_deref(), Some("Finder"));
    assert!(other_names(&Program::File(finder.clone())).contains(&"com.apple.finder".into()));
    assert_eq!(description("/not/there.app"), None);
    assert!(is_a_program(Path::new(&finder)) && !is_a_program(Path::new(&inside)));
  }
}
