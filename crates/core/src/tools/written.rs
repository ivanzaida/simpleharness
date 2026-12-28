use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use super::change::FileChange;
use super::path::plain;

/// One list for the whole runner, for its chats know nothing of each other.
static WATCHED: Mutex<Vec<Weak<Written>>> = Mutex::new(Vec::new());

/// The same for a chat and its helpers.
#[derive(Clone, Default)]
pub(super) struct Writer(Arc<()>);

impl Writer {
  fn is(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }

  /// Has to be told both before and after the files are on the disk, so that nobody finds one there without knowing whose it is.
  pub fn writes(&self, files: &[FileChange]) {
    let mut watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    watched.retain(|written| written.strong_count() > 0);
    for written in watched.iter().filter_map(Weak::upgrade) {
      let of = if written.watcher.is(self) {
        &written.by_us
      } else {
        &written.by_others
      };
      let mut of = of.lock().unwrap_or_else(PoisonError::into_inner);
      of.extend(files.iter().map(|file| spelled(&file.place.full)));
    }
  }

  pub fn watches(&self) -> Arc<Written> {
    let written = Arc::new(Written {
      watcher: self.clone(),
      by_us: Mutex::default(),
      by_others: Mutex::default(),
    });
    let mut watched = WATCHED.lock().unwrap_or_else(PoisonError::into_inner);
    watched.push(Arc::downgrade(&written));
    written
  }
}

/// Only with the tools for files: what a command writes, nobody knows.
pub struct Written {
  watcher: Writer,
  by_us: Mutex<HashSet<String>>,
  by_others: Mutex<HashSet<String>>,
}

impl Written {
  pub fn is_only_by_others(&self, path: &Path) -> bool {
    let path = spelled(path);
    let has = |of: &Mutex<HashSet<String>>| of.lock().unwrap_or_else(PoisonError::into_inner).contains(&path);
    has(&self.by_others) && !has(&self.by_us)
  }
}

fn spelled(path: &Path) -> String {
  plain(path).to_lowercase()
}
