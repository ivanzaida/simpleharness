use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime};

use tempfile::TempPath;
use tokio::sync::{Notify, mpsc, oneshot};

use super::log::{Change, hash};
use super::path::{Place, shortened};
use super::replacement::{
  changed, keep_beside, make_folder, move_to_free, open_folder, open_to_replace, remove_file, remove_folder, replace,
  still_is, write_beside,
};
use super::text::Text;
use crate::hidden::MARK;
use crate::question::Who;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
  pub place: Place,
  pub before: Option<Text>,
  /// A file that moves is two changes: one is deleted, one is new.
  pub after: Option<Text>,
  /// By [`Place::full`]. The rights, attributes and streams of that file go along.
  pub moved_from: Option<PathBuf>,
  /// The door finds out. Such a text is kept as little as one with keys.
  pub has_secret: bool,
}

impl FileChange {
  pub fn changes_nothing(&self) -> bool {
    self.before == self.after
  }

  /// The door has covered what is shown of it, and [`Place::full`] is not to be kept either.
  pub fn is_named_by_a_secret(&self) -> bool {
    self.has_secret && self.place.shown.contains(MARK)
  }

  /// It gets a name that it has not had, also where another file has that one.
  pub fn is_newly_named(&self) -> bool {
    self.after.is_some() && (self.before.is_none() || self.moved_from.is_some())
  }

  pub fn record(&self) -> Change {
    let hash = |text: &Option<Text>| text.as_ref().map(|text| text.hash.clone());
    Change {
      path: self.place.shown.clone(),
      before: hash(&self.before),
      after: hash(&self.after),
    }
  }
}

#[derive(Debug)]
pub struct Meant {
  pub who: Who,
  pub call: String,
  pub files: Arc<Vec<FileChange>>,
  /// As [`Place::full`] spells them.
  pub new_folders: Vec<String>,
  code: u64,
}

impl Meant {
  pub fn new(who: &Who, call: &str, files: &Arc<Vec<FileChange>>) -> io::Result<Self> {
    Ok(Self {
      who: who.clone(),
      call: call.into(),
      files: files.clone(),
      new_folders: Vec::new(),
      code: code()?,
    })
  }

  /// With the same names beside the files, so that the note of the one is good for the other as well.
  pub fn reversed(&self) -> Self {
    let went_to = |place: &Path| {
      let mut files = self.files.iter();
      let new = files.find(|file| file.moved_from.as_deref() == Some(place))?;
      Some(new.place.full.clone())
    };
    let files = self.files.iter().map(|file| FileChange {
      place: file.place.clone(),
      before: file.after.clone(),
      after: file.before.clone(),
      moved_from: went_to(&file.place.full),
      has_secret: file.has_secret,
    });
    Self {
      who: self.who.clone(),
      call: self.call.clone(),
      files: Arc::new(files.collect()),
      new_folders: Vec::new(),
      code: self.code,
    }
  }

  /// When the call is over none of these is there, unless Windows did not let us remove or rename it. Those beside a file that is
  /// named by a secret are missing: their folder can have the secret in its name, and the note keeps them.
  pub fn beside(&self) -> impl Iterator<Item = PathBuf> {
    let files = self.files.iter().enumerate();
    let told = files.filter(|(_, file)| !file.is_named_by_a_secret());
    told.flat_map(|(number, _)| self.names(number))
  }

  fn names(&self, number: usize) -> [PathBuf; 2] {
    let file = &self.files[number].place.full;
    ["", "-old"].map(|end| file.with_file_name(format!(".simpleharness-{:016x}-{number}{end}", self.code)))
  }
}

fn missing_folders(files: &[FileChange]) -> Vec<String> {
  let is_missing = |folder: &&Path| {
    let there = folder.symlink_metadata();
    there.is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
  };
  let new = files.iter().filter(|file| file.before.is_none());
  let folders = new.flat_map(|file| file.place.full.ancestors().skip(1).take_while(is_missing));
  let mut folders: Vec<_> = folders.map(|folder| folder.to_string_lossy().into_owned()).collect();
  folders.sort_unstable();
  folders.dedup();
  folders
}

