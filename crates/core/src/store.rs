use std::any::Any;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, Transaction, TransactionBehavior};
use simpleharness_link::data_folder::DATABASE;
use simpleharness_link::local::NOT_OURS;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::sync::{mpsc, oneshot};
use url::Url;

use crate::agent::chat;
use crate::scripts::trust;
use crate::work::remembered;
use crate::{conversation, settings, worktrees};

/// A version that has been released is never changed: the next one is added, which also moves what is there.
const VERSIONS: &[&[&str]] = &[
  &[conversation::TABLES, chat::TABLES, settings::TABLES, remembered::TABLES],
  &[conversation::TURNS],
  &[conversation::WAITING],
  &[conversation::UNTOLD],
  &[conversation::LATER],
  &[trust::TABLES],
  &[worktrees::table::TABLES],
  &[worktrees::of_helpers::TABLES],
  &[trust::EACH_VERSION],
  &[trust::SECRETS],
  &[conversation::GOALS],
  &[conversation::LABELS],
  &[conversation::BETWEEN],
  &[conversation::SUGGESTIONS],
  &[conversation::WINDOWS],
  &[conversation::SERVERS],
  &[conversation::WRITTEN],
  &[worktrees::of_chats::TABLES],
  &[conversation::ENTERED],
];
/// Another program may look into the file, and that can hold it for a moment.
const PATIENCE: Duration = Duration::from_secs(10);
const KEPT_READERS: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
  #[error("{}", self.told())]
  Open { file: PathBuf, source: rusqlite::Error },
  #[error("{}", self.told())]
  Newer { file: PathBuf },
  #[error("{}", self.told())]
  NotOurs { file: PathBuf },
  #[error("{}", self.told())]
  Failed(#[from] rusqlite::Error),
  #[error("{}", self.told())]
  Broken,
}

impl StoreError {
  pub fn told(&self) -> Told {
    match self {
      Self::Open { file, source } => {
        let file = file.display().to_string();
        told!("database.not_opened", file, why = source.to_string())
      }
      Self::Newer { file } => told!("database.newer", file = file.display().to_string()),
      Self::NotOurs { file } => {
        let folder = file.parent().unwrap_or(file).display().to_string();
        told!("data_folder.no_data", folder)
      }
      Self::Failed(error) => told!("database.not_used", why = error.to_string()),
      Self::Broken => told!("database.fault"),
    }
  }
}

/// SQLite tells a second writer that the database is locked, so one thread does all the writing.
type Job = Box<dyn FnOnce(&mut Connection) + Send>;

pub struct Store {
  file: PathBuf,
  /// `None` only while this is dropped.
  jobs: Option<mpsc::UnboundedSender<Job>>,
  writer: Option<JoinHandle<()>>,
  readers: Mutex<Vec<Connection>>,
}

impl Store {
  /// It blocks for a moment.
  pub fn open(file: &Path) -> Result<Self, StoreError> {
    let failed = |source| StoreError::Open {
      file: file.into(),
      source,
    };
    if fs::metadata(file).is_ok_and(|file| file.len() > 0) && holds(file).map_err(failed)? == Holds::SomethingElse {
      return Err(StoreError::NotOurs { file: file.into() });
    }
    let mut connection = Connection::open(file).map_err(failed)?;
    prepare(&connection).map_err(failed)?;
    let found: u32 = connection
      .query_row("PRAGMA user_version", [], |row| row.get(0))
      .map_err(failed)?;
    let versions = (1u32..).zip(VERSIONS);
    if found as usize > VERSIONS.len() {
      return Err(StoreError::Newer { file: file.into() });
    }
    for (version, tables) in versions.skip(found as usize) {
      let step = connection.transaction().map_err(failed)?;
      tables
        .iter()
        .try_for_each(|tables| step.execute_batch(tables))
        .map_err(failed)?;
      step.pragma_update(None, "user_version", version).map_err(failed)?;
      step.commit().map_err(failed)?;
    }

    let (jobs, mut waiting) = mpsc::unbounded_channel::<Job>();
    let writer = thread::Builder::new()
      .name("database".into())
      .spawn(move || {
        while let Some(job) = waiting.blocking_recv() {
          job(&mut connection);
        }
      })
      .map_err(|error| failed(rusqlite::Error::ToSqlConversionFailure(error.into())))?;
    Ok(Self {
      file: file.into(),
      jobs: Some(jobs),
      writer: Some(writer),
      readers: Mutex::default(),
    })
  }

