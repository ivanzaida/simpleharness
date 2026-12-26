use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use super::arguments::{Actor, Arguments, By, SCRIPTED, TASKS, Trials, What, Who};
use super::program_with;

const UNSEEN: (&str, &str) = ("SIMPLEHARNESS_UNSEEN", "1");

fn parse(line: &str) -> Result<Arguments, String> {
  Arguments::parse(line.split_whitespace().map(str::to_owned))
}

#[test]
fn prove_understands_which_tasks_in_apps_are_wanted() {
  let agent = |list, asks_first| By::Agent {
    agent: Actor {
      who: Who::DeepSeek,
      model: Some("a:model".into()),
    },
    list,
    asks_first,
  };
  let expect = |by, numbers: &[usize], times, fake| {
    let numbers = numbers.to_vec();
    let what = What::Computer(Trials { by, numbers, times });
    Ok(Arguments { what, fake })
  };
  let all: Vec<_> = (1..=TASKS).collect();
  for (line, expected) in [
    ("computer deepseek:a:model", expect(agent(false, true), &all, 1, false)),
    (
      "computer deepseek:a:model 4 --list 2 4 --times 3 --yes",
      expect(agent(true, false), &[4, 2], 3, false),
    ),
    (
      "computer --fake deepseek:a:model",
      expect(agent(false, true), &SCRIPTED, 1, true),
    ),
    (
      "computer deepseek:a:model 7 --fake",
      expect(agent(false, true), &[7], 1, true),
    ),
    ("--times 2 computer by-hand 10", expect(By::Hand, &[10], 2, false)),
  ] {
    assert_eq!(parse(line), expected, "{line}");
  }
  for (wrong, about) in [
    ("computer", "Which agent"),
    ("computer gemini", "gemini"),
    ("computer claude 0", "1 to 10"),
    ("computer claude 11", "1 to 10"),
    ("computer claude codex", "1 to 10"),
    ("computer claude --times", "--times"),
    ("computer claude --times 0", "--times"),
    ("computer claude --times 3000", "--times"),
    ("computer claude --search", "--search"),
    ("computer claude --late", "--late"),
    ("computer claude 3 --fake", "only the tasks 1, 6, 7"),
    ("computer claude --fake --list", "--list"),
    ("computer by-hand", "Which task"),
    ("computer by-hand 1 2", "one at a time"),
    ("computer by-hand 1 --fake", "--fake"),
    ("computer by-hand 1 --list", "--list"),
    ("claude --list", "--list"),
    ("switch claude codex --yes", "--yes"),
    ("delegate claude codex --times 2", "--times"),
  ] {
    let why = parse(wrong).unwrap_err();
    assert!(why.contains(about), "{wrong}: {why}");
  }
}

fn written_table(said: &str) -> (String, Vec<Vec<String>>) {
  let line = said.lines().find_map(|line| line.strip_prefix("It is also in `"));
  let file = Path::new(line.unwrap_or_else(|| panic!("{said}")).trim_end_matches("`."));
  let text = fs::read_to_string(file).unwrap();
  fs::remove_file(file).unwrap();
  assert!(said.contains(&text), "{text}\nis not in\n{said}");
  let rows = text.lines().filter(|line| line.starts_with('|')).skip(2);
  let cells = |line: &str| {
    line
      .trim_matches('|')
      .split(" | ")
      .map(|cell| cell.trim().to_owned())
      .collect()
  };
  let rows = rows.map(cells).collect();
  (text, rows)
}

#[test]
fn prove_computer_does_a_task_in_a_window_that_nobody_sees() {
  let (exit, said, trouble) = program_with(&["computer", "deepseek", "--fake", "7", "--yes"], &[UNSEEN]);
  let (text, rows) = written_table(&said);
  assert!(text.starts_with("# Computer use: DeepSeek\n"), "{text}");
  assert!(text.contains("- model: a scripted one\n"), "{text}");
  let user = std::env::var("USERNAME").unwrap();
  assert!(!text.contains(&user), "{text}");
  let [row] = &*rows else { panic!("{text}") };
  assert_eq!(
    [&*row[0], &*row[2], &*row[4], &*row[5], &*row[11]],
    ["7", "yes", "1", "0", "0"],
    "{said}{trouble}"
  );
  assert_eq!(exit, Some(0), "{said}{trouble}");
}

