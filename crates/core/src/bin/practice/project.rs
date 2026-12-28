use std::path::Path;
use std::{fs, io};

use image::{ImageError, ImageFormat, Rgb, RgbImage};

pub const CODE: &str = "src/import/csv.rs";
pub const WRONG_LINE: &str = "    while input.read_line(&mut line)? > 0 && line.ends_with('\\n') {";
pub const RIGHT_LINE: &str = "    while input.read_line(&mut line)? > 0 {";
pub const TESTS: &str = "tests/csv_rows.rs";
pub const REVIEWER: &str = "reviewer";

/// If the folder is there already, it stays as it is: somebody has worked in it.
pub fn write(folder: &Path) -> io::Result<()> {
  if folder.exists() {
    return Ok(());
  }
  // Only a whole project gets the name, or half of one would be left alone the next time.
  let making = folder.with_extension("new");
  if making.exists() {
    fs::remove_dir_all(&making)?;
  }
  for (path, text) in FILES {
    let file = making.join(path);
    if let Some(folder) = file.parent() {
      fs::create_dir_all(folder)?;
    }
    fs::write(file, text)?;
  }
  let saved = picture().save_with_format(making.join("harbour.png"), ImageFormat::Png);
  saved.map_err(|error| match error {
    ImageError::IoError(error) => error,
    other => io::Error::other(other),
  })?;
  fs::rename(making, folder)
}

fn picture() -> RgbImage {
  let (width, height, horizon) = (640, 360, 210);
  RgbImage::from_fn(width, height, |x, y| {
    let hull = (190..222).contains(&y) && x > 100 + y && x + y < 670;
    let cabin = (340..430).contains(&x) && (160..190).contains(&y);
    let window = cabin && (168..178).contains(&y) && x % 16 < 9;
    let sun = (f64::from(x) - 150.0).hypot(f64::from(y) - 150.0) < 34.0;
    let part = |from: u32, to: u32, at: u32, of: u32| ((from * (of - at) + to * at) / of) as u8;
    match () {
      () if window => Rgb([250, 214, 130]),
      () if cabin => Rgb([236, 232, 222]),
      () if hull => Rgb([176, 58, 46]),
      () if sun && y < horizon => Rgb([255, 226, 160]),
      () if y < horizon => Rgb([
        part(70, 236, y, horizon),
        part(90, 160, y, horizon),
        part(140, 120, y, horizon),
      ]),
      () => {
        let below = y - horizon;
        let wave = if (x / 9 + y / 3) % 7 == 0 { 14 } else { 0 };
        let deep = height - horizon;
        Rgb([
          part(60, 16, below, deep) + wave,
          part(96, 40, below, deep) + wave,
          part(120, 70, below, deep) + wave,
        ])
      }
    }
  })
}

const FILES: [(&str, &str); 25] = [
  (".gitignore", "/target\n"),
  (
    ".simpleharness/commands/changelog.js",
    include_str!("scripts/changelog.js"),
  ),
  (
    ".simpleharness/commands/lib/heading.js",
    include_str!("scripts/lib/heading.js"),
  ),
  (".simpleharness/commands/standup.js", include_str!("scripts/standup.js")),
  (".simpleharness/commands/build.js", include_str!("scripts/build.js")),
  (".simpleharness/commands/endless.js", include_str!("scripts/endless.js")),
  (".simpleharness/commands/poster.js", include_str!("scripts/poster.js")),
  (".simpleharness/commands/publish.js", include_str!("scripts/publish.js")),
  (".claude/skills/release/SKILL.md", RELEASE),
  (".claude/skills/harbour-times/SKILL.md", HARBOUR_TIMES),
  (".claude/skills/status/SKILL.md", STATUS),
  (
    ".claude/skills/broken/SKILL.md",
    "---\nname: broken\ndescription: \"Its quotes stay open\n---\nNobody can pick this.\n",
  ),
  (".claude/agents/reviewer.md", REVIEWER_MD),
  (".claude/agents/broken.md", "Nobody can take this role.\n"),
  (
    ".claude/commands/deploy/site.md",
    "Build the site, then copy it to the server.\n\nThe server is $1.\n",
  ),
  ("AGENTS.md", AGENTS_MD),
  ("Cargo.toml", CARGO_TOML),
  ("README.md", README_MD),
  ("src/error.rs", ERROR_RS),
  ("src/import.rs", IMPORT_RS),
  (CODE, CSV_RS),
  ("src/lib.rs", LIB_RS),
  ("src/time.rs", TIME_RS),
  ("timetables/harbour.csv", "route,leaves\nA1,07:40\nA2,08:15\nA3,09:05"),
  ("timetables/island.csv", "route,leaves\nB1,10:30\nB2,11:45\n"),
];

const REVIEWER_MD: &str = "---
name: reviewer
description: Reads what somebody else has built, and says what is wrong with it
tools: Read, Grep, Glob, Bash(git diff:*)
model: opus
---

You review what somebody else has built. Change nothing, and say in which line something is wrong.
";

const RELEASE: &str = "---
name: release
description: Publishes a new version with its notes
---

# Release

The user wants this: $ARGUMENTS

