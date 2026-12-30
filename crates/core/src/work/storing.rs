use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use simpleharness_link::data_folder::{Home, Place};
use simpleharness_link::messages::Refusal;
use simpleharness_link::storage::{Stands, Storage, Target};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep};
use tokio_util::task::AbortOnDropHandle;

use super::gate::Shut;
use super::refusal::refused;
use super::updating::Around;
use crate::storage::{self, Means, fits, look, settles, size};

const LOOKS_AGAIN: Duration = Duration::from_millis(200);
/// A window has to save what it remembers and to end its browser.
const WINDOWS_HAVE: Duration = Duration::from_secs(30);
/// The runner before this one and its programs still hold something of the old folder at first.
const TRIES: u32 = 120;
const TRIES_AGAIN: Duration = Duration::from_secs(1);

pub struct Storing {
  of: Option<Of>,
  now: watch::Sender<Option<Storage>>,
  stops_everything: AtomicBool,
  is_cancelled: Arc<AtomicBool>,
  counting: Mutex<Option<AbortOnDropHandle<()>>>,
  task: Mutex<Option<AbortOnDropHandle<()>>>,
  ready: Mutex<Option<Ready>>,
}

#[derive(Clone)]
struct Of {
  home: Arc<Home>,
  folder: PathBuf,
  means: Means,
  /// Whoever changes the small file reads it first.
  file: Arc<Mutex<()>>,
}

pub struct Ready {
  pub home: Arc<Home>,
  pub from: PathBuf,
  pub to: PathBuf,
  pub size: u64,
  pub means: Means,
  pub is_cancelled: Arc<AtomicBool>,
  /// Whether a window was there, which comes back.
  pub is_seen: bool,
  /// Nothing begins any more until all of it has ended.
  _shut: Shut,
}

impl Of {
  fn changes(&self, change: impl FnOnce(&mut Place) -> bool) {
    let _turn = self.file.lock().unwrap_or_else(PoisonError::into_inner);
    let changed = self.home.read().and_then(|place| {
      let mut place = place.unwrap_or_else(|| Place {
        folder: self.folder.clone(),
        ..Place::default()
      });
      match change(&mut place) {
        true => self.home.write(&place),
        false => Ok(()),
      }
    });
    if let Err(error) = changed {
      tracing::warn!(%error, "where the data lies is not noted");
    }
  }

  fn settles(&self) -> bool {
    let _turn = self.file.lock().unwrap_or_else(PoisonError::into_inner);
    settles(&self.home, &self.folder).unwrap_or_else(|error| {
      tracing::warn!(%error, "what a move has left is still there");
      false
    })
  }
}

impl Storing {
  pub fn new(means: Option<Means>, folder: &Path) -> Arc<Self> {
    let of = means.map(|means| Of {
      home: Arc::new(Home::new(&means.home, None)),
      folder: folder.to_owned(),
      means,
      file: Arc::default(),
    });
    let now = of.as_ref().map(|of| {
      let not_moved = of.home.read().ok().flatten().and_then(|place| place.not_moved);
      Storage {
        folder: of.folder.display().to_string(),
        size: None,
        stands: not_moved.map_or(Stands::AtRest, |why| Stands::NotMoved { why }),
      }
    });
    Arc::new(Self {
      of,
      now: watch::Sender::new(now),
      stops_everything: AtomicBool::new(false),
      is_cancelled: Arc::default(),
      counting: Mutex::default(),
      task: Mutex::default(),
      ready: Mutex::default(),
    })
  }

  /// Once the runner works in the folder, and not before: until then the old one is all that is sure.
  pub fn is_begun(&self) {
    let Some(of) = self.of.clone() else { return };
    of.changes(|place| !std::mem::replace(&mut place.is_begun, true));
    // On a thread of its own, for a large folder takes long to delete and nobody waits for it.
    std::thread::spawn(move || {
      for _ in 0..TRIES {
        if of.settles() {
          return;
        }
        std::thread::sleep(TRIES_AGAIN);
      }
    });
  }

  pub fn follow(&self) -> watch::Receiver<Option<Storage>> {
    self.now.subscribe()
  }

  fn is(&self, stands: impl Fn(&Stands) -> bool) -> bool {
    self.now.borrow().as_ref().is_some_and(|now| stands(&now.stands))
  }

  pub fn is_under_way(&self) -> bool {
    self.is(Stands::is_under_way)
  }

  pub fn is_moving(&self) -> bool {
    self.is(Stands::is_moving)
  }

  fn of(&self) -> Result<&Of, Refusal> {
    self.of.as_ref().ok_or_else(|| refused(told!("storage.not_here")))
  }

  /// One that is under way will do.
  pub fn counts(self: &Arc<Self>) -> Result<(), Refusal> {
    let folder = self.of()?.folder.clone();
    let mut counting = locked(&self.counting);
    if counting.as_ref().is_some_and(|counting| !counting.is_finished()) {
      return Ok(());
    }
    let storing = self.clone();
    *counting = Some(AbortOnDropHandle::new(tokio::spawn(async move {
      storing.counted(folder).await;
    })));
    Ok(())
  }

  async fn counted(&self, folder: PathBuf) -> u64 {
    let size = spawn_blocking(move || size(&folder)).await.unwrap_or_default();
    self.now.send_if_modified(|now| match now {
      Some(now) if now.size != Some(size) => {
        now.size = Some(size);
        true
      }
      _ => false,
    });
    size
  }

