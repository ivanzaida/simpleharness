use std::collections::HashMap;
use std::fs::{self, Metadata};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use crate::tools::Desk;
use crate::tools::list_files::walk::Start;
use crate::tools::log::hash;

const LONGEST_READ: u64 = 4 * 1024 * 1024;
/// Of all files together. All behind that go by their size and time alone.
const MOST_READ: u64 = 512 * 1024 * 1024;

/// What git ignores is not in it, so what a build makes counts for nothing.
#[derive(Clone, Default)]
pub struct Files(HashMap<PathBuf, File>);

#[derive(Clone, PartialEq)]
struct File {
  size: u64,
  changed: Option<SystemTime>,
  text: Option<String>,
}

impl PartialEq for Files {
  /// One that was written again with the same text has not changed.
  fn eq(&self, other: &Self) -> bool {
    let is_same = |(path, file): (&PathBuf, &File)| {
      other.0.get(path).is_some_and(|other| match (&file.text, &other.text) {
        (Some(one), Some(other)) => one == other,
        _ => (file.size, file.changed) == (other.size, other.changed),
      })
    };
    self.0.len() == other.0.len() && self.0.iter().all(is_same)
  }
}

impl File {
  fn of(path: &PathBuf, metadata: &Metadata, known: &Files, read: &AtomicU64) -> Self {
    let (size, changed) = (metadata.len(), metadata.modified().ok());
    let before = known.0.get(path);
    if let Some(before) = before.filter(|before| changed.is_some() && (before.size, before.changed) == (size, changed))
    {
      return before.clone();
    }
    let is_read = size <= LONGEST_READ && read.fetch_add(size, Ordering::Relaxed) + size <= MOST_READ;
    let bytes = is_read.then(|| fs::read(path).ok()).flatten();
    Self {
      size,
      changed,
      text: bytes.map(|bytes| hash(&bytes)),
    }
  }
}

/// `None` if nobody can say it.
pub async fn look(desk: Arc<Desk>, known: Option<Files>) -> Option<Files> {
  let stop = CancellationToken::new();
  let (_stops, walks) = (stop.clone().drop_guard(), stop);
  let looked = spawn_blocking(move || {
    let (known, read) = (known.unwrap_or_default(), AtomicU64::new(0));
    let found = Mutex::new(Files::default());
    let start = Start::of(desk.workspace(), ".", Vec::new(), false).ok()?;
    let missed = start.walk(None, &walks, || {
      |entry| {
        let is_file = entry.file_type().is_some_and(|kind| kind.is_file());
        if let Some(metadata) = is_file.then(|| entry.metadata().ok()).flatten() {
          let path = entry.into_path();
          let file = File::of(&path, &metadata, &known, &read);
          let mut found = found.lock().unwrap_or_else(PoisonError::into_inner);
          found.0.insert(path, file);
        }
      }
    });
    let is_whole = missed.is_ok() && !walks.is_cancelled();
    is_whole.then(|| found.into_inner().unwrap_or_else(PoisonError::into_inner))
  });
  looked.await.ok().flatten()
}
