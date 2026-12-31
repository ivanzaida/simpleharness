use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use simpleharness_ios::made_up::World;
use simpleharness_ios::stubs::Stub;

fn code(folder: &Path) -> String {
  let entries = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path());
  let read = entries.map(|path| match path.is_dir() {
    true => code(&path),
    false if path.ends_with("stubs.rs") => String::new(),
    false => fs::read_to_string(&path).unwrap(),
  });
  read.collect()
}

#[test]
fn stubs_are_the_ones_in_the_document() {
  let document = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/ios-stubs.md");
  let document = fs::read_to_string(document).unwrap();
  let written = document
    .lines()
    .filter_map(|line| line.strip_prefix("| `")?.split_once('`'));
  let written: Vec<&str> = written.map(|(id, _)| id).collect();
  let ids: BTreeSet<&str> = Stub::ALL.iter().map(|stub| stub.id()).collect();
  assert_eq!(ids.len(), Stub::ALL.len(), "two stubs have one id");
  assert_eq!(
    written.len(),
    written.iter().collect::<BTreeSet<_>>().len(),
    "a stub stands there twice"
  );
  assert_eq!(written.into_iter().collect::<BTreeSet<_>>(), ids);
}

#[test]
fn stubs_are_all_still_in_use() {
  let code = code(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
  let unused = Stub::ALL
    .iter()
    .filter(|stub| !code.contains(&format!("Stub::{stub:?}")));
  let unused: Vec<_> = unused.collect();
  assert!(
    unused.is_empty(),
    "remove them, and their lines in docs/ios-stubs.md: {unused:?}"
  );
}

#[test]
fn stubs_have_a_made_up_world_to_show() {
  let world = World::read();
  assert!(world.chat(&world.new.opens).is_some());
}