1. Write the notes into `CHANGELOG.md`, as in ${CLAUDE_SKILL_DIR}/notes.md.
2. Ask before you push the tag.
";

const HARBOUR_TIMES: &str = "---
name: harbour-times
description: Compares our timetable with the pages of the harbour office, line by line, and says which departures are missing, which have moved, and which are only there on some days of the week
disable-model-invocation: true
---

Compare each line of `timetables/harbour.csv` with the page of the harbour office.
";

const STATUS: &str = "---
name: status
description: Says what is going on in the project
---

What git says: !`git status --short`

What was done last: !`git log -3 --oneline`

Say it in three sentences.
";

const AGENTS_MD: &str = "# ferry-times

Reads the timetables of the ferries.

- Run `cargo test` before you say that something works.
- Times are local to the harbour.
";

const README_MD: &str = "# ferry-times

Reads the timetables of the ferries from CSV files. The harbour office exports them from its spreadsheet.

![A ferry in the evening](harbour.png)

This project was made for practising. It can be changed and removed.
";

/// A workspace of its own: around it there can be another one.
const CARGO_TOML: &str = r#"[package]
name = "ferry-times"
version = "0.4.0"
edition = "2021"

[workspace]
"#;

const LIB_RS: &str = "//! The timetables of the ferries.

pub mod error;
pub mod import;
pub mod time;
";

const IMPORT_RS: &str = "//! Brings timetables in.

mod csv;

pub use csv::{read_rows, Row};
";

const TIME_RS: &str = r#"//! The time of a departure.

use crate::error::ImportError;

/// Hours and minutes of a day at the harbour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Time {
    pub hours: u8,
    pub minutes: u8,
}

/// Reads a time such as `07:40`.
pub fn parse_time(text: &str) -> Result<Time, ImportError> {
    let wrong = || ImportError::Time { value: text.into() };
    let (hours, minutes) = text.split_once(':').ok_or_else(wrong)?;
    let time = Time {
        hours: hours.parse().map_err(|_| wrong())?,
        minutes: minutes.parse().map_err(|_| wrong())?,
    };
    if time.hours < 24 && time.minutes < 60 {
        Ok(time)
    } else {
        Err(wrong())
    }
}
"#;

const ERROR_RS: &str = r#"//! What can be wrong with a file that is imported.

use std::fmt;
use std::io;

#[derive(Debug)]
pub enum ImportError {
    Read(io::Error),
    Header { found: String },
    Columns { line: String },
    Time { value: String },
}

impl From<io::Error> for ImportError {
    fn from(error: io::Error) -> Self {
        Self::Read(error)
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(error) => write!(f, "the file cannot be read: {error}"),
            Self::Header { found } => write!(f, "`{found}` is not the header of a timetable"),
            Self::Columns { line } => write!(f, "`{line}` has no departure in it"),
            Self::Time { value } => write!(f, "`{value}` is no time"),
        }
    }
}
"#;

const CSV_RS: &str = r#"//! Reads timetable files in CSV form.

use std::io::BufRead;

use crate::error::ImportError;
use crate::time::{parse_time, Time};

/// One departure from a timetable file.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub route: String,
    pub leaves: Time,
}

const HEADER: &str = "route,leaves";

/// Refuses a file whose first line isn't the header.
fn check_header(line: &str) -> Result<(), ImportError> {
    let found = line.trim_end();
    if found == HEADER {
        Ok(())
    } else {
        Err(ImportError::Header {
            found: found.to_string(),
        })
    }
}

/// Reads every row after the header line.
///
/// # Errors
///
/// Stops at the first row that can't be read, and says
/// which value was wrong.
pub fn read_rows(
    mut input: impl BufRead,
) -> Result<Vec<Row>, ImportError> {
    let mut rows = Vec::new();
    let mut line = String::new();
    input.read_line(&mut line)?;
    check_header(&line)?;
    line.clear();

    while input.read_line(&mut line)? > 0 && line.ends_with('\n') {
        rows.push(parse_row(line.trim_end())?);
        line.clear();
    }
    Ok(rows)
}

/// Reads one line, such as `A1,07:40`.
fn parse_row(line: &str) -> Result<Row, ImportError> {
    let Some((route, leaves)) = line.split_once(',') else {
        return Err(ImportError::Columns { line: line.into() });
    };
    Ok(Row {
        route: route.to_string(),
        leaves: parse_time(leaves)?,
    })
}
"#;

pub const CSV_ROWS: &str = r#"use ferry_times::import::read_rows;

#[test]
fn keeps_last_row_with_newline() {
    let csv = "route,leaves\nA1,07:40\n";
    let rows = read_rows(csv.as_bytes()).unwrap();
    assert_eq!(rows.len(), 1);
}

#[test]
fn keeps_last_row_without_newline() {
    let csv = "route,leaves\nA1,07:40";
    let rows = read_rows(csv.as_bytes()).unwrap();
    assert_eq!(rows.len(), 1);
}

#[test]
fn keeps_header_only_file_empty() {
    let csv = "route,leaves\n";
    let rows = read_rows(csv.as_bytes()).unwrap();
    assert!(rows.is_empty());
}
"#;
