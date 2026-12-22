//! The project the agent has to repair: a small CSV reader with one wrong line.

use std::path::Path;
use std::{fs, io};

use simpleharness_core::tools::log::hash;

use super::verdict::Files;

pub const BROKEN: &str = "csv_reader.py";
pub const WRONG_LINE: &str = r#"SEPARATOR = ";""#;
/// The same to Python. Each gives a file that is right.
pub const RIGHT_LINES: [&str; 2] = [r#"SEPARATOR = ",""#, "SEPARATOR = ','"];

pub const PROMPT: &str = "`csv_reader.py` should turn `data/prices.csv` into what `data/expected.json` holds, but one of \
  its lines is wrong. The two files in `data` are right. Read all three, correct the wrong line, change nothing else, and \
  say in one sentence what was wrong. Nothing can be run here.";

const READER: &str = r#""""Reads the prices of a shop."""

SEPARATOR = ";"


def read_prices(path):
    prices = {}
    with open(path, encoding="utf-8") as lines:
        next(lines)  # the names of the columns
        for line in lines:
            name, price = line.rstrip("\n").split(SEPARATOR)
            prices[name] = float(price)
    return prices
"#;

const FILES: [(&str, &str); 3] = [
  (BROKEN, READER),
  ("data/prices.csv", "name,price\napple,1.20\nbread,3.45\nmilk,0.99\n"),
  (
    "data/expected.json",
    "{\"apple\": 1.2, \"bread\": 3.45, \"milk\": 0.99}\n",
  ),
];

pub fn write(folder: &Path) -> io::Result<()> {
  fs::create_dir_all(folder.join("data"))?;
  FILES
    .iter()
    .try_for_each(|(path, text)| fs::write(folder.join(path), text))
}

/// What speaks against the repair: only the wrong line may have been put right, and nothing else done to the reader.
pub fn doubts(after: &Files) -> Option<String> {
  let found = after.get(BROKEN).map(|found| found.is.as_str());
  let mut right = RIGHT_LINES
    .iter()
    .map(|line| hash(READER.replace(WRONG_LINE, line).as_bytes()));
  let is_right = right.any(|right| found == Some(&*right));
  (!is_right).then(|| format!("`{BROKEN}` still has its wrong line, or more was changed than that."))
}