  pub async fn looks(&self, chosen: String) -> Result<Target, Refusal> {
    let from = self.of()?.folder.clone();
    let size = self.counted(from.clone()).await;
    let found = spawn_blocking(move || look(&from, Path::new(&chosen), size)).await;
    found.unwrap_or_else(|_| Err(told!("storage.fault"))).map_err(refused)
  }

  pub fn moves(self: &Arc<Self>, around: Around, to: String, stops_everything: bool) -> Result<(), Refusal> {
    let of = self.of()?.clone();
    let mut task = locked(&self.task);
    let mut is_for_another = false;
    let begins = self.now.send_if_modified(|now| {
      let Some(now) = now else { return false };
      is_for_another = match &now.stands {
        Stands::WhenDone { to: other } => *other != to,
        stands => stands.is_under_way(),
      };
      let begins = !now.stands.is_under_way();
      if begins {
        now.stands = Stands::WhenDone { to: to.clone() };
      }
      begins
    });
    if is_for_another {
      return Err(refused(told!("storage.under_way")));
    }
    if !begins {
      self.stops_everything.fetch_or(stops_everything, Ordering::Relaxed);
      return Ok(());
    }
    self.stops_everything.store(stops_everything, Ordering::Relaxed);
    self.is_cancelled.store(false, Ordering::Relaxed);
    let storing = self.clone();
    *task = Some(AbortOnDropHandle::new(tokio::spawn(async move {
      let stands = match storing.goes(of, &around, to.into()).await {
        Ok(true) => return,
        Ok(false) => Stands::AtRest,
        Err(why) => {
          tracing::warn!(error = %why, "the data are not moved");
          Stands::NotMoved { why }
        }
      };
      storing.stands(stands);
    })));
    Ok(())
  }

  fn stands(&self, to: Stands) {
    self.now.send_modify(|now| {
      if let Some(now) = now {
        now.stands = to;
      }
    });
  }

  /// `false` if nobody is there any more who would see the window go and come.
  async fn goes(&self, of: Of, around: &Around, to: PathBuf) -> Result<bool, Told> {
    let size = self.counted(of.folder.clone()).await;
    let (looks, there) = (of.clone(), to.clone());
    let can_go = spawn_blocking(move || {
      if !looks.settles() {
        return Err(told!("storage.left_over"));
      }
      fits(&looks.folder, &there, size)
    });
    can_go.await.unwrap_or_else(|_| Err(told!("storage.fault")))?;
    let shut = loop {
      if !around.windows.is_anybody_there() {
        return Ok(false);
      }
      if let Some(shut) = around.rooms.shuts_if_idle() {
        break shut;
      }
      if self.stops_everything.load(Ordering::Relaxed) {
        around.rooms.stop_all().await;
      }
      sleep(LOOKS_AGAIN).await;
    };
    self.stands(Stands::Begins);
    let begun = Instant::now();
    // One that hangs is cut off. If its browser goes on, the copy finds out.
    while !around.windows.have_left() && begun.elapsed() < WINDOWS_HAVE {
      sleep(LOOKS_AGAIN).await;
    }
    *locked(&self.ready) = Some(Ready {
      home: of.home,
      from: of.folder,
      to,
      size,
      means: of.means,
      is_cancelled: self.is_cancelled.clone(),
      is_seen: around.windows.is_anybody_there(),
      _shut: shut,
    });
    Ok(true)
  }

  pub fn take_back(&self) {
    let mut task = locked(&self.task);
    if self.is(|stands| matches!(stands, Stands::WhenDone { .. })) {
      task.take();
      self.stands(Stands::AtRest);
    } else {
      // Its windows have ended their browsers, so the app has to open again all the same.
      self.is_cancelled.store(true, Ordering::Relaxed);
    }
  }

  pub fn saw_not_moved(&self) {
    if self.is(|stands| matches!(stands, Stands::NotMoved { .. })) {
      self.stands(Stands::AtRest);
    }
    if let Some(of) = self.of.clone() {
      spawn_blocking(move || of.changes(|place| place.not_moved.take().is_some()));
    }
  }

  pub fn is_ready(&self) -> bool {
    locked(&self.ready).is_some()
  }

  pub fn take_ready(&self) -> Option<Ready> {
    locked(&self.ready).take()
  }
}

/// `Err` if the data are somewhere else by now, which a window that hung meanwhile does not know.
pub fn is_the_one(means: Option<&storage::Means>, folder: &Path) -> Result<(), Told> {
  let place = means.and_then(|means| Home::new(&means.home, None).read().ok().flatten());
  match place {
    Some(place) if !simpleharness_link::data_folder::is_same(&place.folder, folder) => {
      let folder = place.folder.display().to_string();
      Err(told!("storage.elsewhere", folder))
    }
    _ => Ok(()),
  }
}

/// Nobody has worked in the new folder, so the old one is as good as it was.
pub fn goes_back(means: Option<&storage::Means>, why: &Told) {
  let Some(means) = means else { return };
  let home = Home::new(&means.home, None);
  if let Ok(Some(mut place)) = home.read()
    && place.goes_back(told!("storage.not_opened", why = why.clone()))
    && let Err(error) = home.write(&place)
  {
    tracing::warn!(%error, "where the data lies is not noted");
  }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
