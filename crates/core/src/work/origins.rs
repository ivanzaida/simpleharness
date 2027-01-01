use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::join_all;
use simpleharness_link::project::Origin;
use simpleharness_link::settings::Settings;
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::worktrees::Worktrees;
use crate::worktrees::git::GitError;

/// It only reads a few small files, and asks git about them if they have changed.
const EVERY: Duration = Duration::from_secs(10);
/// There can be many projects when the runner begins, and somebody waits for other things then.
const AT_ONCE: usize = 2;

/// `None` for a project that has none. One that is not in it has not been read yet, or its folder is not there.
type All = BTreeMap<String, Option<Origin>>;

pub struct Origins {
  reader: Reader,
  stop: CancellationToken,
  reading: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Clone)]
struct Reader {
  worktrees: Arc<Worktrees>,
  settings: watch::Receiver<Arc<Settings>>,
  known: watch::Sender<All>,
  looks: watch::Sender<()>,
  git: Arc<Semaphore>,
  every: Duration,
}

impl Origins {
  pub fn begin(worktrees: Arc<Worktrees>, settings: watch::Receiver<Arc<Settings>>) -> Self {
    Self::begin_with(worktrees, settings, EVERY)
  }

  fn begin_with(worktrees: Arc<Worktrees>, settings: watch::Receiver<Arc<Settings>>, every: Duration) -> Self {
    let reader = Reader {
      worktrees,
      settings,
      known: watch::Sender::default(),
      looks: watch::Sender::default(),
      git: Arc::new(Semaphore::new(AT_ONCE)),
      every,
    };
    let stop = CancellationToken::new();
    let reading = tokio::spawn(reader.clone().keep_all(stop.clone()));
    Self {
      reader,
      stop,
      reading: Mutex::new(Some(reading)),
    }
  }

  /// What is known now, without waiting. It is looked at once more as well.
  pub fn follow(&self) -> watch::Receiver<All> {
    let known = self.reader.known.subscribe();
    self.reader.looks.send_replace(());
    known
  }

  /// Until git is gone as well, which works in the folder of our data.
  pub async fn close(&self) {
    self.stop.cancel();
    let reading = self.reading.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(reading) = reading {
      let _ = reading.await;
    }
  }
}

impl Drop for Origins {
  fn drop(&mut self) {
    self.stop.cancel();
  }
}

impl Reader {
  /// Each by itself, for one on a slow share would hold up the others.
  async fn keep_all(mut self, stop: CancellationToken) {
    let mut all: HashMap<String, AbortOnDropHandle<()>> = HashMap::new();
    loop {
      let settings = self.settings.borrow_and_update().clone();
      let is_there = |folder: &String| settings.project(folder).is_some();
      all.retain(|folder, _| is_there(folder));
      self.known.send_if_modified(|known| {
        let before = known.len();
        known.retain(|folder, _| is_there(folder));
        known.len() != before
      });
      for project in &settings.projects {
        let folder = &project.folder;
        if !all.contains_key(folder) {
          let keeps = tokio::spawn(self.clone().keep(folder.clone()));
          all.insert(folder.clone(), AbortOnDropHandle::new(keeps));
        }
      }
      tokio::select! {
        Ok(()) = self.settings.changed() => {}
        () = stop.cancelled() => break,
      }
    }
    all.values().for_each(AbortOnDropHandle::abort);
    join_all(all.into_values()).await;
  }

  async fn keep(self, folder: String) {
    let mut looks = self.looks.subscribe();
    let mut seen = None;
    // Only where there are several computers somebody wants to know, and for nobody else a disk is kept awake.
    while self.known.receiver_count() == 0 {
      let _ = looks.changed().await;
    }
    loop {
      let written = self.worktrees.written(&folder).await;
      if seen.as_ref() != Some(&written) {
        let read = match &written {
          Some(written) => {
            let _place = self.git.acquire().await;
            self.worktrees.origin(written).await.map_err(Some)
          }
          None if !is_there(&folder).await => Err(None),
          None => Ok(None),
        };
        // It can be installed while we run.
        let is_read = !matches!(read, Err(None | Some(GitError::NotInstalled)));
        match read {
          Ok(origin) => self.tell(&folder, origin),
          Err(_) if is_read => tracing::warn!(project = folder, "the settings of its repository cannot be read"),
          Err(_) => {}
        }
        seen = is_read.then_some(written);
      }
      tokio::select! {
        () = self.is_due() => {}
        _ = looks.changed() => {}
      }
    }
  }

  async fn is_due(&self) {
    loop {
      sleep(self.every).await;
      if self.known.receiver_count() > 0 {
        return;
      }
    }
  }

  fn tell(&self, folder: &str, origin: Option<Origin>) {
    self.known.send_if_modified(|known| {
      // It can have been taken out of the settings just now, and nobody would take this back.
      let is_new = known.get(folder) != Some(&origin) && self.settings.borrow().project(folder).is_some();
      if is_new {
        known.insert(folder.to_owned(), origin);
      }
      is_new
    });
  }
}

async fn is_there(folder: &str) -> bool {
  let found = tokio::fs::metadata(folder).await;
  found.is_ok_and(|found| found.is_dir())
}

#[cfg(test)]
mod tests {
  use std::fs;
  use std::path::Path;

  use simpleharness_link::settings::Project;
  use tokio::time::timeout;

  use super::*;
  use crate::store::Store;

  fn with_project(folder: &Path) -> Arc<Settings> {
    Arc::new(Settings {
      projects: vec![Project {
        folder: folder.to_str().unwrap().into(),
        ..Project::default()
      }],
      ..Settings::default()
    })
  }

  #[tokio::test]
  async fn origin_that_changes_is_told_without_a_question() {
    let folder = tempfile::tempdir().unwrap();
    let (data, project) = (folder.path().join("data"), folder.path().join("app"));
    fs::create_dir(&data).unwrap();
    fs::create_dir_all(project.join(".git")).unwrap();
    let store = Arc::new(Store::open(&data.join("a.db")).unwrap());
    let worktrees = Arc::new(Worktrees::new(store, data, None));
    let settings = watch::Sender::new(with_project(&project));
    let origins = Origins::begin_with(worktrees, settings.subscribe(), Duration::from_millis(20));
    let mut known = origins.follow();
    for name in ["one", "two"] {
      let config = format!("[remote \"origin\"]\n\turl = https://github.com/kim/{name}\n");
      fs::write(project.join(".git/config"), config).unwrap();
      let address = format!("github.com/kim/{name}");
      let told = known.wait_for(|known| known.values().flatten().any(|origin| origin.address == address));
      timeout(Duration::from_secs(60), told).await.unwrap().unwrap();
    }
    settings.send_replace(Arc::default());
    let gone = known.wait_for(BTreeMap::is_empty);
    timeout(Duration::from_secs(60), gone).await.unwrap().unwrap();
    timeout(Duration::from_secs(60), origins.close()).await.unwrap();
  }
}
