//! What agents have done to files in a chat, beginning with what the files were before.
//!
//! Of each file the chat knows two versions: what it was before its first change here, and what it is after the last. The
//! list of them is worked out anew with each call that changes files, and saved together with the entry of that call. The
//! texts of the versions are saved beside it under their hashes, for as long as a file in the list has them.
//!
//! What a call is about to do is noted before it does, see [`notes`].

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

use super::shared::Shared;
use crate::tools::change::FileChange;
use crate::tools::path::{Place, holds_keys};
use crate::tools::text::Text;

pub(super) mod notes;

/// The text of a larger file is not kept, in bytes.
const LARGEST_KEPT: u64 = 1024 * 1024;
/// Up to here the lines of a single call are counted.
const LARGEST_COUNTED: u64 = 8 * LARGEST_KEPT;
/// A megabyte takes a fraction of a second, but there are texts with which it is much more, see [`compare`].
pub(super) static COUNTING: Counting = Counting {
  places: Semaphore::const_new(4),
  patience: Duration::from_secs(5),
  compare: &|before, after| compare(before, after).lines,
};

/// A file as it was at some time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Version {
  /// [`Place::full`]
  full: String,
  shown: String,
  hash: String,
  bytes: u64,
}

impl Version {
  fn new(place: &Place, text: &Text) -> Self {
    Self {
      full: place.full.to_string_lossy().into_owned(),
      shown: place.shown.clone(),
      hash: text.hash.clone(),
      bytes: text.whole.len() as u64,
    }
  }

  fn is_small(&self) -> bool {
    self.bytes <= LARGEST_KEPT
  }
}

/// For Windows, two names that differ only in their letter case are one. A folder can be told to keep them apart, but
/// hardly any is, and there two such files count as one here.
fn is_same(one: &str, other: &str) -> bool {
  one == other || one.to_lowercase() == other.to_lowercase()
}

/// Texts by their hashes.
pub(super) type Texts = HashMap<String, Arc<str>>;
/// The hashes of a file before and after. `None` where there is none.
type Pair = [Option<String>; 2];

/// By how many lines the versions of a file differ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Count {
  /// It had no turn yet, or its texts are not kept.
  #[default]
  Open,
  /// It was tried and took too long. It is not tried again until one of the versions is another, for each try holds a call
  /// up.
  TooLong,
  Known(Lines),
}

/// A file that an agent has changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct File {
  was: Option<Version>,
  is: Option<Version>,
  /// It is likely to hold keys, or its text was once in such a file, or is in one now. So none of its texts is kept.
  keys: bool,
  /// Who changed it last.
  who: Who,
  lines: Count,
}

impl File {
  fn versions(&self) -> impl Iterator<Item = &Version> {
    self.was.iter().chain(&self.is)
  }

  fn pair(&self) -> Pair {
    [&self.was, &self.is].map(|version| Some(version.as_ref()?.hash.clone()))
  }

  /// Both texts, or neither: one alone does not show what is changed.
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

  /// The version under whose path it is shown. There is always one, unless it is about to leave the list.
  fn now(&self) -> Option<&Version> {
    self.is.as_ref().or(self.was.as_ref())
  }

  /// The two texts, for whoever has them: the hashes of those that are kept.
  pub fn texts(&self) -> Vec<String> {
    let versions = self.versions().filter(|_| self.is_kept());
    versions.map(|version| version.hash.clone()).collect()
  }

  /// As a window gets it. If a text is not there, both are left out.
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
      after: side(&self.is),
    }
  }

  fn shown(&self) -> Option<Edited> {
    let now = self.now()?;
    let moved = self.was.as_ref().filter(|was| !is_same(&was.full, &now.full));
    Some(Edited {
      path: now.shown.clone(),
      from: moved.map(|was| was.shown.clone()),
      how: how(self.was.is_some(), self.is.is_some()),
      lines: match self.lines {
        Count::Known(lines) => Some(lines),
        Count::Open | Count::TooLong => None,
      },
      who: self.who.clone(),
    })
  }
}

fn how(was: bool, is: bool) -> How {
  match (was, is) {
    (false, _) => How::New,
    (true, true) => How::Changed,
    (true, false) => How::Deleted,
  }
}

/// The files of a chat that are not as they were. The one that was changed first comes first.
///
/// No two of them were at the same place or are there now, and none is where another was deleted. So each has a path of its
/// own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Files(Vec<File>);

impl Files {
  pub fn shown(&self) -> Vec<Edited> {
    self.0.iter().filter_map(File::shown).collect()
  }

  /// By its [`Edited::path`].
  pub fn find(&self, path: &str) -> Option<&File> {
    self
      .0
      .iter()
      .find(|file| file.now().is_some_and(|now| now.shown == path))
  }

