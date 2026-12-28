//! The log may be shown to somebody else, so only what is known to be harmless goes into it: the fixed words of our own
//! events, numbers, an error up to the first thing that could be a name or somebody's words, and what the person calls
//! the server or the API that was not reached.

use std::fmt::{Debug, Write as _};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::panic;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use jiff::Timestamp;
use simpleharness_link::fault;
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

const FILE: &str = "runner.log";
const OLDER: &str = "runner.old.log";
const MOST: u64 = 1024 * 1024;
const LONGEST_ERROR: usize = 300;
/// These are written as they are, so only fields whose texts are fixed words of ours may be here.
const OURS: [&str; 6] = ["ask", "kind", "place", "status", "stays_for", "version"];

pub fn keep_in(folder: &Path) {
  match Log::open(folder, MOST) {
    // It fails if the program has another one, which is as good.
    Ok(log) => _ = tracing::subscriber::set_global_default(log),
    Err(error) => eprintln!("There is no log of the runner: {error}"),
  }
  let folder = folder.to_owned();
  panic::set_hook(Box::new(move |panic| {
    // Without what it says, for that can quote anything.
    let place = panic.location().map(fault::place).unwrap_or_default();
    tracing::error!(place, "a fault");
    if let Err(error) = fault::report(&folder, fault::Program::Runner, panic.location()) {
      tracing::error!(%error, "a fault cannot be reported");
    }
  }));
}

struct Log {
  folder: PathBuf,
  most: u64,
  /// `None` after it could not be begun anew.
  file: Mutex<Option<Writing>>,
}

struct Writing {
  file: File,
  size: u64,
}

impl Log {
  fn open(folder: &Path, most: u64) -> io::Result<Self> {
    let file = OpenOptions::new().append(true).create(true).open(folder.join(FILE))?;
    let size = file.metadata()?.len();
    Ok(Self {
      folder: folder.into(),
      most,
      file: Mutex::new(Some(Writing { file, size })),
    })
  }

  fn write(&self, line: &str) {
    let mut place = self.file.lock().unwrap_or_else(PoisonError::into_inner);
    let length = line.len() as u64;
    if place
      .as_ref()
      .is_none_or(|now| now.size > 0 && now.size + length > self.most)
    {
      // Windows moves no file that is open.
      drop(place.take());
      *place = self.begin().ok();
    }
    if let Some(now) = &mut *place
      && now.file.write_all(line.as_bytes()).is_ok()
    {
      now.size += length;
    }
  }

  fn begin(&self) -> io::Result<Writing> {
    let file = self.folder.join(FILE);
    // If somebody has it open and it cannot be moved, what is in it goes.
    let _ = fs::rename(&file, self.folder.join(OLDER));
    let file = File::create(file)?;
    Ok(Writing { file, size: 0 })
  }
}

impl Subscriber for Log {
  fn enabled(&self, metadata: &Metadata<'_>) -> bool {
    // Libraries log what they send and get.
    let ours = metadata.target().starts_with("simpleharness");
    ours && metadata.is_event() && *metadata.level() <= Level::INFO
  }

  fn max_level_hint(&self) -> Option<LevelFilter> {
    Some(LevelFilter::INFO)
  }

  fn event(&self, event: &Event<'_>) {
    let metadata = event.metadata();
    let mut line = Line::default();
    event.record(&mut line);
    let Line { message, fields } = line;
    let (level, target) = (metadata.level(), metadata.target());
    self.write(&format!(
      "{:.3} {level} {target}: {message}{fields}\n",
      Timestamp::now()
    ));
  }

  fn new_span(&self, _: &Attributes<'_>) -> Id {
    Id::from_u64(1)
  }

  fn record(&self, _: &Id, _: &Record<'_>) {}

  fn record_follows_from(&self, _: &Id, _: &Id) {}

  fn enter(&self, _: &Id) {}

  fn exit(&self, _: &Id) {}
}

#[derive(Default)]
struct Line {
  message: String,
  fields: String,
}

impl Line {
  fn put(&mut self, field: &Field, value: &str) {
    let _ = write!(self.fields, " {}={value}", field.name());
  }

  fn text(&mut self, field: &Field, value: &dyn Debug) {
    match field.name() {
      // Always the first one. Another field of this name is what somebody else said.
      "message" if field.index() == 0 => self.message = harmless(&format!("{value:?}")),
      "error" | "who" => self.put(field, &harmless(&format!("{value:?}"))),
      name if OURS.contains(&name) => self.put(field, &format!("{value:?}")),
      _ => {}
    }
  }
}

impl Visit for Line {
  fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
    self.text(field, value);
  }

