#[cfg_attr(any(target_os = "macos", target_os = "ios"), path = "crash/mac.rs")]
#[cfg_attr(windows, path = "crash/windows.rs")]
mod system;

use std::env::consts;
use std::fmt::Write;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use jiff::Timestamp;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::fault::Program;

const FILE: &str = "crash.json";
const BEING_WRITTEN: &str = "crash.new.json";
const FATE: &str = "crash.fate.json";
const FATE_BEING_WRITTEN: &str = "crash.fate.new.json";
const LARGEST: u64 = 64 * 1024;
const MOST_PLACES: usize = 128;
const PLACES: &[(&str, usize)] = include!(concat!(env!("OUT_DIR"), "/places.rs"));
pub const UNKNOWN_CODE: &str = "an unknown code";
/// In milliseconds. A panic that ends the program leaves a record of Windows as well, which says less.
const OF_THE_SAME: u64 = 60_000;

/// The person is shown each of these, so nothing is sent that is not here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crash {
  pub number: String,
  pub program: String,
  pub version: String,
  pub arch: String,
  pub build: Option<String>,
  pub system: String,
  /// In milliseconds since 1970.
  pub when: u64,
  pub broke: Broke,
  /// The innermost first, counted from the beginning of our own program.
  pub way: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Broke {
  At(String),
  Somewhere,
  EndedWith(String),
}

/// Kept beside the crash, for that file may be one that cannot be removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Fate {
  number: String,
  program: String,
  when: u64,
  failures: u32,
  stands: Stands,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Stands {
  Waits,
  /// It waits again if this first try surely fails.
  Underway,
  /// Nothing takes this back.
  MayHaveArrived,
  Settled,
}

struct Standing {
  build: Option<String>,
  way: Vec<u32>,
}

/// Only the first one of a program: what breaks after it mostly does so because of it.
pub(crate) fn broke_here(folder: &Path, program: Program, place: Option<String>) -> io::Result<()> {
  static HAS_BROKEN: AtomicBool = AtomicBool::new(false);
  if HAS_BROKEN.swap(true, Ordering::Relaxed) && folder.join(FILE).exists() {
    return Ok(());
  }
  let Some(Standing { build, way }) = system::standing() else {
    return Ok(());
  };
  let broke = place.map_or(Broke::Somewhere, Broke::At).without_strange_places();
  keep(folder, &Crash::of(program, SystemTime::now(), broke, build, way)?)
}

pub fn was_ended(folder: &Path, program: Program, when: SystemTime, code: &str) -> io::Result<()> {
  let ended = Crash::of(program, when, Broke::EndedWith(code.to_owned()), None, Vec::new())?;
  let is_the_same =
    |program: &str, when: u64| program == ended.program && when.saturating_add(OF_THE_SAME) >= ended.when;
  let is_told_of = match find(folder)? {
    Some(kept) => kept.when >= ended.when || is_the_same(&kept.program, kept.when),
    None => false,
  };
  let settled = fate(folder)?.filter(|fate| fate.stands == Stands::Settled);
  if is_told_of || settled.is_some_and(|fate| is_the_same(&fate.program, fate.when)) {
    return Ok(());
  }
  keep(folder, &ended)
}

/// `None` as well for a file that no program of ours can have written, and for a crash that is settled.
pub fn find(folder: &Path) -> io::Result<Option<Crash>> {
  let kept = read::<Crash>(&folder.join(FILE))?.filter(Crash::is_ours);
  let kept = kept.map(|crash| Crash {
    broke: crash.broke.without_strange_places(),
    ..crash
  });
  let Some(crash) = kept else { return Ok(None) };
  let is_settled = fate_of(folder, &crash)?.stands == Stands::Settled;
  Ok((!is_settled).then_some(crash))
}

/// Not for one that somebody sends just now.
pub fn may_have_arrived(folder: &Path, crash: &Crash) -> io::Result<bool> {
  Ok(fate_of(folder, crash)?.stands != Stands::Waits)
}

