use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use futures_util::stream::{FuturesUnordered, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::{Semaphore, mpsc};
use tokio::time::timeout;

use super::{File, Files, Version, is_same};
use crate::tools::change::FileChange;
use crate::tools::log::hash;
use crate::tools::path::{Place, disk_of, open};
use crate::tools::text::LARGEST_FILE;

const PLACES_ON_A_DISK: usize = 4;
const PATIENCE: Duration = Duration::from_secs(2);

/// Where a file is, and where it was at first: either of the two can hang.
type Disks = (PathBuf, PathBuf);

static PLACES: LazyLock<Mutex<HashMap<Disks, Arc<Semaphore>>>> = LazyLock::new(Mutex::default);
static LOOKING_SINCE: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Mutex::default);

fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
  it.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Content {
  AsLeft,
  Original,
  Gone,
  Other(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
  bytes: u64,
  modified: i64,
}

impl Stamp {
  const OF_NO_FILE: Self = Self {
    bytes: u64::MAX,
    modified: 0,
  };

  /// In steps of 100 ns, as Windows counts. Before 1970 it is negative, and serde refuses such a `SystemTime`.
  fn new(bytes: u64, modified: SystemTime) -> Self {
    let steps = |time: Duration| i64::try_from(time.as_nanos() / 100).unwrap_or(i64::MAX);
    let modified = match modified.duration_since(SystemTime::UNIX_EPOCH) {
      Ok(after) => steps(after),
      Err(before) => -steps(before.duration()),
    };
    Self { bytes, modified }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Seen {
  stamp: Option<Stamp>,
  /// Of what is now where a moved file was at first.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  first_place: Option<Stamp>,
  content: Content,
}

impl Seen {
  /// The same place, but now it is compared with another first version, so the next look may not trust the stamp.
  pub(super) fn beside_another_first(self) -> Option<Self> {
    (self.content != Content::Original).then_some(Self {
      stamp: Some(Stamp::OF_NO_FILE),
      first_place: None,
      ..self
    })
  }
}

struct Found {
  stamp: Stamp,
  is_file: bool,
}

impl Found {
  fn at(full: &str) -> io::Result<Option<Self>> {
    let path = Path::new(full);
    match fs::symlink_metadata(path) {
      Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
        disk_of(path).metadata()?;
        Ok(None)
      }
      Err(error) => Err(error),
      Ok(metadata) => Ok(Some(Self {
        stamp: Stamp::new(metadata.len(), metadata.modified()?),
        is_file: metadata.is_file(),
      })),
    }
  }

  fn can_be(&self, version: &Version) -> bool {
    self.is_file && self.stamp.bytes == version.bytes && version.bytes <= LARGEST_FILE
  }
}

impl File {
  pub(super) fn on_disk(&self) -> Content {
    self.disk.map_or(Content::AsLeft, |seen| seen.content)
  }

  fn moved_from(&self) -> Option<&Version> {
    let now = self.now()?;
    self.was.as_ref().filter(|was| !is_same(&was.full, &now.full))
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
          stamp: Some(Stamp::new(is.bytes, *time)),
          first_place: None,
          content: Content::AsLeft,
        });
      }
    }
  }

  fn look(&self, file: &File, now: &Version, read: impl Fn(&Version) -> io::Result<String>) -> io::Result<Seen> {
    let there = Found::at(&now.full)?;
    let stamp = there.as_ref().map(|there| there.stamp);
    let seen = file.disk.filter(|seen| seen.stamp == stamp);
    if let Some(seen) = seen.filter(|seen| seen.content == Content::AsLeft) {
      return Ok(seen);
    }
    let from = file.moved_from();
    // If its first place does not answer, the file is still gone from where it was moved to.
    let at_first_place = from.and_then(|from| Found::at(&from.full).ok().flatten());
    let mut first_place = at_first_place.as_ref().map(|found| found.stamp);
    if let Some(seen) = seen.filter(|seen| seen.first_place == first_place) {
      return Ok(seen);
    }

    let mut found = None;
    let mut is_there = |version: &Version| {
      if !there.as_ref().is_some_and(|there| there.can_be(version)) {
        return Ok(false);
      }
      if found.is_none() {
        found = Some(read(now)?);
      }
      Ok::<_, io::Error>(found.as_ref() == Some(&version.hash))
    };
    let is_as_left = match &file.is {
      Some(is) => is_there(is)?,
      None => there.is_none(),
    };
    if is_as_left {
      return Ok(Seen {
        stamp,
        first_place: None,
        content: Content::AsLeft,
      });
    }
    let at_first = self.0.iter().find(|other| other.was_at(&now.full));
    let is_as_at_first = match at_first.and_then(|other| other.was.as_ref()) {
      Some(first) => is_there(first)?,
      None => there.is_none(),
    };
    let is_back = match (from, &at_first_place) {
      (None, _) => true,
      (Some(from), Some(found)) if is_as_at_first && found.can_be(from) => match read(from) {
        Ok(found) => found == from.hash,
        Err(_) => {
          first_place = None;
          false
        }
      },
      _ => false,
    };
    let content = match &there {
      None if file.was.is_none() => Content::Gone,
      _ if is_as_at_first && is_back => Content::Original,
      None => Content::Gone,
      Some(there) => Content::Other(there.stamp.bytes),
    };
    Ok(Seen {
      stamp,
      first_place,
      content,
    })
  }
}

