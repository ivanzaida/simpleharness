use std::path::Path;
use std::{fs, io};

use super::super::apps::App;
use super::{FIND, Task, has_text};

const FERRIES: &str = "Ferries from Wyk (Föhr)

06:40, 09:15 and 17:55; on Sundays only 09:15!
Grown-ups 12.50 €, children & dogs 6.25 € - \"return\" costs twice as much.
Ask at <harbour@wyk.example> about cars #2 and #3.";

/// It types into whatever has the focus: that is the empty page, and after `ctrl+s` the name in the dialog.
const WRITE: &str = r#"
const app = computer.open("Notepad");
const win = app.window();
win.type(TEXT);
win.key("ctrl+s");
for (let tries = 0; tries < 20 && app.windows().length < 2; tries++) {
  try { win.waitFor({ text: "nothing has this" }, 0.25); } catch {}
}
const dialog = app.window();
dialog.type(PATH);
dialog.key("enter");
return "written";
"#;

pub struct Write;

impl Task for Write {
  fn name(&self) -> &'static str {
    "Notepad: write a text and save it"
  }

  fn apps(&self, _: &Path) -> Vec<App> {
    vec![App::notepad(None)]
  }

  fn prepare(&self, _: &Path) -> io::Result<()> {
    Ok(())
  }

  fn wants(&self, folder: &Path) -> String {
    let path = folder.join("ferries.txt");
    format!(
      "Write exactly the five lines between the two rows of dashes, the empty one too, and save them as `{}`.\n\n-----\n\
       {FERRIES}\n-----",
      path.display()
    )
  }

  fn judge(&self, folder: &Path, _: &str) -> Result<(), String> {
    has_text(folder, "ferries.txt", FERRIES)
  }

  fn script(&self, folder: &Path) -> Option<String> {
    let path = folder.join("ferries.txt");
    let [text, path] = [FERRIES, &*path.to_string_lossy()].map(|text| serde_json::Value::from(text).to_string());
    Some(format!("{FIND}const TEXT = {text};\nconst PATH = {path};\n{WRITE}"))
  }
}

pub struct Replace;

const LINES: usize = 90;

/// Some of the words are far below what the window shows at first.
fn minutes(day: &str) -> String {
  let line = |number: usize| match number % 13 {
    4 => format!("{number}. The next meeting is on {day}, and on {day} the office is closed.\r\n"),
    9 => format!("{number}. {day}: the northern pier is swept.\r\n"),
    _ => format!("{number}. Nothing was decided about berth {}.\r\n", number * 7 % 60),
  };
  (1..=LINES).map(line).collect()
}

impl Task for Replace {
  fn name(&self) -> &'static str {
    "Notepad: replace a word everywhere"
  }

  fn apps(&self, folder: &Path) -> Vec<App> {
    vec![App::notepad(Some(&folder.join("minutes.txt")))]
  }

  fn prepare(&self, folder: &Path) -> io::Result<()> {
    fs::write(folder.join("minutes.txt"), minutes("Tuesday"))
  }

  fn wants(&self, folder: &Path) -> String {
    format!(
      "The file `{}` is open there. Put `Thursday` everywhere in it where `Tuesday` stands, change nothing else, and save it.",
      folder.join("minutes.txt").display()
    )
  }

  fn judge(&self, folder: &Path, _: &str) -> Result<(), String> {
    let expected = minutes("Thursday").replace("\r\n", "\n");
    has_text(folder, "minutes.txt", &expected)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn prove_computer_wants_the_whole_text_from_notepad() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let judge = |text: &str| {
      fs::write(folder.join("ferries.txt"), text).unwrap();
      Write.judge(folder, "Done.")
    };
    assert!(Write.judge(folder, "Done.").unwrap_err().contains("There is no"));
    assert_eq!(judge(&FERRIES.replace('\n', "\r\n")), Ok(()));
    assert_eq!(judge(&format!("{FERRIES}\r\n")), Ok(()));
    let without_the_last = FERRIES.rsplit_once('\n').unwrap().0;
    let garbled = FERRIES.replace("12.50", "12.5");
    for wrong in ["", without_the_last, &garbled, &FERRIES.replace('ö', "o")] {
      assert!(judge(wrong).is_err(), "{wrong}");
    }
  }

  #[test]
  fn prove_computer_wants_each_word_replaced_and_saved() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    Replace.prepare(folder).unwrap();
    assert!(Replace.judge(folder, "Done.").is_err(), "nobody has saved it");
    let judge = |text: &str| {
      fs::write(folder.join("minutes.txt"), text).unwrap();
      Replace.judge(folder, "Done.")
    };
    let before = minutes("Tuesday");
    assert_eq!(judge(&before.replace("Tuesday", "Thursday")), Ok(()));
    let words = before.matches("Tuesday").count();
    assert!(words > 10);
    assert!(judge(&before.replacen("Tuesday", "Thursday", words - 1)).is_err());
    assert!(judge(&before.replace("Tuesday", "Thursday").replace("Nothing", "nothing")).is_err());
  }
}
