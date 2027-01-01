use std::fs;

use serde_json::{Value, json};
use simpleharness_link::approval::{Approval, Decision, Mode, Need, Offer};
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::chat::{Begun, Message, Question, Reply, What};
use simpleharness_link::commands::Command;
use simpleharness_link::question::{Choice, Picked, PlanReply, ProposedPlan};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, Failure, FailureKind, Image, Step, ToolAnswer, ToolCall, Usage};
use simpleharness_ui::screen::now;

use crate::message_box::drawn;
use crate::questions::{blank_lines, nightly, where_to};
use crate::sidebar::{FARES, WEEK};
use crate::support::conversation::{Conversation, who};
use crate::support::scene::{
  self, FERRY_TIMES, Far, LINKS, NOTES_SITE, PERSONAL, TESTS_PRINTED, changes_the_loop, claude, codex, csv, time,
};

const REVIEW: &str = "Run the tests and review the change.";
const FIX: &str = "Fix that as well.";
const COMPILING: &str = "   Compiling ferry-times v0.4.0\n";
const TESTS: &str = "cargo test --test csv_rows";

pub fn since(mut chat: Conversation, said: &str) -> Conversation {
  let is_said = |what: &What| matches!(what, What::Said(text) if text == said);
  let begin = chat.entries.iter().position(|entry| is_said(&entry.what));
  let begin = chat.entries[begin.expect("it was said")].number;
  // The details still name the helpers of what is left out.
  let stays = |what: &What| matches!(what, What::Helped(_));
  chat.entries.retain(|entry| entry.number >= begin || stays(&entry.what));
  chat
}

fn codex_holds_percent(chat: &mut Conversation, percent: u64) {
  chat.step(Step::Context(272_000 * percent / 100));
  chat.step(Step::Usage(Usage {
    context_window: Some(272_000),
    ..Usage::default()
  }));
}

pub fn ended(mut chat: Conversation, how: Ended) -> Conversation {
  chat.ends(how);
  at_once(chat)
}

pub fn at_once(mut chat: Conversation) -> Conversation {
  chat.ends_at(now());
  chat
}

pub fn goes_on(chat: &mut Conversation, said: &str) {
  chat.wait(35);
  chat.said(said);
  chat.begins(&codex());
  chat.wait(4);
}

fn reads(chat: &mut Conversation, files: &[&str]) {
  for file in files {
    let call = format!("read-{}", chat.last());
    chat.uses(&call, "read_file", json!({ "path": file }), "1\tferries\n");
  }
  chat.wait(3);
}

fn searches(chat: &mut Conversation, pattern: &str) {
  let call = format!("search-{}", chat.last());
  chat.uses(
    &call,
    "search",
    json!({ "pattern": pattern }),
    "README.md\n12:ferries\n",
  );
}

fn edits(chat: &mut Conversation, path: &str, added: u64, removed: u64) {
  let call = format!("edit-{}", chat.last());
  chat.calls(&call, "edit_file", json!({ "path": path }));
  let how = match removed {
    0 => How::New,
    _ => How::Changed,
  };
  let edited = Edited {
    path: path.to_owned(),
    from: None,
    how,
    lines: Some(Lines { added, removed }),
    who: who("Codex"),
  };
  chat.edits(&call, edited);
  chat.gives(&call, "Done.");
}

fn runs(chat: &mut Conversation, task: u32, command: &str, background: bool) {
  chat.calls(&format!("run-{task}"), "run_command", json!({ "command": command }));
  goes(chat, task, command, background);
}

fn goes(chat: &mut Conversation, task: u32, command: &str, background: bool) {
  chat.runs(Task {
    id: task,
    who: who("Codex"),
    call: format!("run-{task}"),
    command: command.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: None,
    background,
    begun: chat.at,
    state: TaskState::Running,
    from_terminal: false,
  });
}

fn is_over(chat: &mut Conversation, task: u32, seconds: u64, code: i32, printed: &str) {
  chat.prints(task, printed);
  chat.wait(seconds);
  chat.is_over(task, code);
  let says = format!("Exit code {code} after {seconds}.0 s.\n\n{printed}");
  chat.gives(&format!("run-{task}"), &says);
}