pub(in crate::conversation) async fn inspect(files: Arc<Files>) -> (Arc<Files>, Option<Files>) {
  let mut disks = HashMap::new();
  for (index, file) in files.0.iter().enumerate() {
    if let Some(now) = file.now() {
      let disk = |version: &Version| disk_of(Path::new(&version.full)).to_owned();
      disks
        .entry((disk(now), disk(file.moved_from().unwrap_or(now))))
        .or_insert_with(Vec::new)
        .push(index);
    }
  }
  let mut checks: FuturesUnordered<_> = disks
    .into_iter()
    .map(|(disks, indices)| check(disks, files.clone(), indices, read))
    .collect();
  let mut after = None;
  while let Some(changes) = checks.next().await {
    for (index, seen) in changes {
      after.get_or_insert_with(|| (*files).clone()).0[index].disk = Some(seen);
    }
  }
  (files, after)
}

/// `None` if somebody has looked at it for too long already: each further look would lose a thread to it.
fn unless_it_hangs<T>(full: &str, look: impl FnOnce() -> T) -> Option<T> {
  let since = *lock(&LOOKING_SINCE).entry(full.to_owned()).or_insert_with(Instant::now);
  if since.elapsed() >= PATIENCE {
    return None;
  }
  let seen = look();
  lock(&LOOKING_SINCE).remove(full);
  Some(seen)
}