  fn record_str(&mut self, field: &Field, value: &str) {
    self.text(field, &format_args!("{value}"));
  }

  fn record_i64(&mut self, field: &Field, value: i64) {
    self.put(field, &value.to_string());
  }

  fn record_u64(&mut self, field: &Field, value: u64) {
    self.put(field, &value.to_string());
  }

  fn record_f64(&mut self, field: &Field, value: f64) {
    self.put(field, &value.to_string());
  }

  fn record_bool(&mut self, field: &Field, value: bool) {
    self.put(field, &value.to_string());
  }
}

/// Behind a path it goes on after the next colon, for no file has one in its name.
fn harmless(text: &str) -> String {
  let mut kept = String::new();
  let mut rest = text;
  while let Some(at) = doubtful(rest) {
    kept.push_str(&rest[..at]);
    kept.push('\u{2026}');
    rest = &rest[at..];
    let is_path = rest.starts_with(|letter: char| letter.is_ascii_alphabetic()) && rest[1..].starts_with(":\\");
    let behind = rest.get(2..).filter(|_| is_path).and_then(|path| path.split_once(": "));
    match behind {
      Some((_, behind)) => {
        kept.push_str(": ");
        rest = behind;
      }
      None => {
        rest = system_error(rest).unwrap_or_default();
        break;
      }
    }
  }
  kept.push_str(rest);
  let kept: String = kept
    .chars()
    .map(|letter| if letter.is_control() { ' ' } else { letter })
    .collect();
  kept[..kept.floor_char_boundary(LONGEST_ERROR)].into()
}

fn doubtful(text: &str) -> Option<usize> {
  let words = text.split_inclusive(char::is_whitespace);
  let mut begins = 0;
  for word in words {
    let quotes = |letter| matches!(letter, '"' | '`' | '\u{ab}' | '\u{2018}' | '\u{201c}' | '\u{201e}');
    // Within a word it is an apostrophe.
    let is_quoted = word.trim_start_matches(['(', '[', '{']).starts_with('\'');
    if is_quoted || word.contains(|letter| quotes(letter) || matches!(letter, '\\' | '/' | '@' | '=')) {
      return Some(begins);
    }
    begins += word.len();
  }
  None
}

fn system_error(text: &str) -> Option<&str> {
  const MARK: &str = " (os error ";
  let begins = text.rfind(MARK)?;
  let number = &text[begins + MARK.len()..];
  let ends = number.find(')')?;
  let is_number = number[..ends].bytes().all(|byte| byte.is_ascii_digit());
  is_number.then(|| &text[begins..begins + MARK.len() + ends + 1])
}

#[cfg(test)]
mod tests {
  use std::env;
  use std::process::Command;

  use tracing::subscriber::with_default;

  use super::*;
  use crate::reach;

  #[test]
  fn runner_log_keeps_of_an_error_only_what_is_harmless() {
    for (error, kept) in [
      ("Access is denied. (os error 5)", "Access is denied. (os error 5)"),
      (
        "the database cannot be used: disk I/O error",
        "the database cannot be used: disk \u{2026}",
      ),
      (
        r"the database C:\Users\Jane Doe\a b.db cannot be opened: unable to open database file: Error code 14",
        "the database \u{2026}: unable to open database file: Error code 14",
      ),
      (
        r"C:\Users\Jane\x.txt: C:\Users\Jane\y.txt: no",
        "\u{2026}: \u{2026}: no",
      ),
      (r"\\?\C:\Users\Jane: gone (os error 2)", "\u{2026} (os error 2)"),
      (
        r#"invalid type: string "sk-123", expected u32"#,
        "invalid type: string \u{2026}",
      ),
      ("unknown variant `my secret` (os error x)", "unknown variant \u{2026}"),
      ("sent to ('sk-1 2 3')", "sent to \u{2026}"),
      ("it doesn't work", "it doesn't work"),
      ("asked https://jane.example/a?b: no", "asked \u{2026}"),
      ("jane@example.com is at the limit", "\u{2026}"),
      ("password=1234 is wrong", "\u{2026}"),
      ("one\ntwo", "one two"),
    ] {
      assert_eq!(harmless(error), kept);
    }
    assert_eq!(harmless(&"\u{e4}".repeat(1000)).len(), LONGEST_ERROR);
  }

