use std::sync::Arc;

use simpleharness_link::approval::{FileChange, Part};
use simpleharness_link::changes::{How, Lines};
use simpleharness_ui::pane::{File, NotApplied, OnDisk};

pub struct Edited {
  pub path: String,
  pub from: Option<&'static str>,
  by: &'static str,
  before: Option<String>,
  after: Option<String>,
}

impl Edited {
  pub fn row(&self, is_applied: bool) -> File {
    File {
      path: self.path.as_str().into(),
      from: self.from.map(Arc::from),
      how: match (&self.before, &self.after) {
        (None, _) => How::New,
        (_, None) => How::Deleted,
        _ => How::Changed,
      },
      lines: Some(self.lines()),
      applied_by: is_applied.then(|| self.by.into()),
      instead_of_folder: None,
    }
  }

  pub fn text(&self) -> &str {
    self.after.as_deref().unwrap_or_default()
  }

  /// What is only in one of the two texts has changed, for no line is moved in these.
  fn lines(&self) -> Lines {
    let lines = |of: &Option<String>| -> Vec<String> {
      let text = of.as_deref().unwrap_or_default();
      text.lines().map(str::to_owned).collect()
    };
    let (before, after) = (lines(&self.before), lines(&self.after));
    let only = |of: &[String], other: &[String]| of.iter().filter(|line| !other.contains(line)).count() as u64;
    Lines {
      added: only(&after, &before),
      removed: only(&before, &after),
    }
  }

  pub fn change(&self) -> FileChange {
    FileChange {
      path: self.path.clone(),
      before: self.before.clone().map(Part::Whole),
      after: self.after.clone().map(Part::Whole),
    }
  }
}

pub fn all_lines(files: &[File]) -> Lines {
  files
    .iter()
    .filter_map(|file| file.lines)
    .fold(Lines::default(), |all, lines| Lines {
      added: all.added + lines.added,
      removed: all.removed + lines.removed,
    })
}

