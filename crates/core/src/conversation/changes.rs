use std::collections::{HashMap, HashSet};
use std::mem;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use simpleharness_link::approval::{FileChange as Shown, Part};
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::diff::compare;
use simpleharness_link::question::Who;
use tokio::sync::Semaphore;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::spawn_blocking;
use tokio::time::timeout;

use self::kept::Kept;
use super::shared::Shared;
use crate::hidden::MARK;
use crate::tools::change::FileChange;
use crate::tools::path::{Place, holds_keys};
use crate::tools::text::Text;

pub(super) mod disk;
pub(super) mod kept;
pub(super) mod notes;
pub(super) mod returning;

const LARGEST_KEPT: u64 = 1024 * 1024;
const LARGEST_COUNTED: u64 = 8 * LARGEST_KEPT;
pub(super) static COUNTING: Counting = Counting {
  places: Semaphore::const_new(4),
  patience: Duration::from_secs(5),
  compare: &|before, after| compare(before, after).lines,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Version {
  full: String,
  shown: String,
  hash: String,
  bytes: u64,
}

impl Version {
  fn new(change: &FileChange, text: &Text) -> Self {
    Self {
      full: kept_place(change),
      shown: change.place.shown.clone(),
      hash: text.hash.clone(),
      bytes: text.whole.len() as u64,
    }
  }

  fn is_named_by_a_secret(&self) -> bool {
    self.full.starts_with(NAMED_BY_A_SECRET)
  }

  fn is_small(&self) -> bool {
    self.bytes <= LARGEST_KEPT
  }
}

/// The names of files with `[hidden]` in them.
#[derive(Debug, Default)]
pub(crate) struct WithMark {
  pub covered: HashSet<String>,
  /// The file is really called so.
  pub real: HashSet<String>,
}

impl WithMark {
  fn add(&mut self, version: &Version) {
    if version.shown.contains(MARK) {
      let names = match version.is_named_by_a_secret() {
        true => &mut self.covered,
        false => &mut self.real,
      };
      names.insert(version.shown.clone());
    }
  }
}

/// No path begins with it, so nobody takes such a place for that of another file.
const NAMED_BY_A_SECRET: char = '|';

fn kept_place(change: &FileChange) -> String {
  match change.is_named_by_a_secret() {
    true => format!("{NAMED_BY_A_SECRET}{}", change.place.shown),
    false => change.place.full.to_string_lossy().into_owned(),
  }
}

/// For Windows, two names that differ only in their letter case are one. A folder can be told to keep them apart, but
/// hardly any is, and there two such files count as one here.
fn is_same(one: &str, other: &str) -> bool {
  one == other || one.to_lowercase() == other.to_lowercase()
}

pub(super) type Texts = HashMap<String, Arc<str>>;
type Pair = [Option<String>; 2];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Count {
  /// Not counted yet, or its texts are not kept.
  #[default]
  Open,
  /// It is not tried again until one of the versions is another, for each try holds a call up.
  TooLong,
  Known(Lines),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct File {
  was: Option<Version>,
  is: Option<Version>,
  /// It is likely to hold keys, or its text was once in such a file or is in one now: none of its texts is kept.
  keys: bool,
  who: Who,
  lines: Count,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  disk: Option<disk::Seen>,
}

impl File {
  fn versions(&self) -> impl Iterator<Item = &Version> {
    self.was.iter().chain(&self.is)
  }

  fn pair(&self) -> Pair {
    [&self.was, &self.is].map(|version| Some(version.as_ref()?.hash.clone()))
  }

  fn is_kept(&self) -> bool {
    !self.keys && self.versions().all(Version::is_small)
  }

  fn is_deleted_at(&self, full: &str) -> bool {
    self.is.is_none() && self.was_at(full)
  }

  fn was_at(&self, full: &str) -> bool {
    self.was.as_ref().is_some_and(|was| is_same(&was.full, full))
  }

  fn is_at(&self, full: &str) -> bool {
    self.is.as_ref().is_some_and(|is| is_same(&is.full, full))
  }

  fn is_as_it_was(&self) -> bool {
    match (&self.was, &self.is) {
      (Some(was), Some(is)) => was.hash == is.hash && is_same(&was.full, &is.full),
      (was, is) => was.is_none() && is.is_none(),
    }
  }

  fn now(&self) -> Option<&Version> {
    self.is.as_ref().or(self.was.as_ref())
  }

  pub fn texts(&self) -> Vec<String> {
    let versions = self.versions().filter(|_| self.is_kept());
    versions.map(|version| version.hash.clone()).collect()
  }

  pub fn compared(&self, texts: &Texts) -> Shown {
    let there = self.is_kept() && self.versions().all(|version| texts.contains_key(&version.hash));
    let side = |version: &Option<Version>| {
      let version = version.as_ref()?;
      Some(match texts.get(&version.hash).filter(|_| there) {
        Some(text) => Part::Whole(text.to_string()),
        None => Part::LeftOut { bytes: version.bytes },
      })
    };
    Shown {
      path: self.now().map(|now| now.shown.clone()).unwrap_or_default(),
      before: side(&self.was),
      after: match self.on_disk() {
        disk::Content::Gone => None,
        disk::Content::Other(bytes) => Some(Part::LeftOut { bytes }),
        _ => side(&self.is),
      },
    }
  }

  fn shown(&self) -> Option<Edited> {
    let now = self.now()?;
    let moved = self.was.as_ref().filter(|was| !is_same(&was.full, &now.full));
    let current = self.on_disk();
    if current == disk::Content::Original || (current == disk::Content::Gone && self.was.is_none()) {
      return None;
    }
    let mut edited = Edited {
      path: now.shown.clone(),
      from: moved.map(|was| was.shown.clone()),
      how: how(self.was.is_some(), self.is.is_some()),
      lines: match self.lines {
        Count::Known(lines) => Some(lines),
        Count::Open | Count::TooLong => None,
      },
      who: self.who.clone(),
    };
    if current != disk::Content::AsLeft {
      edited.how = how(self.was.is_some(), current != disk::Content::Gone);
      edited.lines = None;
      edited.who = Who {
        agent: String::new(),
        helper_of: None,
        helper: None,
        script: None,
      };
    }
    Some(edited)
  }
}

fn how(was: bool, is: bool) -> How {
  match (was, is) {
    (false, _) => How::New,
    (true, true) => How::Changed,
    (true, false) => How::Deleted,
  }
}

/// No two of them were at the same place or are there now, and none is where another was deleted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Files(Vec<File>);

impl Files {
  pub fn shown(&self) -> Vec<Edited> {
    self.0.iter().filter_map(File::shown).collect()
  }

  pub fn find(&self, path: &str) -> Option<&File> {
    self
      .0
      .iter()
      .find(|file| file.now().is_some_and(|now| now.shown == path) && file.shown().is_some())
  }

  pub fn with_mark(&self, names: &mut WithMark) {
    self
      .0
      .iter()
      .flat_map(File::versions)
      .for_each(|version| names.add(version));
  }

  pub fn ever_named(mut self, in_small_letters: &HashSet<String>) -> Self {
    let is_named = |version: &Version| in_small_letters.contains(&version.shown.to_lowercase());
    self.0.retain(|file| file.versions().any(is_named));
    self
  }

  /// Beside a text that is too large the other one is kept as well, for the file can be smaller again.
  pub fn kept(&self) -> impl Iterator<Item = &str> {
    let files = self.0.iter().filter(|file| !file.keys);
    let versions = files.flat_map(File::versions).filter(|version| version.is_small());
    versions.map(|version| &*version.hash)
  }

  fn after(&self, call: &[File]) -> Self {
    let mut files = self.clone();
    for file in call {
      files.change(file.clone());
    }
    files.0.retain(|file| !file.is_as_it_was());
    files
  }

  fn change(&mut self, call: File) {
    let (before, after, who) = (call.was, call.is, &call.who);
    let comes = match (&before, &after) {
      (Some(before), Some(after)) => !is_same(&before.full, &after.full),
      (before, _) => before.is_none(),
    };
    // Nothing was there. If the list has something, somebody else has taken it away.
    if comes
      && let Some(after) = &after
      && let Some(gone) = self.position(|file| file.is_at(&after.full))
    {
      self.delete(gone, who);
    }
    let changed = before.map(|before| self.known(before, who));
    let keys = call.keys || changed.is_some_and(|changed| self.0[changed].keys);
    if let Some(changed) = changed {
      self.0[changed].keys = keys;
    }
    let Some(after) = after else {
      if let Some(changed) = changed {
        self.delete(changed, who);
      }
      return;
    };
    let deleted_there = self.position(|file| comes && file.is_deleted_at(&after.full));
    let at = deleted_there.or(changed).unwrap_or_else(|| self.add(None, who));
    let file = &mut self.0[at];
    file.disk = None;
    (file.is, file.who) = (Some(after), who.clone());
    file.keys |= keys;
    if let Some(moved) = changed.filter(|moved| *moved != at) {
      self.delete(moved, who);
    }
  }

  fn position(&self, wanted: impl Fn(&File) -> bool) -> Option<usize> {
    self.0.iter().position(wanted)
  }

  fn add(&mut self, was: Option<Version>, who: &Who) -> usize {
    self.0.push(File {
      was,
      is: None,
      keys: false,
      who: who.clone(),
      lines: Count::Open,
      disk: None,
    });
    self.0.len() - 1
  }

  fn known(&mut self, before: Version, who: &Who) -> usize {
    let is_there = self.position(|file| file.is_at(&before.full));
    // It was deleted, and somebody else has made it again.
    let deleted = || self.position(|file| file.is_deleted_at(&before.full));
    if let Some(known) = is_there.or_else(deleted) {
      return known;
    }
    // The one that was there has moved, and somebody else has made another.
    let is_new = self.position(|file| file.was_at(&before.full)).is_some();
    self.add((!is_new).then_some(before), who)
  }

  /// It is gone from where it is now, so what was deleted is what it was at first. If another file has come by now to where
  /// it was then, that is what has become of it, and that other one is gone from where it was itself.
  fn delete(&mut self, mut at: usize, who: &Who) {
    self.0[at].disk = None;
    self.0[at].is = None;
    self.0[at].who = who.clone();
    while let Some(was) = &self.0[at].was
      && let Some(other) = self.position(|file| file.is_at(&was.full))
    {
      let file = &mut self.0[other];
      let disk = file.disk.take().and_then(disk::Seen::beside_another_first);
      let (is, by, keys) = (file.is.take(), mem::replace(&mut file.who, who.clone()), file.keys);
      let file = &mut self.0[at];
      file.disk = disk;
      (file.is, file.who) = (is, by);
      file.keys |= keys;
      at = other;
    }
  }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Step {
  before: Option<Version>,
  after: Option<Version>,
  moved_from: Option<String>,
  keys: bool,
}

impl Step {
  fn full(&self) -> &str {
    let version = self.before.as_ref().or(self.after.as_ref());
    version.map(|version| &*version.full).unwrap_or_default()
  }

  fn kept(&self) -> impl Iterator<Item = &Version> {
    let versions = self.before.iter().chain(&self.after);
    versions.filter(|version| !self.keys && version.is_small())
  }
}

fn steps(files: &Files, changes: &[FileChange]) -> Vec<Step> {
  let has_keys = |full: &Path| {
    let there = full.to_string_lossy();
    let mut with_keys = files.0.iter().filter(|file| file.keys);
    holds_keys(full) || with_keys.any(|file| file.is_at(&there) || file.is_deleted_at(&there))
  };
  let step = |change: &FileChange| {
    let Place { full, .. } = &change.place;
    let version = |text: &Option<Text>| Some(Version::new(change, text.as_ref()?));
    // A text that comes from a file with keys has them as well, and so has one that goes where keys are.
    let mut goes_to = changes.iter().filter(|other| other.moved_from.as_ref() == Some(full));
    Step {
      before: version(&change.before),
      after: version(&change.after),
      moved_from: change
        .moved_from
        .as_ref()
        .map(|from| match changes.iter().find(|other| other.place.full == *from) {
          Some(old) => kept_place(old),
          None => from.to_string_lossy().into_owned(),
        }),
      keys: change.has_secret
        || has_keys(full)
        || change.moved_from.as_deref().is_some_and(has_keys)
        || goes_to.any(|other| has_keys(&other.place.full)),
    }
  };
  let changes_something = changes.iter().filter(|change| !change.changes_nothing());
  changes_something.map(step).collect()
}

fn done(who: &Who, steps: &[Step]) -> Vec<File> {
  // A file that is moved over another one is not taken for moved: the other one is changed, and it is deleted.
  let from = |step: &Step| step.moved_from.clone().filter(|_| step.before.is_none());
  let mut done = Vec::with_capacity(steps.len());
  for step in steps {
    let is_half = step.after.is_none() && steps.iter().any(|new| from(new).as_deref() == Some(step.full()));
    if is_half {
      continue;
    }
    let old = from(step).and_then(|from| steps.iter().find(|old| old.full() == from));
    done.push(File {
      was: old.unwrap_or(step).before.clone(),
      is: step.after.clone(),
      keys: step.keys,
      who: who.clone(),
      lines: Count::Open,
      disk: None,
    });
  }
  done
}

#[derive(Debug)]
pub(super) struct Told {
  pub edited: Vec<Edited>,
  pub files: Files,
  pub texts: Texts,
  pub kept: Kept,
  pub before: Texts,
}

struct Uncounted {
  call: Vec<File>,
  files: Files,
}

impl Uncounted {
  fn new(files: &Files, call: Vec<File>) -> Self {
    let known = files
      .0
      .iter()
      .filter(|file| file.is_kept() && file.lines != Count::Open);
    let known = known.map(|file| (file.pair(), file.lines)).collect();
    let mut after = files.after(&call);
    for file in &mut after.0 {
      file.lines = Count::Open;
    }
    let mut uncounted = Self { call, files: after };
    uncounted.fill_in(&known);
    uncounted
  }

  fn fill_in(&mut self, counts: &HashMap<Pair, Count>) {
    let listed = self.files.0.iter_mut().filter(|file| file.is_kept());
    for file in self.call.iter_mut().chain(listed) {
      if file.lines == Count::Open {
        file.lines = counts.get(&file.pair()).copied().unwrap_or_default();
      }
    }
  }

  fn open(&self) -> impl Iterator<Item = &File> {
    let is_small = |file: &&File| file.versions().all(|version| version.bytes <= LARGEST_COUNTED);
    let listed = self.files.0.iter().filter(|file| file.is_kept());
    let all = self.call.iter().filter(is_small).chain(listed);
    all.filter(|file| file.lines == Count::Open)
  }

  fn counted(mut self, counts: &HashMap<Pair, Count>) -> (Vec<Edited>, Files) {
    self.fill_in(counts);
    (self.call.iter().filter_map(File::shown).collect(), self.files)
  }
}

/// The smallest is first, so that a large one does not take the time of all others.
fn pairs<'a>(files: impl Iterator<Item = &'a File>) -> Vec<Pair> {
  let mut files: Vec<_> = files.collect();
  files.sort_by_key(|file| file.versions().map(|version| version.bytes).sum::<u64>());
  let mut seen = HashSet::new();
  let pairs = files.into_iter().map(File::pair);
  pairs.filter(|pair| seen.insert(pair.clone())).collect()
}

pub(super) async fn told(
  chat: &Shared,
  counting: &'static Counting,
  files: &Files,
  who: &Who,
  changes: Arc<Vec<FileChange>>,
) -> Told {
  let steps = steps(files, &changes);
  let kept = Kept::of(who, &steps);
  let uncounted = Uncounted::new(files, done(who, &steps));
  let written = by_hash(&changes);
  let text = |hash: &str| Some((hash.to_owned(), Arc::from(*written.get(hash)?)));
  let before = kept.hashes().into_iter().filter_map(text).collect();
  let (edited, listed, texts) = counted(chat, counting, files, uncounted, &changes, Texts::new()).await;
  Told {
    edited,
    files: listed,
    texts,
    kept,
    before,
  }
}

async fn counted(
  chat: &Shared,
  counting: &'static Counting,
  before: &Files,
  uncounted: Uncounted,
  changes: &Arc<Vec<FileChange>>,
  known: Texts,
) -> (Vec<Edited>, Files, Texts) {
  let wanted = pairs(uncounted.open());
  let mut written = by_hash(changes);
  written.extend(known.iter().map(|(hash, text)| (&**hash, &**text)));
  let sides = wanted.iter().flatten().flatten();
  let missing = sides
    .filter(|hash| !written.contains_key(hash.as_str()))
    .cloned()
    .collect();
  let before: HashSet<_> = before.kept().collect();
  let new = uncounted.files.kept().filter(|hash| !before.contains(hash));
  let texts = new
    .filter_map(|hash| Some((hash.to_owned(), Arc::from(*written.get(hash)?))))
    .collect();
  let kept = chat.texts(missing).await.unwrap_or_else(|error| {
    tracing::error!(%error, chat = chat.chat, "what files were before cannot be read");
    Texts::new()
  });
  let known = known.into_iter().chain(kept).collect();
  let counts = counting.count(wanted, changes.clone(), known).await;
  let (edited, files) = uncounted.counted(&counts);
  (edited, files, texts)
}

fn by_hash(changes: &[FileChange]) -> HashMap<&str, &str> {
  let texts = changes
    .iter()
    .flat_map(|change| change.before.iter().chain(&change.after));
  texts.map(|text| (&*text.hash, &*text.whole)).collect()
}

/// No thread can be stopped, so only a few compare at a time: a difficult file that is written again and again would
/// soon have all of them.
pub(super) struct Counting {
  places: Semaphore,
  patience: Duration,
  compare: &'static (dyn Fn(&str, &str) -> Lines + Send + Sync),
}

impl Counting {
  async fn run<T: Send + 'static>(&'static self, count: impl FnOnce(UnboundedSender<T>) + Send + 'static) -> Vec<T> {
    let mut counted = Vec::new();
    let all = async {
      let place = self.places.acquire().await;
      let (sender, mut receiver) = unbounded_channel();
      let counting = spawn_blocking(move || {
        count(sender);
        // Only here, for a thread that is late still has its place.
        drop(place);
      });
      while let Some(one) = receiver.recv().await {
        counted.push(one);
      }
      counting.await
    };
    match timeout(self.patience, all).await {
      Ok(Ok(())) => {}
      Ok(Err(error)) => tracing::error!(%error, "the lines of a change could not be counted"),
      Err(_) => tracing::warn!("the lines of a change take too long to count"),
    }
    counted
  }

  async fn count(&'static self, wanted: Vec<Pair>, changes: Arc<Vec<FileChange>>, kept: Texts) -> HashMap<Pair, Count> {
    if wanted.is_empty() {
      return HashMap::new();
    }
    // One that begins later may only have had too little time.
    let half = Instant::now() + self.patience / 2;
    let count = move |counted: UnboundedSender<_>| {
      let mut texts = by_hash(&changes);
      texts.extend(kept.iter().map(|(hash, text)| (&**hash, &**text)));
      for pair in wanted {
        let text = |side: &Option<String>| match side {
          Some(hash) => texts.get(&**hash).copied(),
          None => Some(""),
        };
        let [Some(before), Some(after)] = pair.each_ref().map(text) else {
          continue;
        };
        // What was told last of a pair counts, and that is this if the comparison is not over in time.
        let begun = if Instant::now() < half {
          Count::TooLong
        } else {
          Count::Open
        };
        if counted.send((pair.clone(), begun)).is_err() {
          return;
        }
        let _ = counted.send((pair, Count::Known((self.compare)(before, after))));
      }
    };
    self.run(count).await.into_iter().collect()
  }
}

#[cfg(test)]
mod tests {
  use std::collections::{BTreeMap, BTreeSet};
  use std::sync::Mutex;
  use std::sync::atomic::{AtomicUsize, Ordering};

  use super::super::database::Found;
  use super::super::list::List;
  use super::*;
  use crate::store::Store;

  fn place(path: &str) -> Place {
    Place {
      full: match cfg!(windows) {
        true => format!(r"\\?\C:\app\{path}").into(),
        false => format!("/app/{path}").into(),
      },
      shown: path.into(),
      outside: false,
    }
  }

  fn change(path: &str, before: Option<&str>, after: Option<&str>) -> FileChange {
    let text = |text: &str| Text::new(text.into());
    FileChange {
      place: place(path),
      before: before.map(text),
      after: after.map(text),
      moved_from: None,
      has_secret: false,
    }
  }

  pub(super) fn writes(path: &str, before: &str, after: &str) -> Vec<FileChange> {
    vec![change(path, Some(before), Some(after))]
  }

  fn makes(path: &str, text: &str) -> Vec<FileChange> {
    vec![change(path, None, Some(text))]
  }

  fn deletes(path: &str, text: &str) -> Vec<FileChange> {
    vec![change(path, Some(text), None)]
  }

  fn moves(from: &str, to: &str, before: &str, after: &str, there: Option<&str>) -> Vec<FileChange> {
    let new = FileChange {
      moved_from: Some(place(from).full),
      ..change(to, there, Some(after))
    };
    vec![new, change(from, Some(before), None)]
  }

  pub(super) fn who(agent: &str) -> Who {
    Who {
      agent: agent.into(),
      helper_of: None,
      helper: None,
      script: None,
    }
  }

  fn list(calls: impl IntoIterator<Item = Vec<FileChange>>) -> Files {
    let next = |files: Files, call: Vec<FileChange>| files.after(&done(&who("Codex"), &steps(&files, &call)));
    calls.into_iter().fold(Files::default(), next)
  }

  #[track_caller]
  fn leaves<const N: usize, const M: usize>(calls: [Vec<FileChange>; N], expected: [&str; M]) {
    assert_eq!(in_short(&list(calls)), expected);
  }

  pub(super) fn in_short(files: &Files) -> Vec<String> {
    let in_short = |file: Edited| {
      let how = match file.how {
        How::New => '+',
        How::Changed => '~',
        How::Deleted => '-',
      };
      let from = file.from.map(|from| format!(" from {from}")).unwrap_or_default();
      format!("{how}{}{from}", file.path)
    };
    files.shown().into_iter().map(in_short).collect()
  }

  #[test]
  fn changes_of_a_file_are_seen_from_its_first_version_to_its_last() {
    let calls = [
      writes("a", "1", "2"),
      makes("b", "x"),
      writes("a", "2", "3"),
      writes("b", "x", "y"),
    ];
    let files = list(calls);
    assert_eq!(in_short(&files), ["~a", "+b"]);
    let hash = |text: &str| Some(Text::new(text.into()).hash);
    assert_eq!(files.0[0].pair(), [hash("1"), hash("3")]);
    assert_eq!(files.0[1].pair(), [None, hash("y")]);
  }

  #[test]
  fn changes_leave_out_a_file_that_is_as_it_was() {
    leaves(
      [writes("a", "1", "2"), writes("b", "1", "2"), writes("a", "2", "1")],
      ["~b"],
    );
    leaves([deletes("a", "1"), makes("a", "1")], []);
    leaves([makes("a", "1"), deletes("a", "1")], []);
    leaves([writes("a", "1", "1")], []);
    leaves(
      [
        writes("a", "1", "2"),
        writes("b", "1", "2"),
        writes("a", "2", "1"),
        writes("a", "1", "3"),
      ],
      ["~b", "~a"],
    );
  }

  #[test]
  fn changes_follow_a_file_that_moves() {
    leaves([moves("a", "b", "1", "1", None)], ["~b from a"]);
    leaves([moves("a", "b", "1", "2", None), writes("b", "2", "3")], ["~b from a"]);
    leaves(
      [moves("a", "b", "1", "2", None), moves("b", "c", "2", "2", None)],
      ["~c from a"],
    );
    leaves(
      [moves("a", "b", "1", "2", None), moves("b", "a", "2", "2", None)],
      ["~a"],
    );
    leaves([moves("a", "b", "1", "1", None), moves("b", "a", "1", "1", None)], []);
    leaves([moves("a", "b", "1", "1", None), deletes("b", "1")], ["-a"]);
    leaves([makes("a", "1"), moves("a", "b", "1", "1", None)], ["+b"]);
  }

  #[test]
  fn changes_name_no_place_twice_when_a_file_comes_where_another_was() {
    leaves([moves("a", "b", "1", "1", None), makes("a", "2")], ["~b from a", "+a"]);
    leaves(
      [moves("a", "b", "1", "1", None), makes("a", "2"), deletes("b", "1")],
      ["~a"],
    );
    leaves([deletes("b", "1"), moves("a", "b", "2", "2", None)], ["~b", "-a"]);
    leaves(
      [deletes("b", "1"), makes("a", "2"), moves("a", "b", "2", "2", None)],
      ["~b"],
    );
    leaves([moves("a", "b", "1", "2", Some("3"))], ["~b", "-a"]);
    leaves([makes("b", "3"), moves("a", "b", "1", "2", Some("3"))], ["+b", "-a"]);
    let change_places = || {
      [
        moves("a", "c", "1", "1", None),
        moves("b", "a", "2", "2", None),
        moves("c", "b", "1", "1", None),
      ]
    };
    leaves(change_places(), ["~b from a", "~a from b"]);
    let [first, second, third] = change_places();
    leaves([first, second, third, deletes("b", "1")], ["~a", "-b"]);
  }

  #[test]
  fn changes_take_two_spellings_of_a_place_for_one() {
    leaves(
      [writes(r"src\Csv.rs", "1", "2"), writes(r"SRC\csv.rs", "2", "3")],
      [r"~SRC\csv.rs"],
    );
    leaves([deletes("Csv.rs", "1"), makes("csv.RS", "1")], []);
    leaves([makes("Csv.rs", "1"), deletes("CSV.rs", "1")], []);
  }

  #[test]
  fn changes_go_on_after_somebody_else_has_changed_something() {
    leaves([writes("a", "1", "2"), writes("a", "5", "6")], ["~a"]);
    leaves([deletes("a", "1"), writes("a", "5", "6")], ["~a"]);
    leaves([writes("a", "1", "2"), makes("a", "3")], ["~a"]);
    leaves([makes("a", "1"), makes("a", "3")], ["+a"]);
    leaves([moves("a", "b", "1", "1", None), makes("b", "3")], ["-a", "+b"]);
    leaves(
      [moves("a", "b", "1", "1", None), writes("a", "5", "6")],
      ["~b from a", "+a"],
    );
    leaves([makes("b", "2"), moves("a", "b", "1", "1", None)], ["~b from a"]);
  }

  #[test]
  fn changes_name_who_did_the_last_one() {
    let [claude, codex] = ["Claude Code", "Codex"].map(who);
    let call = |files: &Files, who: &Who, call: Vec<FileChange>| files.after(&done(who, &steps(files, &call)));
    let files = call(&Files::default(), &claude, writes("a", "1", "2"));
    let files = call(&files, &codex, writes("b", "1", "2"));
    let files = call(&files, &codex, moves("a", "c", "2", "2", None));
    let files = call(&files, &claude, makes("a", "3"));
    let by = |files: &Files| {
      let shown = files.shown().into_iter();
      shown.map(|file| (file.path, file.who.agent)).collect::<Vec<_>>()
    };
    let expected = |files: &[(&str, &str)]| {
      let files = files.iter();
      files
        .map(|(path, by)| (path.to_string(), by.to_string()))
        .collect::<Vec<_>>()
    };
    let all = [("c", "Codex"), ("b", "Codex"), ("a", "Claude Code")];
    assert_eq!(by(&files), expected(&all));
    let files = call(&files, &codex, deletes("c", "2"));
    assert_eq!(by(&files), expected(&[("a", "Claude Code"), ("b", "Codex")]));
  }

  #[test]
  fn changes_keep_no_text_that_is_or_was_in_a_file_with_keys() {
    let kept = |files: &Files| files.kept().count();
    let files = list([writes(".env", "KEY=1", "KEY=2")]);
    assert_eq!((in_short(&files), kept(&files)), (vec!["~.env".into()], 0));
    let calls = [
      moves(".env", "notes.txt", "KEY=1", "KEY=1", None),
      writes("notes.txt", "KEY=1", "KEY=1 and 2"),
      moves("notes.txt", "more.txt", "KEY=1 and 2", "KEY=3", None),
    ];
    let files = list(calls.clone());
    assert_eq!(
      (in_short(&files), kept(&files)),
      (vec!["~more.txt from .env".into()], 0)
    );
    let over = moves("more.txt", "other.txt", "KEY=3", "KEY=3", Some("other"));
    let files = list(calls.into_iter().chain([over]));
    assert_eq!(
      (in_short(&files), kept(&files)),
      (vec!["-.env".into(), "~other.txt".into()], 0)
    );

    let write = writes("settings", "KEY=0", "KEY=1");
    assert_eq!(kept(&list([write.clone()])), 2);
    let in_short_and_kept = |calls: Vec<Vec<FileChange>>| {
      let files = list(calls);
      (in_short(&files).join(" "), kept(&files))
    };
    let moved = moves("settings", ".env", "KEY=1", "KEY=1", None);
    let there = "~.env from settings".to_owned();
    assert_eq!(in_short_and_kept(vec![moved.clone()]), (there.clone(), 0));
    assert_eq!(in_short_and_kept(vec![write.clone(), moved.clone()]), (there, 0));
    let over = moves("settings", ".env", "KEY=1", "KEY=1", Some("KEY=9"));
    assert_eq!(
      in_short_and_kept(vec![write.clone(), over]),
      ("-settings ~.env".into(), 0)
    );
    let calls = vec![deletes(".env", "KEY=9"), write, moved];
    assert_eq!(in_short_and_kept(calls), ("~.env -settings".into(), 0));
  }

  #[tokio::test]
  async fn changes_wait_only_so_long_for_their_numbers() {
    async fn in_time<T>(it: impl Future<Output = T>) -> T {
      timeout(Duration::from_secs(60), it).await.unwrap()
    }
    let counting: &Counting = Box::leak(Box::new(Counting {
      places: Semaphore::new(1),
      patience: Duration::from_millis(500),
      compare: &|_, _| unreachable!("nothing is compared"),
    }));
    let (go_on, wait) = std::sync::mpsc::channel::<()>();
    let slow = counting.run(move |counted| {
      counted.send("one").unwrap();
      let _ = wait.recv();
      assert!(counted.send("two").is_err(), "somebody still waits");
    });
    assert_eq!(in_time(slow).await, ["one"]);
    let quick = || counting.run(|counted| counted.send("three").unwrap());
    assert_eq!(in_time(quick()).await, [""; 0]);
    drop(go_on);
    drop(in_time(counting.places.acquire()).await);
    assert_eq!(in_time(quick()).await, ["three"]);
  }

  struct Slow {
    shared: Shared,
    counting: &'static Counting,
    tried: Arc<AtomicUsize>,
    _go_on: std::sync::mpsc::Sender<()>,
    _folder: tempfile::TempDir,
  }

  impl Slow {
    fn new(places: usize) -> Self {
      let folder = tempfile::tempdir().unwrap();
      let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
      let (go_on, wait) = std::sync::mpsc::channel::<()>();
      let (tried, wait) = (Arc::new(AtomicUsize::new(0)), Mutex::new(wait));
      let count = tried.clone();
      let slowly = move |before: &str, after: &str| {
        if after.contains("difficult") {
          count.fetch_add(1, Ordering::Relaxed);
          let _ = wait.lock().unwrap().recv();
        }
        compare(before, after).lines
      };
      Self {
        shared: Shared::new(1, Arc::new(List::of_a_test(store)), 0, Found::default()),
        counting: Box::leak(Box::new(Counting {
          places: Semaphore::new(places),
          patience: Duration::from_secs(2),
          compare: Box::leak(Box::new(slowly)),
        })),
        tried,
        _go_on: go_on,
        _folder: folder,
      }
    }

    async fn call(&self, changes: Vec<FileChange>) -> Vec<String> {
      let files = self.shared.state().files.clone();
      let codex = who("Codex");
      let told = told(&self.shared, self.counting, &files, &codex, Arc::new(changes));
      let at_most = self.counting.patience + Duration::from_secs(60);
      let told = timeout(at_most, told).await.unwrap();
      self.shared.append_changed(1, "call".into(), told);
      let files = self.shared.state().files.clone();
      let saved = serde_json::to_string(&*files).unwrap();
      assert_eq!(serde_json::from_str::<Files>(&saved).unwrap(), *files);
      let numbers = |lines: Lines| format!(" +{} -{}", lines.added, lines.removed);
      let shown = files.shown().into_iter();
      shown
        .map(|file| file.path + &file.lines.map(numbers).unwrap_or_default())
        .collect()
    }

    fn tried(&self) -> usize {
      self.tried.load(Ordering::Relaxed)
    }
  }

  #[tokio::test]
  async fn changes_that_got_no_place_are_counted_with_the_next_call() {
    let chat = Slow::new(1);
    let place = chat.counting.places.acquire().await;
    assert_eq!(chat.call(writes("a", "1", "2")).await, ["a"]);
    drop(place);
    assert_eq!(chat.call(writes("b", "1", "2")).await, ["a +1 -1", "b +1 -1"]);
  }

  #[tokio::test]
  async fn changes_of_a_difficult_file_take_the_time_of_the_others_only_once() {
    let chat = Slow::new(2);
    let large = "large\n".repeat(1000);
    let call = [
      writes("a", "1", "difficult"),
      writes("b", "1", "2"),
      writes("c", "1", &large),
    ];
    assert_eq!(chat.call(call.concat()).await, ["a", "b +1 -1", "c"]);
    let known = ["a", "b +1 -1", "c +1000 -1", "d +1 -1"];
    assert_eq!(chat.call(writes("d", "1", "2")).await, known);
    assert_eq!(chat.call(writes("d", "2", "3")).await, known);
    assert_eq!(chat.tried(), 1);
    assert_eq!(chat.call(writes("a", "difficult", "2")).await[0], "a +1 -1");
  }

  #[tokio::test]
  async fn changes_that_were_compared_too_late_are_tried_again() {
    static PATIENT: Counting = Counting {
      places: Semaphore::const_new(1),
      patience: Duration::from_secs(60),
      compare: &|before, after| compare(before, after).lines,
    };
    let mut chat = loop {
      let chat = Slow::new(2);
      let places = chat.counting.places.acquire_many(2).await;
      let late = async {
        tokio::time::sleep(chat.counting.patience * 3 / 4).await;
        drop(places);
      };
      let (files, ()) = tokio::join!(chat.call(writes("a", "1", "difficult")), late);
      assert_eq!(files, ["a"]);
      // On a busy computer it can come so late that nobody waits any more, and then nothing is compared.
      if chat.tried() == 1 {
        break chat;
      }
    };
    chat.counting = &PATIENT;
    assert_eq!(chat.call(writes("b", "1", "2")).await, ["a +1 -1", "b +1 -1"]);
  }

  pub(super) fn random() -> impl FnMut(usize) -> usize {
    let mut random = 88_172_645_463_325_252_u64;
    move |end| {
      random ^= random << 13;
      random ^= random >> 7;
      random ^= random << 17;
      random as usize % end
    }
  }

  #[track_caller]
  fn have_paths_of_their_own(files: &Files) {
    let shown = files.shown();
    let paths: BTreeSet<_> = shown.iter().map(|file| file.path.to_lowercase()).collect();
    assert_eq!(paths.len(), shown.len(), "{files:?}");
  }

  #[test]
  fn changes_name_each_file_once_whatever_somebody_else_does() {
    let mut below = random();
    for _ in 0..3000 {
      let mut files = Files::default();
      for _ in 0..12 {
        let [from, to] = [below(5), below(5)].map(|place| ["a", "b", "c", "d", "A"][place]);
        let [before, after] = [below(3), below(3)].map(|text| ["1", "2", "3"][text]);
        let call = match below(5) {
          0 => makes(to, after),
          1 => deletes(from, before),
          2 | 3 if from != to => moves(from, to, before, after, [None, Some("4")][below(2)]),
          _ => writes(from, before, after),
        };
        files = files.after(&done(&who("Codex"), &steps(&files, &call)));
        have_paths_of_their_own(&files);
      }
    }
  }

  const PLACES: [&str; 5] = ["a", "b", "c", "d", "e"];

  pub(super) type Disk = BTreeMap<&'static str, &'static str>;

  pub(super) fn first() -> Disk {
    BTreeMap::from([("a", "1"), ("b", "2"), ("c", "3")])
  }

  pub(super) fn any_call(below: &mut impl FnMut(usize) -> usize, disk: &mut Disk) -> Vec<FileChange> {
    let (place, text) = (PLACES[below(5)], ["1", "2", "3", "4"][below(4)]);
    match (disk.get(place).copied(), below(3)) {
      (None, _) => {
        disk.insert(place, text);
        makes(place, text)
      }
      (Some(before), 1) => {
        disk.remove(place);
        deletes(place, before)
      }
      (Some(before), what) => {
        let to = PLACES[below(5)];
        if what == 0 || to == place {
          disk.insert(place, text);
          return writes(place, before, text);
        }
        disk.remove(place);
        moves(place, to, before, text, disk.insert(to, text))
      }
    }
  }

  pub(super) fn differs(place: &str, version: &Option<Version>, disk: &Disk) -> bool {
    let there = disk.get(place).map(|text| Text::new((*text).into()).hash);
    version.as_ref().map(|version| &version.hash) != there.as_ref()
  }

  #[track_caller]
  pub(super) fn tell_what_differs(files: &Files, first: &Disk, disk: &Disk) {
    let mut told = BTreeSet::new();
    for file in &files.0 {
      assert!(!file.is_as_it_was());
      if let Some(was) = &file.was {
        assert!(!differs(&was.shown, &file.was, first));
        told.insert(was.shown.clone());
      }
      assert!(!differs(&file.now().unwrap().shown, &file.is, disk));
      told.extend(file.is.iter().map(|is| is.shown.clone()));
    }
    for place in PLACES {
      assert!(
        told.contains(place) || first.get(place) == disk.get(place),
        "{place} {files:?}"
      );
    }
    have_paths_of_their_own(files);
  }

  #[test]
  fn changes_tell_what_differs_whatever_happens() {
    let mut below = random();
    for _ in 0..3000 {
      let (mut disk, mut files) = (first(), Files::default());
      for _ in 0..12 {
        let call = any_call(&mut below, &mut disk);
        files = files.after(&done(&who("Codex"), &steps(&files, &call)));
        tell_what_differs(&files, &first(), &disk);
      }
    }
  }
}
