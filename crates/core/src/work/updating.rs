use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::update::{Changed, Offer, Stands, Update};
use tokio::sync::{Mutex as InTurn, oneshot, watch};
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;

use super::refusal::refused;
use super::remembered;
use super::room::Parts;
use super::rooms::Rooms;
use super::windows::Windows;
use crate::clock::Clock;
use crate::settings::SettingsStore;
use crate::store::{Store, StoreError};
use crate::update::record::{self, Became};
use crate::update::{self, Fault, Found, Ready, Source, Updates, VerifiedArtifact};

const NAME: &str = "update";
const LOOKS_AGAIN: Duration = Duration::from_millis(200);
/// A window has to save what it remembers before it closes.
const WINDOWS_HAVE: Duration = Duration::from_secs(60);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
  looked: Option<u64>,
  offer: Option<Offer>,
  changed: Option<Changed>,
}

pub struct Updating {
  updates: Option<Updates>,
  data: PathBuf,
  store: Arc<Store>,
  settings: Arc<SettingsStore>,
  clock: Arc<dyn Clock>,
  now: watch::Sender<Update>,
  saves: InTurn<()>,
  /// The SDK keeps one file for all that it knows.
  asks: Arc<InTurn<()>>,
  downloads: AtomicU64,
  stops_everything: AtomicBool,
  task: Mutex<Option<AbortOnDropHandle<()>>>,
  ready: Mutex<Option<Ready>>,
}

pub struct Around {
  pub parts: Arc<Parts>,
  pub rooms: Arc<Rooms>,
  pub windows: Arc<Windows>,
}

impl Around {
  fn works(&self) -> bool {
    !self.parts.chats.working().is_empty() || self.rooms.works()
  }
}

enum Why {
  /// Somebody has taken it back, or nobody is there any more.
  NotWanted,
  Failed(Told),
}

impl Updating {
  pub async fn open(
    updates: Option<Updates>,
    data: &Path,
    store: Arc<Store>,
    settings: Arc<SettingsStore>,
    clock: Arc<dyn Clock>,
  ) -> Result<Arc<Self>, StoreError> {
    let version = updates
      .as_ref()
      .map_or_else(|| Source::ours(), |updates| updates.source.clone());
    let version = version.version().clone();
    let kept: Kept = remembered::find(&store, NAME).await?.unwrap_or_default();
    let is_newer = |offer: &Offer| semver::Version::parse(&offer.version).is_ok_and(|offered| offered > version);
    let mut now = Update {
      is_installed: updates.is_some(),
      looked: kept.looked,
      offer: kept.offer.filter(is_newer),
      stands: Stands::AtRest,
      changed: kept.changed.filter(|changed| changed.to == version.to_string()),
      version: version.to_string(),
    };
    let folder = data.to_owned();
    let became = spawn_blocking(move || {
      let became = record::find(&folder, &version);
      update::sweep(&folder);
      became
    });
    match became.await.ok().flatten() {
      Some(Became::Installed(changed)) => now.changed = Some(changed),
      Some(Became::NotInstalled { version, why }) => {
        let why = why.whole();
        now.stands = Stands::NotInstalled { version, why };
      }
      None => {}
    }
    let updating = Arc::new(Self {
      updates,
      data: data.to_owned(),
      store,
      settings,
      clock,
      now: watch::Sender::new(now),
      saves: InTurn::default(),
      asks: Arc::default(),
      downloads: AtomicU64::new(0),
      stops_everything: AtomicBool::new(false),
      task: Mutex::default(),
      ready: Mutex::default(),
    });
    if !updating.may_look() {
      updating.is_off();
    }
    if updating.save().await {
      record::forget(data);
    }
    Ok(updating)
  }

  pub fn follow(&self) -> watch::Receiver<Update> {
    self.now.subscribe()
  }

  pub fn may_look(&self) -> bool {
    self.updates.is_some() && self.settings.now().general.looks_for_updates
  }

  pub fn looked(&self) -> Option<Timestamp> {
    let looked = i64::try_from(self.now.borrow().looked?).ok()?;
    Timestamp::from_millisecond(looked).ok()
  }

  pub fn is_installing(&self) -> bool {
    self.now.borrow().stands == Stands::Installing
  }

