use std::iter::repeat_n;

use serde_json::json;
use simpleharness_link::approval::FileChange;
use simpleharness_link::turn::Ended;

use crate::panes::{CSV_RS, change, edited};
use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, claude};

const CSV_ROWS: &str = "tests/csv_rows.rs";
const TESTED: &str = "Exit code 0 after 18.0 s.\n\ntest result: ok. 61 passed; 0 failed; 0 ignored; 0 measured; 0 filtered \
                      out; finished in 0.31s\n";

fn importer() -> FileChange {
  let folded = |many: usize| "// What the drawing folds\n".repeat(many);
  let before = format!(
    "{}pub struct Row {{\n    pub route: String,\n    pub leaves: Time,\n}}\n\nconst HEADER: &str = \"route,leaves\";\n\n/// \
     Refuses a file whose first line isn't the header.\nfn check_header(line: &str) -> Result<(), ImportError> \
     {{\n{}fn parse_row(line: &str) -> Result<Row, ImportError> {{\n    let mut fields = line.split(',');\n    let route = \
     fields.next().unwrap_or_default().to_string();\n    Ok(Row {{ route, leaves: next_time(&mut fields, \"leaves\")? \
     }})\n}}\n",
    folded(9),
    folded(37)
  );
  let after = before
    .replace("leaves: Time,\n", "leaves: Time,\n    pub arrives: Time,\n")
    .replace("route,leaves\"", "route,leaves,arrives\"")
    .replace(
      "\"leaves\")? })",
      "\"leaves\")?, arrives: next_time(&mut fields, \"arrives\")? })",
    );
  change(CSV_RS, Some(&before), Some(&after))
}

pub fn arrival_times() -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Add arrival times", 0);
  chat.said("Add the arrival time to every importer.");
  chat.begins(&claude());
  for at in 1..=3 {
    chat.uses(
      &format!("search-{at}"),
      "search",
      json!({"pattern": "leaves"}),
      "src/import/csv.rs\n11:    pub leaves: Time,\n",
    );
  }
  for at in 1..=17 {
    let file = json!({"path": format!("src/import/file{at}.rs")});
    chat.uses(&format!("read-{at}"), "read_file", file, "1\tuse crate::time::Time;\n");
  }
  chat.text("Every importer drops the arrival. I’ll add it to Row, read it in each importer and extend the tests.");
  let mut files = vec![
    edited(CSV_RS, 3, 2),
    edited("src/import/gtfs.rs", 64, 20),
    edited("src/import/operators/north_harbours.rs", 45, 31),
    edited("src/import/mod.rs", 18, 6),
    edited("src/search/routes.rs", 22, 9),
    edited(CSV_ROWS, 57, 0),
  ];
  let others = [("json", 90, 12), ("xml", 60, 10), ("mail", 21, 4), ("sheets", 14, 2)];
  files.extend(others.map(|(name, added, removed)| edited(&format!("src/import/{name}.rs"), added, removed)));
  let operators = ["baltic", "west_coast", "islands", "lakes"].into_iter();
  let lines = repeat_n(4, 3).chain([6]);
  files.extend(
    operators
      .zip(lines)
      .map(|(name, added)| edited(&format!("src/import/operators/{name}.rs"), added, 0)),
  );
  chat.changes.push(importer());
  chat.calls(
    "edit",
    "apply_patch",
    json!({"patch": "*** Begin Patch\n*** End Patch"}),
  );
  for file in files {
    if file.path != CSV_RS {
      chat.changes.push(change(&file.path, Some("one\n"), Some("two\n")));
    }
    chat.edits("edit", file);
  }
  chat.gives("edit", "Done.");
  chat.calls("tests", "run_command", json!({"command": "cargo test --workspace"}));
  chat.wait(18);
  chat.gives("tests", TESTED);
  chat.text("Done. All importers read the arrival now, and the tests pass.");
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  chat
}