#[test]
fn prove_computer_goes_on_when_claude_code_does_not_name_its_models() {
  let folder = tempfile::tempdir().unwrap();
  let program = "@if \"%~4\"==\"status\" echo {\"loggedIn\": true}\r\n";
  fs::write(folder.path().join("claude.cmd"), program).unwrap();
  let folder = folder.path().to_str().unwrap();
  let environment = [UNSEEN, ("PATH", folder), ("CLAUDE_CONFIG_DIR", folder)];
  let (_, said, trouble) = program_with(&["computer", "claude", "7"], &environment);
  assert!(trouble.contains("Nobody has pressed Enter"), "{said}{trouble}");
}

#[test]
fn prove_computer_goes_on_after_a_task_that_takes_too_long() {
  let arguments = ["computer", "deepseek", "--fake", "6", "7", "--times", "2", "--yes"];
  let (exit, said, trouble) = program_with(&arguments, &[UNSEEN, ("SIMPLEHARNESS_SECONDS", "0")]);
  let (_, rows) = written_table(&said);
  let seen: Vec<_> = rows.iter().map(|row| [&*row[0], &*row[2], &*row[12]]).collect();
  let late = "It was not over in time.";
  assert_eq!(seen, [["6", "0 of 2", late], ["7", "0 of 2", late]], "{said}{trouble}");
  assert_eq!(exit, Some(1));
}

#[test]
fn prove_computer_begins_nothing_before_somebody_presses_enter() {
  let (exit, said, trouble) = program_with(&["computer", "deepseek", "--fake", "7"], &[UNSEEN]);
  assert!(
    said.contains("the mouse and the keyboard") && said.contains("Esc"),
    "{said}"
  );
  assert!(!said.contains("==="), "{said}");
  assert!(trouble.contains("Nobody has pressed Enter"), "{trouble}");
  assert_eq!(exit, Some(1));
}

fn by_hand(arguments: &[&str]) -> (Option<i32>, String) {
  let mut program = Command::new(env!("CARGO_BIN_EXE_simpleharness-prove"))
    .args(["computer", "by-hand"])
    .args(arguments)
    .envs([UNSEEN])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
  let (mut keys, screen) = (program.stdin.take().unwrap(), program.stdout.take().unwrap());
  let mut said = String::new();
  for line in BufReader::new(screen).lines() {
    let line = line.unwrap();
    let answers = [
      ("Which app does it", "Another app 1.2 with its model"),
      ("Press Enter to go on", ""),
      ("Send it, and press Enter", ""),
      ("The time runs", ""),
    ];
    if let Some((_, answer)) = answers.iter().find(|(question, _)| line.starts_with(question)) {
      writeln!(keys, "{answer}").unwrap();
    }
    said += &format!("{line}\n");
  }
  (program.wait().unwrap().code(), said)
}

#[test]
fn prove_computer_judges_what_an_app_of_somebody_else_has_done() {
  let (exit, said) = by_hand(&["7"]);
  assert_eq!(exit, Some(1), "{said}");
  let (text, rows) = written_table(&said);
  assert!(
    text.starts_with("# Computer use by hand: Another app 1.2 with its model\n"),
    "{text}"
  );
  // It has only said that it is done.
  assert_eq!([&*rows[0][2], &*rows[0][12]], ["no", "The list was not saved."]);
  assert_eq!(rows[0][4], "-");
}

#[test]
fn prove_computer_goes_on_after_an_app_that_does_not_start() {
  let (exit, said) = by_hand(&["3", "--times", "2"]);
  assert_eq!(exit, Some(1), "{said}");
  let (_, rows) = written_table(&said);
  assert_eq!([&*rows[0][2], &*rows[0][3]], ["0 of 2", "-"], "{said}");
  // Somebody can be using it while the tests run.
  let why = ["Calculator did not start.", "Calculator was open."];
  assert!(why.iter().any(|why| rows[0][12].contains(why)), "{said}");
  let has_warned = said.contains("Open nothing in Calculator");
  assert_eq!(has_warned, rows[0][12].contains(why[0]), "{said}");
}

#[test]
#[ignore = "takes the mouse and the keyboard of whoever sits there"]
fn live_prove_computer_does_the_three_scripted_tasks() {
  let (exit, said, trouble) = program_with(&["computer", "deepseek", "--fake", "--yes"], &[]);
  let (_, rows) = written_table(&said);
  let done: Vec<_> = rows.iter().map(|row| [&*row[0], &*row[2]]).collect();
  assert_eq!(done, [["1", "yes"], ["6", "yes"], ["7", "yes"]], "{said}{trouble}");
  assert_eq!(exit, Some(0));
}
