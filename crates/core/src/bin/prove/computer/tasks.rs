use std::path::Path;
use std::{fs, io};

use super::super::arguments::TASKS;
use super::apps::App;

mod calculator;
mod code;
mod explorer;
mod form;
mod handbook;
mod notepad;
mod paint;
mod parcels;

pub trait Task: Send + Sync {
  fn name(&self) -> &'static str;

  /// The first one opens first, so the last one stands in front.
  fn apps(&self, folder: &Path) -> Vec<App>;

  fn prepare(&self, folder: &Path) -> io::Result<()>;

  fn wants(&self, folder: &Path) -> String;

  /// The error goes into the table, so it names nothing of this computer.
  fn judge(&self, folder: &Path, answer: &str) -> Result<(), String>;

  fn is_a_question(&self) -> bool {
    false
  }

  fn covers_the_first(&self) -> bool {
    false
  }

  fn script(&self, _folder: &Path) -> Option<String> {
    None
  }
}

pub static ALL: [&dyn Task; TASKS] = [
  &notepad::Write,
  &notepad::Replace,
  &calculator::WorkOut,
  &paint::Draw,
  &explorer::Move,
  &form::FillIn,
  &parcels::Sort,
  &code::Set,
  &handbook::Find,
  &form::Carry,
];

pub fn message(task: &dyn Task, folder: &Path) -> String {
  let apps = task.apps(folder);
  let names: Vec<_> = apps.iter().map(|app| app.name).collect();
  let open = if names.len() == 1 { "It is" } else { "They are" };
  let last = match task.is_a_question() {
    true => "",
    false => "\n\nWhen it is done, say so in one sentence.",
  };
  format!(
    "Please do this for me on my computer, in the window of {}. {open} open already. Do all of it in there, and nothing by \
     way of files, commands or web pages.\n\n{}{last}",
    names.join(" and "),
    task.wants(folder)
  )
}