fn plans(chat: &mut Conversation, headline: &str, steps: &[&str], done: usize) {
  let steps = steps.iter().enumerate().map(|(at, step)| {
    let status = match at {
      at if at < done => "completed",
      at if at == done => "in_progress",
      _ => "pending",
    };
    json!({ "step": step, "status": status })
  });
  let call = format!("plan-{done}");
  let plan = json!({ "headline": headline, "plan": steps.collect::<Vec<_>>() });
  chat.uses(&call, "update_plan", plan, "The user sees the plan.");
}

pub fn reviewed() -> Conversation {
  since(csv(Far::Passed), REVIEW)
}

pub fn asked_to_run() -> Conversation {
  let mut chat = csv(Far::Asked);
  // As in the design, though Codex has only begun.
  codex_holds_percent(&mut chat, 34);
  chat
}

pub fn tests_run() -> Conversation {
  let mut chat = since(csv(Far::Asked), REVIEW);
  chat.answered(scene::asked(&chat), Reply::Decision(Decision::Allow { offer: None }));
  codex_holds_percent(&mut chat, 34);
  chat.runs(Task {
    id: 1,
    who: who("Codex"),
    call: "x4".to_owned(),
    command: TESTS.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: None,
    background: false,
    begun: chat.at,
    state: TaskState::Running,
    from_terminal: false,
  });
  let printed: Vec<_> = TESTS_PRINTED.split_inclusive('\n').take(7).collect();
  chat.prints(1, &printed.concat());
  chat.wait(4);
  at_once(chat)
}

const CHECKS: &str = "I’ll check formatting, lints and all the tests in one go.";
const CHECK: &str = "Check everything before I commit.";
const FAILED: &str = r"     Running tests\gtfs_import.rs

test reads_feed_with_bom ... FAILED

thread 'reads_feed_with_bom' panicked at tests\gtfs_import.rs:31:5:
assertion `left == right` failed
  left: 0
 right: 128

test result: FAILED. 60 passed; 1 failed; finished in 2.14s
";

pub fn tests_failed() -> Conversation {
  let mut chat = csv(Far::Passed);
  goes_on(&mut chat, CHECK);
  chat.text(CHECKS);
  let command =
    "cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --workspace";
  runs(&mut chat, 2, command, false);
  is_over(&mut chat, 2, 41, 101, FAILED);
  chat.text(
    "Formatting and lints are fine, but one test fails: a GTFS file that starts with a byte order mark gives no rows. \
     This change didn’t cause it. Shall I fix it?",
  );
  codex_holds_percent(&mut chat, 34);
  ended(since(chat, CHECK), Ended::Done)
}

fn asks(said: &str, answers: &str, call: ToolCall, needs: Need, offers: Vec<Offer>) -> Conversation {
  let approval = Approval {
    call,
    needs: vec![needs],
    changes: Vec::new(),
    offers,
  };
  asks_for(said, answers, Question::Approval(approval))
}

fn asks_for(said: &str, answers: &str, question: Question) -> Conversation {
  let mut chat = reviewed();
  goes_on(&mut chat, said);
  chat.text(answers);
  if let Question::Approval(approval) = &question {
    chat.step(Step::ToolCall(approval.call.clone()));
  }
  chat.asks(who("Codex"), question);
  at_once(chat)
}

fn call(tool: &str, arguments: Value) -> ToolCall {
  ToolCall {
    id: "a1".to_owned(),
    tool: tool.to_owned(),
    arguments,
  }
}

pub fn asks_for_a_long_command() -> Conversation {
  let mut command = "cargo fmt --check\n&& cargo clippy --all-targets --all-features -- -D warnings\n".to_owned();
  for at in 1..=9 {
    command.push_str(&format!("&& cargo test --test case_{at}\n"));
  }
  command.push_str("&& cargo test --workspace");
  let call = call("run_command", json!({ "command": &command }));
  asks_for(CHECK, CHECKS, scene::runs(call, &command, false))
}

pub fn asks_for_another_folder() -> Conversation {
  let path = r"E:\code\ferry-archive\winter-2019.csv".to_owned();
  asks(
    "Compare this winter with 2019.",
    "The old timetables are in another folder. I’ll read the one from winter 2019 first.",
    call("read_file", json!({ "path": path })),
    Need::Read {
      path: path.clone(),
      outside: true,
      special: None,
    },
    vec![Offer::File(path), Offer::Folder(r"E:\code\ferry-archive".to_owned())],
  )
}

