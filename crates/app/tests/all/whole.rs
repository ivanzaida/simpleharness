use std::fs;
use std::path::{Path, PathBuf};

mod back;
mod beside;
mod browser;
mod computer;
mod ends;
mod hands;
mod later;
#[cfg(windows)]
mod measures;
mod pages;
mod secrets;
mod settings;
mod slash;
mod stops;
#[cfg(windows)]
mod storage;
mod suggesting;
/// For a Mac it is switched on here once its runner starts a shell.
#[cfg(windows)]
mod terminal;
mod usage;
mod waiting;
mod window;
mod woken;
mod work;
mod worktrees;

fn variants(file: &str, name: &str) -> Vec<String> {
  let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../link/src").join(file);
  let text = fs::read_to_string(file).unwrap();
  let begin = format!("pub enum {name} {{\n");
  let (_, own) = text.split_once(&begin).unwrap();
  let own = own.split("\n}").next().unwrap();
  let variants = own.lines().filter_map(|line| {
    let line = line.strip_prefix("  ")?;
    let end = line.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(line.len());
    line
      .starts_with(|c: char| c.is_ascii_uppercase())
      .then(|| line[..end].to_owned())
  });
  variants.collect()
}

fn sources(folder: PathBuf, all: &mut String) {
  for entry in fs::read_dir(folder).unwrap() {
    let path = entry.unwrap().path();
    if path.is_dir() {
      sources(path, all);
    } else {
      let text = fs::read_to_string(path).unwrap();
      // These files can mean another `Ask`, `News` or `Change` than the one of the runner.
      let others = [
        "use simpleharness_link::devices::",
        "event::{Event, News}",
        "enum News {",
        "enum Change {",
      ];
      if !others.iter().any(|other| text.contains(other)) {
        all.push_str(&text);
      }
    }
  }
}

#[test]
fn whole_uses_everything_that_a_runner_does_and_says() {
  let mut window = String::new();
  sources(Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut window);
  let is_used = |name: &str| {
    let mut found = window.match_indices(name);
    let goes_on = |c: char| c.is_ascii_alphanumeric();
    // `ScriptNews::Ended` is no use of `News::Ended`.
    found.any(|(at, _)| !window[..at].ends_with(goes_on) && !window[at + name.len()..].starts_with(goes_on))
  };
  for (file, name, count) in [
    ("messages.rs", "Ask", 118),
    ("messages.rs", "News", 25),
    ("settings.rs", "Change", 32),
  ] {
    let mut all = variants(file, name);
    assert_eq!(all.len(), count, "{all:?}");
    // The runner remembers it by itself with each chat that begins.
    all.retain(|variant| variant != "ProjectInWorktree");
    // Another computer wants it, by way of the program that keeps the connection to the relay.
    all.retain(|variant| variant != "UpdateTo");
    all.retain(|variant| !is_used(&format!("{name}::{variant}")));
    assert!(all.is_empty(), "nobody uses {all:?} of `{name}`");
  }
}
