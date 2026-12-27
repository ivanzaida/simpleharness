use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard};
use std::time::Duration;

use ignore::DirEntry;
use simpleharness_link::project::Found;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::{CancellationToken, DropGuard};

use super::find::{Listed, at_first, find};
use crate::tools::list_files::links_to_a_folder;
use crate::tools::list_files::walk::Start;
use crate::tools::path::Workspace;

const FRESH_FOR: Duration = Duration::from_secs(3);
const KEPT_FOR: Duration = Duration::from_secs(5 * 60);
/// A project can be a whole drive. So many take about 50 MB.
const MOST_LISTED: usize = 300_000;

const AT_ONCE: usize = 256;
const SOON: Duration = Duration::from_millis(50);

pub struct Lists {
  all: Arc<Mutex<HashMap<String, Arc<Project>>>>,
  fresh_for: Duration,
  kept_for: Duration,
}

impl Default for Lists {
  fn default() -> Self {
    Self {
      all: Arc::default(),
      fresh_for: FRESH_FOR,
      kept_for: KEPT_FOR,
    }
  }
}

pub struct Project {
  trusted: Vec<PathBuf>,
  /// Each is read by itself, for one on a slow share would hold up the others.
  folders: Vec<Arc<Folder>>,
  asked: Mutex<Instant>,
  _ends_reading: DropGuard,
}

struct Folder {
  project: PathBuf,
  trusted: Option<PathBuf>,
  all_trusted: Vec<PathBuf>,
  data: PathBuf,
  listed: RwLock<Vec<Listed>>,
  reading: Mutex<Reading>,
  stop: CancellationToken,
}

#[derive(Clone, Copy, Default)]
struct Reading {
  goes_on: bool,
  ended: Option<Instant>,
}

impl Lists {
  pub fn of(&self, project: &str, trusted: Vec<PathBuf>, data: &Path, reads_again: bool) -> Arc<Project> {
    let mut all = locked(&self.all);
    let known = all.get(project).filter(|known| known.trusted == trusted).cloned();
    let known = known.unwrap_or_else(|| {
      let new = Arc::new(Project::new(project.as_ref(), trusted, data));
      all.insert(project.into(), new.clone());
      self.forget_later(project, &new);
      new
    });
    *locked(&known.asked) = Instant::now();
    drop(all);
    for folder in &known.folders {
      folder.read(reads_again.then_some(self.fresh_for));
    }
    known
  }

  /// Otherwise the end of the runner could wait until a whole drive is read.
  pub fn forget(&self) {
    locked(&self.all).clear();
  }

  fn forget_later(&self, name: &str, project: &Arc<Project>) {
    let (all, name, project) = (Arc::downgrade(&self.all), name.to_owned(), Arc::downgrade(project));
    let kept_for = self.kept_for;
    tokio::spawn(async move {
      while let (Some(all), Some(project)) = (all.upgrade(), project.upgrade()) {
        let until = {
          let mut all = locked(&all);
          let until = *locked(&project.asked) + kept_for;
          if until <= Instant::now() {
            if all.get(&name).is_some_and(|known| Arc::ptr_eq(known, &project)) {
              all.remove(&name);
            }
            return;
          }
          until
        };
        drop((all, project));
        sleep_until(until).await;
      }
    });
  }
}

impl Project {
  fn new(project: &Path, trusted: Vec<PathBuf>, data: &Path) -> Self {
    let stop = CancellationToken::new();
    let folder = |of: Option<&PathBuf>| {
      Arc::new(Folder {
        project: project.into(),
        trusted: of.cloned(),
        all_trusted: trusted.clone(),
        data: data.into(),
        listed: RwLock::default(),
        reading: Mutex::default(),
        stop: stop.clone(),
      })
    };
    Self {
      folders: [None].into_iter().chain(trusted.iter().map(Some)).map(folder).collect(),
      asked: Mutex::new(Instant::now()),
      _ends_reading: stop.drop_guard(),
      trusted,
    }
  }