  /// Whoever stops waiting does not stop it. A power cut can still take the last moment of what was saved.
  /// `work` does nothing but use the database: until it is over, everybody else waits.
  pub async fn write<T: Send + 'static>(
    &self,
    work: impl FnOnce(&Transaction) -> rusqlite::Result<T> + Send + 'static,
  ) -> Result<T, StoreError> {
    let write = move |connection: &mut Connection| {
      let change = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
      let made = work(&change)?;
      change.commit()?;
      Ok(made)
    };
    self.hand_in(write).await
  }

  /// Otherwise the write-ahead log has what was deleted for as long as the runner is there. If somebody reads all the
  /// time, this gives up after a while.
  pub async fn clear_log(&self) -> Result<(), StoreError> {
    let clear = |connection: &mut Connection| connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    self.hand_in(clear).await
  }

  async fn hand_in<T: Send + 'static>(
    &self,
    work: impl FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
  ) -> Result<T, StoreError> {
    let (done, result) = oneshot::channel();
    let job: Job = Box::new(move |connection| {
      let result = catch_unwind(AssertUnwindSafe(|| work(connection))).map_err(broken);
      let _ = done.send(result.and_then(|result| result.map_err(StoreError::Failed)));
    });
    let jobs = self.jobs.as_ref().ok_or(StoreError::Broken)?;
    jobs.send(job).map_err(|_| StoreError::Broken)?;
    result.await.map_err(|_| StoreError::Broken)?
  }

  pub async fn read<T: Send + 'static>(
    &self,
    work: impl FnOnce(&Connection) -> rusqlite::Result<T> + Send + 'static,
  ) -> Result<T, StoreError> {
    let kept = self.readers().pop();
    let file = self.file.clone();
    let read = tokio::task::spawn_blocking(move || {
      let mut reader = match kept {
        Some(reader) => reader,
        None => reader(&file)?,
      };
      let look = || {
        // One state for all that is looked up, whatever is written meanwhile.
        let state = reader.transaction()?;
        work(&state)
      };
      let result = catch_unwind(AssertUnwindSafe(look)).map_err(broken)?;
      Ok::<_, StoreError>((reader, result?))
    });
    let (reader, result) = read.await.map_err(|_| StoreError::Broken)??;
    let mut readers = self.readers();
    if readers.len() < KEPT_READERS {
      readers.push(reader);
    }
    Ok(result)
  }

  fn readers(&self) -> std::sync::MutexGuard<'_, Vec<Connection>> {
    self.readers.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl Drop for Store {
  fn drop(&mut self) {
    // First, for SQLite only clears its log away when the last connection to close can write. Until then the log also
    // has what was deleted.
    self.readers().clear();
    self.jobs = None;
    if let Some(writer) = self.writer.take()
      && writer.thread().id() != thread::current().id()
    {
      let _ = writer.join();
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holds {
  Nothing,
  OurTables,
  SomethingElse,
}

/// It writes nothing into the file. Only if that has a log SQLite can put its index of the log beside it.
fn holds(file: &Path) -> rusqlite::Result<Holds> {
  let mut log = file.as_os_str().to_owned();
  log.push("-wal");
  let has_a_log = fs::metadata(log).is_ok_and(|log| log.len() > 0);
  let address = std::path::absolute(file)
    .ok()
    .and_then(|file| Url::from_file_path(file).ok());
  let connection = match address.filter(|_| !has_a_log) {
    Some(mut address) => {
      address.set_query(Some("immutable=1"));
      let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_URI;
      Connection::open_with_flags(address.as_str(), flags)?
    }
    None => reader(file)?,
  };
  let version: i32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
  let version = usize::try_from(version).unwrap_or_default();
  let found = columns(&connection)?;
  if version == 0 {
    return Ok(match found.is_empty() {
      true => Holds::Nothing,
      false => Holds::SomethingElse,
    });
  }
  let ours = Connection::open_in_memory()?;
  // What a newer version still has of the later tables is not known here.
  let known = if version > VERSIONS.len() { 1 } else { version };
  for tables in VERSIONS[..known].iter().copied().flatten() {
    ours.execute_batch(tables)?;
  }
  Ok(match columns(&ours)?.is_subset(&found) {
    true => Holds::OurTables,
    false => Holds::SomethingElse,
  })
}

fn columns(connection: &Connection) -> rusqlite::Result<HashSet<(String, String)>> {
  let all = "SELECT m.name, c.name FROM sqlite_master m JOIN pragma_table_info(m.name) c WHERE m.type = 'table'";
  let mut all = connection.prepare(all)?;
  let all = all.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
  all.collect()
}

/// The end of the program is the answer, see [`Local::holds_data`](simpleharness_link::local::Local::holds_data).
pub fn checks(folder: Option<OsString>) -> ExitCode {
  let Some(folder) = folder else { return ExitCode::from(2) };
  match holds(&Path::new(&folder).join(DATABASE)) {
    Ok(Holds::OurTables) => ExitCode::SUCCESS,
    Ok(_) => ExitCode::from(NOT_OURS as u8),
    Err(rusqlite::Error::SqliteFailure(error, _))
      if matches!(error.code, ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) =>
    {
      ExitCode::from(NOT_OURS as u8)
    }
    Err(_) => ExitCode::FAILURE,
  }
}

fn prepare(connection: &Connection) -> rusqlite::Result<()> {
  connection.busy_timeout(PATIENCE)?;
  connection.pragma_update(None, "journal_mode", "WAL")?;
  // With the write-ahead log this never leaves a broken file. FULL would wait for the disk with every entry of a chat.
  connection.pragma_update(None, "synchronous", "NORMAL")?;
  // Without this SQLite only forgets where a deleted text was, and leaves it in the file.
  connection.pragma_update(None, "secure_delete", true)?;
  connection.pragma_update(None, "foreign_keys", true)
}

fn reader(file: &Path) -> rusqlite::Result<Connection> {
  let reader = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
  reader.busy_timeout(PATIENCE)?;
  Ok(reader)
}

fn broken(_: Box<dyn Any + Send>) -> StoreError {
  // The panic itself is in the log already.
  StoreError::Broken
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;
  use std::sync::atomic::{AtomicBool, Ordering};

  use futures_util::future::join_all;
  use rusqlite::params;

  use super::*;

  async fn sample() -> (tempfile::TempDir, Arc<Store>) {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(&folder.path().join("a.db")).unwrap();
    let table = "CREATE TABLE sample (chat INTEGER, number INTEGER, text TEXT, PRIMARY KEY (chat, number)) STRICT";
    store.write(move |change| change.execute_batch(table)).await.unwrap();
    (folder, Arc::new(store))
  }

  async fn add(store: &Store, chat: u32, number: u32) -> Result<usize, StoreError> {
    let text = "x".repeat(500);
    store
      .write(move |change| change.execute("INSERT INTO sample VALUES (?, ?, ?)", params![chat, number, text]))
      .await
  }

  async fn count(store: &Store) -> u32 {
    let count = store.read(|look| look.query_row("SELECT count(*) FROM sample", [], |row| row.get(0)));
    count.await.unwrap()
  }

  #[tokio::test(flavor = "multi_thread")]
  async fn store_is_never_locked_for_ten_chats_at_once() {
    let (folder, store) = sample().await;
    let is_over = Arc::new(AtomicBool::new(false));
    let chats = (0..10).map(|chat| {
      let (store, is_over) = (store.clone(), is_over.clone());
      tokio::spawn(async move {
        let mut written = 0;
        while written == 0 || !is_over.load(Ordering::Relaxed) {
          add(&store, chat, written).await.unwrap();
          written += 1;
        }
        written
      })
    });
    let chats: Vec<_> = chats.collect();
    let readers = (0..4).map(|_| {
      let (store, is_over) = (store.clone(), is_over.clone());
      tokio::spawn(async move {
        let mut last = 0;
        while !is_over.load(Ordering::Relaxed) {
          let now = count(&store).await;
          assert!(now >= last, "it had {last}, and then {now}");
          last = now;
        }
      })
    });
    let readers: Vec<_> = readers.collect();

    let file = folder.path().join("a.db");
    let other_program = tokio::task::spawn_blocking(move || {
      let mut other = Connection::open(file).unwrap();
      // Ten chats that write without a pause leave it little room.
      other.busy_timeout(10 * PATIENCE).unwrap();
      for _ in 0..20 {
        let hold = other.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
        thread::sleep(Duration::from_millis(5));
        hold.rollback().unwrap();
        thread::sleep(Duration::from_millis(20));
      }
    });
    other_program.await.unwrap();
    is_over.store(true, Ordering::Relaxed);
    for reader in join_all(readers).await {
      reader.unwrap();
    }
    let written = join_all(chats).await.into_iter().map(Result::unwrap);
    assert_eq!(count(&store).await, written.sum::<u32>());
  }

  #[tokio::test]
  async fn store_changes_everything_or_nothing() {
    let (_folder, store) = sample().await;
    add(&store, 1, 1).await.unwrap();
    let twice = store.write(|change| {
      change.execute("INSERT INTO sample VALUES (1, 2, '')", [])?;
      change.execute("INSERT INTO sample VALUES (1, 1, '')", [])
    });
    assert!(matches!(twice.await, Err(StoreError::Failed(_))));
    assert_eq!(count(&store).await, 1);

    let broken = store.write(|change| -> rusqlite::Result<()> {
      change.execute("INSERT INTO sample VALUES (1, 3, '')", [])?;
      panic!("on purpose")
    });
    assert!(matches!(broken.await, Err(StoreError::Broken)));
    assert_eq!(count(&store).await, 1);
    add(&store, 1, 2).await.unwrap();
  }

  #[tokio::test]
  async fn store_leaves_nothing_of_what_was_deleted_in_the_file() {
    let (folder, store) = sample().await;
    // Longer than a page as well, for that lies elsewhere.
    for (chat, times) in [(1, 1), (1, 2000), (2, 1)] {
      let text = format!("secret{chat} ").repeat(times);
      let add = move |change: &Transaction| {
        change.execute("INSERT INTO sample VALUES (?, ?, ?)", params![chat, times as u32, text])
      };
      store.write(add).await.unwrap();
    }
    let delete = |change: &Transaction| change.execute("DELETE FROM sample WHERE chat = 1", []);
    assert_eq!(store.write(delete).await.unwrap(), 2);
    // A connection that has read is open now, and must not keep the log from being cleared.
    assert_eq!(count(&store).await, 1);
    drop(Arc::into_inner(store).unwrap());

    let files: Vec<_> = std::fs::read_dir(folder.path()).unwrap().map(Result::unwrap).collect();
    let [file] = &files[..] else {
      panic!("SQLite has left something beside its file: {files:?}")
    };
    let bytes = std::fs::read(file.path()).unwrap();
    let has = |words: &[u8]| bytes.windows(words.len()).any(|found| found == words);
    assert!(has(b"secret2") && !has(b"secret1"));
  }

  #[tokio::test]
  async fn store_cannot_be_changed_by_reading() {
    let (_folder, store) = sample().await;
    let sly = store.read(|look| look.execute("INSERT INTO sample VALUES (1, 1, '')", []));
    assert!(sly.await.is_err());
    assert_eq!(count(&store).await, 0);
  }

  #[tokio::test]
  async fn store_finishes_what_it_was_given_and_opens_again() {
    let (folder, store) = sample().await;
    for number in 0..50 {
      let mut write = Box::pin(add(&store, 1, number));
      let begun = futures_util::poll!(&mut write);
      assert!(!matches!(begun, std::task::Poll::Ready(Err(_))));
    }
    let store = Arc::into_inner(store).unwrap();
    tokio::task::spawn_blocking(move || drop(store)).await.unwrap();

    let file = folder.path().join("a.db");
    assert_eq!(count(&Store::open(&file).unwrap()).await, 50);
    let newer = Connection::open(&file).unwrap();
    newer.pragma_update(None, "user_version", 1000).unwrap();
    drop(newer);
    assert!(matches!(Store::open(&file), Err(StoreError::Newer { .. })));
  }
}
