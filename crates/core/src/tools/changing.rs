use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use tokio::sync::{Mutex as Door, OwnedMutexGuard};

use super::path::{Identity, plain};

/// One list for the whole runner, for its chats know nothing of each other.
static FOLDERS: Mutex<Vec<Folder>> = Mutex::new(Vec::new());

struct Folder {
  identity: Option<Identity>,
  in_small_letters: String,
  door: Weak<Door<()>>,
}

/// The same for all who work in this folder, by whichever name. A folder in another one is a place of its own: a worktree lies
/// in its project, and the two do not wait for each other. `folder` has to be as the disk spells it.
pub(super) fn door_of(folder: &Path) -> Arc<Door<()>> {
  let (identity, in_small_letters) = (Identity::of(folder), plain(folder).to_lowercase());
  let mut folders = FOLDERS.lock().unwrap_or_else(PoisonError::into_inner);
  folders.retain(|known| known.door.strong_count() > 0);
  // By its name as well: one that was deleted and made again is another one for the disk.
  let is_it =
    |known: &&Folder| known.in_small_letters == in_small_letters || identity.is_some() && known.identity == identity;
  if let Some(door) = folders.iter().find(is_it).and_then(|known| known.door.upgrade()) {
    return door;
  }
  let door = Arc::default();
  folders.push(Folder {
    identity,
    in_small_letters,
    door: Arc::downgrade(&door),
  });
  door
}

/// Held by a call that may change files until it is over.
pub(super) struct Changing {
  _in_chat: OwnedMutexGuard<()>,
  in_folder: Option<OwnedMutexGuard<()>>,
}

impl Changing {
  /// Without the folder if somebody else has it: for a question nobody has to wait.
  pub async fn begin(in_chat: &Arc<Door<()>>, in_folder: &Arc<Door<()>>) -> Self {
    // In this order everywhere, or two could wait for each other.
    let in_chat = in_chat.clone().lock_owned().await;
    Self {
      _in_chat: in_chat,
      in_folder: in_folder.clone().try_lock_owned().ok(),
    }
  }

  pub fn can_change(&self) -> bool {
    self.in_folder.is_some()
  }

  /// A person can take a night to answer, and no other chat has to wait for that. What was asked about is looked at anew
  /// after it.
  pub fn lets_others(&mut self) {
    self.in_folder = None;
  }

  pub async fn waits(&mut self, in_folder: &Arc<Door<()>>) {
    self.in_folder = Some(in_folder.clone().lock_owned().await);
  }
}

#[cfg(test)]
mod tests {
  use std::ffi::OsString;
  use std::fs;
  use std::os::windows::ffi::{OsStrExt, OsStringExt};
  use std::path::PathBuf;
  use std::process::Command;

  use futures_util::FutureExt;
  use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;

  use super::*;
  use crate::tools::path::Workspace;

  /// The same as the long one where a disk keeps no short names.
  fn short(path: &Path) -> PathBuf {
    let long: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut short = vec![0; 1024];
    // SAFETY: the path ends with a zero, and the buffer is as long as is said.
    let length = unsafe { GetShortPathNameW(long.as_ptr(), short.as_mut_ptr(), short.len() as u32) };
    assert!(length > 0);
    OsString::from_wide(&short[..length as usize]).into()
  }

  fn door(folder: &Path) -> Arc<Door<()>> {
    door_of(Workspace::open(folder, &[], None).unwrap().root())
  }

  fn waits(folder: &Path) -> bool {
    let changing = Changing::begin(&Arc::default(), &door(folder)).now_or_never();
    !changing.expect("nobody else is in this chat").can_change()
  }

  #[tokio::test]
  async fn worktree_and_project_wait_for_none_but_those_in_the_same_folder() {
    let place = tempfile::tempdir().unwrap();
    let project = place.path().join("A long name of a project");
    let worktree = project.join(r".simpleharness\worktrees\one");
    let link = place.path().join("link");
    fs::create_dir_all(&worktree).unwrap();
    let made = Command::new("cmd")
      .args(["/c", "mklink", "/J"])
      .args([&link, &project])
      .output();
    assert!(made.unwrap().status.success());

    let ours = door(&project);
    let mut first = Changing::begin(&Arc::default(), &ours).await;
    let capitals = PathBuf::from(project.to_str().unwrap().to_uppercase());
    let same = [
      project.clone(),
      short(&project),
      capitals,
      link,
      project.join(r"src\.."),
    ];
    for folder in &same {
      assert!(waits(folder), "{}", folder.display());
    }
    assert!(!waits(&worktree) && !waits(place.path()));
    fs::remove_dir_all(&project).unwrap();
    fs::create_dir(&project).unwrap();
    assert!(waits(&project));
    first.lets_others();
    for folder in &same {
      assert!(!waits(folder), "{}", folder.display());
    }
    first.waits(&ours).await;
    assert!(waits(&project));
  }
}