pub fn asks_for_a_server() -> Conversation {
  let arguments = json!({
    "owner": "example",
    "repo": "ferry-times",
    "title": "Import stops at a blank line",
    "body": "A blank line inside a CSV file goes to parse_row,\nwhich rejects it and stops the whole import.",
  });
  let question = scene::calls_a_server(call("GitHub__create_issue", arguments), "GitHub", "create_issue");
  asks_for(
    "Open a GitHub issue for the blank line.",
    "I’ll open one in example/ferry-times.",
    question,
  )
}

pub fn asks_for_a_page() -> Conversation {
  let page = "https://www.rfc-editor.org/rfc/rfc4180.html";
  asks(
    "What does the CSV standard say about blank lines?",
    "The format is written down in RFC 4180. I’ll read it.",
    call("web_fetch", json!({ "url": page })),
    Need::Page {
      url: page.parse().unwrap(),
    },
    vec![Offer::Site("www.rfc-editor.org".to_owned())],
  )
}

pub fn asks_for_a_search() -> Conversation {
  let query = "csv reader blank line inside file site:docs.python.org".to_owned();
  asks(
    "How do other programs treat a blank line?",
    "I’ll look for what the usual CSV readers do.",
    call("web_search", json!({ "query": query })),
    Need::Search {
      query,
      with: Some("Codex, Work".to_owned()),
    },
    vec![Offer::Tool("web_search".to_owned())],
  )
}

pub fn opened_an_issue() -> Conversation {
  since(scene::csv_issue_opened(), REVIEW)
}

fn wants_to_know(chat: &mut Conversation, choices: impl Into<Vec<Choice>>) -> u64 {
  let choices = choices.into();
  chat.calls("ask", "ask_user", json!({ "questions": choices }));
  chat.asks(who("Codex"), Question::Choices(choices))
}

pub fn asks_where() -> Conversation {
  let mut chat = reviewed();
  goes_on(&mut chat, "Put the fix into the release notes as well.");
  reads(&mut chat, &["CHANGELOG.md", "README.md"]);
  searches(&mut chat, "1.4");
  chat.text("There are two places for that.");
  wants_to_know(&mut chat, [where_to()]);
  at_once(chat)
}

fn asks_how(mut chat: Conversation) -> Conversation {
  goes_on(&mut chat, FIX);
  chat.text("That can go several ways, and it changes what your users see.");
  wants_to_know(&mut chat, blank_lines());
  chat
}

pub fn asks_three_things() -> Conversation {
  at_once(asks_how(reviewed()))
}

fn picked(labels: &[&str], words: Option<&str>) -> Picked {
  Picked {
    labels: labels.iter().map(|label| (*label).to_owned()).collect(),
    words: words.map(str::to_owned),
  }
}

fn knows_how(chat: Conversation) -> Conversation {
  let mut chat = asks_how(chat);
  let several = ["One blank line between two rows", "Several blank lines at the end"];
  let answers = vec![
    picked(&["Skip it and write it to the log"], None),
    picked(&several, Some("And a line with only commas")),
    picked(&[], None),
  ];
  chat.answered(scene::asked(&chat), Reply::Picked(answers));
  chat.gives("ask", "The user answered.");
  chat.text("Thanks. I’ll look at how the import reports errors today, then say what I’d change.");
  chat
}

pub fn answered() -> Conversation {
  let mut chat = knows_how(reviewed());
  chat.calls("i", "read_file", json!({ "path": "src/import.rs" }));
  at_once(chat)
}

const SKIPS_THEM: &str = "Skipping blank lines and writing them to the log";
const BLANK_LINES: [&str; 5] = [
  "Skip blank lines",
  "Write each one to import.log with its file and line",
  "Add tests for your three cases",
  "Run the tests for CSV files",
  "Say in the README where the log is",
];

fn begins_to_fix(chat: Conversation) -> Conversation {
  let mut chat = knows_how(chat);
  reads(&mut chat, &["src/import.rs"]);
  chat.text(
    "I’d skip blank lines, write each one to import.log with its file and line, and cover your three cases. That touches \
     four files. Shall I?",
  );
  chat.ends(Ended::Done);
  goes_on(&mut chat, "Yes, go ahead.");
  reads(&mut chat, &["src/import/csv.rs", "src/lib.rs"]);
  edits(&mut chat, "src/import/csv.rs", 9, 1);
  plans(&mut chat, SKIPS_THEM, &BLANK_LINES, 1);
  runs(&mut chat, 2, "cargo check --tests", false);
  chat
}