fn importer(name: &str) -> (String, String) {
  let before = format!(
    "//! Reads the {name} files of the harbours.

use std::io::BufRead;

use crate::error::ImportError;
use crate::time::Time;

pub struct Row {{
    pub route: String,
    pub leaves: Time,
}}

const HEADER: &str = \"route,leaves\";

/// Refuses a file whose first line isn’t the header.
fn check_header(line: &str) -> Result<(), ImportError> {{
    if line.trim_end() == HEADER {{ Ok(()) }} else {{ Err(ImportError::Header) }}
}}

pub fn read_{name}(mut input: impl BufRead) -> Result<Vec<Row>, ImportError> {{
    let mut line = String::new();
    input.read_line(&mut line)?;
    check_header(&line)?;
    line.clear();

    let mut rows = Vec::new();
    while input.read_line(&mut line)? > 0 {{
        rows.push(parse_row(line.trim_end())?);
        line.clear();
    }}
    Ok(rows)
}}

fn parse_row(line: &str) -> Result<Row, ImportError> {{
    let mut fields = line.split(',');
    let route = fields.next().unwrap_or_default().to_string();
    Ok(Row {{ route, leaves: next_time(&mut fields, \"leaves\")? }})
}}
"
  );
  let after = before
    .replace(
      "    pub leaves: Time,\n",
      "    pub leaves: Time,\n    pub arrives: Time,\n",
    )
    .replace("\"route,leaves\"", "\"route,leaves,arrives\"")
    .replace(
      "    Ok(Row { route, leaves: next_time(&mut fields, \"leaves\")? })\n",
      "    let leaves = next_time(&mut fields, \"leaves\")?;\n    let arrives = next_time(&mut fields, \"arrives\")?;\n    \
       Ok(Row { route, leaves, arrives })\n",
    );
  (before, after)
}

fn document(title: &str) -> (String, String) {
  let before = format!("# {title}\n\nA timetable has one line for each ferry, with its route and when it leaves.\n");
  let after = format!(
    "# {title}\n\nA timetable has one line for each ferry, with its route, when it leaves and when it arrives.\n\nA file \
     without the times of arrival is refused.\n"
  );
  (before, after)
}

const TESTS: &str = "use ferry_times::import::read_rows;

#[test]
fn keeps_the_last_row_without_a_newline() {
    let rows = read_rows(\"route,leaves,arrives\\nA1,07:40,08:10\".as_bytes()).unwrap();
    assert_eq!(rows[0].arrives.to_string(), \"08:10\");
}
";

pub fn fourteen() -> Vec<Edited> {
  let changed = |path: &str, (before, after): (String, String)| Edited {
    path: path.to_owned(),
    from: None,
    by: "Claude Code",
    before: Some(before),
    after: Some(after),
  };
  let (_, gone) = importer("legacy");
  let mut new = changed("tests/csv_rows.rs", (String::new(), TESTS.to_owned()));
  new.before = None;
  let mut deleted = changed("src/import/legacy.rs", (gone, String::new()));
  deleted.after = None;
  vec![
    changed("src/import/csv.rs", importer("csv")),
    changed("src/import/gtfs.rs", importer("gtfs")),
    changed("src/import/operators/scandinavia/north_harbours.rs", importer("north")),
    new,
    Edited {
      from: Some("src/import/formats/before-2026/json.rs"),
      ..changed("src/import/json.rs", importer("json"))
    },
    deleted,
    Edited {
      by: "Codex",
      ..changed("src/import/operators/baltic.rs", importer("baltic"))
    },
    changed("src/import/operators/west_coast.rs", importer("west")),
    changed("src/import/xml.rs", importer("xml")),
    changed("src/import/sheets.rs", importer("sheets")),
    changed("src/import/mail.rs", importer("mail")),
    changed("docs/importers.md", document("Importers")),
    changed("README.md", document("ferry-times")),
    Edited {
      by: "Codex",
      ..changed("CHANGELOG.md", document("Changes"))
    },
  ]
}

pub fn changed_by_somebody_else() -> Vec<OnDisk> {
  let file = |path: &str, how| {
    OnDisk(File {
      path: path.into(),
      from: None,
      how,
      lines: None,
      applied_by: None,
      instead_of_folder: None,
    })
  };
  vec![
    file("src/import/legacy.rs", How::Deleted),
    file("src/import/csv.rs", How::Changed),
  ]
}

pub fn proposed_files(applied_by: Option<&str>) -> Vec<File> {
  let file = |path: &str, how, added, removed| File {
    path: path.into(),
    from: None,
    how,
    lines: Some(Lines { added, removed }),
    applied_by: applied_by.map(Into::into),
    instead_of_folder: None,
  };
  vec![
    file("src/import/csv.rs", How::Changed, 1, 1),
    file("src/import/legacy.rs", How::Deleted, 0, 48),
  ]
}

pub fn denied_files() -> Vec<NotApplied> {
  proposed_files(None).into_iter().map(NotApplied).collect()
}

pub fn with_strange_names() -> Vec<File> {
  let file = |path: &str| File {
    path: path.into(),
    from: None,
    how: How::Changed,
    lines: Some(Lines { added: 23, removed: 1 }),
    applied_by: Some("Claude Code".into()),
    instead_of_folder: None,
  };
  let deep = "timetables/checked-by-hand/".repeat(9);
  vec![
    file(&format!("{deep}ferries.csv")),
    file(&format!("src/{}.rs", "departures_and_arrivals_of_".repeat(8))),
    file("תחבורה/לוחות-זמנים/מעבורות.csv"),
    file("notes/\u{202e}fdp.timetable.exe"),
    File {
      instead_of_folder: Some("src/import".into()),
      applied_by: Some("winter · Claude Code".into()),
      ..file(r"E:\code\ferry-times\.simpleharness\worktrees\winter\src\import\winter.rs")
    },
  ]
}

pub const STEPS: &str = "Three tests are in `tests/csv_rows.rs`, one for each case, and all of them pass.\n\nThe file with only a \
                         header gives an empty list and no error. If you would rather have an error there, say so and I’ll \
                         change `read_rows`.";

pub const SERVES: &str = "\u{1b}[1m\u{1b}[32m   Compiling\u{1b}[0m ferry-times v1.4.2 (E:\\code\\ferry-times)
\u{1b}[1m\u{1b}[32m    Finished\u{1b}[0m `dev` profile [unoptimized + debuginfo] target(s) in 4.31s
\u{1b}[1m\u{1b}[32m     Running\u{1b}[0m `target\\debug\\ferry-times.exe serve`
Reading timetables/2026.csv, 1,204 rows
Listening on http://localhost:8080
GET /routes 200 in 4 ms
GET /routes/A1 200 in 2 ms
GET /routes/Z9 \u{1b}[33m404\u{1b}[0m in 1 ms
";

pub const BUILDS: &str = "\u{1b}[1m\u{1b}[32m   Compiling\u{1b}[0m ferry-times v1.4.2 (E:\\code\\ferry-times)
\u{1b}[1m\u{1b}[32m    Finished\u{1b}[0m `release` profile [optimized] target(s) in 1m 08s
";
