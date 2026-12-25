use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};

use tokio::sync::{Mutex as Door, OwnedMutexGuard};
use tokio::task::spawn_blocking;

use super::path::{Same, plain};

/// One for the whole runner, for its chats know nothing of each other. A folder in another one is a place of its own: a
/// worktree lies in its project, and the two do not wait for each other.
static FOLDERS: LazyLock<Mutex<HashMap<Same, Weak<Door<()>>>>> = LazyLock::new(Mutex::default);

/// Held by a call that may change files until it is over.
pub(super) struct Changing {
  _in_chat: OwnedMutexGuard<()>,
  in_folder: Option<OwnedMutexGuard<()>>,
}

impl Changing {
  pub async fn begin(in_chat: Arc<Door<()>>, folder: &Path) -> Self {
    // In this order everywhere, or two could wait for each other.
    let in_chat = in_chat.lock_owned().await;
    Self {
      _in_chat: in_chat,
      in_folder: Some(only_one_in(folder).await),
    }
  }

  /// A person can take a night to answer, and no other chat has to wait for that. What was asked about is looked at anew
  /// after it.
  pub fn lets_others(&mut self) {
    self.in_folder = None;
  }

  pub async fn goes_on(&mut self, folder: &Path) {
    self.in_folder = Some(only_one_in(folder).await);
  }
}

async fn only_one_in(folder: &Path) -> OwnedMutexGuard<()> {
  let (path, name) = (folder.to_owned(), plain(folder));
  let same = spawn_blocking(move || Same::of(&path)).await;
  let same = same.unwrap_or_else(|_| Same::Named(name.to_lowercase()));
  let door = {
    let mut folders = FOLDERS.lock().unwrap_or_else(PoisonError::into_inner);
    folders.retain(|_, door| door.strong_count() > 0);
    let known = folders.get(&same).and_then(Weak::upgrade);
    known.unwrap_or_else(|| {
      let new = Arc::default();
      folders.insert(same, Arc::downgrade(&new));
      new
    })
  };
  door.lock_owned().await
}