pub fn plan_at_work() -> Conversation {
  let mut chat = begins_to_fix(csv(Far::Passed));
  chat.prints(2, "    Checking ferry-times v0.4.0\n");
  chat.wait(3);
  codex_holds_percent(&mut chat, 38);
  at_once(since(chat, FIX))
}

fn fixes(chat: Conversation) -> Conversation {
  let mut chat = begins_to_fix(chat);
  is_over(&mut chat, 2, 4, 0, "    Checking ferry-times v0.4.0\n");
  edits(&mut chat, "src/import_log.rs", 31, 0);
  edits(&mut chat, "tests/csv_rows.rs", 34, 0);
  runs(&mut chat, 3, TESTS, false);
  let passed = "test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n";
  is_over(&mut chat, 3, 7, 0, &format!("{COMPILING}\n{passed}"));
  edits(&mut chat, "README.md", 3, 0);
  plans(&mut chat, SKIPS_THEM, &BLANK_LINES, 5);
  chat.text(
    "Blank lines are skipped now, and import.log says which line of which file it was. The six tests for CSV files pass; \
     I haven’t run the others.",
  );
  codex_holds_percent(&mut chat, 44);
  chat.ends(Ended::Done);
  chat
}

pub fn names_a_file() -> Conversation {
  let mut chat = csv(Far::Passed);
  goes_on(&mut chat, "Does @src/import/csv.rs keep a line that has only spaces?");
  reads(&mut chat, &["src/import/csv.rs"]);
  chat.text(
    "No. parse_row trims the fields, not the line, so spaces count as one empty field and the row is refused with \
     “expected 6 fields, got 1”.",
  );
  chat.ends(Ended::Done);
  at_once(since(chat, REVIEW))
}

pub fn released() -> Conversation {
  let mut chat = csv(Far::Passed);
  chat.wait(40);
  let skill = scene::skills().remove(0);
  chat.said_as(&Message {
    text: "/release only a patch, for the fix of the last row".to_owned(),
    images: Vec::new(),
    command: Some(Command::Skill {
      name: skill.name,
      file: skill.file,
    }),
    device: None,
  });
  chat.begins(&codex());
  edits(&mut chat, "Cargo.toml", 1, 1);
  edits(&mut chat, "CHANGELOG.md", 3, 0);
  chat.text(
    "The version is 0.4.1 now, and the notes name the fix. The next step pushes the tag, and the skill wants your yes for \
     that. Shall I?",
  );
  chat.ends(Ended::Done);
  at_once(since(chat, REVIEW))
}

pub fn plan_done() -> Conversation {
  at_once(since(fixes(csv(Far::Passed)), FIX))
}

fn goes_nightly() -> Conversation {
  let mut chat = fixes(csv(Far::Passed));
  goes_on(&mut chat, "Do the same for the nightly import.");
  let files = ["src/nightly.rs", "tests/nightly.rs", "nightly.toml", "README.md"];
  reads(&mut chat, &files);
  searches(&mut chat, "blank");
  chat.text("Two tests stand in the way there.");
  chat
}

pub fn works_nightly() -> Conversation {
  let mut chat = goes_nightly();
  codex_holds_percent(&mut chat, 46);
  at_once(chat)
}

pub fn asks_long() -> Conversation {
  let mut chat = goes_nightly();
  codex_holds_percent(&mut chat, 47);
  wants_to_know(&mut chat, [nightly()]);
  at_once(chat)
}

fn shows_a_plan(chat: &mut Conversation, call: &str, third: &str) {
  let plan = format!(
    "The nightly import has a reader of its own, so the fix never reached it. I’d let both use the same one.\n\n\
     1. Move the reader out of src/import/csv.rs into src/csv.rs, and let both imports use it.\n\
     2. Skip blank lines there, and write each one to import.log with its file and line.\n\
     3. {third}\n\
     4. Run the nightly import on last week’s files and compare the result with what we have.\n\n\
     Files that can be read today give the same result as before. Six files change."
  );
  let plan = ProposedPlan {
    title: "Skip blank lines in the nightly import".to_owned(),
    plan,
  };
  chat.calls(call, "present_plan", json!(plan));
  chat.asks(who("Codex"), Question::Plan(plan));
}