fn code() -> io::Result<u64> {
  let mut code = [0; 8];
  getrandom::fill(&mut code).map_err(io::Error::other)?;
  Ok(u64::from_ne_bytes(code))
}

/// The call blocks until each is answered.
#[derive(Debug)]
pub enum News {
  Begins {
    what: Arc<Meant>,
    noted: oneshot::Sender<Result<u64, String>>,
  },
  Made {
    note: u64,
    what: Arc<Meant>,
    modified: Vec<Option<SystemTime>>,
    written_down: oneshot::Sender<()>,
  },
  Refused {
    note: u64,
    forgotten: oneshot::Sender<()>,
  },
  Called {
    call: String,
    entry: oneshot::Sender<Option<u64>>,
  },
}

#[derive(Clone, Debug)]
pub struct Changes {
  news: mpsc::Sender<News>,
  pub(crate) refresh: Arc<Notify>,
}

impl Changes {
  pub fn new() -> (Self, mpsc::Receiver<News>) {
    let (sender, receiver) = mpsc::channel(16);
    (
      Self {
        news: sender,
        refresh: Arc::default(),
      },
      receiver,
    )
  }

  /// The chat has heard all that was sent before this once it answers. `None` if the agent tells of this call only later.
  pub async fn entry_of(&self, call: &str) -> Option<u64> {
    let (entry, found) = oneshot::channel();
    let called = News::Called {
      call: call.into(),
      entry,
    };
    self.news.send(called).await.ok()?;
    found.await.ok()?
  }

  /// Blocks until the chat has a note of it. Only then may it be done: after a crash nobody would find it otherwise.
  pub fn note(&self, who: &Who, call: &str, files: &Arc<Vec<FileChange>>) -> Result<Noted<'_>, String> {
    let what = Meant::new(who, call, files).map_err(|error| format!("No name can be made up: {error}.{NOTHING}"))?;
    let what = Arc::new(Meant {
      new_folders: missing_folders(files),
      ..what
    });
    let (noted, wait) = oneshot::channel();
    let begins = News::Begins {
      what: what.clone(),
      noted,
    };
    let gone = || format!("The chat of this call is closed.{NOTHING}");
    self.news.blocking_send(begins).map_err(|_| gone())?;
    let note = wait.blocking_recv().map_err(|_| gone())??;
    Ok(Noted {
      modified: Vec::new(),
      chat: &self.news,
      note,
      what,
    })
  }
}

/// If nobody says how it ended, the next runner looks for itself.
#[must_use]
pub struct Noted<'a> {
  modified: Vec<Option<SystemTime>>,
  chat: &'a mpsc::Sender<News>,
  note: u64,
  what: Arc<Meant>,
}

impl Noted<'_> {
  /// Blocks until the chat has written it down, so that whatever the call answers comes after it.
  pub fn made(self) {
    let Self {
      chat,
      note,
      what,
      modified,
    } = self;
    tell(chat, |written_down| News::Made {
      note,
      what,
      modified,
      written_down,
    });
  }

  /// Blocks until the note is gone, for with it the next runner would take the call for one that a crash interrupted.
  pub fn refused(self) {
    let Self { chat, note, .. } = self;
    tell(chat, |forgotten| News::Refused { note, forgotten });
  }
}

fn tell(chat: &mpsc::Sender<News>, news: impl FnOnce(oneshot::Sender<()>) -> News) {
  let (heard, wait) = oneshot::channel();
  if chat.blocking_send(news(heard)).is_ok() {
    let _ = wait.blocking_recv();
  }
}

/// On Windows no other program can write into the old files until this is dropped. Dropping it changes nothing.
pub struct Ready {
  // Dropped before the folders, so that those are empty when their turn comes.
  files: Vec<ReadyFile>,
  folders: NewFolders,
}

