use std::fs;
use std::path::{Path, PathBuf};

use simpleharness_link::data_folder::{DATABASE, FILE, Filled, Home, Missing, Place, holds_data, within};
use simpleharness_link::told::Told;
use tempfile::TempDir;

struct Pc {
  _all: TempDir,
  home: PathBuf,
  program: PathBuf,
}

impl Pc {
  fn new() -> Self {
    let all = tempfile::tempdir().unwrap();
    let (home, program) = (all.path().join("home"), all.path().join("program"));
    fs::create_dir(&program).unwrap();
    Self {
      _all: all,
      home,
      program,
    }
  }

  fn home(&self) -> Home {
    Home::new(&self.home, Some(&self.program))
  }

  fn beside(&self) -> PathBuf {
    self.program.join("data")
  }
}

fn has_data(folder: &Path) {
  fs::create_dir_all(folder).unwrap();
  fs::write(folder.join(DATABASE), "chats").unwrap();
}

#[test]
fn data_folder_is_beside_the_program_at_first() {
  let pc = Pc::new();
  assert_eq!(pc.home().find().unwrap(), pc.beside());
  assert!(pc.beside().is_dir());
  has_data(&pc.beside());

  let elsewhere = pc.program.with_file_name("another");
  fs::create_dir(&elsewhere).unwrap();
  let installed_again = Home::new(&pc.home, Some(&elsewhere));
  assert_eq!(installed_again.find().unwrap(), pc.beside());
}

#[test]
fn data_folder_stays_where_the_data_were_before() {
  let pc = Pc::new();
  has_data(&pc.home);
  assert_eq!(pc.home().find().unwrap(), pc.home);
  assert_eq!(pc.home().read().unwrap().unwrap().folder, pc.home);
  assert!(!pc.beside().exists());
}

#[test]
fn data_folder_of_a_program_that_is_thrown_away_is_never_beside_it() {
  let pc = Pc::new();
  assert_eq!(Home::new(&pc.home, None).find().unwrap(), pc.home);
}

#[test]
fn data_folder_beside_a_program_in_a_place_nobody_may_write_to_is_the_one_from_before() {
  let pc = Pc::new();
  fs::write(pc.beside(), "a file, so no folder can be made").unwrap();
  assert_eq!(pc.home().find().unwrap(), pc.home);
}

#[test]
fn data_folder_that_is_gone_is_said_and_none_is_begun() {
  let pc = Pc::new();
  has_data(&pc.beside());
  pc.home().find().unwrap();
  let away = pc.program.join("away");
  fs::rename(pc.beside(), &away).unwrap();
  let missing = pc.home().find().unwrap_err();
  assert!(matches!(&missing, Missing::Folder(folder) if *folder == pc.beside()));
  assert!(!pc.beside().exists());

  let nothing = pc.program.join("nothing");
  fs::create_dir(&nothing).unwrap();
  assert_eq!(pc.home().choose(&nothing).unwrap_err().key, "data_folder.no_data");
  assert!(pc.home().find().is_err());
  assert_eq!(pc.home().choose(&away).unwrap(), away);
  assert_eq!(pc.home().find().unwrap(), away);
}

#[test]
fn data_folder_can_be_chosen_by_the_folder_around_it() {
  let pc = Pc::new();
  let drive = pc.program.join("drive");
  has_data(&within(&drive));
  assert_eq!(pc.home().choose(&drive).unwrap(), within(&drive));
  assert_eq!(pc.home().choose(&drive.join("simpleharness")).unwrap(), within(&drive));
}

#[test]
fn data_folder_is_not_guessed_when_the_file_cannot_be_read() {
  let pc = Pc::new();
  has_data(&pc.home);
  for broken in ["", "{", "[]", "{}", r#"{"folder":"data"}"#] {
    fs::write(pc.home.join(FILE), broken).unwrap();
    assert!(matches!(pc.home().find(), Err(Missing::File(_))), "{broken}");
  }
  assert!(!pc.beside().exists());
}

#[test]
fn data_folder_goes_back_only_as_long_as_nobody_has_worked_in_the_new_one() {
  let pc = Pc::new();
  let (old, new) = (pc.program.join("old"), pc.program.join("new"));
  has_data(&old);
  let mut place = Place {
    folder: new.clone(),
    is_begun: false,
    before: Some(old.clone()),
    filled: Some(Filled {
      folder: new.clone(),
      made: vec![new.clone()],
    }),
    not_moved: None,
  };
  pc.home().write(&place).unwrap();
  assert_eq!(pc.home().find().unwrap(), old);
  let now = pc.home().read().unwrap().unwrap();
  assert_eq!(now.not_moved.unwrap().key, "data_folder.new_one_missing");
  assert_eq!(now.filled, place.filled, "what was copied there still has to go");

  place.is_begun = true;
  pc.home().write(&place).unwrap();
  assert!(pc.home().find().is_err());
  assert!(!place.goes_back(Told::said("no")));
  assert!(!holds_data(&new));
}