async fn check(
  disks: Disks,
  files: Arc<Files>,
  indices: Vec<usize>,
  read: impl Fn(&Version) -> io::Result<String> + Send + 'static,
) -> Vec<(usize, Seen)> {
  let mut changes = Vec::new();
  let places = lock(&PLACES)
    .entry(disks)
    .or_insert_with(|| Arc::new(Semaphore::new(PLACES_ON_A_DISK)))
    .clone();
  let work = async {
    let Ok(place) = places.acquire_owned().await else {
      return;
    };
    let (send, mut receive) = mpsc::unbounded_channel();
    // A missing share can hang even during runtime shutdown. Its thread keeps its slot until the OS answers.
    let thread = std::thread::Builder::new().spawn(move || {
      let _place = place;
      for index in indices {
        if send.is_closed() {
          break;
        }
        let file = &files.0[index];
        if let Some(now) = file.now().filter(|now| !now.is_named_by_a_secret())
          && let Some(Ok(seen)) = unless_it_hangs(&now.full, || files.look(file, now, &read))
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
  use std::io::Write;
  use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
  use std::time::UNIX_EPOCH;

  use super::super::{done, steps, tests::in_short, tests::who};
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
          has_secret: false,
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

  fn disks(name: &str) -> Disks {
    (name.into(), name.into())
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
    let scan = |files| check(disks("500"), files, (0..500).collect(), counted.clone());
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
    assert!(check(disks("denied"), files.clone(), vec![0], denied).await.is_empty());
    fs::remove_file(folder.path().join("0")).unwrap();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let slow = move |now: &Version| {
      let _ = wait.recv();
      read(now)
    };
    let partial = timeout(PATIENCE * 3, check(disks("slow"), files, vec![0, 1], slow))
      .await
      .unwrap();
    drop(release);
    assert_eq!(partial.len(), 1);
    assert_eq!(partial[0].1.content, Content::Gone);
  }

  #[tokio::test]
  async fn changes_are_seen_beside_files_that_hang_again_and_again() {
    let folder = tempfile::tempdir().unwrap();
    let mut files = written(folder.path(), 8);
    files.0.iter_mut().for_each(|file| file.disk = None);
    let files = Arc::new(files);
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let wait = Arc::new(Mutex::new(wait));
    let hangs = |hanging: &'static [&str]| {
      let wait = wait.clone();
      move |now: &Version| {
        if hanging.contains(&&*now.shown) {
          let _ = lock(&wait).recv();
        }
        read(now)
      }
    };
    let gone = |seen: Vec<(usize, Seen)>| {
      let gone = seen.into_iter().filter(|(_, seen)| seen.content == Content::Gone);
      gone.map(|(index, _)| index).collect::<Vec<_>>()
    };

    let all = || (0..8).collect::<Vec<_>>();
    assert_eq!(check(disks("one"), files.clone(), all(), hangs(&["0"])).await.len(), 0);
    fs::remove_file(folder.path().join("7")).unwrap();
    for _ in 0..PLACES_ON_A_DISK * 2 {
      let seen = check(disks("one"), files.clone(), all(), hangs(&["0"])).await;
      assert_eq!(gone(seen), [7]);
    }

    let share = (1..6).map(|index| {
      check(
        disks("share"),
        files.clone(),
        vec![index],
        hangs(&["1", "2", "3", "4", "5"]),
      )
    });
    let seen = futures_util::future::join_all(share).await;
    assert!(seen.iter().all(Vec::is_empty));
    assert_eq!(lock(&PLACES)[&disks("share")].available_permits(), 0);
    let (_, after) = timeout(PATIENCE * 3, inspect(files)).await.unwrap();
    assert_eq!(after.unwrap().shown().len(), 7);
    drop(release);
  }

  #[tokio::test]
  async fn changes_of_moved_files_go_when_a_command_moves_them_back() {
    let folder = tempfile::tempdir().unwrap();
    let place = |shown: &str| Place {
      full: folder.path().canonicalize().unwrap().join(shown),
      shown: shown.into(),
      outside: false,
    };
    let text = |text: &str| Some(Text::new(text.into()));
    let moves = |from: &str, to: &str, content: &str| {
      let new = FileChange {
        place: place(to),
        before: None,
        after: text(content),
        moved_from: Some(place(from).full),
        has_secret: false,
      };
      let old = FileChange {
        place: place(from),
        before: text(content),
        after: None,
        moved_from: None,
        has_secret: false,
      };
      vec![new, old]
    };
    let list = |calls: Vec<Vec<FileChange>>| {
      let next = |files: Files, call: Vec<FileChange>| files.after(&done(&who("Codex"), &steps(&files, &call)));
      calls.into_iter().fold(Files::default(), next)
    };
    let written = AtomicU64::new(0);
    let has = |files: &[(&str, &str)]| {
      for name in ["a", "b"] {
        let _ = fs::remove_file(folder.path().join(name));
      }
      for (name, text) in files {
        let mut file = fs::File::create(folder.path().join(name)).unwrap();
        file.write_all(text.as_bytes()).unwrap();
        // The clock can stand still between two of them, and then the second is not seen to be another one.
        let time = UNIX_EPOCH + Duration::from_secs(written.fetch_add(1, Ordering::Relaxed));
        file.set_modified(time).unwrap();
      }
    };
    let look = async |files: Files| {
      let (before, after) = inspect(Arc::new(files)).await;
      after.unwrap_or_else(|| (*before).clone())
    };

    has(&[("b", "one")]);
    let files = look(list(vec![moves("a", "b", "one")])).await;
    assert_eq!(in_short(&files), ["~b from a"]);
    has(&[]);
    let files = look(files).await;
    assert_eq!(in_short(&files), ["-b from a"]);
    has(&[("a", "two")]);
    let files = look(files).await;
    assert_eq!(in_short(&files), ["-b from a"]);
    has(&[("a", "one ")]);
    let files = look(files).await;
    has(&[("a", "one")]);
    let files = look(files).await;
    assert_eq!(in_short(&files), [""; 0]);
    has(&[("b", "one")]);
    let files = look(files).await;
    assert_eq!(
      (in_short(&files), files.shown()[0].who.clone()),
      (vec!["~b from a".into()], who("Codex"))
    );

    let changed_places = vec![moves("a", "c", "one"), moves("b", "a", "two"), moves("c", "b", "one")];
    has(&[("a", "two"), ("b", "one")]);
    let files = look(list(changed_places)).await;
    assert_eq!(in_short(&files), ["~b from a", "~a from b"]);
    has(&[("a", "one"), ("b", "two")]);
    assert_eq!(in_short(&look(files).await), [""; 0]);
  }
}
