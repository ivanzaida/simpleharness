use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use crate::support::{handbook, listed, turn_to};

const NO_COMPONENTS: [&str; 8] = [
  "clock", "dialogs", "keys", "screen", "signals", "theme", "window", "words",
];

#[test]
fn handbook_shows_every_component() {
  let mut shown = BTreeSet::new();
  let mut screen = handbook((1200, 900));
  for page in listed() {
    turn_to(&mut screen, page.name);
    for name in screen.ids("").into_iter().filter(|id| id.contains("::")) {
      assert!(shown.insert(name.clone()), "{name} is shown twice");
    }
  }
  let there: BTreeSet<String> = files()
    .into_iter()
    .flat_map(|file| components(&file, &source(&file)))
    .collect();
  let (missing, gone): (Vec<_>, Vec<_>) = (there.difference(&shown).collect(), shown.difference(&there).collect());
  assert!(
    missing.is_empty(),
    "these stand on no page of the handbook: {missing:?}"
  );
  assert!(gone.is_empty(), "the handbook shows what `ui` does not have: {gone:?}");
}

fn source(file: &str) -> String {
  let folder = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/src"));
  fs::read_to_string(folder.join(format!("{file}.rs"))).unwrap()
}

fn files() -> Vec<String> {
  let lib = source("lib");
  let files: Vec<String> = lib
    .lines()
    .filter_map(|line| line.strip_prefix("pub mod ")?.strip_suffix(';'))
    .map(str::to_owned)
    .collect();
  for name in NO_COMPONENTS {
    assert!(files.iter().any(|file| file == name), "there is no {name}.rs any more");
  }
  files
    .into_iter()
    .filter(|file| !NO_COMPONENTS.contains(&file.as_str()))
    .collect()
}

/// Each public function, and each public type that becomes an element, but for one that such a function gives: that is seen
/// with it.
fn components(file: &str, source: &str) -> Vec<String> {
  let functions: Vec<&str> = source
    .split("\npub fn ")
    .skip(1)
    .map(|rest| rest.split_once(" {\n").map_or(rest, |(signature, _)| signature))
    .collect();
  let gives = |name: &str| {
    let given = functions.iter().filter_map(|signature| signature.rsplit_once("-> "));
    given.into_iter().any(|(_, given)| word(given) == name)
  };
  let types = source
    .lines()
    .filter_map(|line| line.strip_prefix("pub struct ").or(line.strip_prefix("pub enum ")))
    .map(word)
    .filter(|name| is_drawn(name, source) && !gives(name));
  let functions = functions.iter().map(|signature| word(signature));
  functions.chain(types).map(|name| format!("{file}::{name}")).collect()
}

fn is_drawn(name: &str, source: &str) -> bool {
  source.lines().filter(|line| line.starts_with("impl")).any(|line| {
    let from = line.split_once(" From<").filter(|_| line.contains(" for Element"));
    let component = line.split_once(" Component for ");
    from.or(component).is_some_and(|(_, of)| word(of) == name)
  })
}

fn word(text: &str) -> &str {
  let end = text.find(|sign: char| !sign.is_alphanumeric() && sign != '_');
  &text[..end.unwrap_or(text.len())]
}

#[test]
fn handbook_finds_what_is_a_component() {
  let source = "
pub const WIDE: f32 = 320.0;
pub struct Handle;
pub struct Entry {
}
impl From<Entry> for Element {
pub enum Mark {
}
impl From<Mark> for Element {
pub struct Reply<T> {
impl<T> Component for Reply<T> {
struct Hidden;
impl Component for Hidden {
pub fn row(name: &str) -> Entry {
}
pub fn segments<T: Clone>(
  value: T,
) -> Element {
}
pub(crate) fn part() -> Element {
fn own() -> Element {
";
  assert_eq!(
    components("rows", source),
    ["rows::row", "rows::segments", "rows::Mark", "rows::Reply"]
  );
}
