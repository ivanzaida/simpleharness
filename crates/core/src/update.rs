//! What comes from outside is only text and an offer that the SDK has checked. Nothing but its [`VerifiedArtifact`] reaches the
//! installer.

pub mod record;
#[cfg_attr(target_os = "macos", path = "update/mac.rs")]
#[cfg_attr(windows, path = "update/windows.rs")]
mod system;

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

use jiff::Timestamp;
use semver::Version;
pub use shipmap_sdk::VerifiedArtifact;
use shipmap_sdk::{SdkError, ShipmapClient, ShipmapConfig, Target, TrustedKey, UpdateCheck, UpdateOffer};
use shipmap_updater::UpdateError;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::update::Release;

use record::Record;
#[cfg(windows)]
pub use system::{AFTER_UPDATE, after_update};

const ADDRESS: &str = "https://shipmap.lurq.dev";
const APPLICATION: &str = "c47651c8-fd2a-4acd-9c5a-0ae96600a4de";
const CHANNEL: &str = "stable";
const KEY: &str = "UptrDNrUk3_-E5WoDByGgpblQOMViYmPc6mTVVCMq6E";

const FOLDER: &str = "updates";
const PACKAGES: &str = "packages";
const LONGEST_NOTES: usize = 20_000;

/// Neither a setting nor an environment variable has a say in it.
#[derive(Clone)]
pub struct Source {
  address: String,
  key: String,
  version: Version,
  is_on_this_computer: bool,
}

impl Source {
  pub fn ours() -> Self {
    Self {
      address: ADDRESS.into(),
      key: KEY.into(),
      version: Version::parse(env!("CARGO_PKG_VERSION")).expect("cargo takes no other version"),
      is_on_this_computer: false,
    }
  }

  #[cfg(feature = "testing")]
  pub fn of_a_test(address: &str, key: &str, version: &str) -> Self {
    Self {
      address: address.into(),
      key: key.into(),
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
      platform: "windows".into(),
      arch: "x86_64".into(),
      package_type: "msi".into(),
    };
    let version = self.version.clone();
    let mut config = ShipmapConfig::new(&*self.address, APPLICATION, version, target, vec![key], folder);
    config.channel = Some(CHANNEL.into());
    config.report_update_attempts = false;
    config.allow_insecure_loopback = self.is_on_this_computer;
    let (client, _) = ShipmapClient::initialize(config)?;
    Ok(client)
  }

  /// This and the next one block, and neither may be called by a task of the runtime.
  pub fn look(&self, data: &Path) -> Result<Option<Found>, Fault> {
    let checked = self.client(&data.join(FOLDER))?.check_for_update();
    match checked {
      Ok(UpdateCheck::Available(offer)) => Ok(Some(Found::of(offer))),
      Err(SdkError::Update(UpdateError::NotNewer)) => Ok(None),
      Ok(UpdateCheck::MetadataStale { .. }) => Err(Fault::Nonsense("what it says is too old".into())),
      Ok(_) => Ok(None),
      Err(error) => Err(error.into()),
    }
  }

  /// It asks once more whether the version may be installed.
  pub fn fetch(&self, data: &Path, found: &Found, number: u64) -> Result<VerifiedArtifact, Fault> {
    let folder = data.join(FOLDER);
    let packages = folder.join(PACKAGES).join(number.to_string());
    fs::create_dir_all(&packages)?;
    Ok(self.client(&folder)?.download(&found.offer, &packages)?)
  }
}

pub struct Found {
  offer: UpdateOffer,
}

impl Found {
  fn of(offer: UpdateOffer) -> Self {
    Self { offer }
  }

  pub fn version(&self) -> String {
    self.offer.version().to_string()
  }

  pub fn is_same(&self, other: &Self) -> bool {
    self.offer.release_id() == other.offer.release_id()
  }

  pub fn notes(&self) -> String {
    cut(self.offer.notes().unwrap_or_default())
  }

  pub fn record(&self, from: &Version) -> Record {
    let mut releases: Vec<Release> = self
      .offer
      .history()
      .iter()
      // The server knows which version it was asked for, but nobody has signed that it has listened.
      .filter(|entry| Version::parse(&entry.version).is_ok_and(|version| version > *from))
      .map(|entry| Release {
        version: entry.version.clone(),
        published: millis(Some(&entry.published_at)),
        notes: cut(&entry.notes),
      })
      .collect();
    if releases.is_empty() {
      releases.push(Release {
        version: self.version(),
        published: millis(self.offer.published_at()),
        notes: self.notes(),
      });
    }
    Record {
      from: from.to_string(),
      to: self.version(),
      releases,
      is_cut: self.offer.history_truncated(),
      ended: None,
      why: None,
    }
  }
}

fn cut(notes: &str) -> String {
  notes.chars().take(LONGEST_NOTES).collect()
}

fn millis(time: Option<&str>) -> Option<u64> {
  let time: Timestamp = time?.parse().ok()?;
  u64::try_from(time.as_millisecond()).ok()
}

#[derive(Debug, thiserror::Error)]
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
  pub fn told(&self, version: Option<&str>) -> Told {
    match (self, version) {
      (Self::NotReached(_), _) => told!("update.not_reached"),
      (Self::NotOurs(_), _) => told!("update.not_ours"),
      (Self::Damaged(_), _) => told!("update.damaged"),
      (Self::Withdrawn, Some(version)) => told!("update.withdrawn", version),
      (Self::Nonsense(_) | Self::Withdrawn, _) => told!("update.nonsense"),
      (Self::NotKept(why), _) => told!("update.not_kept", why = &**why),
      (Self::NotInstalled, _) => told!("update.not_installed"),
      (Self::IsOff, _) => told!("update.is_off"),
      (Self::Ours, _) => told!("update.fault"),
    }
  }
}

/// Tests put something else there, so that nothing is installed.
pub trait Installer: Send + Sync + 'static {
  /// Called when all that the runner has started is gone. It returns as soon as the runner may end. From then on somebody else sees
  /// to it that a window opens, whatever comes of it.
  fn installs(&self, package: &VerifiedArtifact, folder: &Path) -> Result<(), Told>;

  fn opens_window(&self) -> io::Result<()>;
}

#[derive(Clone)]
pub struct Updates {
  pub source: Source,
  pub installer: Arc<dyn Installer>,
}

impl Updates {
  /// `None` for a copy that the installer has not put there: it would install another one beside it.
  pub fn of_this_computer() -> Option<Self> {
    let installer = system::installer()?;
    let source = Source::ours();
    Some(Self { source, installer })
  }
}

pub struct Ready {
  pub updates: Updates,
  pub package: VerifiedArtifact,
  pub record: Record,
}

impl Ready {
  /// Blocks. The pipe of the runner is still held, so no other one can begin.
  pub fn installs(self, data: &Path) {
    let Self {
      updates: Updates { source, installer },
      package,
      mut record,
    } = self;
    let folder = data.join(FOLDER);
    let begun = record
      .keep(&folder)
      .map_err(|error| told!("update.not_kept", why = &error));
    let begun = begun.and_then(|()| {
      let begun = source
        .client(&folder)
        .and_then(|client| Ok(client.begin_install(&package)?));
      if let Err(error) = begun {
        tracing::warn!(%error, "the SDK does not know that an update begins");
      }
      installer.installs(&package, &folder)
    });
    let Err(why) = begun else { return };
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
  let folder = data.join(FOLDER);
  let _ = fs::remove_dir_all(folder.join(PACKAGES));
  system::sweep(&folder);
}
