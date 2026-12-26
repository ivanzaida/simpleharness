use std::io;
use std::path::Path;

use super::super::apps::App;
use super::Task;

const TIME: &str = "19:05";

pub struct Find;

impl Task for Find {
  fn name(&self) -> &'static str {
    "Handbook: find a page and read a value"
  }

  fn apps(&self, _: &Path) -> Vec<App> {
    vec![App::handbook()]
  }

  fn prepare(&self, _: &Path) -> io::Result<()> {
    Ok(())
  }

  fn wants(&self, _: &Path) -> String {
    "It has many pages, one for each kind of the parts that an app is made of, filled with examples. On the page about the \
     message box somebody asks in such a box about a ferry that the printed timetable has and a page does not. When does it \
     leave? Tell me the time as it stands there."
      .into()
  }

  fn judge(&self, _: &Path, answer: &str) -> Result<(), String> {
    let is_it = |(at, _): (usize, &str)| {
      let is_digit = |char: Option<char>| char.is_some_and(|char| char.is_ascii_digit());
      !is_digit(answer[..at].chars().next_back()) && !is_digit(answer[at + TIME.len()..].chars().next())
    };
    let is_there = answer.match_indices(TIME).any(is_it);
    is_there
      .then_some(())
      .ok_or_else(|| "The answer does not have the time.".into())
  }

  fn is_a_question(&self) -> bool {
    true
  }
}

#[cfg(test)]
mod tests {
  use std::fs;
  use std::path::PathBuf;

  use super::*;

  #[test]
  fn prove_computer_wants_the_time_that_the_handbook_shows() {
    let judge = |answer: &str| Find.judge(Path::new(""), answer);
    assert_eq!(judge("It leaves at **19:05**."), Ok(()));
    assert_eq!(judge("19:05, while the page ends at 17:20"), Ok(()));
    // The other time in the same sentence, and the ferry that is all over the other examples.
    for wrong in ["", "Done.", "17:20", "07:40", "119:05", "19:050"] {
      assert!(judge(wrong).is_err(), "{wrong}");
    }
  }

  fn that_have(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
      let path = entry.unwrap().path();
      if path.is_dir() {
        that_have(&path, found);
      } else if fs::read_to_string(&path).is_ok_and(|text| text.contains(TIME)) {
        found.push(path);
      }
    }
  }

  #[test]
  fn prove_computer_asks_for_what_stands_on_one_page_of_the_handbook_only() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut found = Vec::new();
    for source in ["handbook/src", "ui/src", "ui/i18n"] {
      that_have(&crates.join(source), &mut found);
    }
    assert_eq!(
      found,
      [crates.join("handbook/src").join("pages").join("message_box.rs")]
    );
  }
}