fn plans_nightly() -> Conversation {
  let mut chat = fixes(csv(Far::Passed));
  chat.listed.mode = Mode::Read;
  goes_on(&mut chat, "Do the same for the nightly import. Show me a plan first.");
  let files = ["src/nightly.rs", "tests/nightly.rs", "nightly.toml", "README.md"];
  reads(&mut chat, &files);
  searches(&mut chat, "blank");
  chat.text("I’ve looked at how it reads its files. This is what I’d do.");
  codex_holds_percent(&mut chat, 47);
  let third = "Change the two tests in tests/nightly.rs that expect the import to stop.";
  shows_a_plan(&mut chat, "plan-1", third);
  chat
}

pub fn plan_to_approve() -> Conversation {
  at_once(plans_nightly())
}

pub fn plan_started() -> Conversation {
  let mut chat = plans_nightly();
  let different = "Leave both tests as they are, and tell me first how many rows of last week we lost.".to_owned();
  chat.answered(scene::asked(&chat), Reply::Plan(PlanReply::SendBack { different }));
  chat.gives("plan-1", "The user has not approved the plan.");
  let days = [9, 10, 11, 12, 13, 14].map(|day| format!("data/2026-03-{day:02}.csv"));
  reads(&mut chat, &days.each_ref().map(String::as_str));
  chat.text(
    "Eleven rows in last week’s files, all of them blank. The two tests stay as they are, with an option that turns \
     skipping off.",
  );
  let third = "Add an option that turns skipping off, so that both tests stay as they are.";
  shows_a_plan(&mut chat, "plan-2", third);
  chat.answered(scene::asked(&chat), Reply::Plan(PlanReply::Start { allow_edits: true }));
  chat.listed.mode = Mode::Write;
  chat.gives("plan-2", "The user approved the plan.");
  chat.calls("edit", "edit_file", json!({ "path": "src/csv.rs" }));
  at_once(chat)
}

const LAST_ROW: [&str; 4] = [
  "Find out why the last row is lost",
  "Fix it",
  "Add tests for files with and without a last line end",
  "Run the tests",
];

fn loses_the_last_row(by: &Begun) -> Conversation {
  let mut chat = csv(Far::Found);
  for entry in &mut chat.entries {
    if let What::Begun(own) = &mut entry.what {
      *own = by.clone();
    }
  }
  changes_the_loop(&mut chat);
  plans(&mut chat, "Keeping the last row of every file", &LAST_ROW, 2);
  chat
}

pub fn no_answer_yet() -> Conversation {
  let mut chat = at_once(loses_the_last_row(&claude()));
  chat.step(Step::Retry {
    attempt: 3,
    of: Some(10),
    at: chat.at + 8_000,
  });
  chat
}

fn fails(by: &Begun, kind: FailureKind, sentence: &str) -> Conversation {
  let mut chat = loses_the_last_row(by);
  chat.step(Step::Context(180_000));
  chat.step(Step::Usage(Usage {
    context_window: Some(1_000_000),
    ..Usage::default()
  }));
  let told = Told::said(sentence);
  ended(chat, Ended::Failed(Failure { kind, told }))
}

pub fn gave_up() -> Conversation {
  let sentence = "Claude Code gave up: API Error: Repeated 529 Overloaded errors.";
  fails(&claude(), FailureKind::Other, sentence)
}

pub fn at_the_limit() -> Conversation {
  let personal = Begun {
    account: PERSONAL.to_owned(),
    ..claude()
  };
  let until = Some(time("2026-03-12 16:00"));
  let sentence = "Claude Code is at its limit.";
  fails(&personal, FailureKind::AtLimit { until }, sentence)
}

fn image(name: &str) -> Image {
  let kind = if name.ends_with("png") { "png" } else { "jpeg" };
  Image {
    media_type: format!("image/{kind}"),
    bytes: fs::read(drawn(name)).unwrap().into(),
  }
}