  /// For the daily look, which says nothing if it fails.
  pub async fn looks_by_itself(&self) {
    if let Err(error) = self.looks().await {
      tracing::info!(%error, "nobody knows today whether there is a newer version");
    }
  }

  pub async fn look(&self) -> Result<(), Refusal> {
    if self.now.borrow().stands.is_under_way() {
      return Ok(());
    }
    let looked = self.looks().await;
    looked.map(drop).map_err(|fault| refused(fault.told(None)))
  }

  async fn looks(&self) -> Result<Option<Found>, Fault> {
    let turn = self.asks.clone().lock_owned().await;
    let (source, data) = (self.source()?, self.data.clone());
    let found = aside(move || {
      let _turn = turn;
      source.look(&data)
    });
    let found = found.await;
    // What comes after it was switched off is not wanted any more.
    self.source()?;
    let found = found?;
    let offer = found.as_ref().map(|found| Offer {
      version: found.version(),
      notes: found.notes(),
    });
    let looked = u64::try_from(self.clock.now().timestamp().as_millisecond()).ok();
    self.now.send_modify(|now| {
      let newest = offer.as_ref().map(|offer| &*offer.version);
      if matches!(&now.stands, Stands::NotInstalled { version, .. } if newest != Some(version)) {
        now.stands = Stands::AtRest;
      }
      (now.looked, now.offer) = (looked, offer);
    });
    self.save().await;
    Ok(found)
  }

  fn source(&self) -> Result<Source, Fault> {
    let updates = self.updates.as_ref().ok_or(Fault::NotInstalled)?;
    match self.may_look() {
      true => Ok(updates.source.clone()),
      false => Err(Fault::IsOff),
    }
  }

  async fn fetches(&self, found: Arc<Found>) -> Result<VerifiedArtifact, Fault> {
    let (source, data) = (self.source()?, self.data.clone());
    // One that nobody wanted any more can still go on.
    let number = self.downloads.fetch_add(1, Ordering::Relaxed);
    aside(move || source.fetch(&data, &found, number)).await
  }

  pub fn update(self: &Arc<Self>, around: Around, stops_everything: bool) -> Result<(), Refusal> {
    self.source().map_err(|fault| refused(fault.told(None)))?;
    let mut task = locked(&self.task);
    let begins = self.now.send_if_modified(|now| {
      let begins = !now.stands.is_under_way() && wanted(now).is_some();
      if begins {
        now.stands = Stands::Downloading;
      }
      begins
    });
    if !begins {
      if !self.now.borrow().stands.is_under_way() {
        return Err(refused(told!("update.nothing_newer")));
      }
      self.stops_everything.fetch_or(stops_everything, Ordering::Relaxed);
      return Ok(());
    }
    self.stops_everything.store(stops_everything, Ordering::Relaxed);
    let updating = self.clone();
    let version = wanted(&self.now.borrow()).unwrap_or_default();
    let goes = tokio::spawn(async move {
      match updating.goes(&around, version).await {
        Err((version, Why::Failed(why))) => {
          tracing::warn!(error = %why, "an update is not installed");
          let why = why.whole();
          updating.stands(Stands::NotInstalled { version, why });
        }
        Err((_, Why::NotWanted)) => _ = updating.stands(Stands::AtRest),
        Ok(()) => {}
      }
    });
    *task = Some(AbortOnDropHandle::new(goes));
    Ok(())
  }

