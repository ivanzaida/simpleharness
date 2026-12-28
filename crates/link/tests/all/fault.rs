use std::fs;
use std::panic::Location;

use simpleharness_link::fault::{FILE, Program, report};

#[test]
fn fault_report_says_which_program_broke_and_where() {
  let folder = tempfile::tempdir().unwrap();
  let here = Location::caller();
  report(folder.path(), Program::Window, Some(here)).unwrap();
  report(folder.path(), Program::Runner, None).unwrap();
  let text = fs::read_to_string(folder.path().join(FILE)).unwrap();
  let lines: Vec<_> = text.lines().collect();
  let [window, runner] = lines[..] else { panic!("{text}") };
  let version = env!("CARGO_PKG_VERSION");
  assert!(window.starts_with(&format!("simpleharness {version}, ")), "{window}");
  let place = format!(": a fault in tests/all/fault.rs:{}", here.line());
  assert!(window.ends_with(&place), "{window}");
  assert!(
    runner.starts_with(&format!("simpleharness-runner {version}, ")),
    "{runner}"
  );
  assert!(runner.ends_with(": a fault in a place that is not known"), "{runner}");
}

#[test]
fn fault_report_stops_growing() {
  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join(FILE);
  fs::write(&file, vec![b'\n'; 64 * 1024]).unwrap();
  report(folder.path(), Program::Window, None).unwrap();
  assert_eq!(fs::metadata(&file).unwrap().len(), 64 * 1024);
}
