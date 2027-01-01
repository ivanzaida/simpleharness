mod courier;
pub mod previous;
pub mod record;
#[cfg_attr(target_os = "macos", path = "update/mac.rs")]
#[cfg_attr(windows, path = "update/windows.rs")]
mod system;

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use std::{env, fs};

use jiff::Timestamp;
use reqwest::{Client, redirect};
use semver::Version;
use serde::{Deserialize, Serialize};
use shipmap_sdk::{
  SdkError, ShipmapClient, ShipmapConfig, Target, TrustedKey, UpdateCheck, UpdateOffer, VerifiedArtifact,
};
use shipmap_updater::UpdateError;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::update::{Offer, Release};
use url::Url;

pub use courier::{Courier, ERRANDS, Program, Stop, aside, runs_errands};
use previous::Package;
use record::Record;
#[cfg(windows)]
pub(crate) use system::{opens as opens_window, processes};

use crate::agent::versions::Versions;
use crate::here::past_proxy;

const ADDRESS: &str = "https://shipmap.lurq.dev";
const APPLICATION: &str = "c47651c8-fd2a-4acd-9c5a-0ae96600a4de";
const CHANNEL: &str = "stable";
const KEY: &str = "UptrDNrUk3_-E5WoDByGgpblQOMViYmPc6mTVVCMq6E";

pub const FOLDER: &str = "updates";
const PACKAGES: &str = "packages";
const LONGEST_NOTES: usize = 20_000;

const VERSIONS: &str = "https://raw.githubusercontent.com/ivanzaida/simpleharness/versions/versions.json";
const VERSIONS_WAIT: Duration = Duration::from_secs(10);
const LONGEST_VERSIONS: usize = 1024 * 1024;

#[derive(Clone)]
pub struct Source {
  address: String,
  key: String,
  versions: String,
  version: Version,
  is_on_this_computer: bool,
}

impl Source {
  pub fn ours() -> Self {
    Self {
      address: ADDRESS.into(),
      key: KEY.into(),
      versions: VERSIONS.into(),
      version: Version::parse(env!("CARGO_PKG_VERSION")).expect("cargo takes no other version"),
      is_on_this_computer: false,
    }
  }

  #[cfg(feature = "testing")]
  pub fn of_a_test(address: &str, key: &str, version: &str) -> Self {
    Self {
      address: address.into(),
      key: key.into(),
      versions: format!("{address}/versions.json"),
      version: Version::parse(version).expect("a test gives a version"),
      is_on_this_computer: true,
    }
  }

  pub fn version(&self) -> &Version {
    &self.version
  }

  fn client(&self, folder: &Path) -> Result<ShipmapClient, Fault> {
    fs::create_dir_all(folder)?;
    let key = TrustedKey::from_base64url(&self.key).map_err(SdkError::from)?;
    let target = Target {
      platform: system::PLATFORM.into(),
      arch: env::consts::ARCH.into(),
      package_type: system::PACKAGE.into(),
    };
    let version = self.version.clone();
    let mut config = ShipmapConfig::new(&*self.address, APPLICATION, version, target, vec![key], folder);
    config.channel = Some(CHANNEL.into());
    config.report_update_attempts = false;
    config.allow_insecure_loopback = self.is_on_this_computer;
    let (client, _) = ShipmapClient::initialize(config)?;
    Ok(client)
  }

  /// This and the next two block, and only [`runs_errands`] calls them: nothing else can end them before a server has answered.
  fn look(&self, data: &Path) -> Result<Option<UpdateOffer>, Fault> {
    let checked = self.client(&data.join(FOLDER))?.check_for_update();
    match checked {
      Ok(UpdateCheck::Available(offer)) => Ok(Some(offer)),
      Err(SdkError::Update(UpdateError::NotNewer)) => Ok(None),
      Ok(UpdateCheck::MetadataStale { .. }) => Err(Fault::Nonsense("what it says is too old".into())),
      Ok(_) => Ok(None),
      Err(error) => Err(error.into()),
    }
  }

  fn fetch(&self, data: &Path, offer: &UpdateOffer, into: &Path) -> Result<VerifiedArtifact, Fault> {
    Ok(self.client(&data.join(FOLDER))?.download(offer, into)?)
  }