pub fn shows_a_picture() -> Conversation {
  let images = [
    "timetable-page-before.png",
    "timetable-printed.jpg",
    "timetable-page-after.png",
  ];
  let [before, printed, after] = images.map(image);
  let mut chat = csv(Far::Passed);
  let said = "The page still ends at 17:20, but the printed timetable has a ferry at 19:05. Where does it get lost?";
  chat.wait(35);
  runs(&mut chat, 2, "cargo run -- serve", true);
  chat.wait(176);
  chat.said_with(said, &[before, printed]);
  chat.begins(&codex());
  chat.wait(4);
  searches(&mut chat, "19:05");
  reads(&mut chat, &["src/site.rs", "src/import/csv.rs"]);
  chat.text(
    "The import keeps that row now, but the page is older: it was built on Friday, before the fix. I’ll build it again \
     and look at it.",
  );
  runs(&mut chat, 3, "cargo run -- build-site", false);
  is_over(&mut chat, 3, 4, 0, "Built 14 pages.\n");
  runs(
    &mut chat,
    4,
    "npx playwright screenshot http://localhost:8080 page.png",
    false,
  );
  is_over(&mut chat, 4, 2, 0, "");
  chat.calls("page", "read_file", json!({ "path": "page.png" }));
  chat.step(Step::ToolResult {
    id: "page".to_owned(),
    answer: ToolAnswer {
      images: vec![after],
      ..ToolAnswer::ok("")
    },
  });
  chat.text(
    "The 19:05 is on the page now. Nothing builds the page after an import, so this can happen again. Shall I add that?",
  );
  codex_holds_percent(&mut chat, 41);
  ended(since(chat, said), Ended::Done)
}

pub fn code_in_a_reply() -> Conversation {
  let mut chat = reviewed();
  goes_on(
    &mut chat,
    "How do I print the first departures of a file from a program of my own?",
  );
  chat.text(
    r#"read_rows takes any buffered reader. This prints the first five departures of harbour.csv:

```rust
use std::{error::Error, fs::File, io::BufReader};
use ferry_times::import::read_rows;

fn main() -> Result<(), Box<dyn Error>> {
    let file = BufReader::new(File::open("harbour.csv")?);
    // The header line is checked and left out.
    for row in read_rows(file)?.iter().take(5) {
        println!("{} leaves at {}", row.route, row.leaves);
    }
    Ok(())
}
```

Save it as examples/departures.rs and run it in the project folder:

```sh
cargo run --example departures
```

If the first line isn’t the header, or a row can’t be read, read_rows stops there and says what is wrong."#,
  );
  codex_holds_percent(&mut chat, 34);
  ended(chat, Ended::Done)
}

pub fn broken_links() -> Conversation {
  let mut chat = Conversation::new(LINKS, NOTES_SITE, "Broken links on mobile", 0);
  chat.said("On my phone the links in the footer do nothing. Can you see why?");
  chat.begins(&claude());
  chat.wait(4);
  reads(&mut chat, &["index.html", "footer.css", "banner.css", "banner.js"]);
  chat.text(
    "A closed cookie banner only turns invisible. It still lies over the footer and catches every tap. I’ll take it away \
     for good once it is closed.",
  );
  edits(&mut chat, "src/banner.js", 4, 2);
  runs(&mut chat, 1, "npm.cmd run check", false);
  is_over(&mut chat, 1, 6, 0, "");
  chat.text("Fixed, and the check of the site passes. Please try it once on your phone, I can’t tap.");
  chat.step(Step::Context(90_000));
  chat.step(Step::Usage(Usage {
    context_window: Some(1_000_000),
    ..Usage::default()
  }));
  ended(chat, Ended::Done)
}

pub fn fares() -> Conversation {
  let mut chat = Conversation::new(FARES, FERRY_TIMES, "Fares for bicycles", 0);
  chat.said("Bicycles cost extra on the two big ferries from May on. Show the fare in the timetable.");
  chat.begins(&codex());
  chat.wait(4);
  let files = [
    "ships.toml",
    "src/timetable.rs",
    "src/ship.rs",
    "src/site.rs",
    "README.md",
  ];
  reads(&mut chat, &files);
  chat.text(
    "ships.toml already says which ship takes bicycles, so the fare can stand there too. The timetable then shows it \
     beside each sailing.",
  );
  edits(&mut chat, "ships.toml", 6, 0);
  edits(&mut chat, "src/timetable.rs", 18, 4);
  runs(&mut chat, 1, "cargo test --test timetable", false);
  let passed = "test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s\n";
  is_over(&mut chat, 1, 5, 0, passed);
  chat.text(
    "The fare for a bicycle stands beside every sailing of the two big ferries now. The small ones don’t take bicycles, \
     so there it says nothing.",
  );
  codex_holds_percent(&mut chat, 12);
  chat.ends(Ended::Done);
  chat.ends_at(now() - 3 * WEEK);
  chat.listed.put_away = true;
  chat
}

pub fn is_running(chat: &mut Conversation, commands: u32) {
  for task in 1..=commands {
    goes(chat, 100 + task, "cargo watch", true);
  }
}
