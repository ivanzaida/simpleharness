use std::collections::HashMap;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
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

#[derive(Clone)]
struct File {
  size: u64,
  changed: Option<SystemTime>,
  text: Option<String>,
}

impl Files {
  pub fn changed_since<'a>(&'a self, before: &'a Self) -> impl Iterator<Item = &'a Path> {
    let changed = self.0.iter().filter(|(path, file)| {
      let before = before.0.get(*path);
      before.is_none_or(|before| !file.is_same(before))
    });
    let gone = before.0.keys().filter(|path| !self.0.contains_key(*path));
    changed.map(|(path, _)| path).chain(gone).map(PathBuf::as_path)
  }
}

impl File {
  /// One that was written again with the same text has not changed.
  fn is_same(&self, other: &Self) -> bool {
    match (&self.text, &other.text) {
      (Some(one), Some(other)) => one == other,
      _ => (self.size, self.changed) == (other.size, other.changed),
    }
  }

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
