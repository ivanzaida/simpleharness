use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::stream::{FuturesUnordered, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::{Semaphore, mpsc};
use tokio::time::timeout;

use super::{File, Files, Version};
use crate::tools::change::FileChange;
use crate::tools::log::hash;
use crate::tools::path::{Place, disk_of, open};
use crate::tools::text::LARGEST_FILE;

static PLACES: Semaphore = Semaphore::const_new(8);
const PATIENCE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Content {
  AsLeft,
  Original,
  Gone,
  Other(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Seen {
  #[serde(default, skip_serializing_if = "before_epoch")]
  stamp: Option<(u64, SystemTime)>,
  content: Content,
}

// Serde cannot write a SystemTime before 1970. Only its cache is lost on restart.
fn before_epoch(stamp: &Option<(u64, SystemTime)>) -> bool {
  stamp.is_some_and(|(_, time)| time < SystemTime::UNIX_EPOCH)
}

impl File {
  pub(super) fn on_disk(&self) -> Content {
    self.disk.map_or(Content::AsLeft, |seen| seen.content)
  }

  fn look(&self, now: &Version, read: impl FnOnce(&Version) -> io::Result<String>) -> io::Result<Seen> {
    let path = Path::new(&now.full);
    let metadata = match fs::symlink_metadata(path) {
      Err(error) if error.kind() == io::ErrorKind::NotFound => {
        disk_of(path).metadata()?;
        let content = if self.is.is_some() {
          Content::Gone
        } else {
          Content::AsLeft
        };
        return Ok(Seen { stamp: None, content });
      }
      found => found?,
    };
    let bytes = metadata.len();
    let stamp = Some((bytes, metadata.modified()?));
    if !metadata.is_file() {
      return Ok(Seen {
        stamp: None,
        content: Content::Other(bytes),
      });
    }
    if let Some(seen) = self.disk
      && seen.stamp == stamp
    {
      return Ok(seen);
    }
    let was = self.was.as_ref().filter(|_| self.was_at(&now.full));
    let is = self.is.as_ref();
    let matches_size = |version: &Version| version.bytes == bytes;
    let content = if is.into_iter().chain(was).any(matches_size) && bytes <= LARGEST_FILE {
      let found = read(now)?;
      if is.is_some_and(|is| is.hash == found) {
        Content::AsLeft
      } else if was.is_some_and(|was| was.hash == found) {
        Content::Original
      } else {
        Content::Other(bytes)
      }
    } else {
      Content::Other(bytes)
    };
    Ok(Seen { stamp, content })
  }
}

fn read(now: &Version) -> io::Result<String> {
  let place = Place {
    full: now.full.clone().into(),
    shown: now.shown.clone(),
    outside: false,
  };
  let mut bytes = Vec::new();
  open(&place)?.take(LARGEST_FILE + 1).read_to_end(&mut bytes)?;
  Ok(hash(&bytes))
}

impl Files {
  pub(in crate::conversation) fn written(&mut self, changes: &[FileChange], modified: Vec<Option<SystemTime>>) {
    let times: HashMap<_, _> = changes
      .iter()
      .zip(modified)
      .filter_map(|(change, time)| Some((change.place.full.as_path(), time?)))
      .collect();
    for file in &mut self.0 {
      if let Some(is) = &file.is
        && let Some(time) = times.get(Path::new(&is.full))
      {
        file.disk = Some(Seen {
          stamp: Some((is.bytes, *time)),
          content: Content::AsLeft,
        });
      }
    }
  }
}

pub(in crate::conversation) async fn inspect(files: Arc<Files>) -> (Arc<Files>, Option<Files>) {
  let mut disks = HashMap::new();
  for (index, file) in files.0.iter().enumerate() {
    if let Some(now) = file.now() {
      disks
        .entry(disk_of(Path::new(&now.full)))
        .or_insert_with(Vec::new)
        .push(index);
    }
  }
  let mut checks: FuturesUnordered<_> = disks
    .into_values()
    .map(|indices| check(files.clone(), indices, read))
    .collect();
  let mut after = None;
  while let Some(changes) = checks.next().await {
    for (index, seen) in changes {
      after.get_or_insert_with(|| (*files).clone()).0[index].disk = Some(seen);
    }
  }
  (files, after)
}

async fn check(
  files: Arc<Files>,
  indices: Vec<usize>,
  read: impl Fn(&Version) -> io::Result<String> + Send + 'static,
) -> Vec<(usize, Seen)> {
  let mut changes = Vec::new();
  let work = async {
    let Ok(place) = PLACES.acquire().await else { return };
    let (send, mut receive) = mpsc::unbounded_channel();
    // A missing share can hang even during runtime shutdown. Its thread keeps its slot until the OS answers.
    let thread = std::thread::Builder::new().spawn(move || {
      let _place = place;
      for index in indices {
        if send.is_closed() {
          break;
        }
        let file = &files.0[index];
        if let Some(now) = file.now()
          && let Ok(seen) = file.look(now, &read)
          && file.disk != Some(seen)
        {
          let _ = send.send((index, seen));
        }
      }
    });
    while let Some(change) = receive.recv().await {
      changes.push(change);
    }
    if let Ok(thread) = thread {
      let _ = thread.join();
    }
  };
  let _ = timeout(PATIENCE, work).await;
  changes
}

#[cfg(test)]
mod tests {
  use std::sync::atomic::{AtomicUsize, Ordering};
  use std::time::UNIX_EPOCH;

  use super::super::{done, steps, tests::who};
  use super::*;
  use crate::tools::text::Text;

  fn written(folder: &Path, count: usize) -> Files {
    let changes: Vec<_> = (0..count)
      .map(|index| {
        let shown = index.to_string();
        let full = folder.join(&shown);
        fs::write(&full, "abc").unwrap();
        FileChange {
          place: Place {
            full: full.canonicalize().unwrap(),
            shown,
            outside: false,
          },
          before: None,
          after: Some(Text::new("abc".into())),
          moved_from: None,
        }
      })
      .collect();
    let files = Files::default();
    let mut files = files.after(&done(&who("Codex"), &steps(&files, &changes)));
    let times = changes
      .iter()
      .map(|change| Some(change.place.full.metadata().unwrap().modified().unwrap()))
      .collect();
    files.written(&changes, times);
    files
  }

  #[tokio::test]
  async fn changes_read_only_one_of_500_files_after_a_same_size_edit() {
    let folder = tempfile::tempdir().unwrap();
    let files = Arc::new(written(folder.path(), 500));
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let counted = move |now: &Version| {
      count.fetch_add(1, Ordering::Relaxed);
      read(now)
    };
    let scan = |files| check(files, (0..500).collect(), counted.clone());
    assert!(scan(files.clone()).await.is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let path = folder.path().join("317");
    fs::write(&path, "xyz").unwrap();
    fs::File::options()
      .write(true)
      .open(path)
      .unwrap()
      .set_modified(UNIX_EPOCH + Duration::from_secs(1000000000))
      .unwrap();
    fs::remove_file(folder.path().join("5")).unwrap();
    fs::write(folder.path().join("81"), "longer").unwrap();
    let changes = scan(files.clone()).await;
    assert_eq!(changes.len(), 3);
    let mut files = Arc::try_unwrap(files).unwrap();
    for (at, seen) in changes {
      files.0[at].disk = Some(seen);
    }
    assert_eq!(files.shown().len(), 499);
    assert!(scan(Arc::new(files)).await.is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
  }

  #[tokio::test]
  async fn changes_keep_the_last_view_when_reads_are_denied_or_hang() {
    let folder = tempfile::tempdir().unwrap();
    let mut files = written(folder.path(), 2);
    for file in &mut files.0 {
      file.disk = None;
    }
    let old = serde_json::to_string(&files).unwrap();
    assert!(!old.contains("disk"));
    let files = Arc::new(serde_json::from_str::<Files>(&old).unwrap());
    let denied = |_: &Version| Err(io::ErrorKind::PermissionDenied.into());
    assert!(check(files.clone(), vec![0], denied).await.is_empty());
    fs::remove_file(folder.path().join("0")).unwrap();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let slow = move |now: &Version| {
      let _ = wait.recv();
      read(now)
    };
    let partial = timeout(PATIENCE * 3, check(files, vec![0, 1], slow)).await.unwrap();
    drop(release);
    assert_eq!(partial.len(), 1);
    assert_eq!(partial[0].1.content, Content::Gone);
  }
}
