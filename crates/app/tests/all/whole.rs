use std::fs;
use std::path::{Path, PathBuf};

mod browser;
mod computer;
mod ends;
mod hands;
mod settings;
mod window;
mod work;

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
  // The buttons for the last three are task 68, those for messages that wait are task 86, and the first is task 79. They
  // take them out of here.
  let not_yet = [
    "Usage",
    "TakeOut",
    "PutBack",
    "SendNow",
    "SayInstead",
    "GoBack",
    "BeginFrom",
  ];
  for (file, name, count, unused) in [
    ("messages.rs", "Ask", 39, &not_yet[..]),
    ("messages.rs", "News", 12, &[]),
    ("settings.rs", "Change", 21, &[]),
  ] {
    let mut all = variants(file, name);
    assert_eq!(all.len(), count, "{all:?}");
    all.retain(|variant| !is_used(&format!("{name}::{variant}")));
    assert_eq!(all, unused, "of `{name}`");
  }
}
