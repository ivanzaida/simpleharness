use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use std::{fs, io};

use serde::{Deserialize, Serialize};
use simpleharness_link::chat::{Changed, ChatId};
use simpleharness_link::diff::compare;
use simpleharness_link::question::Who;
use tokio::sync::Semaphore;
use tokio::sync::mpsc::unbounded_channel;
use tokio::task::JoinSet;
use tokio::time::timeout;

use super::kept::Kept;
use super::{Count, Counting, Files, Step, Texts, Uncounted, Version, by_hash, done, pairs, steps};
use crate::conversation::database;
use crate::store::{Store, StoreError};
use crate::tools::change::{Meant, patiently};
use crate::tools::log::hash;
use crate::tools::path::disk_of;

#[derive(Debug, Serialize, Deserialize)]
pub(in crate::conversation) struct Note {
  who: Who,
  call: String,
  steps: Vec<Step>,
  beside: Vec<String>,
  #[serde(default)]
  new_folders: Vec<String>,
}

impl Note {
  pub fn new(files: &Files, what: &Meant) -> Self {
    Self {
      who: what.who.clone(),
      call: what.call.clone(),
      steps: steps(files, &what.files),
      beside: what.beside().map(|path| path.to_string_lossy().into_owned()).collect(),
      new_folders: what.new_folders.clone(),
    }
  }

  pub fn texts<'a>(&'a self, what: &'a Meant) -> BTreeMap<&'a str, &'a str> {
    let texts = by_hash(&what.files);
    let kept = self.steps.iter().flat_map(Step::kept);
    kept
      .filter_map(|version| Some((&*version.hash, *texts.get(&*version.hash)?)))
      .collect()
  }
}

#[derive(Debug)]
pub(in crate::conversation) struct Left {
  pub chat: ChatId,
  pub files: Files,
  /// The oldest first.
  pub notes: Vec<Note>,
  pub texts: Texts,
}

/// Whether what is under this path is what was there before a call. An error means that nobody can tell.
type Look = dyn Fn(&Path, Option<&Version>) -> io::Result<bool> + Send + Sync;

impl Left {
  fn look(&self, look: &Look, undone: impl Fn(usize, usize)) {
    // What a later call has found there says more than the disk, on which that one has gone on.
    let mut later: HashMap<String, Option<&Version>> = HashMap::new();
    for (note, Note { steps, .. }) in self.notes.iter().enumerate().rev() {
      for (number, step) in steps.iter().enumerate() {
        let before = step.before.as_ref();
        let is_as_before = match later.get(&step.full().to_lowercase()) {
          Some(found) => Ok(found.map(|found| &found.hash) == before.map(|before| &before.hash)),
          None => look(Path::new(step.full()), before),
        };
        match is_as_before {
          Ok(true) => undone(note, number),
          Ok(false) => {}
          Err(error) => tracing::warn!(%error, chat = self.chat, "nobody can tell whether a file was changed"),
        }
      }
      let found = steps
        .iter()
        .map(|step| (step.full().to_lowercase(), step.before.as_ref()));
      later.extend(found);
    }
  }

  /// An old version that a refused call had to leave is safe: it got another name before anybody was told of it.
  fn clear(&self) {
    for path in self.notes.iter().flat_map(|note| &note.beside) {
      let removed = patiently(|| match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
      });
      if let Err(error) = removed {
        tracing::error!(%error, file = path, "what a crash has left beside a file cannot be removed");
      }
    }
  }
}

#[derive(Debug, Default)]
pub(in crate::conversation) struct Settled {
  pub calls: Vec<(Changed, Kept)>,
  pub files: Files,
  pub texts: Texts,
}

/// A disk can take minutes to say that it is not there, so the looking gets no more time than the counting.
pub(in crate::conversation) struct Settling {
  look: &'static Look,
  counting: Counting,
}

pub(in crate::conversation) static SETTLING: Settling = Settling {
  look: &is_as_before,
  counting: Counting {
    places: Semaphore::const_new(1),
    patience: Duration::from_secs(2),
    compare: &|before, after| compare(before, after).lines,
  },
};

