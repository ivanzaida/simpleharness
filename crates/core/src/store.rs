//! The one database of the runner: its chats and its settings.
//!
//! SQLite lets one write at a time and tells a second one that the database is locked. So nobody writes but one thread
//! here, and all others hand it their work and wait for their turn. Reading goes on beside it, on connections of its
//! own: with a write-ahead log neither of the two waits for the other.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, Transaction, TransactionBehavior};
use tokio::sync::{mpsc, oneshot};

use crate::agent::chat;
use crate::work::remembered;
use crate::{conversation, settings};

/// What each version has added to the one before it. A version that has been released is never changed: whoever needs
/// something else adds the next one, which also moves what is there.
const VERSIONS: &[&[&str]] = &[&[conversation::TABLES, chat::TABLES, settings::TABLES, remembered::TABLES]];
/// Somebody may look into the file with a program of their own, and that can hold it for a moment.
const PATIENCE: Duration = Duration::from_secs(10);
/// So many connections stay open for the next to read.
const KEPT_READERS: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
  #[error("the database {} cannot be opened: {source}", file.display())]
  Open { file: PathBuf, source: rusqlite::Error },
  #[error("the database {} was written by a newer version of simpleharness", file.display())]
  Newer { file: PathBuf },
  #[error("the database cannot be used: {0}")]
  Failed(#[from] rusqlite::Error),
  /// Of what was to be done nothing was.
  #[error("a fault in simpleharness kept it from using the database")]
  Broken,
}

/// Work for the thread that writes.
type Job = Box<dyn FnOnce(&mut Connection) + Send>;

pub struct Store {
  file: PathBuf,
  /// `None` only while this is dropped.
  jobs: Option<mpsc::UnboundedSender<Job>>,
  writer: Option<JoinHandle<()>>,
  readers: Mutex<Vec<Connection>>,
}

impl Store {
  /// Opens the file, or makes it, and brings it to this version. It blocks for a moment.
  pub fn open(file: &Path) -> Result<Self, StoreError> {
    let failed = |source| StoreError::Open {
      file: file.into(),
      source,
    };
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
      // Each version as a whole or not at all.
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

  /// Changes something, all of it or nothing. What was given first is done first. When this comes back it is saved, and
  /// a crash no longer takes it away; a power cut can take the last moment. Whoever stops waiting does not stop it.
  ///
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

  /// Takes what was deleted out of the write-ahead log too, which would keep it for as long as the runner is there. If
  /// somebody reads all the time, this gives up after a while, and it is gone when the runner ends.
  pub async fn clear_log(&self) -> Result<(), StoreError> {
    let clear = |connection: &mut Connection| connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    self.hand_in(clear).await
  }

  /// Has it done by the thread that writes, when its turn comes.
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

  /// Looks something up, as it was when it began. It never waits for a write.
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
  /// Waits for what was handed in, so that the file is whole and closed afterwards.
  fn drop(&mut self) {
    // First, for SQLite only clears its log away when the last connection to close is one that can write. Until then the
    // log has everything that was changed, and also what was deleted.
    self.readers().clear();
    self.jobs = None;
    if let Some(writer) = self.writer.take()
      && writer.thread().id() != thread::current().id()
    {
      // A panic of a job was caught there.
      let _ = writer.join();
    }
  }
}

fn prepare(connection: &Connection) -> rusqlite::Result<()> {
  connection.busy_timeout(PATIENCE)?;
  connection.pragma_update(None, "journal_mode", "WAL")?;
  // With the write-ahead log this never leaves a broken file. FULL would wait for the disk with every entry of a chat.
  connection.pragma_update(None, "synchronous", "NORMAL")?;
  // Otherwise SQLite only forgets where it was. Whoever deletes a chat wants its words gone, and a large one takes a few
  // tenths of a second longer for it.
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
  use std::time::Instant;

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

  /// Ten chats write as fast as they can while others read all the time and another program holds the file now and then.
  #[tokio::test(flavor = "multi_thread")]
  async fn store_is_never_locked_for_ten_chats_at_once() {
    const EACH: u32 = 200;
    let (folder, store) = sample().await;
    let writing = Arc::new(AtomicBool::new(true));

    let file = folder.path().join("a.db");
    let go_on = writing.clone();
    let other_program = tokio::task::spawn_blocking(move || {
      let mut other = Connection::open(file).unwrap();
      other.busy_timeout(PATIENCE).unwrap();
      let mut held = 0;
      while go_on.load(Ordering::Relaxed) {
        let hold = other.transaction_with_behavior(TransactionBehavior::Immediate).unwrap();
        thread::sleep(Duration::from_millis(5));
        hold.rollback().unwrap();
        held += 1;
        thread::sleep(Duration::from_millis(20));
      }
      held
    });
    let readers = (0..4).map(|_| {
      let (store, writing) = (store.clone(), writing.clone());
      tokio::spawn(async move {
        let (mut last, mut reads) = (0, 0);
        while writing.load(Ordering::Relaxed) {
          let now = count(&store).await;
          assert!(now >= last, "it had {last}, and then {now}");
          (last, reads) = (now, reads + 1);
        }
        reads
      })
    });
    let readers: Vec<_> = readers.collect();
    let chats = (0..10).map(|chat| {
      let store = store.clone();
      tokio::spawn(async move {
        for number in 0..EACH {
          add(&store, chat, number).await.unwrap();
        }
      })
    });
    let chats: Vec<_> = chats.collect();
    for chat in join_all(chats).await {
      chat.unwrap();
    }
    writing.store(false, Ordering::Relaxed);

    assert!(other_program.await.unwrap() > 0);
    for reads in join_all(readers).await {
      assert!(reads.unwrap() > 0);
    }
    assert_eq!(count(&store).await, 10 * EACH);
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
    // With a connection that has read.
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

  /// What was handed in is saved, also when nobody waits for it any more, and is there the next time.
  #[tokio::test]
  async fn store_finishes_what_it_was_given_and_opens_again() {
    let (folder, store) = sample().await;
    for number in 0..50 {
      let mut write = Box::pin(add(&store, 1, number));
      let begun = futures_util::poll!(&mut write);
      assert!(!matches!(begun, std::task::Poll::Ready(Err(_))));
    }
    let store = Arc::into_inner(store).unwrap();
    let begun = Instant::now();
    tokio::task::spawn_blocking(move || drop(store)).await.unwrap();
    assert!(begun.elapsed() < Duration::from_secs(10));

    let file = folder.path().join("a.db");
    assert_eq!(count(&Store::open(&file).unwrap()).await, 50);
    let newer = Connection::open(&file).unwrap();
    newer.pragma_update(None, "user_version", 1000).unwrap();
    drop(newer);
    assert!(matches!(Store::open(&file), Err(StoreError::Newer { .. })));
  }
}