  /// The hashes of all texts that the chat keeps. Beside one that is too large the other one is kept as well, for the file
  /// can be smaller again.
  pub fn kept(&self) -> impl Iterator<Item = &str> {
    let files = self.0.iter().filter(|file| !file.keys);
    let versions = files.flat_map(File::versions).filter(|version| version.is_small());
    versions.map(|version| &*version.hash)
  }

  /// The files after a call that has done this to some of them.
  fn after(&self, call: &[File]) -> Self {
    let mut files = self.clone();
    for file in call {
      files.change(file.clone());
    }
    files.0.retain(|file| !file.is_as_it_was());
    files
  }

  /// What became of a file by one call.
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
    });
    self.0.len() - 1
  }

  /// The one that this version is of. If the list has none, it is here for the first time.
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
    self.0[at].is = None;
    self.0[at].who = who.clone();
    while let Some(was) = &self.0[at].was
      && let Some(other) = self.position(|file| file.is_at(&was.full))
    {
      let file = &mut self.0[other];
      let (is, by, keys) = (file.is.take(), mem::replace(&mut file.who, who.clone()), file.keys);
      let file = &mut self.0[at];
      (file.is, file.who) = (is, by);
      file.keys |= keys;
      at = other;
    }
  }
}

/// What a call does at one place.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Step {
  before: Option<Version>,
  after: Option<Version>,
  /// [`FileChange::moved_from`]
  moved_from: Option<String>,
  /// See [`File::keys`].
  keys: bool,
}

impl Step {
  /// [`Place::full`]
  fn full(&self) -> &str {
    let version = self.before.as_ref().or(self.after.as_ref());
    version.map(|version| &*version.full).unwrap_or_default()
  }

  /// Those whose texts are kept.
  fn kept(&self) -> impl Iterator<Item = &Version> {
    let versions = self.before.iter().chain(&self.after);
    versions.filter(|version| !self.keys && version.is_small())
  }
}

/// What a call does to its files, when the list is this one. A file that stays as it is has no step.
fn steps(files: &Files, changes: &[FileChange]) -> Vec<Step> {
  let has_keys = |full: &Path| {
    let there = full.to_string_lossy();
    let mut with_keys = files.0.iter().filter(|file| file.keys);
    holds_keys(full) || with_keys.any(|file| file.is_at(&there) || file.is_deleted_at(&there))
  };
  let step = |change: &FileChange| {
    let Place { full, .. } = &change.place;
    let version = |text: &Option<Text>| Some(Version::new(&change.place, text.as_ref()?));
    // A text that comes from a file with keys has them as well, and so has one that goes where keys are.
    let mut goes_to = changes.iter().filter(|other| other.moved_from.as_ref() == Some(full));
    Step {
      before: version(&change.before),
      after: version(&change.after),
      moved_from: change
        .moved_from
        .as_ref()
        .map(|from| from.to_string_lossy().into_owned()),
      keys: has_keys(full)
        || change.moved_from.as_deref().is_some_and(has_keys)
        || goes_to.any(|other| has_keys(&other.place.full)),
    }
  };
  let changes_something = changes.iter().filter(|change| !change.changes_nothing());
  changes_something.map(step).collect()
}

/// What a call has done to files, for its entry: each as it was before the call and as it is after it.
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
    });
  }
  done
}

/// What a call has changed, as the chat writes it down.
#[derive(Debug)]
pub(super) struct Told {
  /// Empty if the call has changed nothing after all.
  pub edited: Vec<Edited>,
  pub files: Files,
  /// Those that are new in the list.
  pub texts: Texts,
}

/// The same before its lines are counted.
struct Uncounted {
  call: Vec<File>,
  files: Files,
}

impl Uncounted {
  /// A call has done this, and the list was this one until then.
  fn new(files: &Files, call: Vec<File>) -> Self {
    // Most files of the list are as they were before this call.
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

  /// Those whose lines are worth counting and not known.
  fn open(&self) -> impl Iterator<Item = &File> {
    let is_small = |file: &&File| file.versions().all(|version| version.bytes <= LARGEST_COUNTED);
    let listed = self.files.0.iter().filter(|file| file.is_kept());
    let all = self.call.iter().filter(is_small).chain(listed);
    all.filter(|file| file.lines == Count::Open)
  }

  fn counted(mut self, counts: &HashMap<Pair, Count>, texts: Texts) -> Told {
    self.fill_in(counts);
    Told {
      edited: self.call.iter().filter_map(File::shown).collect(),
      files: self.files,
      texts,
    }
  }
}

/// What to compare for these files, each pair once. The smallest is first, so that a large one does not take the time of
/// all others.
fn pairs<'a>(files: impl Iterator<Item = &'a File>) -> Vec<Pair> {
  let mut files: Vec<_> = files.collect();
  files.sort_by_key(|file| file.versions().map(|version| version.bytes).sum::<u64>());
  let mut seen = HashSet::new();
  let pairs = files.into_iter().map(File::pair);
  pairs.filter(|pair| seen.insert(pair.clone())).collect()
}

