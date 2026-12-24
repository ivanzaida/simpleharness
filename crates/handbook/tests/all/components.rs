use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use lurq::node::Element;
use simpleharness_handbook::show::component;

use crate::support::{handbook, listed, turn_to};

const NO_COMPONENTS: [&str; 10] = [
  "clock", "dialogs", "i18n", "keys", "presses", "screen", "signals", "theme", "window", "words",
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
    .flat_map(|file| components(&file, &source))
    .collect();
  let (missing, gone): (Vec<_>, Vec<_>) = (there.difference(&shown).collect(), shown.difference(&there).collect());
  assert!(
    missing.is_empty(),
    "these stand on no page of the handbook: {missing:?}"
  );
  assert!(gone.is_empty(), "the handbook shows what `ui` does not have: {gone:?}");
}

#[test]
#[should_panic(expected = "controls::main is shown in no state")]
fn handbook_shows_no_component_without_a_state() {
  let _ = Element::from(component("controls::main"));
}

fn source(file: &str) -> String {
  let folder = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/src"));
  fs::read_to_string(folder.join(format!("{file}.rs"))).unwrap()
}

fn files() -> Vec<String> {
  let files = modules(&source("lib"), "pub mod ");
  for name in NO_COMPONENTS {
    assert!(files.iter().any(|file| file == name), "there is no {name}.rs any more");
  }
  files
    .into_iter()
    .filter(|file| !NO_COMPONENTS.contains(&file.as_str()))
    .collect()
}

fn modules(source: &str, begins: &str) -> Vec<String> {
  source
    .lines()
    .filter_map(|line| line.strip_prefix(begins)?.strip_suffix(';'))
    .map(str::to_owned)
    .collect()
}

/// The files in the folder of a component's file, whoever else may use them.
fn folder(source: &str) -> Vec<String> {
  let named = source.lines().filter_map(|line| {
    let (seen_by, module) = line.strip_suffix(';')?.split_once("mod ")?;
    (seen_by.is_empty() || seen_by.starts_with("pub")).then(|| module.to_owned())
  });
  named.collect()
}

/// Each public function, and each public type that becomes an element, but for one that such a function gives: that is seen
/// with it.
fn components(file: &str, source: &dyn Fn(&str) -> String) -> Vec<String> {
  let drawn = drawn(file, source);
  let mut public = public(file, source);
  // One that can be used by two paths has the shorter one for its name.
  let shortest = public.clone();
  public.retain(|item| {
    let mut same = shortest
      .iter()
      .filter(|other| other.name == item.name && other.file == item.file);
    same.all(|other| item.path.len() <= other.path.len())
  });
  let given: BTreeSet<&str> = public.iter().filter_map(|item| item.gives.as_deref()).collect();
  public
    .iter()
    .filter(|item| item.is_function || (drawn.contains(&item.name) && !given.contains(&*item.name)))
    .map(|item| format!("{file}::{}", item.path))
    .collect()
}

#[derive(Clone)]
struct Item {
  file: String,
  name: String,
  /// As it is used from the file of the component, which can be another name.
  path: String,
  is_function: bool,
  gives: Option<String>,
}

/// What can be used of a file and of the folder that is named after it.
fn public(file: &str, source: &dyn Fn(&str) -> String) -> Vec<Item> {
  let text = source(file);
  let item = |name: &str, is_function, gives: Option<&str>| Item {
    file: file.to_owned(),
    name: name.to_owned(),
    path: name.to_owned(),
    is_function,
    gives: gives.map(str::to_owned),
  };
  let functions = text.split("\npub fn ").skip(1).map(|rest| {
    let signature = rest.split_once(" {\n").map_or(rest, |(signature, _)| signature);
    let gives = signature.rsplit_once("-> ").map(|(_, given)| word(given));
    item(word(signature), true, gives)
  });
  let types = text
    .lines()
    .filter_map(|line| line.strip_prefix("pub struct ").or(line.strip_prefix("pub enum ")))
    .map(|rest| item(word(rest), false, None));
  let mut all: Vec<Item> = functions.chain(types).collect();
  for module in modules(&text, "pub mod ") {
    let inside = public(&format!("{file}/{module}"), source);
    all.extend(inside.into_iter().map(|item| Item {
      path: format!("{module}::{}", item.path),
      ..item
    }));
  }
  let own = folder(&text);
  for (path, known_as) in used(&text) {
    let path = path.strip_prefix("self::").unwrap_or(&path);
    let Some((module, inside)) = path
      .split_once("::")
      .filter(|(module, _)| own.iter().any(|own| own == module))
    else {
      continue;
    };
    let found = public(&format!("{file}/{module}"), source);
    all.extend(found.into_iter().filter_map(|item| {
      let path = match inside.strip_suffix('*') {
        Some(begins) => item.path.strip_prefix(begins)?.to_owned(),
        None if item.path == inside => known_as.clone(),
        None => format!(
          "{known_as}{}",
          item.path.strip_prefix(inside).filter(|rest| rest.starts_with("::"))?
        ),
      };
      Some(Item { path, ..item })
    }));
  }
  all
}

