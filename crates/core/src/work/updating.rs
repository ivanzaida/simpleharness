use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use simpleharness_link::agent::Trial;
use simpleharness_link::messages::Refusal;
use simpleharness_link::settings::AgentKind;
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
use super::rooms::Rooms;
use super::windows::Windows;
use crate::agent::versions::Versions;
use crate::clock::Clock;
use crate::settings::SettingsStore;
use crate::store::{Store, StoreError};
use crate::update::previous::{is_kept, throws_away};
use crate::update::record::{self, Became};
use crate::update::{self, Courier, Fault, Found, Program, Ready, Source, Stop, Updates, aside};

const NAME: &str = "update";
const TRIED: &str = "tried_versions";
const DAY: SignedDuration = SignedDuration::from_hours(24);
const LOOKS_AGAIN: Duration = Duration::from_millis(200);
/// A window has to save what it remembers before it closes.
const WINDOWS_HAVE: Duration = Duration::from_secs(60);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
  looked: Option<u64>,
  offer: Option<Offer>,
  changed: Option<Changed>,
  packages: Packages,
}

/// Both times are in milliseconds since 1970.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Tried {
  asked: Option<i64>,
  came: Option<u64>,
  list: Option<Versions>,
}

/// The digest of each version whose package is kept. It does not lie beside them, where both could be taken for those of another one.
type Packages = BTreeMap<String, String>;

pub struct Updating {
  updates: Option<Updates>,
  data: PathBuf,
  store: Arc<Store>,
  settings: Arc<SettingsStore>,
  clock: Arc<dyn Clock>,
  now: watch::Sender<Update>,
  packages: Packages,
  tried: Mutex<Tried>,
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
  /// How often it was switched off. What was asked before that is not wanted after it, whatever came of it.
  period: u64,
  out: Vec<Stop>,
}

/// By another computer that has this version already.
pub struct Wanted {
  pub version: String,
  pub stops_everything: bool,
  pub by_itself: bool,
}

pub struct Around {
  pub rooms: Arc<Rooms>,
  pub windows: Arc<Windows>,
}