  fn versions(&self) -> Result<Versions, Fault> {
    let nonsense = |error: url::ParseError| Fault::Nonsense(error.to_string());
    let address = Url::parse(&self.versions).map_err(nonsense)?;
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let body = runtime.block_on(async {
      let client = Client::builder()
        .timeout(VERSIONS_WAIT)
        .redirect(redirect::Policy::none());
      let client = past_proxy(client, &address).build()?;
      let mut answer = client.get(address).send().await?.error_for_status()?;
      let mut body = Vec::new();
      while let Some(bytes) = answer.chunk().await? {
        body.extend_from_slice(&bytes);
        if body.len() > LONGEST_VERSIONS {
          return Ok(None);
        }
      }
      Ok::<_, reqwest::Error>(Some(body))
    });
    let body = body.map_err(|error| Fault::NotReached(error.to_string()))?;
    let versions = body.and_then(|body| Versions::read(&body));
    versions.ok_or_else(|| Fault::Nonsense("it is no list of versions that this one can read".into()))
  }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Found {
  pub release: String,
  pub version: String,
  pub notes: String,
  pub record: Record,
}

impl Found {
  fn of(offer: &UpdateOffer, from: &Version) -> Self {
    let notes = cut(offer.notes().unwrap_or_default());
    let newest = Release {
      version: offer.version().to_string(),
      published: millis(offer.published_at()),
      notes: notes.clone(),
    };
    let history = offer.history().iter().map(|entry| Release {
      version: entry.version.clone(),
      published: millis(Some(&entry.published_at)),
      notes: cut(&entry.notes),
    });
    Self {
      release: offer.release_id().to_owned(),
      version: offer.version().to_string(),
      notes,
      record: Record {
        from: from.to_string(),
        to: offer.version().to_string(),
        releases: between(from, offer.version(), newest, history),
        is_cut: offer.history_truncated(),
        ended: None,
        why: None,
        package: None,
      },
    }
  }

  pub fn offer(&self) -> Offer {
    Offer {
      version: self.version.clone(),
      notes: self.notes.clone(),
    }
  }
}

/// Nobody has signed the history, so it can hold any versions in any order.
fn between(from: &Version, to: &Version, newest: Release, history: impl Iterator<Item = Release>) -> Vec<Release> {
  let known = history.filter_map(|release| Some((Version::parse(&release.version).ok()?, release)));
  let mut between: Vec<_> = known.filter(|(version, _)| version > from && version < to).collect();
  between.sort_by(|(one, _), (other, _)| other.cmp(one));
  between.dedup_by(|(one, _), (other, _)| one == other);
  let older = between.into_iter().map(|(_, release)| release);
  std::iter::once(newest).chain(older).collect()
}

fn cut(notes: &str) -> String {
  notes.chars().take(LONGEST_NOTES).collect()
}

fn millis(time: Option<&str>) -> Option<u64> {
  let time: Timestamp = time?.parse().ok()?;
  u64::try_from(time.as_millisecond()).ok()
}

#[derive(Debug, Serialize, Deserialize, thiserror::Error)]
pub enum Fault {
  #[error("the place where updates come from is not reached: {0}")]
  NotReached(String),
  #[error("the place where updates come from gives a strange answer: {0}")]
  Nonsense(String),
  #[error("the update is not ours: {0}")]
  NotOurs(String),
  #[error("the update is damaged: {0}")]
  Damaged(String),
  #[error("the update was withdrawn")]
  Withdrawn,
  #[error("the update cannot be kept: {0}")]
  NotKept(String),
  #[error("the installer has not put this copy here")]
  NotInstalled,
  #[error("nobody wants to look for updates")]
  IsOff,
  #[error("a fault")]
  Ours,
}

impl From<io::Error> for Fault {
  fn from(error: io::Error) -> Self {
    Self::NotKept(error.to_string())
  }
}

impl From<SdkError> for Fault {
  fn from(error: SdkError) -> Self {
    let why = error.to_string();
    match error {
      SdkError::Network(_) | SdkError::RegistrationDeferred { .. } => Self::NotReached(why),
      // Whatever stands before the server, or it itself while it is being changed.
      SdkError::Http {
        status: 429 | 500.., ..
      } => Self::NotReached(why),
      SdkError::Http { .. } | SdkError::Protocol(_) | SdkError::ResponseTooLarge { .. } => Self::Nonsense(why),
      SdkError::NotAuthorized(_) => Self::Withdrawn,
      SdkError::State(_) | SdkError::InvalidConfig(_) | SdkError::InsecureEndpoint => Self::NotKept(why),
      SdkError::Update(error) => match error {
        UpdateError::Http(_) | UpdateError::HttpStatus(_) => Self::NotReached(why),
        UpdateError::DigestMismatch | UpdateError::SizeMismatch | UpdateError::TooLarge => Self::Damaged(why),
        UpdateError::Io(_) | UpdateError::UnsafeDirectory => Self::NotKept(why),
        _ => Self::NotOurs(why),
      },
    }
  }
}

impl Fault {
  pub fn told(&self) -> Told {
    match self {
      Self::NotReached(_) => told!("update.not_reached"),
      Self::NotOurs(_) => told!("update.not_ours"),
      Self::Damaged(_) => told!("update.damaged"),
      Self::Nonsense(_) | Self::Withdrawn => told!("update.nonsense"),
      Self::NotKept(why) => told!("update.not_kept", why = &**why),
      Self::NotInstalled if cfg!(target_os = "macos") => told!("update.not_installed_on_a_mac"),
      Self::NotInstalled => told!("update.not_installed"),
      Self::IsOff => told!("update.is_off"),
      Self::Ours => told!("update.fault"),
    }
  }
}

pub trait Installer: Send + Sync + 'static {
  fn program(&self) -> io::Result<PathBuf>;