/// Each path that is made public with `pub use`, and the name it then has.
fn used(source: &str) -> Vec<(String, String)> {
  let lines = format!("\n{source}");
  let trees = lines
    .split("\npub use ")
    .skip(1)
    .filter_map(|rest| rest.split_once(';'));
  let mut all = Vec::new();
  for (tree, _) in trees {
    let tree: String = tree.split_whitespace().collect::<Vec<_>>().join(" ");
    branches("", &tree, &mut all);
  }
  all
}

fn branches(before: &str, tree: &str, all: &mut Vec<(String, String)>) {
  let Some((path, inside)) = tree.split_once('{') else {
    let (path, known_as) = tree.split_once(" as ").unwrap_or((tree, tree));
    let last = known_as.rsplit("::").next().unwrap_or(known_as);
    all.push((format!("{before}{path}"), last.to_owned()));
    return;
  };
  let (before, inside) = (format!("{before}{path}"), inside.strip_suffix('}').unwrap_or(inside));
  let (mut deep, mut begins) = (0, 0);
  for (at, sign) in inside.char_indices().chain([(inside.len(), ',')]) {
    match sign {
      '{' => deep += 1,
      '}' => deep -= 1,
      ',' if deep == 0 => {
        let branch = inside[begins..at].trim();
        if !branch.is_empty() {
          branches(&before, branch, all);
        }
        begins = at + 1;
      }
      _ => {}
    }
  }
}

/// The types that become an element, in whichever file of the folder it is said.
fn drawn(file: &str, source: &dyn Fn(&str) -> String) -> BTreeSet<String> {
  let text = source(file);
  let own = text.lines().filter(|line| line.starts_with("impl")).filter_map(|line| {
    let from = line.split_once(" From<").filter(|_| line.contains(" for Element"));
    let (_, of) = from.or(line.split_once(" Component for "))?;
    Some(word(of).to_owned())
  });
  let mut all: BTreeSet<String> = own.collect();
  for module in folder(&text) {
    all.extend(drawn(&format!("{file}/{module}"), source));
  }
  all
}

fn word(text: &str) -> &str {
  let end = text.find(|sign: char| !sign.is_alphanumeric() && sign != '_');
  &text[..end.unwrap_or(text.len())]
}

#[test]
fn handbook_finds_what_is_a_component() {
  let rows = "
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
    components("rows", &|_| rows.to_owned()),
    ["rows::row", "rows::segments", "rows::Mark", "rows::Reply"]
  );
}

#[test]
fn handbook_finds_components_in_the_folder_of_a_file() {
  let change = "
pub struct Change {
}
impl From<Change> for Element {
pub struct Fold;
impl Component for Fold {
pub struct Line;
impl From<Line> for Element {
pub fn line(number: usize) -> Line {
}
";
  let found = |diff: &str| {
    let diff = diff.to_owned();
    components("diff", &move |file| match file {
      "diff" => diff.clone(),
      "diff/change" => change.to_owned(),
      other => panic!("nobody has asked for {other}"),
    })
  };
  assert_eq!(found("mod change;\npub use change::Change;\n"), ["diff::Change"]);
  assert_eq!(
    found("pub mod change;\n"),
    ["diff::change::line", "diff::change::Change", "diff::change::Fold"]
  );
  assert_eq!(
    found("pub mod change;\npub use change::{Change, line};\n"),
    ["diff::change::Fold", "diff::Change", "diff::line"]
  );
  assert_eq!(found("mod change;\n"), [""; 0]);
  for seen_by in ["crate", "super", "in crate::diff"] {
    let inside = format!("pub({seen_by}) mod change;\n");
    assert_eq!(found(&inside), [""; 0], "{inside}");
    assert_eq!(found(&format!("{inside}pub use change::Change;\n")), ["diff::Change"]);
  }
  assert_eq!(
    found("mod change;\npub use self::change::{\n  Fold as Folded,\n  Line, line,\n};\npub use crate::rows::Mark;\n"),
    ["diff::Folded", "diff::line"]
  );
  assert_eq!(found("mod change;\npub use change::Line;\n"), ["diff::Line"]);
  assert_eq!(
    found("mod change;\npub use change::*;\n"),
    ["diff::line", "diff::Change", "diff::Fold"]
  );
}
