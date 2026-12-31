use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use super::path::plain;
use crate::worktrees::is_place;

/// Of all chats: whoever deletes a worktree has to know of the calls of another chat too, and those of the deleting.
static WORKTREES: LazyLock<Mutex<Worktrees>> = LazyLock::new(Mutex::default);

#[derive(Default)]
struct Worktrees {
  calls: HashMap<PathBuf, usize>,
  emptied: HashSet<PathBuf>,
}

fn worktrees() -> MutexGuard<'static, Worktrees> {
  WORKTREES.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn small(path: &Path) -> PathBuf {
  plain(path).to_lowercase().into()
}

pub(crate) fn around(path: &Path) -> impl Iterator<Item = PathBuf> {
  let around = path.ancestors();
  around.filter(|folder| folder.parent().is_some_and(is_place)).map(small)
}

pub(super) struct AtWork(Vec<PathBuf>);

/// `None` if one of them is just being deleted.
pub(super) fn begins<'a>(paths: impl Iterator<Item = &'a Path>) -> Option<AtWork> {
  let tops: Vec<_> = paths.flat_map(around).collect();
  if tops.is_empty() {
    return Some(AtWork(tops));
  }
  let mut all = worktrees();
  if tops.iter().any(|top| all.emptied.contains(top)) {
    return None;
  }
  for top in &tops {
    *all.calls.entry(top.clone()).or_default() += 1;
  }
  Some(AtWork(tops))
}

impl Drop for AtWork {
  fn drop(&mut self) {
    if self.0.is_empty() {
      return;
    }
    let mut all = worktrees();
    for top in &self.0 {
      if let Some(calls) = all.calls.get_mut(top) {
        *calls -= 1;
        if *calls == 0 {
          all.calls.remove(top);
        }
      }
    }
  }
}

pub struct NobodyIn(PathBuf);

/// `None` while a call works in it, or somebody else keeps it empty. No call begins there until this is dropped. A command in the
/// background works on without a call, so look for one only after this.
pub fn keep_empty(top: &Path) -> Option<NobodyIn> {
  let top = small(top);
  if top.as_os_str().is_empty() {
    return Some(NobodyIn(top));
  }
  let mut all = worktrees();
  let is_free = !all.calls.contains_key(&top) && all.emptied.insert(top.clone());
  is_free.then_some(NobodyIn(top))
}

impl Drop for NobodyIn {
  fn drop(&mut self) {
    worktrees().emptied.remove(&self.0);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn worktree_that_is_deleted_lets_no_call_begin_and_waits_for_those_in_it() {
    let project = Path::new("only for this test");
    let place = project.join(".simpleharness").join("worktrees");
    let (one, other) = (place.join("one"), place.join("other"));
    let file = one.join("src").join("a.rs");
    let begins_at = |path: &Path| begins([path].into_iter());

    let calls = [begins_at(&file).unwrap(), begins_at(&one).unwrap()];
    for call in calls {
      assert!(keep_empty(&one).is_none());
      drop(call);
    }
    let kept = keep_empty(&one).unwrap();
    assert!(keep_empty(&one).is_none());
    assert!(begins_at(&file).is_none() && begins_at(&one).is_none());
    assert!(begins_at(&other).is_some() && begins_at(project).is_some());
    drop(kept);
    assert!(begins_at(&file).is_some());
  }
}
