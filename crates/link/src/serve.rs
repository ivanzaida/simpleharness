//! The runner's end of the connection, the same however the windows reach it.

use std::marker::PhantomData;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde::Serialize;
use serde::de::IgnoredAny;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::queue::{Inlet, queue};
use crate::runner::{Talk, Way};
use crate::wire::{self, Asked, Fate, Hello, Said, WireError, Wish};

/// How long a window may take to say its version, and one of another version to go.
const PATIENCE: Duration = Duration::from_secs(10);

type Ask<S> = <<S as Service>::Talk as Talk>::Ask;
type Reply<S> = <<S as Service>::Talk as Talk>::Reply;

/// What the runner does for its windows.
pub trait Service: Send + Sync + 'static {
  type Talk: Talk;

  /// Answers one ask. All asks are answered at the same time, also those of one window, so nothing says in which order
  /// they begin. When the window goes, this still runs to its end: what it does counts, not who asked for it. Whatever
  /// only waits for something on behalf of the window ends with [`Window::gone`] instead.
  ///
  /// The window can be kept, to tell it news from then on.
  fn answer<'a>(&'a self, window: &'a Window<Self::Talk>, ask: Ask<Self>) -> BoxFuture<'a, Reply<Self>>;

  /// Whether something would be lost if the runner ended now. It answers at once. What an ask has begun shows here before
  /// the ask is answered.
  fn works(&self) -> bool;
}

/// A window that is connected.
pub struct Window<T: Talk> {
  out: Inlet<Vec<u8>>,
  gone: CancellationToken,
  _talk: PhantomData<fn() -> T>,
}

impl<T: Talk> Clone for Window<T> {
  fn clone(&self) -> Self {
    Self {
      out: self.out.clone(),
      gone: self.gone.clone(),
      _talk: PhantomData,
    }
  }
}

#[derive(Debug, thiserror::Error)]
pub enum Untold {
  /// It will hear nothing more. The person may have closed it, or it did not read and was dropped.
  #[error("the window is gone")]
  Gone,
  /// Only this one cannot be sent.
  #[error(transparent)]
  NotSent(#[from] WireError),
}

impl<T: Talk> Window<T> {
  /// Says something to the window without waiting for it. News and replies arrive in the order in which they were said.
  ///
  /// A window that leaves 128 MB unread is dropped. It can come back and ask for what it missed.
  pub fn tell(&self, news: &T::News) -> Result<(), Untold> {
    self.say(&Said::News::<(), _>(news))
  }

  /// Waits until the window has read most of what it was told, or is gone. Whoever has a lot to tell at once, such as a
  /// long chat, waits here before each part: otherwise a window would be dropped that reads as fast as it can.
  pub async fn room(&self) {
    tokio::select! {
      () = self.out.room() => {}
      () = self.gone.cancelled() => {}
    }
  }

  /// Comes back once the window is gone.
  pub async fn gone(&self) {
    self.gone.cancelled().await;
  }

  fn answer(&self, id: u64, reply: &T::Reply) {
    if let Err(Untold::NotSent(error)) = self.say(&Said::Reply::<_, ()> { id, reply }) {
      self.fail(id, error.to_string());
    }
  }

  fn fail(&self, id: u64, why: String) {
    // If it is gone, nobody waits for it either.
    let _ = self.say(&Said::Unanswered::<(), ()> { id, why });
  }

  fn say(&self, said: &impl Serialize) -> Result<(), Untold> {
    if self.gone.is_cancelled() {
      return Err(Untold::Gone);
    }
    let packed = wire::pack(said)?;
    let size = packed.len();
    self.out.put(packed, size).map_err(|_| {
      tracing::warn!("a window does not read what it is told and is dropped");
      self.gone.cancel();
      Untold::Gone
    })
  }
}

/// Serves a single window until it goes, over whatever carries bytes: one on another computer would come through our stdin
/// and stdout. It returns when everything that was asked is done.
pub async fn serve_one<S: Service>(mut way: Way, service: Arc<S>) {
  let host = Host::new(service);
  if let Parting::End = host.converse(&mut way.incoming, &mut way.outgoing).await {
    confirm_end(&mut way.incoming, &mut way.outgoing).await;
  }
  drop(way);
  host.asks.close();
  host.asks.wait().await;
}

/// The service with all that its windows have asked.
pub(crate) struct Host<S> {
  service: Arc<S>,
  /// Those that are not answered yet.
  asks: TaskTracker,
  /// The runner is about to end. No ask begins any more: it would be cut off in the middle.
  ending: Mutex<bool>,
}

/// How a conversation ended.
pub(crate) enum Parting {
  Gone,
  /// The window has asked the runner to end, and nothing works. It waits for [`confirm_end`].
  End,
}

impl<S: Service> Host<S> {
  pub fn new(service: Arc<S>) -> Arc<Self> {
    Arc::new(Self {
      service,
      asks: TaskTracker::new(),
      ending: Mutex::new(false),
    })
  }