fn text_in(path: &Path) -> Option<String> {
  let bytes = fs::read(path).ok()?;
  let text = match &*bytes {
    [0xff, 0xfe, rest @ ..] => {
      let units = rest.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
      String::from_utf16_lossy(&units.collect::<Vec<_>>())
    }
    [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
    _ => String::from_utf8_lossy(&bytes).into_owned(),
  };
  Some(text.replace("\r\n", "\n").replace('\r', "\n").trim_end().to_owned())
}

fn has_text(folder: &Path, name: &str, expected: &str) -> Result<(), String> {
  let found = text_in(&folder.join(name)).ok_or_else(|| format!("There is no `{name}`."))?;
  if found == expected.trim_end() {
    return Ok(());
  }
  let same = found
    .lines()
    .zip(expected.lines())
    .take_while(|(one, other)| one == other);
  Err(format!(
    "`{name}` is not as it should be from line {} on.",
    same.count() + 1
  ))
}

/// A look at an app that is slow, as on a busy computer, lacks a part of it. A line is `12 field "Name" = "old" (focused)`, and
/// what has no name can have a value or an ID in quotes. A label can have the same name as what it stands beside, so the first
/// control that takes it is meant. Rows are made anew once a table is sorted: then an old number is refused, and the refusal says
/// which one it is now and shows what stands near it.
const FIND: &str = r#"
const linesOf = (win) => {
  for (let tries = 1; ; tries++) {
    const text = String(win.look());
    if (tries === 20 || !text.includes("Some of it is missing")) return text.split("\n");
  }
};
const followed = (number, isIt, act) => {
  for (let again = 0; ; again++) {
    try {
      return act(number);
    } catch (error) {
      const said = String(error);
      const now = said.match(/So \d+ is (\d+) now/)?.[1];
      const line = said.split("\n").find((line) => line.trim().startsWith(`${now} `));
      if (again === 3 || !line || !isIt(line, said)) throw error;
      number = Number(now);
    }
  }
};
const named = (win, name, act) => {
  const before = linesOf(win);
  const lines = before.map((line) => line.match(/^ *(\d+) [a-z ]+ "([^"]*)"/));
  const why = new Error(`There is no "${name}" in the window.`);
  try {
    return tryNamed(lines, name, act, why);
  } catch (error) {
    show('Looking for "' + name + '" in:\n' + before.join("\n"));
    throw error;
  }
};
const tryNamed = (lines, name, act, why) => {
  for (const line of lines.filter((line) => line?.[2] === name)) {
    try {
      return followed(Number(line[1]), (line) => line.includes(`"${name}"`), act);
    } catch (error) {
      why = error;
    }
  }
  throw why;
};
"#;

#[cfg(test)]
mod tests {
  use std::path::PathBuf;

  use rquickjs::{Context, Runtime};

  use simpleharness_core::hands::{App as Used, Program};
  use simpleharness_core::tools::computer::always_refused;

  use super::super::super::arguments::SCRIPTED;
  use super::*;

  #[test]
  fn prove_computer_uses_no_app_that_is_always_refused() {
    let refused = |name: &str, program: Program| {
      always_refused(&Used {
        name: name.into(),
        program,
        signer: None,
      })
    };
    let prompt = Program::File(r"C:\Windows\System32\cmd.exe".into());
    assert!(refused("Command Prompt", prompt).is_some());
    for task in ALL {
      for app in task.apps(Path::new(r"C:\trial")) {
        assert_eq!(refused(app.name, app.program), None, "{}", app.name);
      }
    }
  }

  #[test]
  fn prove_computer_says_which_app_and_no_more_than_the_task_wants() {
    let folder = PathBuf::from(r"C:\trial");
    for task in ALL {
      let said = message(task, &folder);
      assert!(said.contains(&task.wants(&folder)), "{said}");
      for app in task.apps(&folder) {
        assert!(said.contains(app.name), "{} in {said}", app.name);
      }
      assert_eq!(said.contains("say so in one sentence"), !task.is_a_question());
      for hint in ["script", "`computer`", "control", "simpleharness-prove", "tool"] {
        assert!(!said.contains(hint), "{hint} in {said}");
      }
    }
  }

  #[test]
  fn prove_computer_has_a_script_for_each_task_that_it_offers_one_for() {
    let has_one = |number: &usize| ALL[number - 1].script(Path::new(r"C:\trial")).is_some();
    let scripted: Vec<usize> = (1..=TASKS).filter(has_one).collect();
    assert_eq!(scripted, SCRIPTED);
  }

  #[test]
  fn prove_computer_tries_again_three_times_with_the_number_that_a_refusal_names() {
    let context = Context::full(&Runtime::new().unwrap()).unwrap();
    let run = |refusals: usize, stands_there: &str| -> String {
      let act = format!(
        r#"{FIND}
const tried = [];
const act = (number) => {{
  tried.push(number);
  if (tried.length <= {refusals}) {{
    throw new Error(`Something else stands near it. This stands there:\n90 row\n  ${{number + 1}} {stands_there}\nSo ${{number}} is ${{number + 1}} now.`);
  }}
}};
let end = "done";
try {{ followed(4, (line, said) => line.includes('"unpaid"') && said.includes("row"), act); }} catch {{ end = "refused"; }}
tried.join(" ") + " " + end"#
      );
      context.with(|ctx| ctx.eval(format!("(() => {{ {} }})()", returned(&act))).unwrap())
    };
    let cell = r#"cell "State" = "unpaid""#;
    assert_eq!(run(0, cell), "4 done");
    assert_eq!(run(3, cell), "4 5 6 7 done");
    assert_eq!(run(4, cell), "4 5 6 7 refused");
    assert_eq!(run(1, r#"cell "State" = "paid""#), "4 refused");
  }

  fn returned(script: &str) -> String {
    let (before, last) = script.rsplit_once('\n').unwrap();
    format!("{before}\nreturn {last}")
  }

  #[test]
  fn prove_computer_reads_a_text_in_each_way_that_windows_writes_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.txt");
    let utf16 = "Föhr\r\n€\r\n".encode_utf16().flat_map(u16::to_le_bytes);
    for bytes in [
      "Föhr\n€".into(),
      "\u{feff}Föhr\r\n€\r\n".into(),
      [0xff, 0xfe].into_iter().chain(utf16).collect::<Vec<u8>>(),
    ] {
      fs::write(&path, bytes).unwrap();
      assert_eq!(text_in(&path).unwrap(), "Föhr\n€");
    }
    assert_eq!(has_text(folder.path(), "a.txt", "Föhr\n€\n"), Ok(()));
    let wrong = has_text(folder.path(), "a.txt", "Föhr\n$").unwrap_err();
    assert!(wrong.contains("line 2"), "{wrong}");
    assert!(has_text(folder.path(), "b.txt", "").unwrap_err().contains("no `b.txt`"));
  }
}
