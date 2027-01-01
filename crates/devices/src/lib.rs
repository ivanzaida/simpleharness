//! Keeps a device connected to a relay of the person's own, where it finds their others. A computer gives them its runner, and a
//! phone what a computer has for phones.

mod hello;
mod joins;
mod keeper;
mod kept;
mod line;
mod streams;
mod talking;
mod within;

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use simpleharness_link::devices::{Ask, Devices, Reply, Stands, Updating};
use simpleharness_link::messages::Messages;
use simpleharness_link::phone::Phone;
use simpleharness_link::runner::{Runner, Talk, Way};
use simpleharness_link::serve::{Service, Window, refuse_one};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_sealed::wire::Id;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot, watch};
use zeroize::Zeroizing;

pub use keeper::{Keeper, Means};
pub use kept::{hex, id_of};
pub use within::{Inwards, Within};

/// Where the secret keys of this device lie. Each of these blocks for a moment.
pub trait Safe: Send + Sync + 'static {
  fn read(&self, name: &str) -> io::Result<Option<Zeroizing<String>>>;
  fn write(&self, name: &str, secret: &str) -> io::Result<()>;
  /// It is no error if there is none.
  fn remove(&self, name: &str) -> io::Result<()>;
}

/// Through which the windows here come in that want to work with another device.
pub trait Doors: Send + 'static {
  fn are_for(&mut self, computers: &[Id]);
  /// Can be dropped and called again.
  fn next(&mut self) -> BoxFuture<'_, (Id, Way)>;
}

/// What another computer wants of this one. Two versions say it to each other, so it only ever grows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wanted {
  pub version: String,
  #[serde(default)]
  pub stops_everything: bool,
  #[serde(default)]
  pub by_itself: bool,
}

/// This computer updates itself, from where its updates always come from.
pub trait Updates: Send + Sync + 'static {
  fn to(&self, wanted: Wanted);
  fn stands(&self) -> watch::Receiver<Updating>;
}

/// The runner for the phone of this name.
pub type OfPhones = Arc<dyn Fn(&str) -> Arc<dyn Runner> + Send + Sync>;

pub enum Gives {
  Computer {
    runner: Arc<dyn Runner>,
    /// Never the runner itself: a phone can do only what stands in [`Phone`].
    phones: OfPhones,
    updates: Arc<dyn Updates>,
  },
  /// A phone has nothing for the others.
  Nothing,
}

pub struct Remote {
  asks: mpsc::Sender<Asked>,
  shown: Arc<Shown>,
}

struct Asked {
  ask: Ask,
  answer: oneshot::Sender<Result<Reply, Told>>,
}

#[derive(Default)]
struct Shown(Mutex<Showing>);

/// `false` once nobody listens any more.
type Listens = Box<dyn Fn(&Stands) -> bool + Send>;

#[derive(Default)]
struct Showing {
  stands: Stands,
  /// A window here works with another computer, or another one with the runner here.
  carries: bool,
  listen: Vec<Listens>,
}

impl Shown {
  fn lock(&self) -> MutexGuard<'_, Showing> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn follow(&self, listens: Listens) {
    let mut showing = self.lock();
    if listens(&showing.stands) {
      showing.listen.push(listens);
    }
  }

  fn show(&self, stands: Stands) {
    let mut showing = self.lock();
    if showing.stands != stands {
      showing.listen.retain(|listens| listens(&stands));
      showing.stands = stands;
    }
  }

  fn carries(&self, carries: bool) {
    self.lock().carries = carries;
  }
}

impl Remote {
  /// How it stands comes at once, and again whenever it has changed, until `listens` says `false`.
  pub fn follow(&self, listens: impl Fn(&Stands) -> bool + Send + 'static) {
    self.shown.follow(Box::new(listens));
  }

  pub async fn ask(&self, ask: Ask) -> Result<Reply, Told> {
    let (answer, answered) = oneshot::channel();
    let _ = self.asks.send(Asked { ask, answer }).await;
    answered.await.unwrap_or_else(|_| Err(told!("device.over")))
  }
}

impl Service for Remote {
  type Talk = Devices;

  fn answer<'a>(&'a self, window: &'a Window<Devices>, ask: Ask) -> BoxFuture<'a, Result<Reply, Told>> {
    Box::pin(async move {
      if ask == Ask::Follow {
        let window = window.clone();
        self.follow(move |stands| window.tell(stands).is_ok());
        return Ok(Reply::Done);
      }
      self.ask(ask).await
    })
  }

  fn works(&self) -> bool {
    self.shown.lock().carries
  }

  fn stays_for(&self) -> Option<String> {
    let showing = self.shown.lock();
    let is_given = showing.stands.relay.is_some() && showing.stands.lets_use;
    is_given.then(|| "the other computers".into())
  }
}

pub fn way(stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static) -> Way {
  let (incoming, outgoing) = tokio::io::split(stream);
  Way {
    incoming: Box::new(incoming),
    outgoing: Box::new(outgoing),
  }
}

/// The window shows why, and comes again once the person presses "Try again".
fn refuse<T: Talk>(window: Way, why: Told) {
  tokio::spawn(async move { refuse_one::<T>(window, &why).await });
}

/// In the place of a runner: whoever comes hears why there is none.
fn refusing<T: Talk>(why: Told) -> Way {
  let (ours, theirs) = tokio::io::duplex(4096);
  refuse::<T>(way(ours), why);
  way(theirs)
}

fn refuse_here(is_phone: bool, window: Way, why: Told) {
  match is_phone {
    true => refuse::<Phone>(window, why),
    false => refuse::<Messages>(window, why),
  }
}
