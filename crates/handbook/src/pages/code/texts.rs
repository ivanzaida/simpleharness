pub const CSV_BEFORE: &str = r#"//! Reads timetable files in CSV form.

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

pub const WRONG: &str = "    while input.read_line(&mut line)? > 0 && line.ends_with('\\n') {";
pub const RIGHT: &str = "    while input.read_line(&mut line)? > 0 {";

pub const FAILED: &str = "\u{1b}[1m\u{1b}[32m     Running\u{1b}[0m tests\\gtfs_import.rs

test reads_feed_with_bom ... \u{1b}[31mFAILED\u{1b}[0m

thread 'reads_feed_with_bom' panicked at tests\\gtfs_import.rs:31:5:
assertion `left == right` failed
  left: 0
 right: 128

test result: \u{1b}[31mFAILED\u{1b}[0m. 60 passed; 1 failed; finished in 2.14s
";

pub const RUNNING: [&str; 13] = [
  "\u{1b}[1m\u{1b}[32m   Compiling\u{1b}[0m ferry-times v0.4.0\n",
  "\u{1b}[1m\u{1b}[36m    Building\u{1b}[0m [====>                 ] 12/52\r",
  "\u{1b}[1m\u{1b}[36m    Building\u{1b}[0m [============>         ] 31/52\r",
  "\u{1b}[1m\u{1b}[36m    Building\u{1b}[0m [====================> ] 50/52\r",
  "\u{1b}[K\u{1b}[1m\u{1b}[32m    Finished\u{1b}[0m `test` profile in 3.42s\n",
  "\u{1b}[1m\u{1b}[32m     Running\u{1b}[0m tests\\csv_rows.rs\n\n",
  "running 4 tests\n",
  "test keeps_header_only_file_empty ... \u{1b}[32mok\u{1b}[0m\n",
  "test keeps_last_row_with_newline ... \u{1b}[32mok\u{1b}[0m\n",
  "test keeps_last_row_without_newline ... \u{1b}[32mok\u{1b}[0m\n",
  "test keeps_row_before_a_blank_line ... \u{1b}[33mignored\u{1b}[0m\n",
  "\n",
  "test result: \u{1b}[32mok\u{1b}[0m. 3 passed; 0 failed; 1 ignored; finished in 0.01s\n",
];

pub const SENT: &str = "{
  \"repo\": \"ferry-times\",
  \"title\": \"Import stops at a blank line\"
}";
