use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::update::{Changed, Offer, Stands, Update};
use tokio::sync::{Mutex as InTurn, watch};
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;

use super::gate::Shut;
use super::refusal::refused;
use super::remembered;
use super::room::Parts;
use super::rooms::Rooms;
use super::windows::Windows;
use crate::clock::Clock;
use crate::settings::SettingsStore;
use crate::store::{Store, StoreError};
use crate::update::record::{self, Became};
use crate::update::{self, Courier, Fault, Found, Program, Ready, Source, Stop, Updates, aside};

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
  asks: InTurn<()>,
  couriers: Arc<Mutex<Couriers>>,
  stops_everything: AtomicBool,
  task: Mutex<Option<AbortOnDropHandle<()>>>,
  ready: Mutex<Option<(Ready, Shut)>>,
  /// Of the one that was handed over: nothing begins any more until the runner has ended.
  shut: Mutex<Option<Shut>>,
}

#[derive(Default)]
struct Couriers {
  may_go: bool,
  out: Vec<Stop>,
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
  Withdrawn,
  /// The person has only seen what is new in the other one.
  IsAnother(Found),
}

impl From<Fault> for Why {
  fn from(fault: Fault) -> Self {
    match fault {
      Fault::IsOff => Self::NotWanted,
      Fault::Withdrawn => Self::Withdrawn,
      fault => Self::Failed(fault.told()),
    }
  }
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
      .map_or_else(Source::ours, |updates| updates.source.clone());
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
      asks: InTurn::default(),
      couriers: Arc::default(),
      stops_everything: AtomicBool::new(false),
      task: Mutex::default(),
      ready: Mutex::default(),
      shut: Mutex::default(),
    });
    match updating.may_look() {
      true => locked(&updating.couriers).may_go = true,
      false => updating.is_off(),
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

  pub async fn looks_by_itself(&self) {
    if let Err(fault) = self.looks().await {
      tracing::info!(%fault, "nobody knows today whether there is a newer version");
    }
  }

  pub async fn look(&self) -> Result<(), Refusal> {
    self.looks().await.map_err(|fault| refused(fault.told()))
  }

  /// One that is under way looks for itself before it is installed.
  async fn looks(&self) -> Result<(), Fault> {
    if self.now.borrow().stands.is_under_way() {
      return Ok(());
    }
    let _turn = self.asks.lock().await;
    let found = self.courier(Program::that_looks).await?.looks().await;
    let found = found.map_err(|fault| self.or_is_off(fault))?;
    let looked = self.looked_now();
    let hears = self.now.send_if_modified(|now| {
      // What it waits with was begun meanwhile, and stays what the person has said yes to.
      if now.stands.is_under_way() {
        return false;
      }
      let newest = found.as_ref().map(|found| &*found.version);
      if matches!(&now.stands, Stands::NotInstalled { version, .. } if newest != Some(version)) {
        now.stands = Stands::AtRest;
      }
      (now.looked, now.offer) = (looked, found.as_ref().map(Found::offer));
      true
    });
    if hears {
      self.save().await;
    }
    Ok(())
  }

  fn looked_now(&self) -> Option<u64> {
    u64::try_from(self.clock.now().timestamp().as_millisecond()).ok()
  }

  fn updates(&self) -> Result<Updates, Fault> {
    let updates = self.updates.as_ref().ok_or(Fault::NotInstalled)?;
    match self.may_look() {
      true => Ok(updates.clone()),
      false => Err(Fault::IsOff),
    }
  }

  fn or_is_off(&self, fault: Fault) -> Fault {
    match locked(&self.couriers).may_go {
      true => fault,
      false => Fault::IsOff,
    }
  }

  async fn courier(&self, of: fn(&Updates, &Path) -> Result<Program, Fault>) -> Result<Courier, Fault> {
    let (updates, data, couriers) = (self.updates()?, self.data.clone(), self.couriers.clone());
    aside(move || {
      let program = of(&updates, &data)?;
      // Held while it starts, so that whoever switches it off finds it.
      let mut couriers = locked(&couriers);
      if !couriers.may_go {
        return Err(Fault::IsOff);
      }
      couriers.out.retain(|courier| !courier.has_ended());
      let courier = program.starts()?;
      couriers.out.push(courier.stop());
      Ok(courier)
    })
    .await
  }

  /// Returns when no request can be sent any more. [`is_switched`](Self::is_switched) has to come after it.
  pub async fn sends_nothing_more(&self) {
    let couriers = self.couriers.clone();
    let ended = spawn_blocking(move || {
      let mut couriers = locked(&couriers);
      couriers.may_go = false;
      couriers.out.drain(..).for_each(|courier| courier.ends());
    });
    let _ = ended.await;
  }

  pub fn update(self: &Arc<Self>, around: Around, version: &str, stops_everything: bool) -> Result<(), Refusal> {
    self.updates().map_err(|fault| refused(fault.told()))?;
    let mut task = locked(&self.task);
    let mut newest = None;
    let begins = self.now.send_if_modified(|now| {
      newest = wanted(now);
      let begins = !now.stands.is_under_way() && newest.as_deref() == Some(version);
      if begins {
        now.stands = Stands::Downloading;
      }
      begins
    });
    match newest {
      None => return Err(refused(told!("update.nothing_newer"))),
      Some(newest) if newest != version => return Err(refused(told!("update.other_version", newest))),
      Some(_) => {}
    }
    if !begins {
      self.stops_everything.fetch_or(stops_everything, Ordering::Relaxed);
      return Ok(());
    }
    self.stops_everything.store(stops_everything, Ordering::Relaxed);
    let (updating, version) = (self.clone(), version.to_owned());
    let goes = tokio::spawn(async move {
      if let Err(why) = updating.goes(&around, &version).await {
        updating.is_not_installed(version, why).await;
      }
    });
    *task = Some(AbortOnDropHandle::new(goes));
    Ok(())
  }

  async fn is_not_installed(&self, version: String, why: Why) {
    let (offer, why) = match why {
      Why::NotWanted => {
        self.stands(Stands::AtRest);
        return;
      }
      Why::Failed(why) => (None, why),
      Why::Withdrawn => (Some(None), told!("update.withdrawn", version = &*version)),
      Why::IsAnother(found) => {
        let why = told!("update.newer_came", newer = &*found.version, version = &*version);
        (Some(Some(found.offer())), why)
      }
    };
    tracing::warn!(error = %why, "an update is not installed");
    let why = why.whole();
    self.now.send_if_modified(|now| {
      let was_under_way = now.stands.is_under_way();
      if was_under_way {
        now.stands = Stands::NotInstalled { version, why };
        now.offer = offer.unwrap_or(now.offer.take());
      }
      was_under_way
    });
    self.save().await;
  }

  async fn goes(&self, around: &Around, version: &str) -> Result<(), Why> {
    let courier = self.courier(Program::that_installs).await?;
    let found = self.still_newest(&courier, |found| found.version == version).await?;
    let package = {
      let _turn = self.asks.lock().await;
      courier.fetches(&found).await.map_err(|fault| self.or_is_off(fault))?
    };
    let updates = self.updates()?;
    let (installer, folder) = (updates.installer.clone(), self.data.join(update::FOLDER));
    let prepares = spawn_blocking(move || installer.prepares(&folder)).await;
    prepares
      .unwrap_or_else(|_| Err(Fault::Ours.told()))
      .map_err(Why::Failed)?;
    let (found, shut) = loop {
      self.waits(around).await?;
      // It can have been withdrawn while it waited.
      let found = self
        .still_newest(&courier, |newest| newest.release == found.release)
        .await?;
      // The answer can take a while. From here on nothing is waited for.
      if !around.windows.is_anybody_there() {
        return Err(Why::NotWanted);
      }
      if let Some(shut) = around.rooms.shuts_if_idle() {
        break (found, shut);
      }
    };
    let ready = Ready {
      updates,
      courier,
      found,
      package,
    };
    *locked(&self.ready) = Some((ready, shut));
    if !self.stands(Stands::Installing) {
      locked(&self.ready).take();
      return Err(Why::NotWanted);
    }
    // The runner ends with its last window, and takes what is ready.
    loop {
      sleep(WINDOWS_HAVE).await;
      if around.windows.is_anybody_there() {
        locked(&self.ready).take();
        return Err(Why::Failed(told!("update.window_stays")));
      }
    }
  }

  async fn still_newest(&self, courier: &Courier, is_it: impl FnOnce(&Found) -> bool) -> Result<Found, Why> {
    let _turn = self.asks.lock().await;
    let found = courier.looks().await.map_err(|fault| self.or_is_off(fault))?;
    let found = found.ok_or(Why::Withdrawn)?;
    match is_it(&found) {
      true => Ok(found),
      false => Err(Why::IsAnother(found)),
    }
  }

  /// Fails once nobody is there who would see the window go and come.
  async fn waits(&self, around: &Around) -> Result<(), Why> {
    loop {
      if !around.windows.is_anybody_there() {
        return Err(Why::NotWanted);
      }
      if !around.works() {
        return Ok(());
      }
      if self.stops_everything.load(Ordering::Relaxed) {
        around.rooms.stop_all().await;
      } else if !self.stands(Stands::WhenDone) {
        return Err(Why::NotWanted);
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
      locked(&self.couriers).may_go = true;
      return;
    }
    self.sends_nothing_more().await;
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
    let (ready, shut) = locked(&self.ready).take()?;
    *locked(&self.shut) = Some(shut);
    Some(ready)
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

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
