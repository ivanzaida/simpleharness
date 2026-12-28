use std::fs::File;
use std::io::{self, Write};
use std::path::PathBuf;

use super::measure::{Counts, Tokens};
use super::results;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ran {
  /// Goes into the file, so it names nothing of the person's.
  pub why_not: Option<String>,
  /// `None` if it did not begin.
  pub seconds: Option<f64>,
  pub counts: Option<Counts>,
  pub tokens: Option<Tokens>,
}

impl Ran {
  pub fn not_done(why: impl Into<String>) -> Self {
    Self {
      why_not: Some(why.into()),
      ..Self::default()
    }
  }

  pub fn is_done(&self) -> bool {
    self.why_not.is_none()
  }
}

pub struct Row {
  pub number: usize,
  pub name: &'static str,
  pub runs: Vec<Ran>,
}

const HEAD: [&str; 13] = [
  "",
  "task",
  "done",
  "seconds",
  "calls",
  "failed",
  "tokens in",
  "of them cached",
  "tokens out",
  "by control",
  "by message",
  "real input",
  "why not",
];

const PARTS: [&str; 14] = [
  "act", "look", "since", "mark", "aim", "moved", "settle", "quiet", "picture", "compare", "changed", "written",
  "desktop", "consent",
];

pub fn table(rows: &[Row], times: usize) -> String {
  let has_part = |name: &str| {
    let runs = rows.iter().flat_map(|row| &row.runs);
    runs
      .filter_map(|ran| ran.counts.as_ref())
      .any(|counts| counts.parts_us.contains_key(name))
  };
  let parts: Vec<&str> = PARTS.into_iter().filter(|name| has_part(name)).collect();
  let lines: Vec<Vec<String>> = rows.iter().map(|row| cells(row, times, &parts)).collect();
  let mut head: Vec<String> = HEAD.iter().map(|head| (*head).to_owned()).collect();
  head.extend(parts.iter().map(|name| format!("{name} s")));
  let widths: Vec<usize> = (0..head.len())
    .map(|column| {
      let cells = lines.iter().chain([&head]).map(|line| line[column].chars().count());
      cells.max().unwrap_or(0).max(3)
    })
    .collect();
  let is_text = |column: usize| {
    let name = &head[column];
    name == "task" || name == "why not"
  };
  let line = |cells: &[String]| {
    let cells = cells.iter().zip(&widths).enumerate();
    let cells = cells.map(|(column, (cell, &width))| match is_text(column) {
      true => format!("{cell:width$}"),
      false => format!("{cell:>width$}"),
    });
    format!("| {} |\n", cells.collect::<Vec<_>>().join(" | "))
  };
  let rule = widths.iter().enumerate().map(|(column, width)| match is_text(column) {
    true => "-".repeat(*width),
    false => "-".repeat(width - 1) + ":",
  });
  let rule = format!("| {} |\n", rule.collect::<Vec<_>>().join(" | "));
  let lines: String = lines.iter().map(|cells| line(cells)).collect();
  line(&head) + &rule + &lines
}

fn cells(row: &Row, times: usize, parts: &[&str]) -> Vec<String> {
  let shown = |of: &dyn Fn(&Ran) -> Option<f64>| match middle(row.runs.iter().filter_map(of).collect()) {
    Some(value) if value.fract() == 0.0 => format!("{value}"),
    Some(value) => format!("{value:.1}"),
    None => "-".into(),
  };
  let count = |of: fn(&Counts) -> usize| shown(&|ran: &Ran| ran.counts.as_ref().map(|counts| of(counts) as f64));
  let tokens = |of: fn(&Tokens) -> u64| shown(&|ran: &Ran| ran.tokens.as_ref().map(|tokens| of(tokens) as f64));
  let done = row.runs.iter().filter(|ran| ran.is_done()).count();
  let mut why: Vec<String> = Vec::new();
  for ran in &row.runs {
    if let Some(reason) = &ran.why_not
      && !why.contains(reason)
    {
      why.push(reason.clone());
    }
  }
  if row.runs.len() < times {
    why.push(match row.runs.len() {
      0 => "It was over before this one.".into(),
      runs => format!("It was over after {runs} of {times} times."),
    });
  }
  let mut cells = vec![
    row.number.to_string(),
    row.name.into(),
    match (row.runs.len(), times) {
      (0, _) => "-".into(),
      (_, 1) => if done == 1 { "yes" } else { "no" }.into(),
      _ => format!("{done} of {times}"),
    },
    shown(&|ran| ran.seconds.map(f64::round)),
    count(|counts| counts.calls),
    count(|counts| counts.failed),
    tokens(|tokens| tokens.all_input),
    tokens(|tokens| tokens.cached),
    tokens(|tokens| tokens.output),
    count(|counts| counts.control),
    count(|counts| counts.message),
    count(|counts| counts.real),
    why.join(" ").replace('|', "\\|").replace('\n', " "),
  ];
  for name in parts {
    let took = middle(
      row
        .runs
        .iter()
        .filter_map(|ran| Some(*ran.counts.as_ref()?.parts_us.get(*name)? as f64 / 1_000_000.0))
        .collect(),
    );
    cells.push(match took {
      Some(seconds) => format!("{seconds:.2}"),
      None => "-".into(),
    });
  }
  cells
}