/// Works out what the chat writes down of a call. If a text cannot be read or the counting goes wrong, some lines are not
/// known, and all the rest is told all the same.
///
/// It also counts the lines of those files in the list that had no turn with an earlier call.
pub(super) async fn told(
  chat: &Shared,
  counting: &'static Counting,
  files: &Files,
  who: &Who,
  changes: Arc<Vec<FileChange>>,
) -> Told {
  let told = Uncounted::new(files, done(who, &steps(files, &changes)));
  let wanted = pairs(told.open());
  let written = by_hash(&changes);
  let sides = wanted.iter().flatten().flatten();
  let missing = sides
    .filter(|hash| !written.contains_key(hash.as_str()))
    .cloned()
    .collect();
  let before: HashSet<_> = files.kept().collect();
  let new = told.files.kept().filter(|hash| !before.contains(hash));
  let texts = new
    .filter_map(|hash| Some((hash.to_owned(), Arc::from(*written.get(hash)?))))
    .collect();
  let kept = chat.texts(missing).await.unwrap_or_else(|error| {
    tracing::error!(%error, chat = chat.chat, "what files were before cannot be read");
    Texts::new()
  });
  let counts = counting.count(wanted, changes, kept).await;
  told.counted(&counts, texts)
}

/// The texts of a call.
fn by_hash(changes: &[FileChange]) -> HashMap<&str, &str> {
  let texts = changes
    .iter()
    .flat_map(|change| change.before.iter().chain(&change.after));
  texts.map(|text| (&*text.hash, &*text.whole)).collect()
}

/// Lets comparisons run for as long as a call may wait, and only a few at a time over all chats: no thread can be stopped,
/// so without that an agent that writes the same difficult file again and again would soon have all of them.
pub(super) struct Counting {
  places: Semaphore,
  patience: Duration,
  compare: &'static (dyn Fn(&str, &str) -> Lines + Send + Sync),
}

impl Counting {
  /// Runs this on a thread of its own. What it has sent when the time is over is what there is, and that is nothing if it
  /// got no place until then.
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

