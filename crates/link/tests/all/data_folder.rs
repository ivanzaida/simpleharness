use std::fs;
use std::path::{Path, PathBuf};

use simpleharness_link::data_folder::{
  Before, DATABASE, FILE, Filled, Home, Mark, Missing, Place, could_hold_data, holds_data, within,
};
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
  fs::write(folder.join(DATABASE), database()).unwrap();
}

fn database() -> Vec<u8> {
  let mut head = b"SQLite format 3\0".to_vec();
  head.resize(100, 0);
  head[63] = 1;
  head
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
  assert_eq!(could_hold_data(&nothing).count(), 0);
  assert!(pc.home().find().is_err());
  assert!(could_hold_data(&away).eq([away.clone()]));
  pc.home().choose(&away).unwrap();
  assert_eq!(pc.home().find().unwrap(), away);
}

#[test]
fn data_folder_can_be_chosen_by_the_folder_around_it() {
  let pc = Pc::new();
  let drive = pc.program.join("drive");
  has_data(&within(&drive));
  assert!(could_hold_data(&drive).eq([within(&drive)]));
  assert!(could_hold_data(&drive.join("simpleharness")).eq([within(&drive)]));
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
  let mark = Mark::of(&old).unwrap();
  let before = Before {
    folder: old.clone(),
    mark,
    database: String::new(),
  };
  let mut place = Place {
    folder: new.clone(),
    is_begun: false,
    before: Some(before),
    filled: Some(Filled {
      folder: new.clone(),
      disk: mark.disk,
      mark: None,
      stage: "moving-1".into(),
      is_copied: true,
      rights: None,
      made: vec![new.clone()],
    }),
    not_moved: None,
  };
  pc.home().write(&place).unwrap();
  assert_eq!(pc.home().find().unwrap(), old);
  let now = pc.home().read().unwrap().unwrap();
  let said = now.not_moved.unwrap();
  assert_eq!(said.key, "storage.went_back");
  assert!(said.sentence.contains(&new.display().to_string()), "{}", said.sentence);
  assert!(said.sentence.contains("The new folder was gone"), "{}", said.sentence);
  assert_eq!(now.filled, None);

  place.is_begun = true;
  pc.home().write(&place).unwrap();
  assert!(pc.home().find().is_err());
  assert!(!place.goes_back(Told::said("no")));
  assert!(!holds_data(&new));
}

#[test]
fn data_folder_with_another_folder_in_its_place_is_none_of_ours() {
  let pc = Pc::new();
  let (old, new) = (pc.program.join("old"), pc.program.join("new"));
  has_data(&old);
  has_data(&new);
  let filled = Filled {
    folder: new.clone(),
    disk: Mark::of(&new).unwrap().disk,
    mark: Some(Mark::of(&new).unwrap()),
    stage: "moving-1".into(),
    is_copied: true,
    rights: None,
    made: Vec::new(),
  };
  let place = Place {
    folder: new.clone(),
    before: Some(Before {
      folder: old.clone(),
      mark: Mark::of(&old).unwrap(),
      database: String::new(),
    }),
    filled: Some(filled),
    ..Place::default()
  };
  pc.home().write(&place).unwrap();
  assert_eq!(pc.home().find().unwrap(), new);
  let another_in_its_place = |folder: &Path| {
    fs::rename(folder, folder.with_extension("away")).unwrap();
    has_data(folder);
  };
  another_in_its_place(&new);
  assert_eq!(pc.home().find().unwrap(), old);

  pc.home().write(&place).unwrap();
  another_in_its_place(&old);
  assert!(pc.home().find().is_err());
}

#[test]
fn data_folder_with_a_database_that_is_not_ours_is_not_taken_and_stays_as_it_is() {
  let pc = Pc::new();
  let (ours, other) = (pc.program.join("ours"), pc.program.join("other"));
  has_data(&ours);
  has_data(&other);
  pc.home().choose(&ours).unwrap();
  let mut of_another_program = database();
  of_another_program[63] = 0;
  for file in [vec![], b"notes".to_vec(), vec![7; 200], of_another_program] {
    fs::write(other.join(DATABASE), &file).unwrap();
    assert_eq!(could_hold_data(&other).count(), 0);
    assert_eq!(fs::read(other.join(DATABASE)).unwrap(), file);
    assert_eq!(pc.home().find().unwrap(), ours);
  }
  fs::write(ours.join(DATABASE), "").unwrap();
  let missing = pc.home().find().unwrap_err();
  assert!(matches!(&missing, Missing::Data(folder) if *folder == ours));
  assert_eq!(missing.told().key, "data_folder.no_data");
}

#[test]
fn data_folder_beside_the_program_with_something_else_in_it_is_left_alone() {
  let pc = Pc::new();
  fs::create_dir(pc.beside()).unwrap();
  fs::write(pc.beside().join("notes.txt"), "mine").unwrap();
  assert_eq!(pc.home().find().unwrap(), pc.home);
  assert_eq!(fs::read_dir(pc.beside()).unwrap().count(), 1);
}

#[test]
fn data_folder_with_a_damaged_database_is_not_hidden_by_an_empty_one() {
  let pc = Pc::new();
  fs::create_dir_all(&pc.home).unwrap();
  fs::write(pc.home.join(DATABASE), "damaged").unwrap();
  assert_eq!(pc.home().find().unwrap(), pc.home);
  assert!(!pc.beside().exists());
}

#[test]
fn data_folder_that_is_there_and_empty_is_closed_to_others() {
  use simpleharness_link::data_folder::{make_private, rights, set_rights};
  let pc = Pc::new();
  let (made, shared) = (pc.program.join("made"), pc.program.join("shared"));
  make_private(&made).unwrap();
  fs::create_dir(&shared).unwrap();
  let before = rights(&shared).unwrap();
  make_private(&shared).unwrap();
  // Windows notes by itself that it has passed them on to what is in it.
  assert_eq!(rights(&shared).unwrap().replace("D:PAI", "D:P"), rights(&made).unwrap());
  assert_ne!(rights(&shared).unwrap(), before);
  set_rights(&shared, &before).unwrap();
  assert_eq!(rights(&shared).unwrap(), before);
}

#[test]
fn data_folder_is_noted_also_while_somebody_reads_where_it_is() {
  use std::fs::OpenOptions;
  use std::os::windows::fs::OpenOptionsExt;
  let pc = Pc::new();
  let folder = pc.program.join("data");
  let place = Place {
    folder: folder.clone(),
    ..Place::default()
  };
  pc.home().write(&place).unwrap();
  let file = pc.home().folder().join(FILE);
  // Nobody else may delete it, and so not replace it either.
  let reads = OpenOptions::new().read(true).share_mode(1).open(file).unwrap();
  let lets_go = std::thread::spawn(move || {
    std::thread::sleep(std::time::Duration::from_millis(200));
    drop(reads);
  });
  let begun = Place {
    is_begun: true,
    ..place
  };
  pc.home().write(&begun).unwrap();
  lets_go.join().unwrap();
  assert_eq!(pc.home().read().unwrap(), Some(begun));
}