  async fn goes(&self, around: &Around, mut version: String) -> Result<(), (String, Why)> {
    let failed = |version: &str, fault: Fault| (version.to_owned(), Why::Failed(fault.told(Some(version))));
    let newest = async |version: &str| match self.looks().await {
      Ok(found) => found.map(Arc::new).ok_or_else(|| failed(version, Fault::Withdrawn)),
      Err(fault) => Err(failed(version, fault)),
    };
    let mut found = newest(&version).await?;
    loop {
      version = found.version();
      let given_up = || (found.version(), Why::NotWanted);
      if !self.stands(Stands::Downloading) {
        return Err(given_up());
      }
      let package = self.fetches(found.clone()).await;
      let package = package.map_err(|fault| failed(&version, fault))?;
      let again = loop {
        if !self.waits(around).await {
          return Err(given_up());
        }
        // It can have been withdrawn while it waited.
        let again = newest(&version).await?;
        if !again.is_same(&found) || !around.works() {
          break again;
        }
      };
      if !again.is_same(&found) {
        found = again;
        continue;
      }
      let Some(updates) = self.updates.clone() else {
        return Err(given_up());
      };
      let record = again.record(updates.source.version());
      *locked(&self.ready) = Some(Ready {
        updates,
        package,
        record,
      });
      if !self.stands(Stands::Installing) {
        locked(&self.ready).take();
        return Err(given_up());
      }
      break;
    }
    // The runner ends with its last window, and takes what is ready.
    loop {
      sleep(WINDOWS_HAVE).await;
      if around.windows.is_anybody_there() {
        locked(&self.ready).take();
        return Err((version, Why::Failed(told!("update.window_stays"))));
      }
    }
  }

  /// `false` once nobody is there who would see the window go and come.
  async fn waits(&self, around: &Around) -> bool {
    loop {
      if !around.windows.is_anybody_there() {
        return false;
      }
      if !around.works() {
        return true;
      }
      if self.stops_everything.load(Ordering::Relaxed) {
        around.rooms.stop_all().await;
      } else if !self.stands(Stands::WhenDone) {
        return false;
      }
      sleep(LOOKS_AGAIN).await;
    }
  }

  /// `false` if it is not under way any more.
  fn stands(&self, to: Stands) -> bool {
    let mut is_under_way = false;
    self.now.send_if_modified(|now| {
      is_under_way = now.stands.is_under_way();
      let changes = is_under_way && now.stands != to;
      if changes {
        now.stands = to;
      }
      changes
    });
    is_under_way
  }

  pub fn take_back(&self) {
    let mut task = locked(&self.task);
    let is_taken_back = self.now.send_if_modified(|now| {
      let can_be = matches!(now.stands, Stands::Downloading | Stands::WhenDone);
      if can_be {
        now.stands = Stands::AtRest;
      }
      can_be
    });
    if is_taken_back {
      task.take();
    }
  }

  pub async fn is_switched(&self) {
    if self.may_look() {
      return;
    }
    self.is_off();
    self.save().await;
  }

  /// Nothing is left of what was found, so that it is looked for anew once it is switched on again.
  fn is_off(&self) {
    locked(&self.task).take();
    locked(&self.ready).take();
    self.now.send_modify(|now| {
      (now.looked, now.offer) = (None, None);
      if now.stands.is_under_way() {
        now.stands = Stands::AtRest;
      }
    });
  }

  pub async fn saw_what_changed(&self) {
    let is_new = self.now.send_if_modified(|now| {
      let changed = now.changed.as_mut().filter(|changed| !changed.is_seen);
      changed.map(|changed| changed.is_seen = true).is_some()
    });
    if is_new {
      self.save().await;
    }
  }

  pub fn take_ready(&self) -> Option<Ready> {
    locked(&self.task).take();
    locked(&self.ready).take()
  }

  async fn save(&self) -> bool {
    let _turn = self.saves.lock().await;
    let kept = {
      let now = self.now.borrow();
      Kept {
        looked: now.looked,
        offer: now.offer.clone(),
        changed: now.changed.clone(),
      }
    };
    let json = serde_json::to_string(&kept).unwrap_or_default();
    let kept = remembered::keep(&self.store, NAME, json).await;
    if let Err(error) = &kept {
      tracing::error!(%error, "the next runner will not know what was found out about updates");
    }
    kept.is_ok()
  }
}

fn wanted(now: &Update) -> Option<String> {
  match (&now.offer, &now.stands) {
    (Some(offer), _) => Some(offer.version.clone()),
    (None, Stands::NotInstalled { version, .. }) => Some(version.clone()),
    (None, _) => None,
  }
}

/// A thread of the runtime would keep the runner from ending for as long as a server takes.
async fn aside<T: Send + 'static>(work: impl FnOnce() -> Result<T, Fault> + Send + 'static) -> Result<T, Fault> {
  let (tell, told) = oneshot::channel();
  thread::spawn(move || drop(tell.send(work())));
  told.await.unwrap_or(Err(Fault::Ours))
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
