//! Keeps this computer connected to a relay of the person's own. It gives the runner here to their other computers, and lets a
//! window here work with the runner of another one.

mod at_sign_in;
mod doors;
mod hello;
mod joins;
mod keeper;
mod kept;
mod line;
pub mod program;
mod streams;
mod talking;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::future::BoxFuture;
use simpleharness_link::devices::{Ask, Devices, Reply, Stands};
use simpleharness_link::messages::Messages;
use simpleharness_link::runner::Way;
use simpleharness_link::serve::{Service, Window, refuse_one};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, oneshot};

pub use at_sign_in::AtSignIn;
pub use keeper::{Keeper, Means};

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

#[derive(Default)]
struct Showing {
  stands: Stands,
  /// A window here works with another computer, or another one with the runner here.
  carries: bool,
  windows: Vec<Window<Devices>>,
}

impl Shown {
  fn lock(&self) -> MutexGuard<'_, Showing> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn follow(&self, window: &Window<Devices>) {
    let mut showing = self.lock();
    if window.tell(&showing.stands).is_ok() {
      showing.windows.push(window.clone());
    }
  }

  fn show(&self, stands: Stands) {
    let mut showing = self.lock();
    if showing.stands != stands {
      showing.windows.retain(|window| window.tell(&stands).is_ok());
      showing.stands = stands;
    }
  }

  fn carries(&self, carries: bool) {
    self.lock().carries = carries;
  }
}

impl Service for Remote {
  type Talk = Devices;

  fn answer<'a>(&'a self, window: &'a Window<Devices>, ask: Ask) -> BoxFuture<'a, Result<Reply, Told>> {
    Box::pin(async move {
      if ask == Ask::Follow {
        self.shown.follow(window);
        return Ok(Reply::Done);
      }
      let (answer, answered) = oneshot::channel();
      let _ = self.asks.send(Asked { ask, answer }).await;
      answered.await.unwrap_or_else(|_| Err(told!("device.over")))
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

pub(crate) fn way(stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static) -> Way {
  let (incoming, outgoing) = tokio::io::split(stream);
  Way {
    incoming: Box::new(incoming),
    outgoing: Box::new(outgoing),
  }
}

/// The window shows why, and comes again once the person presses "Try again".
fn refuse(window: Way, why: Told) {
  tokio::spawn(async move { refuse_one::<Messages>(window, &why).await });
}

/// In the place of a runner: whoever comes hears why there is none.
fn refusing(why: Told) -> Way {
  let (ours, theirs) = tokio::io::duplex(4096);
  refuse(way(ours), why);
  way(theirs)
}