fn is_as_before(path: &Path, before: Option<&Version>) -> io::Result<bool> {
  let found = match fs::metadata(path) {
    Err(error) if error.kind() == io::ErrorKind::NotFound => {
      // If its whole disk is not there today, this tells nothing.
      disk_of(path).metadata()?;
      return Ok(before.is_none());
    }
    found => found?,
  };
  let Some(before) = before else { return Ok(false) };
  Ok(found.is_file() && found.len() == before.bytes && hash(&fs::read(path)?) == before.hash)
}

/// The notes stay until the chats have what comes of it: if this runner ends before that, the next one does it again.
pub(in crate::conversation) async fn settle(
  store: &Store,
  settling: &'static Settling,
) -> Result<HashMap<ChatId, Settled>, StoreError> {
  let left: Vec<_> = store.read(database::left).await?.into_iter().map(Arc::new).collect();
  if left.is_empty() {
    return Ok(HashMap::new());
  }
  let undone = undone(&left, settling).await;

  let mut calls = Vec::new();
  for (at, left) in left.iter().enumerate() {
    let mut files = left.files.clone();
    for (number, note) in left.notes.iter().enumerate() {
      let steps = note.steps.iter().enumerate();
      let steps = steps.filter(|(step, _)| !undone.contains(&(at, number, *step)));
      let steps: Vec<_> = steps.map(|(_, step)| step.clone()).collect();
      tracing::warn!(
        chat = left.chat,
        files = note.steps.len(),
        done = steps.len(),
        "a crash has interrupted a call that changes files"
      );
      if !steps.is_empty() {
        let uncounted = Uncounted::new(&files, done(&note.who, &steps));
        files = uncounted.files.clone();
        let mut kept = Kept::of(&note.who, &steps);
        kept.add_new_folders(&note.new_folders);
        calls.push((left, &note.call, kept, uncounted));
      }
    }
  }

  // Those of all calls at once, so that together they take no longer than one.
  let wanted = pairs(calls.iter().flat_map(|(.., uncounted)| uncounted.open()));
  let hashes: Vec<String> = wanted.iter().flatten().flatten().cloned().collect();
  let chats: Vec<_> = left.iter().map(|left| left.chat).collect();
  let mut texts = store
    .read(move |look| {
      let mut texts = Texts::new();
      for chat in chats {
        texts.extend(database::texts(look, chat, hashes.clone())?);
      }
      Ok(texts)
    })
    .await?;
  texts.extend(left.iter().flat_map(|left| left.texts.clone()));
  let mut counts = settling.counting.count(wanted, Arc::default(), texts).await;
  // A call waits longer than this, so the next one tries it once more.
  counts.retain(|_, count| *count != Count::TooLong);

  let mut settled: HashMap<ChatId, Settled> = HashMap::new();
  for (left, call, kept, uncounted) in calls {
    let (edited, files) = uncounted.counted(&counts);
    let settled = settled.entry(left.chat).or_default();
    let call = Changed {
      call: call.clone(),
      files: edited,
    };
    settled.calls.push((call, kept));
    (settled.files, settled.texts) = (files, left.texts.clone());
  }
  Ok(settled)
}

/// A step is not among them if nobody can tell in time: a change too many can be looked at, a missing one cannot.
async fn undone(left: &[Arc<Left>], settling: &'static Settling) -> HashSet<(usize, usize, usize)> {
  let (sender, mut told) = unbounded_channel();
  let mut looking = JoinSet::new();
  // Each chat has a thread of its own, so that one whose disk does not answer takes no time from the others. One that is
  // late still removes what is left.
  for (at, left) in left.iter().cloned().enumerate() {
    let sender = sender.clone();
    looking.spawn_blocking(move || {
      left.look(settling.look, |note, step| _ = sender.send((at, note, step)));
      left.clear();
    });
  }
  drop(sender);
  let mut undone = HashSet::new();
  let all = async {
    while let Some(step) = told.recv().await {
      undone.insert(step);
    }
    while let Some(looked) = looking.join_next().await {
      if let Err(error) = looked {
        tracing::error!(%error, "what a crash has left could not be looked at");
      }
    }
  };
  if timeout(settling.counting.patience, all).await.is_err() {
    tracing::warn!("a disk takes too long to say what a crash has left");
  }
  undone
}

#[cfg(test)]
mod tests {
  use std::future::ready;
  use std::sync::Mutex;
  use std::sync::mpsc::{Sender, channel};
  use std::time::Instant;

  use simpleharness_link::approval::Mode;
  use simpleharness_link::changes::Lines;
  use tempfile::TempDir;

