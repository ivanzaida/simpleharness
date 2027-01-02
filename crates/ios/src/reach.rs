use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

use futures_util::future::BoxFuture;
use simpleharness_devices::{Gives, Inwards, Keeper, Means, Remote, Safe, Within};
use simpleharness_link::devices::{Ask, FILE, Reply, Stands};
use simpleharness_link::runner::Runner;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::runtime::Handle;
use tokio_util::task::AbortOnDropHandle;

/// `false` once nobody listens any more.
pub type Listens = Box<dyn Fn(&Stands) -> bool + Send>;

/// The way to the relay and to the computers behind it.
pub trait Reaches: Send + Sync + 'static {
  /// Is called at once, and again with each change.
  fn follow(&self, listens: Listens);
  fn ask(&self, ask: Ask) -> BoxFuture<'static, Result<Reply, Told>>;
  fn to(&self, computer: &str, name: &str) -> Arc<dyn Runner>;
}

pub struct OverRelay {
  remote: Arc<Remote>,
  inwards: Inwards,
  _keeps: AbortOnDropHandle<()>,
}

impl OverRelay {
  pub fn begins(runtime: &Handle, folder: PathBuf, safe: Arc<dyn Safe>) -> io::Result<Self> {
    fs::create_dir_all(&folder)?;
    let begins = || {
      let (inwards, within) = Within::new();
      let means = Means {
        folder: folder.clone(),
        safe: safe.clone(),
        gives: Gives::Nothing,
        doors: Box::new(within),
        is_there: Box::new(|_| {}),
        // Each computer lets the person name it there.
        name: String::new(),
        version: env!("CARGO_PKG_VERSION").into(),
      };
      Keeper::new(means).map(|(keeper, remote)| (keeper, remote, inwards))
    };
    let (keeper, remote, inwards) = begins().or_else(|error| {
      // Any other error can be gone the next time, and then nothing is lost.
      if !matches!(error.kind(), io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof) {
        return Err(error);
      }
      tracing::error!(%error, "what was kept of the relay can't be read");
      sets_aside(&folder.join(FILE))?;
      begins()
    })?;
    Ok(Self {
      remote,
      inwards,
      _keeps: AbortOnDropHandle::new(runtime.spawn(keeper.keep())),
    })
  }
}

/// Without this the app could never be opened again.
fn sets_aside(file: &Path) -> io::Result<()> {
  fs::rename(file, file.with_extension("unreadable"))
}

impl Reaches for OverRelay {
  fn follow(&self, listens: Listens) {
    self.remote.follow(listens);
  }

  fn ask(&self, ask: Ask) -> BoxFuture<'static, Result<Reply, Told>> {
    let remote = self.remote.clone();
    Box::pin(async move { remote.ask(ask).await })
  }

  fn to(&self, computer: &str, name: &str) -> Arc<dyn Runner> {
    Arc::new(self.inwards.to(computer, name))
  }
}

/// When the iPhone has no room for what a connection needs. Holds why.
pub struct Nobody(pub String);

impl Reaches for Nobody {
  fn follow(&self, listens: Listens) {
    listens(&Stands::default());
  }

  fn ask(&self, _: Ask) -> BoxFuture<'static, Result<Reply, Told>> {
    let why = told!("device.not_kept", why = self.0.clone());
    Box::pin(async { Err(why) })
  }

  fn to(&self, _: &str, _: &str) -> Arc<dyn Runner> {
    unreachable!("without a relay there is no computer")
  }
}