impl Ready {
  pub fn make(noted: &mut Noted) -> Result<Self, String> {
    let ready = Self::of(&noted.what)?;
    // After the rename the path might already hold somebody else's version.
    let modified = |file: &ReadyFile| file.new.as_ref()?.metadata().ok()?.modified().ok();
    noted.modified = ready.files.iter().map(modified).collect();
    Ok(ready)
  }

  pub fn of(what: &Meant) -> Result<Self, String> {
    let changes = &*what.files;
    let mut ready = Self {
      files: Vec::with_capacity(changes.len()),
      folders: NewFolders::default(),
    };
    // All are held first: what a moved file takes along comes from one that nobody changes any more.
    for change in changes {
      let file = ReadyFile::hold(change, &mut ready.folders).map_err(|refusal| refusal + NOTHING)?;
      ready.files.push(file);
    }
    for (number, (file, change)) in ready.files.iter_mut().zip(changes).enumerate() {
      file
        .prepare(change, what.names(number), changes.len() > 1)
        .map_err(|refusal| refusal + NOTHING)?;
    }
    Ok(ready)
  }

  pub fn put(mut self) -> Result<(), String> {
    for at in 0..self.files.len() {
      if let Err(refusal) = self.files[at].put() {
        return Err(self.take_back(at, refusal));
      }
    }
    self.folders.0.clear();
    Ok(())
  }

  fn take_back(&mut self, at: usize, mut refusal: String) -> String {
    let undone = self.files[..at].iter_mut().rev().map(|file| file.undo().err());
    let left: String = undone.flatten().collect();
    refusal.push_str(if left.is_empty() { NOTHING } else { &left });
    for file in &mut self.files {
      refusal.extend(file.clear().err());
    }
    refusal
  }
}

const NOTHING: &str = " Nothing was changed.";

#[derive(Default)]
struct NewFolders(Vec<PathBuf>);

impl NewFolders {
  fn hold(&mut self, folder: &Path) -> io::Result<File> {
    let missing = match open_folder(folder) {
      Err(error) if error.kind() == io::ErrorKind::NotFound => error,
      opened => return opened,
    };
    let above = self.hold(folder.parent().ok_or(missing)?)?;
    match make_folder(&above, folder) {
      Ok(()) => self.0.push(folder.into()),
      Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
      Err(error) => return Err(error),
    }
    open_folder(folder)
  }
}

impl Drop for NewFolders {
  fn drop(&mut self) {
    for folder in self.0.iter().rev() {
      if let Err(error) = remove_folder(folder) {
        tracing::warn!(%error, folder = %folder.display(), "a new folder is left behind");
      }
    }
  }
}

/// Dropped in this order: as long as `old` is open, nobody can keep its second name from being removed.
struct ReadyFile {
  file: PathBuf,
  shown: String,
  new: Option<TempPath>,
  /// The hash of what was there when the model read it.
  before: Option<String>,
  /// The hash of what will be there.
  after: Option<String>,
  backup: Option<TempPath>,
  /// On Windows nobody can write into it while this is open.
  old: Option<File>,
  /// Held open, so that on Windows the folder stays where it is.
  _folder: File,
}