/// Before it is sent, so that nobody sends it again by itself if the program ends meanwhile.
pub fn goes_out(folder: &Path, crash: &Crash) -> io::Result<()> {
  let before = fate_of(folder, crash)?;
  let stands = match before.stands {
    Stands::Waits => Stands::Underway,
    Stands::Underway | Stands::MayHaveArrived => Stands::MayHaveArrived,
    Stands::Settled => Stands::Settled,
  };
  let fate = Fate { stands, ..before };
  put(folder, FATE_BEING_WRITTEN, FATE, &fate)
}

/// Only if that is certain of this try. Gives back how often this has happened.
pub fn did_not_arrive(folder: &Path, crash: &Crash) -> io::Result<u32> {
  let before = fate_of(folder, crash)?;
  let failures = before.failures.saturating_add(1);
  let stands = match before.stands {
    Stands::Underway => Stands::Waits,
    stands => stands,
  };
  let fate = Fate {
    failures,
    stands,
    ..before
  };
  put(folder, FATE_BEING_WRITTEN, FATE, &fate)?;
  Ok(failures)
}

/// It is not found again even if its file cannot be removed. Another one that has come meanwhile stays.
pub fn settle(folder: &Path, crash: &Crash) -> io::Result<()> {
  let fate = Fate {
    stands: Stands::Settled,
    ..fate_of(folder, crash).unwrap_or_else(|_| Fate::of(crash))
  };
  let noted = put(folder, FATE_BEING_WRITTEN, FATE, &fate);
  let file = folder.join(FILE);
  let removed = match read::<Crash>(&file) {
    Ok(Some(kept)) if kept.number == crash.number => fs::remove_file(file),
    Ok(_) => Ok(()),
    Err(error) => Err(error),
  };
  noted.and(removed)
}

impl Fate {
  fn of(crash: &Crash) -> Self {
    Self {
      number: crash.number.clone(),
      program: crash.program.clone(),
      when: crash.when,
      failures: 0,
      stands: Stands::Waits,
    }
  }
}

fn fate(folder: &Path) -> io::Result<Option<Fate>> {
  read(&folder.join(FATE))
}

fn fate_of(folder: &Path, crash: &Crash) -> io::Result<Fate> {
  let known = fate(folder)?.filter(|fate| fate.number == crash.number);
  Ok(known.unwrap_or_else(|| Fate::of(crash)))
}

fn read<T: DeserializeOwned>(file: &Path) -> io::Result<Option<T>> {
  let file = match File::open(file) {
    Ok(file) => file,
    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
    Err(error) => return Err(error),
  };
  let mut bytes = Vec::new();
  file.take(LARGEST + 1).read_to_end(&mut bytes)?;
  let fits = bytes.len() as u64 <= LARGEST;
  Ok(fits.then(|| serde_json::from_slice(&bytes).ok()).flatten())
}

fn keep(folder: &Path, crash: &Crash) -> io::Result<()> {
  put(folder, BEING_WRITTEN, FILE, crash)
}

fn put(folder: &Path, being_written: &str, name: &str, what: &impl Serialize) -> io::Result<()> {
  let written = folder.join(being_written);
  fs::write(&written, serde_json::to_vec(what)?)?;
  fs::rename(written, folder.join(name))
}

fn is_hex(text: &str, longest: usize) -> bool {
  (1..=longest).contains(&text.len()) && text.bytes().all(|digit| digit.is_ascii_hexdigit())
}

fn is_number(text: &str, longest: usize) -> bool {
  (1..=longest).contains(&text.len()) && text.bytes().all(|digit| digit.is_ascii_digit())
}

fn is_version(text: &str) -> bool {
  let parts: Vec<_> = text.split('.').collect();
  parts.len() == 3 && parts.iter().all(|part| is_number(part, 5))
}

