use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use simpleharness::ended::report;
use simpleharness_link::fault::FILE;

const PROGRAM: &str = r"D:\apps\simpleharness\simpleharness.exe";

fn record(archive: &Path, name: &str, lines: &str) -> PathBuf {
  let folder = archive.join(name);
  fs::create_dir_all(&folder).unwrap();
  let bytes: Vec<u8> = format!("\u{feff}{}", lines.replace('\n', "\r\n"))
    .encode_utf16()
    .flat_map(u16::to_le_bytes)
    .collect();
  fs::write(folder.join("Report.wer"), bytes).unwrap();
  folder
}

#[test]
fn ended_by_windows_is_reported_once_and_only_of_this_program() {
  let (data, archive) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
  let look = || report(data.path(), archive.path(), Path::new(PROGRAM)).unwrap();
  let told = || fs::read_to_string(data.path().join(FILE)).unwrap_or_default();
  let memory = format!("EventType=BEX64\nSig[6].Value=0000000000117751\nSig[7].Value=c0000409\nAppPath={PROGRAM}\n");
  record(archive.path(), "AppCrash_simpleharness.ex_before", &memory);
  look();
  assert_eq!(told(), "", "what is there at the first start may be old");

  // The clock of a file can stand for some milliseconds.
  sleep(Duration::from_millis(50));
  record(archive.path(), "AppCrash_simpleharness.ex_memory", &memory);
  let access = format!(
    "EventType=APPCRASH\nSig[6].Value=c0000005\nSig[7].Value=0000000000117751\nAppPath={}\n",
    PROGRAM.to_uppercase()
  );
  record(archive.path(), "AppCrash_simpleharness.ex_access", &access);
  let elsewhere = memory.replace("apps", "built");
  record(archive.path(), "AppCrash_simpleharness.ex_elsewhere", &elsewhere);
  record(archive.path(), "AppCrash_another.exe_memory", &memory);
  let strange = memory.replace("c0000409", "the words of Jane");
  record(archive.path(), "AppCrash_simpleharness.ex_strange", &strange);
  look();
  let text = told();
  for line in [
    "ended by Windows with 0xc0000409, see AppCrash_simpleharness.ex_memory",
    "ended by Windows with 0xc0000005, see AppCrash_simpleharness.ex_access",
    "ended by Windows with an unknown code, see AppCrash_simpleharness.ex_strange",
  ] {
    assert!(text.contains(line), "{line} in {text}");
  }
  let mut times = text.lines().map(|line| line.split_once("Z simpleharness ").unwrap().0);
  assert!(times.all(|time| time.starts_with("20")), "{text}");
  assert_eq!(text.lines().count(), 3, "{text}");
  assert!(!text.contains("Jane"), "{text}");
  sleep(Duration::from_millis(50));
  look();
  assert_eq!(told(), text);
}

#[test]
fn each_end_is_told_of_even_if_no_crash_can_be_kept() {
  let (data, archive) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
  let look = || report(data.path(), archive.path(), Path::new(PROGRAM)).unwrap();
  look();
  fs::create_dir(data.path().join("crash.json")).unwrap();
  sleep(Duration::from_millis(50));
  let record_of = |name| {
    let lines = format!("EventType=APPCRASH\nSig[6].Value=c0000005\nAppPath={PROGRAM}\n");
    record(archive.path(), name, &lines);
  };
  record_of("AppCrash_simpleharness.ex_one");
  record_of("AppCrash_simpleharness.ex_two");
  look();
  let text = fs::read_to_string(data.path().join(FILE)).unwrap();
  assert_eq!(text.lines().count(), 2, "{text}");
}