  /// The same, where the installer does not replace it while it runs.
  fn program_beside(&self, folder: &Path) -> io::Result<PathBuf>;

  /// Called while everything still runs. Nothing is installed if it fails.
  fn prepares(&self) -> Result<(), Told>;

  /// Called when all that the runner has started is gone, but for the courier. From then on that one may outlive the runner.
  fn lets_go(&self) -> Result<(), Told>;

  fn window(&self) -> PathBuf;

  fn opens_window(&self) -> io::Result<()>;
}

#[derive(Clone)]
pub struct Updates {
  pub source: Source,
  pub installer: Arc<dyn Installer>,
}

impl Updates {
  /// `None` for a copy that the installer has not put there: it would install another one beside it. On a Mac also for one that
  /// is not signed by us, and where nothing can be changed.
  pub fn of_this_computer() -> Option<Self> {
    let installer = system::installer()?;
    let source = Source::ours();
    Some(Self { source, installer })
  }
}

pub struct Ready {
  pub updates: Updates,
  pub courier: Courier,
  pub found: Found,
  pub package: Package,
}

impl Ready {
  /// Blocks. The pipe of the runner is still held, so no other one can begin, and the courier installs only once this program has
  /// ended.
  pub fn installs(self, data: &Path) {
    let Self {
      updates: Updates { installer, .. },
      courier,
      found: Found {
        release, mut record, ..
      },
      package,
    } = self;
    let folder = data.join(FOLDER);
    record.package = Some(package);
    let kept = record.keep(&folder);
    let handed_over = kept
      .map_err(|error| told!("update.not_kept", why = &error))
      .and_then(|()| installer.lets_go())
      .and_then(|()| courier.installs(release, installer.window()));
    let Err(why) = handed_over else { return };
    tracing::error!(error = %why, "an update is not installed");
    record.why = Some(why);
    if let Err(error) = record.keep(&folder) {
      tracing::error!(%error, "nobody will hear why an update is not installed");
    }
    if let Err(error) = installer.opens_window() {
      tracing::error!(%error, "the window does not open again");
    }
  }
}

/// An installer that still runs keeps what it needs.
pub fn sweep(data: &Path) {
  let _ = fs::remove_dir_all(data.join(FOLDER).join(PACKAGES));
}

#[cfg(test)]
mod tests {
  use super::*;

  fn release(version: &str, notes: &str) -> Release {
    Release {
      version: version.into(),
      published: None,
      notes: notes.into(),
    }
  }

  #[test]
  fn update_tells_of_each_version_once_whatever_the_history_holds() {
    let tells = |history: &[&str]| {
      let history = history.iter().map(|version| release(version, "from the history"));
      let (from, to) = (Version::new(1, 0, 0), Version::new(1, 0, 10));
      let told = between(&from, &to, release("1.0.10", "from the offer"), history);
      assert_eq!(told[0].notes, "from the offer");
      let versions: Vec<_> = told.into_iter().map(|release| release.version).collect();
      versions.join(" ")
    };
    assert_eq!(tells(&[]), "1.0.10");
    assert_eq!(tells(&["1.0.2"]), "1.0.10 1.0.2");
    assert_eq!(tells(&["1.0.2", "1.0.9", "1.0.10", "1.0.2"]), "1.0.10 1.0.9 1.0.2");
    assert_eq!(
      tells(&["1.0.0", "0.9.0", "1.0.11", "2.0.0", "nonsense", "1.0.1"]),
      "1.0.10 1.0.1"
    );
  }
}