fn is_build(text: &str) -> bool {
  let parts: Vec<_> = text.split('-').collect();
  let [id @ .., age] = &parts[..] else { return false };
  let lengths = [8, 4, 4, 4, 12];
  id.len() == lengths.len()
    && id
      .iter()
      .zip(lengths)
      .all(|(part, length)| part.len() == length && is_hex(part, length))
    && is_hex(age, 8)
}

fn is_system(text: &str) -> bool {
  let version = text.strip_prefix("Windows ").and_then(|text| text.split_once(", "));
  text == "macOS" || version.is_some_and(|(major, build)| is_number(major, 2) && is_number(build, 6))
}

fn is_place(text: &str) -> bool {
  let Some((file, line)) = text.rsplit_once(':') else {
    return false;
  };
  let Ok(known) = PLACES.binary_search_by_key(&file, |(file, _)| file) else {
    return false;
  };
  is_number(line, 7)
    && line
      .parse()
      .is_ok_and(|line: usize| (1..=PLACES[known].1).contains(&line))
}

impl Broke {
  /// Such a name can be anybody's. One of a dependency or of another version is lost by that too, but the way leads there.
  fn without_strange_places(self) -> Self {
    match self {
      Self::At(place) if !is_place(&place) => Self::Somewhere,
      broke => broke,
    }
  }

  fn is_ours(&self) -> bool {
    match self {
      Self::At(_) | Self::Somewhere => true,
      Self::EndedWith(code) => code == UNKNOWN_CODE || code.strip_prefix("0x").is_some_and(|code| is_hex(code, 16)),
    }
  }
}

impl Crash {
  pub fn second(&self) -> u64 {
    self.when / 1000
  }

  fn is_ours(&self) -> bool {
    let programs = [Program::Window, Program::Runner];
    let when = i64::try_from(self.when).ok();
    self.number.len() == 32
      && is_hex(&self.number, 32)
      && programs.iter().any(|program| program.name() == self.program)
      && is_version(&self.version)
      && self.arch == consts::ARCH
      && self.build.as_deref().is_none_or(is_build)
      && is_system(&self.system)
      && when.is_some_and(|when| Timestamp::from_millisecond(when).is_ok())
      && self.broke.is_ours()
      && self.way.len() <= MOST_PLACES
  }

  fn of(program: Program, when: SystemTime, broke: Broke, build: Option<String>, way: Vec<u32>) -> io::Result<Self> {
    let mut number = [0; 16];
    getrandom::fill(&mut number).map_err(io::Error::other)?;
    let when = when.duration_since(UNIX_EPOCH).map_err(io::Error::other)?.as_millis();
    Ok(Self {
      number: number.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
      }),
      program: program.name().to_owned(),
      version: env!("CARGO_PKG_VERSION").to_owned(),
      arch: consts::ARCH.to_owned(),
      build,
      system: system::name(),
      when: u64::try_from(when).map_err(io::Error::other)?,
      broke,
      way,
    })
  }
}

#[cfg(test)]
mod tests {
  use std::time::Duration;

  use super::*;

  #[test]
  fn crash_that_was_ended_does_not_take_the_place_of_the_panic_before_it() {
    let folder = tempfile::tempdir().unwrap();
    let now = SystemTime::now();
    let of = |when, broke| Crash::of(Program::Window, when, broke, None, vec![1]).unwrap();
    let panic = of(now, Broke::At("app/src/start.rs:1".into()));
    keep(folder.path(), &panic).unwrap();
    was_ended(
      folder.path(),
      Program::Window,
      now + Duration::from_secs(5),
      "0xc0000409",
    )
    .unwrap();
    assert_eq!(find(folder.path()).unwrap(), Some(panic));

    was_ended(
      folder.path(),
      Program::Window,
      now + Duration::from_secs(600),
      "0xc00000fd",
    )
    .unwrap();
    let ended = find(folder.path()).unwrap().unwrap();
    assert_eq!(ended.broke, Broke::EndedWith("0xc00000fd".into()));
  }

