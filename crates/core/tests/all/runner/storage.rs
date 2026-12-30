use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

use simpleharness_core::storage;
use simpleharness_core::work::Work;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::data_folder::{Before, FILE, Home, Mark, Place};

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

#[tokio::test]
async fn storage_is_not_worked_in_before_that_is_noted() {
  let all = tempfile::tempdir().unwrap();
  let [home, old, new] = ["home", "old", "new"].map(|name| all.path().join(name));
  for folder in [&old, &new] {
    Work::open(folder, means(Arc::new(OfSettings)))
      .await
      .unwrap()
      .close()
      .await;
  }
  let place = Place {
    folder: new.clone(),
    before: Some(Before {
      folder: old.clone(),
      mark: Mark::of(&old).unwrap(),
    }),
    ..Place::default()
  };
  let own = Home::new(&home, None);
  own.write(&place).unwrap();
  // As on a full disk: the small file can be read and not written.
  let blocks = home.join("data-folder.new");
  fs::create_dir(&blocks).unwrap();
  let why = Work::open(&new, means_in(&home)).await.err().unwrap();
  assert_eq!(why.key, "storage.not_begun");
  assert_eq!(own.read().unwrap().unwrap(), place);

  fs::remove_dir(&blocks).unwrap();
  let work = Work::open(&new, means_in(&home)).await.unwrap();
  assert!(own.read().unwrap().unwrap().is_begun);
  work.close().await;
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