  /// It blocks.
  pub fn find(&self, letters: &str, changed: &[String]) -> Found {
    // First: what is read while this looks is then asked for once more, and not missed.
    let reading: Vec<Reading> = self.folders.iter().map(|folder| *locked(&folder.reading)).collect();
    let all_were_read = reading.iter().all(|reading| reading.ended.is_some());
    let lists: Vec<_> = self.folders.iter().map(|folder| folder.listed()).collect();
    let lists: Vec<&[Listed]> = lists.iter().map(|list| &***list).collect();
    Found {
      files: match letters {
        "" => at_first(&lists, changed, all_were_read),
        _ => find(&lists, letters),
      },
      is_reading: reading.iter().any(|reading| reading.goes_on),
    }
  }
}

impl Folder {
  fn listed(&self) -> RwLockReadGuard<'_, Vec<Listed>> {
    self.listed.read().unwrap_or_else(PoisonError::into_inner)
  }

  fn read(self: &Arc<Self>, if_older_than: Option<Duration>) {
    let mut reading = locked(&self.reading);
    let is_old = |ended: Instant| if_older_than.is_some_and(|age| ended.elapsed() >= age);
    let is_wanted = reading.ended.is_none_or(is_old);
    if reading.goes_on || !is_wanted {
      return;
    }
    reading.goes_on = true;
    let (folder, is_first) = (self.clone(), reading.ended.is_none());
    spawn_blocking(move || {
      let _over = Over(&folder);
      if is_first {
        folder.list(&folder.listed);
        return;
      }
      let new = RwLock::default();
      folder.list(&new);
      let new = new.into_inner().unwrap_or_else(PoisonError::into_inner);
      *folder.listed.write().unwrap_or_else(PoisonError::into_inner) = new;
    });
  }

  fn list(&self, into: &RwLock<Vec<Listed>>) {
    let Some((start, listed_apart)) = self.start() else {
      return;
    };
    let (is_trusted, has_name) = (self.trusted.is_some(), start.place.full.file_name().is_some());
    if is_trusted && has_name {
      let itself = Listed::in_trusted(start.place.shown.clone(), true, 1);
      into.write().unwrap_or_else(PoisonError::into_inner).push(itself);
    }
    let enough = self.stop.child_token();
    let walk = |depth: Option<usize>, from: usize| {
      let listed_apart = listed_apart.as_deref();
      start.walk(depth, &enough, || {
        let (start, mut own) = (&start, OfOneThread::new(into, &enough));
        move |entry: DirEntry| {
          let Some(kind) = entry.file_type() else { return };
          let is_listed_apart = listed_apart.is_some_and(|folder| entry.path().starts_with(folder));
          if entry.depth() >= from && !is_listed_apart {
            let is_folder = kind.is_dir() || links_to_a_folder(kind, entry.path());
            let names = entry.depth() + usize::from(has_name);
            let path = start.below(entry.into_path()).shown;
            own.add(match is_trusted {
              true => Listed::in_trusted(path, is_folder, names),
              false => Listed::new(path, is_folder),
            });
          }
        }
      })
    };
    // First what lies at the top, for a menu shows that before anything is typed, and all the rest can take long.
    let all = walk(Some(1), 1).and_then(|_| walk(None, 2));
    if all.is_err() && !self.stop.is_cancelled() {
      let folder = start.place.full.display();
      tracing::warn!(%folder, "only the first {MOST_LISTED} files and folders in it can be named with `@`");
    }
  }

  fn start(&self) -> Option<(Start, Option<PathBuf>)> {
    let workspace = Workspace::open(&self.project, self.trusted.as_slice(), Some(&self.data)).ok()?;
    let start = |path: &str| Start::of(&workspace, path, self.all_trusted.clone(), false).ok();
    let own = start(".")?;
    let Some(trusted) = &self.trusted else {
      return Some((own, None));
    };
    let start = start(&trusted.to_string_lossy())?;
    // One that is in the project is read with it.
    let is_elsewhere = !start.place.outside && Path::new(&start.place.shown).is_absolute();
    is_elsewhere.then_some((start, Some(own.place.full)))
  }
}

struct OfOneThread<'a> {
  found: Vec<Listed>,
  given: std::time::Instant,
  into: &'a RwLock<Vec<Listed>>,
  enough: &'a CancellationToken,
}