impl ReadyFile {
  fn hold(change: &FileChange, folders: &mut NewFolders) -> Result<Self, String> {
    let full = &change.place.full;
    let shown = &shortened(&change.place.shown);
    let above = full.parent().ok_or_else(|| is_there(shown))?;
    let (old, folder) = if let Some(before) = &change.before {
      let open = || -> io::Result<_> {
        let folder = open_folder(above)?;
        let mut old = open_to_replace(full)?;
        let mut contents = Vec::new();
        old.read_to_end(&mut contents)?;
        Ok((folder, old, hash(&contents)))
      };
      match open() {
        Ok((folder, old, now)) if now == before.hash => (Some(old), folder),
        Ok(_) => return Err(changed(shown)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(changed(shown)),
        Err(error) => return Err(cannot_write(shown, &error)),
      }
    } else {
      let folder = folders.hold(above).map_err(|error| cannot_make(shown, &error))?;
      if full.symlink_metadata().is_ok() {
        return Err(is_there(shown));
      }
      (None, folder)
    };
    Ok(Self {
      file: full.clone(),
      shown: shown.clone(),
      new: None,
      before: change.before.as_ref().map(|before| before.hash.clone()),
      after: change.after.as_ref().map(|after| after.hash.clone()),
      backup: None,
      old,
      _folder: folder,
    })
  }

  fn prepare(&mut self, change: &FileChange, [new, old]: [PathBuf; 2], one_of_several: bool) -> Result<(), String> {
    if let Some(after) = &change.after {
      let replaced = change.before.as_ref().map(|_| self.file.as_path());
      let like = change.moved_from.as_deref().or(replaced);
      let new = write_beside(&new, like, after.whole.as_bytes());
      self.new = Some(new.map_err(|error| self.refusal(&error))?);
    }
    if let Some(before) = &change.before
      && one_of_several
    {
      let backup = keep_beside(&old, &self.file, before.whole.as_bytes());
      self.backup = Some(backup.map_err(|error| self.refusal(&error))?);
    }
    Ok(())
  }

  fn put(&mut self) -> Result<(), String> {
    if let Some((old, before)) = self.old.as_ref().zip(self.before.as_ref())
      && !still_is(old, &self.file, before)
    {
      return Err(changed(&self.shown));
    }
    let was_there = self.old.is_some();
    let mut done = self.step(was_there);
    // Windows can replace a file that is open, but not on every disk: FAT and network shares want it closed.
    if done.is_err() && self.old.take().is_some() {
      done = self.step(was_there);
    }
    done.map_err(|error| self.refusal_of(was_there, &error))
  }

  fn step(&self, was_there: bool) -> io::Result<()> {
    match &self.new {
      Some(new) if was_there => replace(new, &self.file),
      Some(new) => move_to_free(new, &self.file),
      None => remove_file(&self.file),
    }
  }

  fn undo(&mut self) -> Result<(), String> {
    // On some disks a deleted file keeps its name until it is closed.
    self.old = None;
    let mut left = match patiently(|| self.restore()) {
      Ok(true) => return Ok(()),
      Ok(false) => format!(
        " But `{}` was already done, and somebody has changed it since. So it stays as it is now.",
        self.shown
      ),
      Err(error) => {
        tracing::error!(%error, file = %self.file.display(), "a change could not be undone");
        format!(" But `{}` could not be made as it was before: {error}.", self.shown)
      }
    };
    if let Some(backup) = self.backup.take() {
      left.push_str(&format!(" Its old version is beside it as `{}`.", name(&keep(backup))));
    }
    left.push_str(" Tell the user.");
    Err(left)
  }

  /// `false` if what is there is not what [`Self::put`] has left there.
  fn restore(&self) -> io::Result<bool> {
    // While it is open nobody can save into it on Windows.
    let mut open = None;
    if let Some(after) = &self.after {
      match open_to_replace(&self.file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(self.backup.is_none()),
        opened => {
          let mut file = opened?;
          let mut contents = Vec::new();
          file.read_to_end(&mut contents)?;
          if hash(&contents) != *after {
            return Ok(false);
          }
          open = Some(file);
        }
      }
    }
    let step = || match &self.backup {
      Some(backup) if self.after.is_some() => replace(backup, &self.file),
      // If somebody has made a file there since, it is not ours to write over.
      Some(backup) => move_to_free(backup, &self.file),
      None => remove_file(&self.file),
    };
    // As in `put`, for a disk that wants it closed.
    let done = step().or_else(|error| match open.take() {
      Some(open) => {
        drop(open);
        step()
      }
      None => Err(error),
    });
    done.map(|()| true)
  }

  fn clear(&mut self) -> Result<(), String> {
    let Some(new) = self.new.take() else { return Ok(()) };
    let left = name(&new);
    match new.close() {
      Err(error) if error.kind() != io::ErrorKind::NotFound => {
        tracing::error!(%error, file = %self.file.display(), left, "the new version of a file is left behind");
        Err(format!(
          " The new version of `{}` is left beside it as `{left}`, because that file cannot be removed now. Tell the \
           user.",
          self.shown
        ))
      }
      _ => Ok(()),
    }
  }

  fn refusal(&self, error: &io::Error) -> String {
    self.refusal_of(self.old.is_some(), error)
  }

  fn refusal_of(&self, was_there: bool, error: &io::Error) -> String {
    match error.kind() {
      _ if was_there => cannot_write(&self.shown, error),
      io::ErrorKind::AlreadyExists => is_there(&self.shown),
      _ => cannot_make(&self.shown, error),
    }
  }
}

/// It gets a name that is in no note: under the old one, the next runner would remove it if the note is still there.
fn keep(mut backup: TempPath) -> PathBuf {
  backup.disable_cleanup(true);
  let renamed = code().and_then(|code| {
    let new = backup.with_file_name(format!(".simpleharness-{code:016x}-old"));
    patiently(|| move_to_free(&backup, &new))?;
    Ok(new)
  });
  renamed.unwrap_or_else(|error| {
    tracing::error!(%error, file = %backup.display(), "the old version of a file keeps the name from the note");
    backup.to_path_buf()
  })
}

fn name(file: &Path) -> String {
  file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Virus scanners and indexers open what is new, for a moment and at times without letting anybody move it.
pub fn patiently<T>(mut act: impl FnMut() -> io::Result<T>) -> io::Result<T> {
  for _ in 0..10 {
    if let Ok(done) = act() {
      return Ok(done);
    }
    thread::sleep(Duration::from_millis(50));
  }
  act()
}

fn cannot_write(shown: &str, error: &io::Error) -> String {
  format!(
    "`{shown}` cannot be written: {error}. It may be write-protected, or open in another program. Try again, or tell the \
     user."
  )
}

fn cannot_make(shown: &str, error: &io::Error) -> String {
  format!("`{shown}` cannot be made: {error}. Check the path, or tell the user.")
}

fn is_there(shown: &str) -> String {
  format!("There is already something at `{shown}` that you have not read. Read it, or take another path.")
}

#[cfg(test)]
mod tests {
  use std::fs;

  use super::*;
  use crate::test_files::{junction, made_and_written, nobody_changes};
  use crate::tools::path::Workspace;

  struct Halfway {
    changes: Vec<FileChange>,
    folder: tempfile::TempDir,
  }

  impl Halfway {
    fn new() -> Self {
      let folder = tempfile::tempdir().unwrap();
      fs::create_dir_all(folder.path().join("app/src")).unwrap();
      fs::write(folder.path().join("app/src/a.txt"), "one").unwrap();
      fs::write(folder.path().join("app/src/b.txt"), "two").unwrap();
      let workspace = Workspace::open(&folder.path().join("app"), &[], None).unwrap();
      let change = |path: &str, after: Option<&str>| {
        let place = workspace.find(path).unwrap();
        FileChange {
          before: place.full.exists().then(|| Text::open(&place).unwrap()),
          after: after.map(|after| Text::new(after.into())),
          place,
          moved_from: None,
          has_secret: false,
        }
      };
      let mut changes = vec![
        change("src/a.txt", Some("1")),
        change("src/b.txt", None),
        change("new/deep/c.txt", Some("2")),
        change("src/d.txt", Some("3")),
      ];
      changes[2].moved_from = Some(changes[1].place.full.clone());
      Self { changes, folder }
    }

    fn only<const N: usize>(numbers: [usize; N]) -> Self {
      let mut halfway = Self::new();
      halfway.changes = numbers.map(|number| halfway.changes[number].clone()).into();
      halfway
    }

    fn path(&self, path: &str) -> PathBuf {
      self.folder.path().join("app").join(path)
    }

    fn src(&self) -> PathBuf {
      self.path("src")
    }

    #[track_caller]
    fn is_refused(&self, because: &str) {
      let refusal = make(&self.changes).err().unwrap();
      assert!(refusal.contains(because), "{refusal}");
    }

    fn files(&self) -> Vec<(String, String)> {
      fn walk(folder: &Path, files: &mut Vec<(String, String)>) {
        for entry in fs::read_dir(folder).unwrap() {
          let path = entry.unwrap().path();
          let name = path.file_name().unwrap().to_string_lossy().into_owned();
          if path.is_dir() {
            files.push((name, "folder".into()));
            walk(&path, files);
          } else {
            files.push((name, fs::read_to_string(&path).unwrap()));
          }
        }
      }
      let mut files = Vec::new();
      walk(&self.path(""), &mut files);
      files.sort();
      files
    }

    #[track_caller]
    fn is_untouched(&self) {
      let expected = [("a.txt", "one"), ("b.txt", "two"), ("src", "folder")];
      assert_eq!(self.files(), expected.map(|(name, text)| (name.into(), text.into())));
    }
  }

  fn meant(changes: &[FileChange]) -> Meant {
    let who = Who {
      agent: "tester".into(),
      helper_of: None,
      helper: None,
      script: None,
    };
    Meant::new(&who, "1", &Arc::new(changes.to_vec())).unwrap()
  }

  fn make(changes: &[FileChange]) -> Result<Ready, String> {
    Ready::of(&meant(changes))
  }

  const CHANGED: &str = "has changed since you read it. Read it again, then edit it.";

  #[test]
  fn change_does_all_of_them() {
    let halfway = Halfway::new();
    make(&halfway.changes).unwrap().put().unwrap();
    let expected = [
      ("a.txt", "1"),
      ("c.txt", "2"),
      ("d.txt", "3"),
      ("deep", "folder"),
      ("new", "folder"),
      ("src", "folder"),
    ];
    assert_eq!(halfway.files(), expected.map(|(name, text)| (name.into(), text.into())));
  }

  #[test]
  fn change_that_is_given_up_leaves_nothing_behind() {
    let halfway = Halfway::new();
    let ready = make(&halfway.changes).unwrap();
    assert!(halfway.path("new/deep").exists());
    drop(ready);
    halfway.is_untouched();
  }

  #[test]
  fn change_undoes_what_was_done_when_the_last_one_fails() {
    let halfway = Halfway::new();
    let state = |path| made_and_written(&halfway.path(path));
    let before = [state("src/a.txt"), state("src/b.txt")];
    let ready = make(&halfway.changes).unwrap();
    fs::write(halfway.path("src/d.txt"), "by a person").unwrap();
    let refusal = ready.put().unwrap_err();
    assert_eq!(refusal, is_there("src/d.txt") + NOTHING);
    assert_eq!(fs::read_to_string(halfway.path("src/d.txt")).unwrap(), "by a person");
    fs::remove_file(halfway.path("src/d.txt")).unwrap();
    halfway.is_untouched();
    assert_eq!([state("src/a.txt"), state("src/b.txt")], before);
  }

  #[test]
  fn change_says_what_it_could_not_undo() {
    let halfway = Halfway::only([0, 3]);
    let what = meant(&halfway.changes);
    let mut ready = Ready::of(&what).unwrap();
    ready.files[0].put().unwrap();
    let held = nobody_changes(&halfway.path("src/a.txt"));
    let left = ready.files[0].undo().unwrap_err();
    drop((ready, held));
    assert!(left.contains("`src/a.txt` could not be made as it was"), "{left}");
    let backup = left.split('`').find(|part| part.starts_with(".simple")).unwrap();
    let backup = halfway.src().join(backup);
    assert_eq!(fs::read_to_string(&backup).unwrap(), "one");
    assert_eq!(fs::read_to_string(halfway.path("src/a.txt")).unwrap(), "1");
    assert!(what.beside().all(|path| path != backup && !path.exists()));
  }

  #[test]
  fn change_leaves_the_old_version_where_it_is_if_it_cannot_be_renamed() {
    let halfway = Halfway::only([0, 3]);
    let what = meant(&halfway.changes);
    let mut ready = Ready::of(&what).unwrap();
    ready.files[0].put().unwrap();
    fs::write(halfway.path("src/a.txt"), "saved by a person").unwrap();
    let [_, old] = what.names(0);
    // The same file under its second name, which nobody can open like this while we could write into it.
    ready.files[0].old = None;
    let held = nobody_changes(&old);
    let left = ready.files[0].undo().unwrap_err();
    drop((ready, held));
    assert!(left.contains(&format!("beside it as `{}`.", name(&old))), "{left}");
    assert_eq!(fs::read_to_string(&old).unwrap(), "one");
  }

  #[test]
  fn change_does_not_undo_what_somebody_saved_since() {
    let by_a_person = "saved by a person";
    let write = |file: &Path| fs::write(file, by_a_person).unwrap();
    let replace = |file: &Path| {
      let new = file.with_extension("new");
      write(&new);
      fs::rename(new, file).unwrap();
    };
    let ways: [&dyn Fn(&Path); 2] = [&write, &replace];
    for save in ways {
      for (numbers, path) in [([0, 3], "src/a.txt"), ([3, 0], "src/d.txt"), ([2, 0], "new/deep/c.txt")] {
        let halfway = Halfway::only(numbers);
        let mut ready = make(&halfway.changes).unwrap();
        ready.files[0].put().unwrap();
        save(&halfway.path(path));
        let refusal = ready.take_back(1, "Refused.".into());
        drop(ready);
        assert_eq!(fs::read_to_string(halfway.path(path)).unwrap(), by_a_person);
        let said = format!("Refused. But `{path}` was already done, and somebody has changed it since.");
        assert!(refusal.starts_with(&said), "{refusal}");
        assert!(!refusal.contains("Nothing was changed"), "{refusal}");
        let backup = refusal.split('`').find(|part| part.starts_with(".simple"));
        let backup = backup.map(|name| fs::read_to_string(halfway.src().join(name)).unwrap());
        assert_eq!(backup.as_deref(), (path == "src/a.txt").then_some("one"), "{refusal}");
      }
    }
  }

  #[test]
  fn change_leaves_alone_what_somebody_deleted_since() {
    for (numbers, path, text) in [
      ([0, 3], "src/a.txt", "somebody has changed it since"),
      ([3, 0], "src/d.txt", NOTHING),
    ] {
      let halfway = Halfway::only(numbers);
      let mut ready = make(&halfway.changes).unwrap();
      ready.files[0].put().unwrap();
      fs::remove_file(halfway.path(path)).unwrap();
      let refusal = ready.take_back(1, "Refused.".into());
      drop(ready);
      assert!(refusal.contains(text), "{refusal}");
      assert!(!halfway.path(path).exists());
    }
  }

  #[test]
  fn change_names_the_new_file_if_it_cannot_be_removed() {
    let halfway = Halfway::only([0]);
    let ready = make(&halfway.changes).unwrap();
    let new = ready.files[0].new.as_ref().unwrap().to_path_buf();
    let held = nobody_changes(&new);
    let refusal = ready.put().unwrap_err();
    assert!(refusal.contains(&name(&new)), "{refusal}");
    drop(held);
    fs::remove_file(new).unwrap();
    halfway.is_untouched();
  }

  #[test]
  fn change_leaves_a_file_that_was_saved_in_between() {
    for number in [0, 1] {
      let halfway = Halfway::only([number]);
      let file = halfway.changes[0].place.full.clone();
      fs::write(&file, "saved by a person").unwrap();
      halfway.is_refused(CHANGED);
      assert_eq!(fs::read_to_string(&file).unwrap(), "saved by a person");
      fs::remove_file(&file).unwrap();
      halfway.is_refused(CHANGED);
      assert_eq!(halfway.files().len(), 2);
    }
  }

  #[cfg(windows)]
  #[test]
  fn change_keeps_others_from_saving_between_the_look_and_the_move() {
    let halfway = Halfway::only([0, 1]);
    let ready = make(&halfway.changes).unwrap();
    for path in ["src/a.txt", "src/b.txt"] {
      assert!(fs::write(halfway.path(path), "saved by a person").is_err());
    }
    ready.put().unwrap();
    assert_eq!(fs::read_to_string(halfway.path("src/a.txt")).unwrap(), "1");
    assert!(!halfway.path("src/b.txt").exists());
    fs::write(halfway.path("src/a.txt"), "saved by a person").unwrap();
  }

  /// Where nobody can be kept from saving, that is seen before anything moves.
  #[cfg(not(windows))]
  #[test]
  fn change_sees_what_others_saved_between_the_look_and_the_move() {
    for number in [0, 1] {
      let halfway = Halfway::only([number]);
      let file = &halfway.changes[0].place.full;
      let ready = make(&halfway.changes).unwrap();
      fs::write(file, "saved by a person").unwrap();
      assert!(ready.put().unwrap_err().contains(CHANGED));
      assert_eq!(fs::read_to_string(file).unwrap(), "saved by a person");
      assert_eq!(halfway.files().len(), 3);
    }
  }

  #[test]
  fn change_leaves_a_file_that_was_replaced_in_between() {
    for number in [0, 1] {
      let halfway = Halfway::only([number]);
      let file = &halfway.changes[0].place.full;
      let ready = make(&halfway.changes).unwrap();
      fs::write(halfway.path("saved"), "saved by a person").unwrap();
      fs::rename(halfway.path("saved"), file).unwrap();
      assert!(ready.put().unwrap_err().contains(CHANGED));
      assert_eq!(fs::read_to_string(file).unwrap(), "saved by a person");
      assert_eq!(halfway.files().len(), 3);
    }
  }

  #[test]
  fn change_does_not_write_over_a_file_that_it_did_not_know_of() {
    let halfway = Halfway::only([3]);
    fs::write(halfway.path("src/d.txt"), "by a person").unwrap();
    halfway.is_refused("There is already something at `src/d.txt`");
    fs::remove_file(halfway.path("src/d.txt")).unwrap();
    fs::create_dir(halfway.path("src/d.txt")).unwrap();
    halfway.is_refused("There is already something at `src/d.txt`");
    fs::remove_dir(halfway.path("src/d.txt")).unwrap();
    halfway.is_untouched();
  }

  #[test]
  fn change_does_not_follow_a_folder_that_became_a_link_in_between() {
    for number in [0, 1, 3] {
      let halfway = Halfway::only([number]);
      let outside = halfway.folder.path().join("outside");
      fs::rename(halfway.src(), &outside).unwrap();
      junction(&halfway.src(), &outside);
      halfway.is_refused("src/");
      assert_eq!(fs::read_dir(&outside).unwrap().count(), 2);
      assert_eq!(fs::read_to_string(outside.join("a.txt")).unwrap(), "one");
    }
    let halfway = Halfway::only([2]);
    let outside = halfway.folder.path().join("outside");
    fs::create_dir(&outside).unwrap();
    junction(&halfway.path("new"), &outside);
    halfway.is_refused("`new/deep/c.txt` cannot be made");
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
  }

  #[cfg(windows)]
  #[test]
  fn change_keeps_the_folders_where_they_are_until_it_is_made() {
    for number in 0..4 {
      let halfway = Halfway::only([number]);
      let ready = make(&halfway.changes).unwrap();
      let folder = halfway.changes[0].place.full.parent().unwrap();
      assert!(fs::rename(folder, halfway.path("elsewhere")).is_err());
      let app = halfway.folder.path().join("app");
      assert!(fs::rename(&app, halfway.folder.path().join("elsewhere")).is_err());
      ready.put().unwrap();
      fs::rename(folder, halfway.path("elsewhere")).unwrap();
    }
  }
}