fn middle(mut values: Vec<f64>) -> Option<f64> {
  values.sort_by(f64::total_cmp);
  let half = values.len() / 2;
  match values.len() % 2 {
    _ if values.is_empty() => None,
    0 => Some((values[half - 1] + values[half]) / 2.0),
    _ => Some(values[half]),
  }
}

pub fn write(who: &str, text: &str) -> io::Result<PathBuf> {
  let (path, mut file) = results::make(&format!("computer-{who}"), ".md", |path| File::create_new(path))?;
  file.write_all(text.as_bytes())?;
  Ok(path)
}

#[cfg(test)]
mod tests {
  use super::*;

  fn ran(why_not: Option<&str>, seconds: f64, calls: usize) -> Ran {
    Ran {
      why_not: why_not.map(Into::into),
      seconds: Some(seconds),
      counts: Some(Counts {
        calls,
        real: 1,
        ..Counts::default()
      }),
      tokens: Some(Tokens {
        all_input: 1000 * calls as u64,
        ..Tokens::default()
      }),
    }
  }

  fn row(runs: Vec<Ran>) -> Row {
    Row {
      number: 4,
      name: "Paint: draw a rectangle",
      runs,
    }
  }

  fn line(runs: Vec<Ran>, times: usize) -> Vec<String> {
    let table = table(&[row(runs)], times);
    let line = table.lines().nth(2).unwrap();
    line
      .trim_matches('|')
      .split(" | ")
      .map(|cell| cell.trim().to_owned())
      .collect()
  }

  #[test]
  fn prove_computer_has_the_middle_value_and_how_often_it_was_done() {
    let late = "It was not over in time.";
    let runs = vec![ran(None, 41.4, 3), ran(Some(late), 300.0, 20), ran(None, 38.0, 5)];
    let cells = line(runs, 3);
    let expected = [
      "4",
      "Paint: draw a rectangle",
      "2 of 3",
      "41",
      "5",
      "0",
      "5000",
      "0",
      "0",
      "0",
      "0",
      "1",
      late,
    ];
    assert_eq!(cells, expected);

    let two = line(vec![ran(None, 40.0, 2), ran(None, 50.0, 3)], 2);
    assert_eq!((&*two[3], &*two[4]), ("45", "2.5"));
    let closed = line(vec![Ran::not_done("Paint was open."), ran(None, 50.0, 3)], 2);
    assert_eq!(
      (&*closed[2], &*closed[3], &*closed[12]),
      ("1 of 2", "50", "Paint was open.")
    );
  }

  #[test]
  fn prove_computer_says_of_one_run_whether_it_was_done_and_of_none_nothing() {
    assert_eq!(line(vec![ran(None, 9.0, 1)], 1)[2], "yes");
    let no = line(vec![Ran::not_done("a | b\nc")], 1);
    assert_eq!((&*no[2], &*no[3], &*no[12]), ("no", "-", "a \\| b c"));
    let none = line(Vec::new(), 2);
    assert_eq!((&*none[2], &*none[12]), ("-", "It was over before this one."));
  }

  #[test]
  fn prove_computer_writes_a_table_in_which_every_line_is_as_long_as_the_head() {
    let rows = [
      row(vec![ran(None, 9.0, 1)]),
      row(vec![Ran::not_done("The form was not sent.")]),
    ];
    let table = table(&rows, 1);
    let lengths: Vec<_> = table.lines().map(str::len).collect();
    assert_eq!(lengths.len(), 4);
    assert!(lengths.iter().all(|length| *length == lengths[0]), "{table}");
  }
}