  fn of_now(broke: Broke) -> Crash {
    let build = Some("63899386-2a1c-1dcb-4c4c-44205044422e-1".into());
    Crash::of(Program::Window, SystemTime::now(), broke, build, vec![1]).unwrap()
  }

  #[test]
  fn crash_is_settled_only_by_its_own_number() {
    let folder = tempfile::tempdir().unwrap();
    let (kept, another) = (of_now(Broke::Somewhere), of_now(Broke::Somewhere));
    keep(folder.path(), &kept).unwrap();
    settle(folder.path(), &another).unwrap();
    assert_eq!(find(folder.path()).unwrap().as_ref(), Some(&kept));
    settle(folder.path(), &kept).unwrap();
    assert!(!folder.path().join(FILE).exists());
    settle(folder.path(), &kept).unwrap();
  }

  #[test]
  fn settled_crash_is_not_found_again_even_if_its_file_stays() {
    let folder = tempfile::tempdir().unwrap();
    let kept = of_now(Broke::Somewhere);
    settle(folder.path(), &kept).unwrap();
    keep(folder.path(), &kept).unwrap();
    assert_eq!(find(folder.path()).unwrap(), None);
  }

  #[test]
  fn record_of_windows_about_a_settled_panic_is_no_second_crash() {
    let folder = tempfile::tempdir().unwrap();
    let kept = of_now(Broke::Somewhere);
    settle(folder.path(), &kept).unwrap();
    let ended = |after| {
      let when = UNIX_EPOCH + Duration::from_millis(kept.when) + Duration::from_secs(after);
      was_ended(folder.path(), Program::Window, when, "0xc0000409").unwrap();
      find(folder.path()).unwrap()
    };
    assert_eq!(ended(5), None);
    assert!(ended(600).is_some());
  }

  #[test]
  fn end_of_the_window_is_told_of_also_just_after_a_crash_of_the_runner() {
    for is_settled in [true, false] {
      let folder = tempfile::tempdir().unwrap();
      let of_runner = Crash {
        program: Program::Runner.name().into(),
        ..of_now(Broke::Somewhere)
      };
      keep(folder.path(), &of_runner).unwrap();
      if is_settled {
        settle(folder.path(), &of_runner).unwrap();
      }
      let when = UNIX_EPOCH + Duration::from_millis(of_runner.when) + Duration::from_secs(5);
      was_ended(folder.path(), Program::Window, when, "0xc0000409").unwrap();
      let found = find(folder.path()).unwrap().unwrap();
      assert_eq!(found.program, Program::Window.name());
    }
  }

  #[test]
  fn failures_are_counted_for_each_crash() {
    let folder = tempfile::tempdir().unwrap();
    let (one, other) = (of_now(Broke::Somewhere), of_now(Broke::Somewhere));
    for failures in 1..=2 {
      goes_out(folder.path(), &one).unwrap();
      assert!(may_have_arrived(folder.path(), &one).unwrap());
      assert_eq!(did_not_arrive(folder.path(), &one).unwrap(), failures);
      assert!(!may_have_arrived(folder.path(), &one).unwrap());
    }
    assert_eq!(did_not_arrive(folder.path(), &other).unwrap(), 1);
  }

  #[test]
  fn crash_that_may_have_arrived_once_stays_so_whatever_comes_later() {
    let folder = tempfile::tempdir().unwrap();
    let crash = of_now(Broke::Somewhere);
    goes_out(folder.path(), &crash).unwrap();
    did_not_arrive(folder.path(), &crash).unwrap();
    // Nobody hears what became of this one.
    goes_out(folder.path(), &crash).unwrap();
    for _ in 0..3 {
      goes_out(folder.path(), &crash).unwrap();
      did_not_arrive(folder.path(), &crash).unwrap();
      assert!(may_have_arrived(folder.path(), &crash).unwrap());
    }
  }

