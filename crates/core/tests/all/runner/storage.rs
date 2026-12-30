use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::sync::Arc;

use rusqlite::Connection;
use simpleharness_core::storage;
use simpleharness_core::work::Work;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::data_folder::{Before, CHECKS, DATABASE, FILE, Home, Mark, Place};

use super::near::until;
use super::{Means, means};

fn means_in(home: &Path) -> Means {
  Means {
    storage: Some(storage::Means {
      home: home.into(),
      opens_the_app: Arc::new(|| io::Result::Ok(())),
    }),
    ..means(Arc::new(OfSettings))
  }
}

async fn has_been_worked_in(folders: &[&Path]) {
  for folder in folders {
    let work = Work::open(folder, means(Arc::new(OfSettings))).await.unwrap();
    work.close().await;
    drop(work);
    // Its log stays if the last to let go of the database could only read.
    let has_no_log = || {
      let _ = Connection::open(folder.join(DATABASE))
        .and_then(|database| database.execute_batch("SELECT * FROM sqlite_schema"));
      !folder.join(format!("{DATABASE}-wal")).exists()
    };
    until(has_no_log).await;
  }
}

#[tokio::test]
async fn storage_is_not_worked_in_before_that_is_noted() {
  for can_be_noted in [false, true] {
    let all = tempfile::tempdir().unwrap();
    let [home, old, new] = ["home", "old", "new"].map(|name| all.path().join(name));
    has_been_worked_in(&[&old, &new]).await;
    let place = Place {
      folder: new.clone(),
      before: Some(Before {
        folder: old.clone(),
        mark: Mark::of(&old).unwrap(),
        database: storage::database_in(&new).unwrap(),
      }),
      ..Place::default()
    };
    let own = Home::new(&home, None);
    own.write(&place).unwrap();
    if can_be_noted {
      let work = Work::open(&new, means_in(&home)).await.unwrap();
      assert!(own.read().unwrap().unwrap().is_begun);
      work.close().await;
    } else {
      // As on a full disk: the small file can be read and not written.
      fs::create_dir(home.join("data-folder.new")).unwrap();
      let why = Work::open(&new, means_in(&home)).await.err().unwrap();
      assert_eq!(why.key, "storage.not_begun");
      assert_eq!(own.read().unwrap().unwrap(), place);
    }
  }
}

#[tokio::test]
async fn storage_with_another_database_than_the_copied_one_is_neither_begun_nor_made() {
  let all = tempfile::tempdir().unwrap();
  let [home, old, new] = ["home", "old", "new"].map(|name| all.path().join(name));
  has_been_worked_in(&[&old, &new]).await;
  let own = Home::new(&home, None);
  let database = new.join(DATABASE);
  let copied = storage::database_in(&new).unwrap();
  let mut place = Place {
    folder: new.clone(),
    before: Some(Before {
      folder: old.clone(),
      mark: Mark::of(&old).unwrap(),
      database: copied.clone(),
    }),
    ..Place::default()
  };
  let is_refused = async |place: &Place| {
    own.write(place).unwrap();
    let why = Work::open(&new, means_in(&home)).await.err().unwrap();
    assert_eq!(why.key, "storage.another_database");
    assert_eq!(own.read().unwrap().as_ref(), Some(place));
  };
  let mut another = fs::read(&database).unwrap();
  *another.last_mut().unwrap() ^= 1;
  fs::write(&database, &another).unwrap();
  is_refused(&place).await;
  assert_eq!(fs::read(&database).unwrap(), another);

  fs::remove_file(&database).unwrap();
  is_refused(&place).await;
  place.is_begun = true;
  is_refused(&place).await;
  assert!(!database.exists());
  assert!(old.join(DATABASE).exists());
}

#[tokio::test]
async fn storage_without_a_small_file_is_worked_in_all_the_same() {
  let all = tempfile::tempdir().unwrap();
  let home = all.path().join("home");
  fs::create_dir(&home).unwrap();
  fs::write(home.join(FILE), "damaged").unwrap();
  let work = Work::open(&all.path().join("data"), means_in(&home)).await;
  assert!(work.is_err(), "what cannot be read is not guessed");
  fs::remove_file(home.join(FILE)).unwrap();
  fs::create_dir(home.join("data-folder.new")).unwrap();
  let work = Work::open(&all.path().join("data"), means_in(&home)).await.unwrap();
  assert!(!home.join(FILE).exists());
  work.close().await;
}

#[tokio::test]
async fn storage_with_a_damaged_database_loses_nothing() {
  let folder = tempfile::tempdir().unwrap();
  let turn = folder.path().join("turns/1/picture.png");
  fs::create_dir_all(turn.parent().unwrap()).unwrap();
  fs::write(&turn, "picture").unwrap();
  let database = folder.path().join("simpleharness.db");
  fs::write(&database, "damaged, and longer than the head of a database: ".repeat(9)).unwrap();
  let before = fs::read(&database).unwrap();
  assert!(Work::open(folder.path(), means(Arc::new(OfSettings))).await.is_err());
  assert_eq!(fs::read(&database).unwrap(), before);
  assert!(turn.exists());
}

fn checks(folder: &Path) -> ExitStatus {
  let mut runner = Command::new(env!("CARGO_BIN_EXE_simpleharness-runner"));
  runner.arg(CHECKS).arg(folder).status().unwrap()
}

#[tokio::test]
async fn storage_with_the_database_of_another_program_is_neither_taken_nor_touched() {
  let all = tempfile::tempdir().unwrap();
  let ours = all.path().join("ours");
  let work = Work::open(&ours, means(Arc::new(OfSettings))).await.unwrap();
  assert!(checks(&ours).success(), "also while its tables are only in the log");
  work.close().await;
  drop(work);
  assert!(checks(&ours).success());

  let version: u32 = Connection::open(ours.join(DATABASE))
    .and_then(|ours| ours.query_row("PRAGMA user_version", [], |row| row.get(0)))
    .unwrap();
  for (name, version, tables) in [
    ("as new as ours", version, "CREATE TABLE notes (text TEXT);"),
    ("newer than ours", version + 1, "CREATE TABLE notes (text TEXT);"),
    (
      "with a table of the same name",
      version,
      "CREATE TABLE chats (id INTEGER);",
    ),
    ("without a version", 0, "CREATE TABLE notes (text TEXT);"),
  ] {
    let folder = all.path().join(name);
    let turn = folder.join("turns/1/picture.png");
    fs::create_dir_all(turn.parent().unwrap()).unwrap();
    fs::write(&turn, "picture").unwrap();
    let database = Connection::open(folder.join(DATABASE)).unwrap();
    database.execute_batch(tables).unwrap();
    database.pragma_update(None, "user_version", version).unwrap();
    drop(database);
    let before = fs::read(folder.join(DATABASE)).unwrap();
    assert_eq!(checks(&folder).code(), Some(3), "{name}");
    let why = Work::open(&folder, means(Arc::new(OfSettings))).await.err().unwrap();
    assert_eq!(why.key, "data_folder.no_data", "{name}");
    assert_eq!(fs::read(folder.join(DATABASE)).unwrap(), before, "{name}");
    assert!(turn.exists(), "{name}");
    let names = fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name());
    assert!(names.into_iter().all(|name| !name.to_string_lossy().contains(".db-")));
  }
}