  #[test]
  fn runner_log_has_nothing_of_what_others_said() {
    let folder = tempfile::tempdir().unwrap();
    let log = Log::open(folder.path(), MOST).unwrap();
    with_default(log, || {
      let message = "the words of Jane";
      tracing::warn!(message, said = "the words of Jane", why = %"Jane", chat = 7, "something failed");
      tracing::error!(error = "it broke \"Jane\"", status = %404, "another thing");
      tracing::debug!("not worth a line");
      tracing::info!(target: "rmcp::service", "of a library");
      tracing::info_span!("a span").in_scope(|| tracing::info!(done = true, share = 0.5, "in it"));
    });
    let text = fs::read_to_string(folder.path().join(FILE)).unwrap();
    let lines: Vec<_> = text.lines().map(|line| line.split_once(' ').unwrap().1).collect();
    let target = "simpleharness_core::work::log::tests";
    assert_eq!(
      lines,
      [
        format!("WARN {target}: something failed chat=7"),
        format!("ERROR {target}: another thing error=it broke \u{2026} status=404"),
        format!("INFO {target}: in it done=true share=0.5"),
      ]
    );
  }

  #[test]
  fn runner_log_names_who_was_not_reached_without_an_address() {
    let folder = tempfile::tempdir().unwrap();
    let log = Log::open(folder.path(), MOST).unwrap();
    with_default(log, || {
      let error = io::Error::from(io::ErrorKind::ConnectionRefused);
      for who in [
        "Ollama in the studio",
        "Mine https://api.example/a-key",
        "api.example?key=a-key",
      ] {
        reach::why(who, &error);
      }
    });
    let text = fs::read_to_string(folder.path().join(FILE)).unwrap();
    let named = text.lines().map(|line| {
      let (_, named) = line.split_once("a server or an API was not reached ").unwrap();
      named.split_once(" error=").unwrap().0
    });
    let named: Vec<_> = named.collect();
    assert_eq!(named, ["who=Ollama in the studio", "who=Mine \u{2026}", "who=\u{2026}"]);
  }

  #[test]
  fn runner_log_is_limited() {
    let folder = tempfile::tempdir().unwrap();
    let write = |from, to| {
      let log = Log::open(folder.path(), 1000).unwrap();
      with_default(log, || (from..to).for_each(|number| tracing::info!(number, "a line")));
    };
    write(0, 55);
    write(55, 100);
    let read = |name| fs::read_to_string(folder.path().join(name)).unwrap();
    let both = [read(OLDER), read(FILE)];
    assert!(
      both.iter().all(|text| !text.is_empty() && text.len() <= 1000),
      "{both:?}"
    );
    let numbers = both.iter().flat_map(|text| text.lines());
    let numbers: Vec<u32> = numbers
      .map(|line| line.rsplit_once('=').unwrap().1.parse().unwrap())
      .collect();
    let first = 100 - numbers.len() as u32;
    assert_eq!(numbers, (first..100).collect::<Vec<_>>());
  }

  const FOLDER: &str = "WHERE_THE_RUNNER_BREAKS";

  #[test]
  #[ignore = "started by another test"]
  fn runner_log_helper_that_breaks() {
    let Some(folder) = env::var_os(FOLDER) else { return };
    keep_in(Path::new(&folder));
    panic!("the words of Jane");
  }

  #[test]
  fn runner_log_has_a_report_beside_it_after_a_fault() {
    let folder = tempfile::tempdir().unwrap();
    let broke = Command::new(env::current_exe().unwrap())
      .args([
        "--exact",
        "work::log::tests::runner_log_helper_that_breaks",
        "--ignored",
      ])
      .env(FOLDER, folder.path())
      .output()
      .unwrap();
    assert!(!broke.status.success());
    let report = fs::read_to_string(folder.path().join(fault::FILE)).unwrap();
    assert!(report.starts_with("simpleharness-runner "), "{report}");
    assert!(report.contains("src/work/log.rs:"), "{report}");
    assert_eq!(report.lines().count(), 1, "{report}");
    let log = fs::read_to_string(folder.path().join(FILE)).unwrap();
    assert!(log.contains("a fault place="), "{log}");
    assert!(!log.contains("Jane"), "{log}");
    assert!(!report.contains("Jane"), "{report}");
  }
}