  fn ending(&self) -> MutexGuard<'_, bool> {
    self.ending.lock().unwrap_or_else(PoisonError::into_inner)
  }

  pub fn is_idle(&self) -> bool {
    self.asks.is_empty() && !self.service.works()
  }

  /// If this is true, the runner has to end: no ask is answered from now on.
  pub fn end_if_idle(&self) -> bool {
    let mut ending = self.ending();
    *ending = *ending || self.is_idle();
    *ending
  }

  /// Talks to one window until it is gone. Dropping this drops the window; its asks go on.
  pub async fn converse(
    &self,
    incoming: &mut (impl AsyncRead + Unpin),
    outgoing: &mut (impl AsyncWrite + Unpin),
  ) -> Parting {
    match timeout(PATIENCE, self.greet(incoming, outgoing)).await {
      Ok(Ok(Greeting::Same)) => {}
      Ok(Ok(Greeting::End)) => return Parting::End,
      Ok(Ok(Greeting::Other)) | Err(_) => return Parting::Gone,
      Ok(Err(error)) => {
        report(&error);
        return Parting::Gone;
      }
    }
    let (out, mut said) = queue();
    let window = Window::<S::Talk> {
      out,
      gone: CancellationToken::new(),
      _talk: PhantomData,
    };
    let _gone = window.gone.clone().drop_guard();
    let hear = async {
      loop {
        match wire::receive(incoming).await {
          Ok((asked, _)) => self.begin(&window, asked),
          Err(error) => break report(&error),
        }
      }
    };
    let say = async {
      while let Some(message) = said.take().await {
        if let Err(error) = wire::send(outgoing, &message).await {
          return report(&error.into());
        }
      }
    };
    tokio::select! {
      () = hear => {}
      () = say => {}
      () = window.gone() => {}
    }
    Parting::Gone
  }

  async fn greet(
    &self,
    incoming: &mut (impl AsyncRead + Unpin),
    outgoing: &mut (impl AsyncWrite + Unpin),
  ) -> Result<Greeting, WireError> {
    let ours = S::Talk::VERSION;
    let (Hello { version }, _) = wire::receive(incoming).await?;
    let hello = Hello { version: ours.into() };
    wire::send(outgoing, &wire::pack(&hello)?).await?;
    if version == ours {
      return Ok(Greeting::Same);
    }
    let (Wish::EndIfIdle, _) = wire::receive(incoming).await?;
    if self.end_if_idle() {
      return Ok(Greeting::End);
    }
    wire::send(outgoing, &wire::pack(&Fate::Works)?).await?;
    until_it_goes(incoming).await;
    Ok(Greeting::Other)
  }

  fn begin(&self, window: &Window<S::Talk>, asked: Asked<Ask<S>>) {
    let ending = self.ending();
    if *ending {
      return;
    }
    let (service, window) = (self.service.clone(), window.clone());
    // Nobody has to wait for this task: a panic is caught in it, and the window is told.
    self.asks.spawn(async move {
      let Asked { id, ask } = asked;
      let answer = async { service.answer(&window, ask).await };
      match AssertUnwindSafe(answer).catch_unwind().await {
        Ok(reply) => window.answer(id, &reply),
        Err(_) => window.fail(id, "a fault in simpleharness kept it from answering".into()),
      }
    });
  }
}

enum Greeting {
  Same,
  Other,
  End,
}

/// Tells the window that asked for it that the runner ends. Before that, whatever would let another window in is closed.
pub(crate) async fn confirm_end(incoming: &mut (impl AsyncRead + Unpin), outgoing: &mut (impl AsyncWrite + Unpin)) {
  let confirm = async {
    wire::send(outgoing, &wire::pack(&Fate::Ends)?).await?;
    until_it_goes(incoming).await;
    Ok::<_, WireError>(())
  };
  if let Ok(Err(error)) = timeout(PATIENCE, confirm).await {
    report(&error);
  }
}

/// The other side has read everything once it closes the connection. If we did it, what is on the way could be lost.
async fn until_it_goes(incoming: &mut (impl AsyncRead + Unpin)) {
  while wire::receive::<IgnoredAny>(incoming).await.is_ok() {}
}

fn report(error: &WireError) {
  match error {
    WireError::Closed | WireError::Way(_) => tracing::debug!(%error, "a window is gone"),
    _ => tracing::warn!(%error, "a window is dropped"),
  }
}