  #[test]
  fn crash_whose_fate_cannot_be_read_is_not_taken_for_one_that_waits() {
    let folder = tempfile::tempdir().unwrap();
    let crash = of_now(Broke::Somewhere);
    keep(folder.path(), &crash).unwrap();
    fs::create_dir(folder.path().join(FATE)).unwrap();
    assert!(find(folder.path()).is_err());
    assert!(may_have_arrived(folder.path(), &crash).is_err());
    assert!(goes_out(folder.path(), &crash).is_err());
  }

  #[test]
  fn place_that_is_not_in_our_code_is_not_named() {
    let folder = tempfile::tempdir().unwrap();
    for place in [
      r"C:\Users\kim\a.rs:1",
      "Jane/Payroll/bonus.rs:7",
      "core/src/bonus.rs:7",
      "core/src/work.rs",
      "core/src/work.rs:0",
      "core/src/work.rs:5551234",
      "core/src/work.rs:12 of Kim",
      "core/src/../work.rs:12",
    ] {
      let crash = of_now(Broke::At(place.into()));
      keep(folder.path(), &crash).unwrap();
      let found = find(folder.path()).unwrap().unwrap();
      assert_eq!(found.broke, Broke::Somewhere, "{place}");
    }
  }

  #[test]
  fn crash_that_we_write_is_found() {
    let folder = tempfile::tempdir().unwrap();
    for broke in [
      Broke::Somewhere,
      Broke::At("core/src/work.rs:12".into()),
      Broke::At("src/work/crashes.rs:1".into()),
      Broke::EndedWith("0xc0000409".into()),
      Broke::EndedWith(UNKNOWN_CODE.into()),
    ] {
      let crash = of_now(broke);
      keep(folder.path(), &crash).unwrap();
      assert_eq!(find(folder.path()).unwrap(), Some(crash));
    }
  }

  #[test]
  fn crash_with_a_value_that_we_do_not_write_is_none() {
    type Spoils = fn(&mut Crash);
    let folder = tempfile::tempdir().unwrap();
    let spoils: [(&str, Spoils); 11] = [
      ("number", |crash| crash.number = "kim".into()),
      ("program", |crash| crash.program = "notepad".into()),
      ("version", |crash| crash.version = "1.0.0 of Kim".into()),
      ("arch", |crash| crash.arch = "Kim".into()),
      ("build", |crash| crash.build = Some("Kim".into())),
      ("build without an age", |crash| {
        crash.build = Some("63899386-2a1c-1dcb-4c4c-44205044422e".into());
      }),
      ("system", |crash| crash.system = "Windows 11, 26300, PC of Kim".into()),
      ("when", |crash| crash.when = u64::MAX),
      ("code", |crash| crash.broke = Broke::EndedWith("Kim".into())),
      ("empty code", |crash| crash.broke = Broke::EndedWith("0x".into())),
      ("way", |crash| crash.way = vec![1; MOST_PLACES + 1]),
    ];
    for (what, spoils) in spoils {
      let mut crash = of_now(Broke::Somewhere);
      spoils(&mut crash);
      keep(folder.path(), &crash).unwrap();
      assert_eq!(find(folder.path()).unwrap(), None, "{what}");
    }
  }

  #[test]
  fn crash_file_that_is_too_large_is_none() {
    let folder = tempfile::tempdir().unwrap();
    let mut written = serde_json::to_vec(&of_now(Broke::Somewhere)).unwrap();
    written.resize(LARGEST as usize, b' ');
    fs::write(folder.path().join(FILE), &written).unwrap();
    assert!(find(folder.path()).unwrap().is_some());
    written.push(b' ');
    fs::write(folder.path().join(FILE), &written).unwrap();
    assert_eq!(find(folder.path()).unwrap(), None);
  }

  #[test]
  fn crash_file_that_is_no_crash_is_none() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join(FILE), "{").unwrap();
    assert_eq!(find(folder.path()).unwrap(), None);
  }
}