enum Why {
  /// Somebody has taken it back, or nobody is there any more.
  NotWanted,
  Failed(Told),
  Withdrawn,
  IsAnother(Box<Found>),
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
    let tried: Tried = remembered::find(&store, TRIED).await?.unwrap_or_default();
    let is_newer = |offer: &Offer| semver::Version::parse(&offer.version).is_ok_and(|offered| offered > version);
    let may_look = updates.is_some() && settings.now().general.looks_for_updates;
    let mut now = Update {
      is_installed: updates.is_some(),
      looked: kept.looked.filter(|_| may_look),
      offer: kept.offer.filter(|offer| may_look && is_newer(offer)),
      versions: tried.came,
      stands: Stands::AtRest,
      changed: kept.changed.filter(|changed| changed.to == version.to_string()),
      version: version.to_string(),
    };
    let (folder, mut packages) = (data.to_owned(), kept.packages);
    let begins = spawn_blocking(move || {
      let became = record::find(&folder, &version);
      update::sweep(&folder);
      if let Some(Became::Installed {
        changed,
        digest: Some(digest),
      }) = &became
      {
        packages.insert(changed.to.clone(), digest.clone());
        // Also that of the version before: this one can start and still be of no use.
        packages.retain(|other, _| {
          let stays = *other == changed.to || *other == changed.from;
          if !stays && let Ok(old) = other.parse() {
            throws_away(&folder, &old);
          }
          stays
        });
      }
      (became, packages)
    });
    let (became, packages) = begins.await.unwrap_or_default();
    match became {
      Some(Became::Installed { changed, .. }) => now.changed = Some(changed),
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
      packages,
      tried: Mutex::new(tried),
      saves: InTurn::default(),
      asks: InTurn::default(),
      couriers: Arc::default(),
      stops_everything: AtomicBool::new(false),
      task: Mutex::default(),
      ready: Mutex::default(),
      shut: Mutex::default(),
    });
    if may_look {
      updating.may_send_again();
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

  pub fn is_under_way(&self) -> bool {
    self.now.borrow().stands.is_under_way()
  }

  pub fn is_installing(&self) -> bool {
    matches!(self.now.borrow().stands, Stands::Installing { .. })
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
    let begun = self.clock.now().timestamp();
    let (courier, period, looked) = {
      let _turn = self.asks.lock().await;
      let period = locked(&self.couriers).period;
      let courier = self.courier(Program::that_looks).await?;
      let looked = self.hears_from(&courier, period).await;
      (courier, period, looked)
    };
    if self.may_ask_for_versions(begun, period) {
      self.fetches_versions(&courier).await;
    }
    looked
  }

  async fn hears_from(&self, courier: &Courier, period: u64) -> Result<(), Fault> {
    let found = courier.looks().await.map_err(|fault| self.or_is_off(fault))?;
    if self.hears(period, found.as_ref())? {
      self.save().await;
    }
    Ok(())
  }

  /// Once a day, whatever comes of it: a look that fails is tried again every hour.
  fn may_ask_for_versions(&self, begun: Timestamp, period: u64) -> bool {
    // Held until it is noted: whoever switches it off meanwhile forgets it after that.
    let couriers = locked(&self.couriers);
    if !couriers.may_go || couriers.period != period {
      return false;
    }
    let now = self.clock.now().timestamp();
    let mut tried = locked(&self.tried);
    let asked = tried.asked.and_then(|asked| Timestamp::from_millisecond(asked).ok());
    let is_due = asked.is_none_or(|asked| asked > now || now.duration_since(asked) >= DAY);
    if is_due {
      // The next look comes a day after this one, and would be a moment too early for anything later.
      tried.asked = Some(begun.as_millisecond());
    }
    is_due
  }

  async fn fetches_versions(&self, courier: &Courier) {
    self.save_tried().await;
    let list = match courier.versions().await {
      Ok(list) => list,
      Err(fault) => {
        let fault = self.or_is_off(fault);
        tracing::info!(%fault, "the list of the versions that were tried stays as it is");
        return;
      }
    };
    let came = u64::try_from(self.clock.now().timestamp().as_millisecond()).ok();
    {
      let mut tried = locked(&self.tried);
      (tried.came, tried.list) = (came, Some(list));
    }
    self.now.send_modify(|now| now.versions = came);
    self.save_tried().await;
  }

  async fn save_tried(&self) {
    let _turn = self.saves.lock().await;
    let json = serde_json::to_string(&*locked(&self.tried)).unwrap_or_default();
    if let Err(error) = remembered::keep(&self.store, TRIED, json).await {
      tracing::error!(%error, "the next runner will not know which versions were tried");
    }
  }

  pub fn trial(&self, agent: &AgentKind, version: &str) -> Option<Trial> {
    locked(&self.tried).list.as_ref()?.trial(agent, version)
  }

  fn hears(&self, period: u64, found: Option<&Found>) -> Result<bool, Fault> {
    // Held until it is told: whoever switches it off meanwhile takes it back after that.
    let couriers = locked(&self.couriers);
    if !couriers.may_go || couriers.period != period {
      return Err(Fault::IsOff);
    }
    let looked = u64::try_from(self.clock.now().timestamp().as_millisecond()).ok();
    Ok(self.now.send_if_modified(|now| {
      // What it waits with was begun meanwhile, and stays what the person has said yes to.
      if now.stands.is_under_way() {
        return false;
      }
      let newest = found.map(|found| &found.version);
      if matches!(&now.stands, Stands::NotInstalled { version, .. } if newest != Some(version)) {
        now.stands = Stands::AtRest;
      }
      (now.looked, now.offer) = (looked, found.map(Found::offer));
      true
    }))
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

  /// Before the settings say so: whoever follows them looks at once.
  pub fn may_send_again(&self) {
    locked(&self.couriers).may_go = true;
  }

  /// Returns when no request can be sent any more. [`is_switched`](Self::is_switched) has to come after it.
  pub async fn sends_nothing_more(&self) {
    let couriers = self.couriers.clone();
    let ended = spawn_blocking(move || {
      let mut couriers = locked(&couriers);
      couriers.may_go = false;
      couriers.period += 1;
      couriers.out.drain(..).for_each(|courier| courier.ends());
    });
    let _ = ended.await;
  }

  pub fn update(self: &Arc<Self>, around: Around, version: &str, stops_everything: bool) -> Result<(), Refusal> {
    self.updates().map_err(|fault| refused(fault.told()))?;
    let mut task = locked(&self.task);
    let mut newest = None;
    let begins = self.now.send_if_modified(|now| {
      newest = now.wanted().map(str::to_owned);
      let begins = !now.stands.is_under_way() && newest.as_deref() == Some(version);
      if begins {
        now.stands = Stands::Downloading {
          version: version.to_owned(),
        };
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

  /// Returns once the windows are told to close.
  pub async fn update_to(self: &Arc<Self>, around: Around, wanted: Wanted) -> Result<(), Refusal> {
    let Wanted {
      version,
      stops_everything,
      by_itself,
    } = wanted;
    let has_failed = match &self.now.borrow().stands {
      Stands::NotInstalled { version: failed, why } if by_itself && *failed == version => Some(why.clone()),
      _ => None,
    };
    if let Some(why) = has_failed {
      return Err(refused(why));
    }
    self.look().await?;
    let is_offered = self.now.borrow().wanted() == Some(&*version);
    if !is_offered {
      return Err(refused(told!("update.not_offered", version)));
    }
    self.update(around, &version, stops_everything)?;
    let mut now = self.now.subscribe();
    let is_over = |now: &Update| !matches!(now.stands, Stands::Downloading { .. } | Stands::WhenDone { .. });
    let became = now.wait_for(is_over).await.map(|now| now.stands.clone());
    match became {
      Ok(Stands::Installing { .. }) => Ok(()),
      Ok(Stands::NotInstalled { why, .. }) => Err(refused(why)),
      _ => Err(refused(told!("update.taken_back"))),
    }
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
    // One that was withdrawn is offered no more, and can have come back.
    self.now.send_if_modified(|now| {
      let is_back = now.offer.is_none() && now.stands.is_under_way();
      if is_back {
        now.offer = Some(found.offer());
      }
      is_back
    });
    let package = {
      let _turn = self.asks.lock().await;
      courier.fetches(&found).await.map_err(|fault| self.or_is_off(fault))?
    };
    let updates = self.updates()?;
    updates.installer.prepares().map_err(Why::Failed)?;
    let before = updates.source.version().clone();
    if let Some(digest) = self.packages.get(&before.to_string()).cloned() {
      let data = self.data.clone();
      // Without a whole one the update goes on as any other.
      let _ = spawn_blocking(move || is_kept(&data, &before, &digest)).await;
    }
    let (found, shut) = loop {
      self.waits(around, version).await?;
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
    let version = version.to_owned();
    if !self.stands(Stands::Installing { version }) {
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
      false => Err(Why::IsAnother(Box::new(found))),
    }
  }

  /// Fails once nobody is there who would see the window go and come.
  async fn waits(&self, around: &Around, version: &str) -> Result<(), Why> {
    loop {
      if !around.windows.is_anybody_there() {
        return Err(Why::NotWanted);
      }
      if around.rooms.shuts_if_idle().is_some() {
        return Ok(());
      }
      let version = version.to_owned();
      if self.stops_everything.load(Ordering::Relaxed) {
        around.rooms.stop_all().await;
      } else if !self.stands(Stands::WhenDone { version }) {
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
      let can_be = matches!(now.stands, Stands::Downloading { .. } | Stands::WhenDone { .. });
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
      return self.may_send_again();
    }
    self.sends_nothing_more().await;
    self.is_off();
    self.save().await;
    self.save_tried().await;
  }

  /// Nothing is left of what was found, so that it is looked for anew once it is switched on again.
  fn is_off(&self) {
    locked(&self.task).take();
    locked(&self.ready).take();
    locked(&self.tried).asked = None;
    self.now.send_modify(|now| {
      (now.looked, now.offer, now.stands) = (None, None, Stands::AtRest);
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
        packages: self.packages.clone(),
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

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
  mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
  use std::io;

  use simpleharness_link::settings::Change;

  use super::*;
  use crate::clock::SystemClock;
  use crate::keys::Keys;
  use crate::secret::Secret;
  use crate::update::Installer;
  use crate::update::record::Record;

  struct NoKeys;

  impl Keys for NoKeys {
    fn read(&self, _: &str) -> io::Result<Option<Secret>> {
      Ok(None)
    }

    fn write(&self, _: &str, _: &Secret) -> io::Result<()> {
      Ok(())
    }

    fn remove(&self, _: &str) -> io::Result<()> {
      Ok(())
    }
  }

  struct Nobody;

  impl Installer for Nobody {
    fn program(&self) -> io::Result<PathBuf> {
      Err(io::ErrorKind::NotFound.into())
    }

    fn program_beside(&self, _: &Path) -> io::Result<PathBuf> {
      self.program()
    }

    fn prepares(&self) -> Result<(), Told> {
      Ok(())
    }

    fn lets_go(&self) -> Result<(), Told> {
      Ok(())
    }

    fn window(&self) -> PathBuf {
      PathBuf::new()
    }

    fn opens_window(&self) -> io::Result<()> {
      Ok(())
    }
  }

  fn found() -> Found {
    let record = Record {
      from: "1.0.0".into(),
      to: "1.0.2".into(),
      releases: Vec::new(),
      is_cut: false,
      ended: None,
      why: None,
      package: None,
    };
    Found {
      release: "a".into(),
      version: "1.0.2".into(),
      notes: String::new(),
      record,
    }
  }

  #[tokio::test]
  async fn update_answer_from_before_it_was_switched_off_is_not_heard() {
    let folder = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open(&folder.path().join("a.db")).unwrap());
    let settings = SettingsStore::open(store.clone(), Arc::new(NoKeys), folder.path()).await;
    let settings = Arc::new(settings.unwrap());
    let updates = Updates {
      source: Source::of_a_test("http://127.0.0.1:1", "", "1.0.0"),
      installer: Arc::new(Nobody),
    };
    let clock = Arc::new(SystemClock::default());
    let updating = Updating::open(Some(updates), folder.path(), store, settings.clone(), clock).await;
    let updating = updating.unwrap();
    let offered = || updating.now.borrow().offer.clone().map(|offer| offer.version);
    let switches = async |looks| {
      match looks {
        true => updating.may_send_again(),
        false => updating.sends_nothing_more().await,
      }
      settings.change(Change::LooksForUpdates(looks)).await.unwrap();
      updating.is_switched().await;
    };

    let before = locked(&updating.couriers).period;
    assert!(updating.hears(before, Some(&found())).unwrap());
    assert_eq!(offered().as_deref(), Some("1.0.2"));
    switches(false).await;
    assert!(matches!(updating.hears(before, Some(&found())), Err(Fault::IsOff)));
    assert_eq!((offered(), updating.looked()), (None, None));
    switches(true).await;
    assert!(matches!(updating.hears(before, Some(&found())), Err(Fault::IsOff)));
    assert_eq!((offered(), updating.looked()), (None, None));
    let after = locked(&updating.couriers).period;
    assert!(updating.hears(after, Some(&found())).unwrap());
    assert_eq!(offered().as_deref(), Some("1.0.2"));
  }
}