  /// Counts the lines of these pairs one after the other, as many as there is time for. One that had no turn is not in the
  /// answer, or [`Count::Open`] still.
  async fn count(&'static self, wanted: Vec<Pair>, changes: Arc<Vec<FileChange>>, kept: Texts) -> HashMap<Pair, Count> {
    if wanted.is_empty() {
      return HashMap::new();
    }
    // One that begins later may have had too little time, and not be too much.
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
        // This is what is known of it if nothing comes after it.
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
    // What was told last of a pair counts.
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
      full: format!(r"\\?\C:\app\{path}").into(),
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

  /// In the order of `apply_patch`. `there` is what stood at the new place.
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
    }
  }

  fn list(calls: impl IntoIterator<Item = Vec<FileChange>>) -> Files {
    let next = |files: Files, call: Vec<FileChange>| files.after(&done(&who("Codex"), &steps(&files, &call)));
    calls.into_iter().fold(Files::default(), next)
  }

  /// `+` is new, `-` is deleted, `~` is changed or moved.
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
    // Changed again, it is the last one.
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
    // Another one at the old place.
    leaves([moves("a", "b", "1", "1", None), makes("a", "2")], ["~b from a", "+a"]);
    leaves(
      [moves("a", "b", "1", "1", None), makes("a", "2"), deletes("b", "1")],
      ["~a"],
    );
    // One that was deleted at the new place.
    leaves([deletes("b", "1"), moves("a", "b", "2", "2", None)], ["~b", "-a"]);
    leaves(
      [deletes("b", "1"), makes("a", "2"), moves("a", "b", "2", "2", None)],
      ["~b"],
    );
    // Over one that was there.
    leaves([moves("a", "b", "1", "2", Some("3"))], ["~b", "-a"]);
    leaves([makes("b", "3"), moves("a", "b", "1", "2", Some("3"))], ["+b", "-a"]);
    // Two that have changed their places, and then one of them goes.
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

  /// With a command, or it was the person.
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
    // Over another one.
    let over = moves("more.txt", "other.txt", "KEY=3", "KEY=3", Some("other"));
    let files = list(calls.into_iter().chain([over]));
    assert_eq!(
      (in_short(&files), kept(&files)),
      (vec!["-.env".into(), "~other.txt".into()], 0)
    );

    // The other way round: what was in a file like any other is where the keys are now.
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

  /// Nothing can stop a comparison. So the call goes on without it, and it takes its place from the next one.
  #[tokio::test]
  async fn changes_wait_only_so_long_for_their_numbers() {
    async fn in_time<T>(it: impl Future<Output = T>) -> T {
      timeout(Duration::from_secs(10), it).await.unwrap()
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

  /// A chat that compares in no time, but for texts with "difficult" in them: with those it is not done before the test is.
  struct Slow {
    shared: Shared,
    counting: &'static Counting,
    /// How often it was tried with a difficult one.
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
        shared: Shared::new(1, Arc::new(List::new(store)), 0, Found::default()),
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

    /// The list after a call that has done this, with the numbers that are known.
    async fn call(&self, changes: Vec<FileChange>) -> Vec<String> {
      let files = self.shared.state().files.clone();
      let codex = who("Codex");
      let told = told(&self.shared, self.counting, &files, &codex, Arc::new(changes));
      let told = timeout(Duration::from_secs(10), told).await.unwrap();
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

  /// The others have all the places. It was not its fault, so the next call counts it as well.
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
    // The small one goes first, wherever it is in the call. The large one has no turn any more.
    assert_eq!(chat.call(call.concat()).await, ["a", "b +1 -1", "c"]);
    let known = ["a", "b +1 -1", "c +1000 -1", "d +1 -1"];
    assert_eq!(chat.call(writes("d", "1", "2")).await, known);
    assert_eq!(chat.call(writes("d", "2", "3")).await, known);
    assert_eq!(chat.tried(), 1);
    // By now it is another one.
    assert_eq!(chat.call(writes("a", "difficult", "2")).await[0], "a +1 -1");
  }

  /// It had only the rest of the time, so nobody knows whether it is difficult.
  #[tokio::test]
  async fn changes_that_were_compared_too_late_are_tried_again() {
    let chat = Slow::new(2);
    let places = chat.counting.places.acquire_many(2).await;
    let late = async {
      tokio::time::sleep(chat.counting.patience * 3 / 4).await;
      drop(places);
    };
    let (files, ()) = tokio::join!(chat.call(writes("a", "1", "difficult")), late);
    assert_eq!((files, chat.tried()), (vec!["a".to_owned()], 1));
    assert_eq!(chat.call(writes("b", "1", "2")).await, ["a", "b +1 -1"]);
    assert_eq!(chat.tried(), 2);
  }

  /// Numbers below the one it is given, the same ones each time.
  fn random() -> impl FnMut(usize) -> usize {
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

  /// Somebody else changes files as well, so what a call finds is not what the one before it has left.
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

  /// A few files, changed in every way there is, and each time the list tells exactly what has become of them.
  #[test]
  fn changes_tell_what_differs_whatever_happens() {
    let mut below = random();
    const PLACES: [&str; 5] = ["a", "b", "c", "d", "e"];
    for _ in 0..3000 {
      let first = BTreeMap::from([("a", "1"), ("b", "2"), ("c", "3")]);
      let (mut disk, mut files) = (first.clone(), Files::default());
      for _ in 0..12 {
        let (place, text) = (PLACES[below(5)], ["1", "2", "3", "4"][below(4)]);
        let call = match (disk.get(place).copied(), below(3)) {
          (None, _) => {
            disk.insert(place, text);
            makes(place, text)
          }
          (Some(before), 0) => {
            disk.insert(place, text);
            writes(place, before, text)
          }
          (Some(before), 1) => {
            disk.remove(place);
            deletes(place, before)
          }
          (Some(before), _) => {
            let to = PLACES[below(5)];
            if to == place {
              continue;
            }
            disk.remove(place);
            moves(place, to, before, text, disk.insert(to, text))
          }
        };
        files = files.after(&done(&who("Codex"), &steps(&files, &call)));

        let hash = |text: &str| Text::new(text.into()).hash;
        let mut told = BTreeSet::new();
        for file in &files.0 {
          assert!(!file.is_as_it_was());
          if let Some(was) = &file.was {
            assert_eq!(Some(&was.hash), first.get(&*was.shown).map(|text| hash(text)).as_ref());
            told.insert(was.shown.clone());
          }
          match &file.is {
            Some(is) => assert_eq!(Some(&is.hash), disk.get(&*is.shown).map(|text| hash(text)).as_ref()),
            None => assert!(!disk.contains_key(&*file.now().unwrap().shown)),
          }
          told.extend(file.is.iter().map(|is| is.shown.clone()));
        }
        for place in PLACES {
          assert!(
            told.contains(place) || first.get(place) == disk.get(place),
            "{place} {files:?}"
          );
        }
        have_paths_of_their_own(&files);
      }
    }
  }
}
