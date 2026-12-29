use std::fs;
use std::path::{Path, PathBuf};

mod back;
mod browser;
mod computer;
mod ends;
mod hands;
mod later;
#[cfg(windows)]
mod measures;
mod secrets;
mod settings;
mod slash;
mod stops;
mod suggesting;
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
      all.push_str(&fs::read_to_string(path).unwrap());
    }
  }
}

#[test]
fn whole_uses_everything_that_a_runner_does_and_says() {
  let mut window = String::new();
  sources(Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut window);
  let is_used = |name: &str| {
    let mut found = window.match_indices(name);
    found.any(|(at, _)| !window[at + name.len()..].starts_with(|next: char| next.is_ascii_alphanumeric()))
  };
  for (file, name, count) in [
    ("messages.rs", "Ask", 78),
    ("messages.rs", "News", 16),
    ("settings.rs", "Change", 29),
  ] {
    let mut all = variants(file, name);
    assert_eq!(all.len(), count, "{all:?}");
    // The page in which an agent waits for the person is task 101, which takes this line out.
    all.retain(|variant| variant != "PageWaits");
    // The runner remembers it by itself with each chat that begins.
    all.retain(|variant| variant != "ProjectInWorktree");
    all.retain(|variant| !is_used(&format!("{name}::{variant}")));
    // The settings that ask for these are task 110, which takes this line out.
    all.retain(|variant| !["Scripts", "NewScript", "TakeBackScript"].contains(&&**variant));
    assert!(all.is_empty(), "nobody uses {all:?} of `{name}`");
  }
}