  use super::super::tests::{in_short, who, writes};
  use super::*;
  use crate::conversation::database::Found;
  use crate::conversation::list::List;
  use crate::conversation::shared::Shared;
  use crate::tools::change::FileChange;

  fn has(text: &'static str) -> &'static Look {
    Box::leak(Box::new(move |_: &Path, before: Option<&Version>| {
      Ok(before.is_some_and(|before| before.hash == hash(text.as_bytes())))
    }))
  }

  struct Crashed {
    store: Arc<Store>,
    _folder: TempDir,
  }

  impl Crashed {
    fn new() -> Self {
      let folder = tempfile::tempdir().unwrap();
      let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
      Self { store, _folder: folder }
    }

    async fn chat<const N: usize>(&self, calls: [Vec<FileChange>; N]) -> ChatId {
      self.open(calls).await.chat
    }

    async fn open<const N: usize>(&self, calls: [Vec<FileChange>; N]) -> Shared {
      let begin = self
        .store
        .write(|change| database::begin(change, "app", Mode::Write, None, 0));
      let chat = begin.await.unwrap();
      let list = Arc::new(List::new(
        self.store.clone(),
        Arc::<crate::clock::SystemClock>::default(),
      ));
      let shared = Shared::new(chat, list, 0, Found::default());
      for call in calls {
        let what = Meant::new(&who("Codex"), "call", &Arc::new(call)).unwrap();
        shared.note(Arc::new(what)).await.unwrap();
      }
      shared
    }

    async fn settled(
      &self,
      look: &'static Look,
      compare: &'static (dyn Fn(&str, &str) -> Lines + Send + Sync),
    ) -> HashMap<ChatId, Settled> {
      let settling = Box::leak(Box::new(Settling {
        look,
        counting: Counting {
          places: Semaphore::new(1),
          patience: Duration::from_millis(500),
          compare,
        },
      }));
      let begun = Instant::now();
      let settled = settle(&self.store, settling).await.unwrap();
      assert!(begun.elapsed() < Duration::from_secs(10), "{:?}", begun.elapsed());
      settled
    }
  }

  fn lines(before: &str, after: &str) -> Lines {
    compare(before, after).lines
  }

  #[tokio::test]
  async fn changes_that_the_next_call_has_undone_are_known_after_a_crash() {
    let crashed = Crashed::new();
    let back = crashed.chat([writes("a", "1", "2"), writes("A", "2", "1")]).await;
    let on = crashed.chat([writes("a", "1", "2"), writes("a", "2", "3")]).await;
    let settled = crashed.settled(has("1"), &lines).await;
    let of = |chat: ChatId| (settled[&chat].calls.len(), in_short(&settled[&chat].files));
    assert_eq!(of(back), (2, Vec::new()));
    assert_eq!(of(on), (2, vec!["~a".into()]));
    let settled = crashed.settled(has("2"), &lines).await;
    assert_eq!(settled[&on].calls.len(), 1);
    assert_eq!(settled[&back].calls.len(), 1);
  }

  fn blocks() -> (Sender<()>, impl Fn() + Send + Sync) {
    let (go_on, wait) = channel::<()>();
    let wait = Mutex::new(wait);
    (go_on, move || _ = wait.lock().unwrap().recv())
  }

  #[tokio::test]
  async fn changes_on_a_disk_that_does_not_answer_count_as_done() {
    let crashed = Crashed::new();
    let call = [writes("a", "1", "2"), writes("slow", "1", "2"), writes("b", "1", "2")];
    let slow = crashed.chat([call.concat()]).await;
    let other = crashed.chat([writes("a", "1", "2")]).await;
    let (_go_on, block) = blocks();
    let look: &Look = Box::leak(Box::new(move |path: &Path, _: Option<&Version>| {
      if path.ends_with("slow") {
        block();
      }
      Ok(true)
    }));
    let settled = crashed.settled(look, &lines).await;
    assert_eq!(in_short(&settled[&slow].files), ["~slow", "~b"]);
    assert!(!settled.contains_key(&other));
  }

  #[tokio::test]
  async fn changes_that_take_long_to_compare_do_not_hold_up_the_start() {
    let crashed = Crashed::new();
    let call = [writes("a", "1", "difficult"), writes("b", "1", "2")];
    let chat = crashed.chat([call.concat()]).await;
    let (_go_on, block) = blocks();
    let compare = Box::leak(Box::new(move |before: &str, after: &str| {
      if after == "difficult" {
        block();
      }
      lines(before, after)
    }));
    let settled = &crashed.settled(has("2"), compare).await[&chat];
    let known: Vec<_> = settled.files.0.iter().map(|file| file.lines).collect();
    let one = Count::Known(Lines { added: 1, removed: 1 });
    assert_eq!(known, [Count::Open, one]);
    assert_eq!(settled.calls[0].0.files.len(), 2);
  }

  #[tokio::test]
  async fn changes_that_were_refused_are_answered_when_the_note_is_gone() {
    let crashed = Crashed::new();
    let shared = crashed.open([writes("a", "1", "2")]).await;
    let left = async || crashed.store.read(database::left).await.unwrap().len();
    tokio::select! {
      biased;
      () = shared.forget(1) => panic!("nobody has saved it yet"),
      () = ready(()) => {}
    }
    assert_eq!(left().await, 1);
    let saving = async {
      tokio::select! {
        () = shared.forget(1) => {}
        () = shared.keep_saving() => {}
      }
    };
    timeout(Duration::from_secs(10), saving).await.unwrap();
    assert_eq!(left().await, 0);
  }

  #[tokio::test]
  async fn changes_of_another_chat_keep_a_note_that_has_the_number_of_an_older_one() {
    let crashed = Crashed::new();
    let deleted = crashed.open([writes("a", "1", "2")]).await;
    let chat = deleted.chat;
    let delete = crashed.store.write(move |change| database::delete(change, chat));
    assert_eq!(delete.await.unwrap(), Some(chat));
    let other = crashed.chat([writes("b", "1", "2")]).await;
    let numbers =
      |look: &rusqlite::Connection| look.query_row("SELECT max(id) FROM chat_notes", [], |row| row.get::<_, i64>(0));
    assert_eq!(crashed.store.read(numbers).await.unwrap(), 1);
    let saving = async {
      tokio::select! {
        () = deleted.forget(1) => {}
        () = deleted.keep_saving() => {}
      }
    };
    timeout(Duration::from_secs(10), saving).await.unwrap();
    let left = crashed.store.read(database::left).await.unwrap();
    assert_eq!(left.iter().map(|left| left.chat).collect::<Vec<_>>(), [other]);
  }

  #[tokio::test]
  async fn changes_whose_note_cannot_be_read_do_not_keep_the_runner_from_beginning() {
    let crashed = Crashed::new();
    let chat = crashed.chat([writes("a", "1", "2"), writes("b", "1", "2")]).await;
    let spoil = |change: &rusqlite::Transaction| change.execute("UPDATE chat_notes SET note = '{}' WHERE id = 1", []);
    crashed.store.write(spoil).await.unwrap();
    let settled = crashed.settled(has("3"), &lines).await;
    assert_eq!(in_short(&settled[&chat].files), ["~b"]);
  }

  #[test]
  fn changes_on_a_disk_that_is_gone_cannot_be_told() {
    let folder = tempfile::tempdir().unwrap();
    let there = |name: &str, before: Option<&str>| {
      let path = folder.path().canonicalize().unwrap().join(name);
      let before = before.map(|text| Version {
        full: String::new(),
        shown: String::new(),
        hash: hash(text.as_bytes()),
        bytes: text.len() as u64,
      });
      is_as_before(&path, before.as_ref()).ok()
    };
    fs::write(folder.path().join("a.txt"), "one").unwrap();
    assert_eq!(there("a.txt", Some("one")), Some(true));
    assert_eq!(there("a.txt", Some("two")), Some(false));
    assert_eq!(there("a.txt", Some("more")), Some(false));
    assert_eq!(there("a.txt", None), Some(false));
    assert_eq!(there("b.txt", None), Some(true));
    assert_eq!(there("sub/b.txt", None), Some(true));
    assert_eq!(there("b.txt", Some("one")), Some(false));
    assert_eq!(there("", Some("one")), Some(false));
    let mut disks = ('A'..='Z').rev().map(|letter| match cfg!(windows) {
      true => format!(r"\\?\{letter}:\"),
      false => format!("/Volumes/no disk {letter}/"),
    });
    let gone = disks.find(|disk| fs::metadata(disk).is_err()).unwrap();
    assert_eq!(there(&format!("{gone}a.txt"), None), None);
  }
}
