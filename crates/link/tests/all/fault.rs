use std::fs;
use std::panic::Location;
use std::thread::sleep;
use std::time::Duration;

use jiff::Timestamp;
use simpleharness_link::fault::{FILE, Program, Unseen, report};

fn without_its_time(line: &str) -> &str {
  let (time, rest) = line.split_once(' ').unwrap();
  let ago = Timestamp::now().duration_since(time.parse().unwrap());
  assert!(ago.as_secs().abs() < 60, "{line}");
  rest
}

#[test]
fn fault_report_says_when_which_program_broke_and_where() {
  let folder = tempfile::tempdir().unwrap();
  let here = Location::caller();
  report(folder.path(), Program::Window, Some(here)).unwrap();
  report(folder.path(), Program::Runner, None).unwrap();
  let text = fs::read_to_string(folder.path().join(FILE)).unwrap();
  let lines: Vec<_> = text.lines().collect();
  let [window, runner] = lines[..] else { panic!("{text}") };
  let (window, runner) = (without_its_time(window), without_its_time(runner));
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
fn fault_report_begins_anew_once_it_is_long() {
  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join(FILE);
  fs::write(&file, "an older line\n".repeat(5000)).unwrap();
  Unseen::find(folder.path()).unwrap().unwrap().mark_seen().unwrap();
  report(folder.path(), Program::Window, None).unwrap();
  assert_eq!(fs::read_to_string(&file).unwrap().lines().count(), 1);
  assert!(Unseen::find(folder.path()).unwrap().is_some());
}

#[test]
fn fault_is_unseen_until_somebody_has_seen_it_and_a_later_one_again() {
  let folder = tempfile::tempdir().unwrap();
  let find = || Unseen::find(folder.path()).unwrap();
  let breaks = || {
    // Two lines of the same moment are the same.
    sleep(Duration::from_millis(5));
    report(folder.path(), Program::Runner, None).unwrap();
  };
  assert!(find().is_none());
  breaks();
  assert!(find().is_some());
  find().unwrap().mark_seen().unwrap();
  assert!(find().is_none());

  fs::remove_file(folder.path().join(FILE)).unwrap();
  assert!(find().is_none());
  breaks();
  assert!(find().is_some(), "the same fault, in a file as long as the one before");

  breaks();
  let found = find().unwrap();
  breaks();
  found.mark_seen().unwrap();
  assert!(find().is_some(), "the last one came after it was looked for");
}