impl<'a> OfOneThread<'a> {
  fn new(into: &'a RwLock<Vec<Listed>>, enough: &'a CancellationToken) -> Self {
    Self {
      found: Vec::with_capacity(AT_ONCE),
      given: std::time::Instant::now(),
      into,
      enough,
    }
  }

  fn add(&mut self, found: Listed) {
    self.found.push(found);
    if self.found.len() == AT_ONCE || self.given.elapsed() >= SOON {
      self.give();
    }
  }

  fn give(&mut self) {
    let mut all = self.into.write().unwrap_or_else(PoisonError::into_inner);
    all.append(&mut self.found);
    if all.len() >= MOST_LISTED {
      all.truncate(MOST_LISTED);
      self.enough.cancel();
    }
    self.given = std::time::Instant::now();
  }
}

impl Drop for OfOneThread<'_> {
  fn drop(&mut self) {
    self.give();
  }
}

struct Over<'a>(&'a Folder);

impl Drop for Over<'_> {
  fn drop(&mut self) {
    *locked(&self.0.reading) = Reading {
      goes_on: false,
      ended: Some(Instant::now()),
    };
  }
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
  use std::fs;

  use simpleharness_link::project::Named;
  use tokio::time::{sleep, timeout};

  use super::*;

  fn project(lists: &Lists, folder: &Path, trusted: &[&Path], reads_again: bool) -> Arc<Project> {
    let trusted = trusted.iter().map(|folder| (*folder).to_owned()).collect();
    lists.of(folder.to_str().unwrap(), trusted, &folder.join("data"), reads_again)
  }

  async fn until(is_so: impl Fn() -> bool) {
    let waits = async {
      while !is_so() {
        sleep(Duration::from_millis(5)).await;
      }
    };
    timeout(Duration::from_secs(20), waits).await.unwrap();
  }

  async fn read(project: &Project) {
    until(|| !project.find("", &[]).is_reading).await;
  }

  fn paths(found: Found) -> Vec<String> {
    found.files.into_iter().map(|named| named.path).collect()
  }

  #[tokio::test]
  async fn naming_reads_a_project_again_only_when_it_is_old() {
    let folder = tempfile::tempdir().unwrap();
    let add = |name: &str| fs::write(folder.path().join(name), "").unwrap();
    add("one.rs");
    let lists = Lists {
      fresh_for: Duration::ZERO,
      ..Lists::default()
    };
    let once = project(&lists, folder.path(), &[], true);
    read(&once).await;
    assert_eq!(paths(once.find("rs", &[])), ["one.rs"]);

    add("two.rs");
    fs::remove_file(folder.path().join("one.rs")).unwrap();
    let still = project(&lists, folder.path(), &[], false);
    assert!(Arc::ptr_eq(&once, &still) && !still.find("rs", &[]).is_reading);
    assert_eq!(paths(still.find("rs", &[])), ["one.rs"]);

    let again = project(&lists, folder.path(), &[], true);
    read(&again).await;
    assert_eq!(paths(again.find("rs", &[])), ["two.rs"]);

    let patient = Lists::default();
    let fresh = project(&patient, folder.path(), &[], true);
    read(&fresh).await;
    assert!(!project(&patient, folder.path(), &[], true).find("", &[]).is_reading);
  }

  #[tokio::test]
  async fn naming_forgets_a_project_that_nobody_asks_for() {
    let (folder, trusted) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let lists = Lists {
      kept_for: Duration::from_millis(100),
      ..Lists::default()
    };
    let count = || locked(&lists.all).len();
    let stop = {
      let one = project(&lists, folder.path(), &[], true);
      let other = project(&lists, folder.path(), &[trusted.path()], true);
      assert!(!Arc::ptr_eq(&one, &other));
      assert_eq!((count(), one.folders.len(), other.folders.len()), (1, 1, 2));
      other.folders[0].stop.clone()
    };
    until(|| count() == 0).await;
    until(|| stop.is_cancelled()).await;

    let stop = project(&Lists::default(), folder.path(), &[], true).folders[0]
      .stop
      .clone();
    assert!(stop.is_cancelled(), "it is read for nobody");
  }

  #[tokio::test]
  async fn naming_answers_from_what_was_read_so_far() {
    let folder = tempfile::tempdir().unwrap();
    let project = Project::new(folder.path(), Vec::new(), folder.path());
    let set = |goes_on, ended| *locked(&project.folders[0].reading) = Reading { goes_on, ended };
    let add = |path: &str| {
      let listed = Listed::new(path.into(), false);
      project.folders[0].listed.write().unwrap().push(listed);
    };
    set(true, None);
    let nothing = Found {
      files: Vec::new(),
      is_reading: true,
    };
    assert_eq!(project.find("csv", &[]), nothing);
    add("src/csv.rs");
    assert_eq!(paths(project.find("csv", &[])), ["src/csv.rs"]);
    let changed = ["src/gone.rs".to_owned(), "src/csv.rs".to_owned()];
    assert_eq!(paths(project.find("", &changed)), changed);
    set(false, Some(Instant::now()));
    assert_eq!(paths(project.find("", &changed)), changed[1..]);
    assert!(!project.find("", &changed).is_reading);
  }

  #[tokio::test]
  async fn naming_answers_in_time_in_a_project_of_50_000_files() {
    let folder = tempfile::tempdir().unwrap();
    let project = Project::new(folder.path(), Vec::new(), folder.path());
    let paths = (0..50_000).map(|number| {
      let (area, part) = (number / 2500, number / 50);
      format!("packages/area-{area}/src/components/part-{part}/Element{number}.test.tsx")
    });
    *project.folders[0].listed.write().unwrap() = paths.map(|path| Listed::new(path, false)).collect();
    let changed: Vec<String> = (0..8).map(|number| format!("ignored/{number}")).collect();
    for letters in [
      "",
      "e",
      "el",
      "element49",
      "area-7/src",
      "pkgel777",
      "\u{fc}",
      "nowhere",
    ] {
      let times = (0..5).map(|_| {
        let begun = thread_time();
        project.find(letters, &changed);
        thread_time() - begun
      });
      // What this thread worked is what looking takes; another program that wants the processor only makes it wait.
      let best = times.min().unwrap();
      println!("{letters:?}: {best:?}");
      assert!(best < Duration::from_millis(50), "{letters:?}: {best:?}");
    }
    let expected = Named {
      path: "packages/area-19/src/components/part-999/Element49999.test.tsx".into(),
      is_folder: false,
    };
    assert_eq!(project.find("ELEMENT49999", &[]).files, [expected]);
  }

  #[cfg(windows)]
  fn thread_time() -> Duration {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadTimes};
    let mut made = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: these outlive the call, which only asks about the thread that makes it.
    let asked = unsafe { GetThreadTimes(GetCurrentThread(), &mut made, &mut exited, &mut kernel, &mut user) };
    assert_ne!(asked, 0);
    let time =
      |filetime: FILETIME| ((u64::from(filetime.dwHighDateTime) << 32) | u64::from(filetime.dwLowDateTime)) * 100;
    Duration::from_nanos(time(kernel) + time(user))
  }

  #[cfg(target_os = "macos")]
  fn thread_time() -> Duration {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `time` outlives the call.
    let asked = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
    assert_eq!(asked, 0);
    Duration::new(time.tv_sec.cast_unsigned(), time.tv_nsec.try_into().unwrap())
  }

  #[tokio::test]
  async fn naming_ends_a_list_that_is_too_long() {
    let into = RwLock::new(Vec::new());
    let enough = CancellationToken::new();
    let listed = |count: usize| (0..count).map(|_| Listed::new(String::new(), false));
    into.write().unwrap().extend(listed(MOST_LISTED - 10));
    let mut own = OfOneThread::new(&into, &enough);
    listed(9).for_each(|listed| own.add(listed));
    own.give();
    assert!(!enough.is_cancelled());
    listed(9).for_each(|listed| own.add(listed));
    drop(own);
    assert!(enough.is_cancelled());
    assert_eq!(into.read().unwrap().len(), MOST_LISTED);
  }
}
