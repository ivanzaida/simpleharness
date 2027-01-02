use std::io;
use std::marker::PhantomData;
use std::panic::AssertUnwindSafe;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde::de::IgnoredAny;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tokio::task::unconstrained;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::load::{HALF, Load, MOST, weight};
use crate::runner::{Talk, Way};
use crate::told;
use crate::told::Told;
use crate::wire::{self, Fate, FromRunner, FromWindow, Hello, WireError, Wish};

const PATIENCE: Duration = Duration::from_secs(10);
const STALLED: Duration = Duration::from_secs(60);
const LARGE: usize = 4;
const WAITING: usize = 10_000;

type Ask<S> = <<S as Service>::Talk as Talk>::Ask;
type Reply<S> = <<S as Service>::Talk as Talk>::Reply;

pub trait Service: Send + Sync + 'static {
  type Talk: Talk;

  /// The next ask of this window begins once this one first waits: a lock that keeps their order has to be taken first.
  /// When the window goes, this runs on: what only waits on its behalf has to end with [`Window::gone`].
  fn answer<'a>(&'a self, window: &'a Window<Self::Talk>, ask: Ask<Self>) -> BoxFuture<'a, Reply<Self>>;

  /// These wait for their turn and are dropped when the window goes: never an ask that changes something or waits long.
  fn is_large(_: &Ask<Self>) -> bool {
    false
  }

  /// What an ask has begun has to show here before the ask is answered.
  fn works(&self) -> bool;

  /// Why the runner stays without a window although nothing works. It goes into the log as it is, so there is nothing in it but
  /// our own words. A runner of another version takes its place all the same, so that must find all that it needs.
  fn stays_for(&self) -> Option<String> {
    None
  }

  /// Whatever [`Self::stays_for`] says. What still works is waited for.
  fn ends_with_its_windows(&self) -> bool {
    false
  }

  /// Cuts off the windows that are there, whatever works. They come back to whoever serves next.
  fn hands_over(&self) -> bool {
    false
  }
}

pub struct Window<T: Talk> {
  out: mpsc::UnboundedSender<Message>,
  /// The window says itself what it has taken of these. A reply counts only until it is sent.
  news: Load,
  replies: Load,
  large: Arc<Semaphore>,
  /// If these counted among the replies, an answer that has its place could wait for those that wait for one, for ever.
  waiting: Load,
  gone: CancellationToken,
  _talk: PhantomData<fn() -> T>,
}

impl<T: Talk> Clone for Window<T> {
  fn clone(&self) -> Self {
    Self {
      out: self.out.clone(),
      news: self.news.clone(),
      replies: self.replies.clone(),
      large: self.large.clone(),
      waiting: self.waiting.clone(),
      gone: self.gone.clone(),
      _talk: PhantomData,
    }
  }
}

enum Message {
  News(Vec<u8>),
  Reply(Vec<u8>, Option<OwnedSemaphorePermit>),
}

#[derive(Debug, thiserror::Error)]
pub enum Untold {
  #[error("{}", self.told())]
  Gone,
  #[error(transparent)]
  NotSent(#[from] WireError),
}

impl Untold {
  pub fn told(&self) -> Told {
    match self {
      Self::Gone => told!("runner.window_gone"),
      Self::NotSent(error) => error.told(),
    }
  }
}

impl<T: Talk> Window<T> {
  /// Never waits: a window that leaves 128 MB of news is dropped. Between news and replies there is no order, so a
  /// state is sent as news, or with a number by which the window can tell what is older.
  pub fn tell(&self, news: &T::News) -> Result<(), Untold> {
    let packed = self.pack_news(news)?;
    if !self.news.add(weight(packed.len())) {
      tracing::warn!("a window does not take its news and is dropped");
      self.gone.cancel();
      return Err(Untold::Gone);
    }
    self.put(Message::News(packed))
  }

  /// Not before the reply to an ask: the window may wait for that before it takes any news.
  pub async fn tell_at_its_pace(&self, news: &T::News) -> Result<(), Untold> {
    let packed = self.pack_news(news)?;
    tokio::select! {
      () = self.news.add_after(weight(packed.len()), MOST / 4) => self.put(Message::News(packed)),
      () = self.gone.cancelled() => Err(Untold::Gone),
    }
  }

  pub async fn gone(&self) {
    self.gone.cancelled().await;
  }

  pub fn is(&self, other: &Self) -> bool {
    self.out.same_channel(&other.out)
  }

  async fn place(&self) -> Option<OwnedSemaphorePermit> {
    self.waiting.count(1);
    let place = tokio::select! {
      // First: a window that is gone also frees the places of its large answers.
      biased;
      () = self.gone.cancelled() => None,
      place = self.large.clone().acquire_owned() => place.ok(),
    };
    self.waiting.take(1);
    place
  }

  async fn answer(&self, id: u64, reply: T::Reply, place: Option<OwnedSemaphorePermit>) {
    let packed = wire::pack(&FromRunner::Reply::<_, ()> { id, reply: &reply });
    drop(reply);
    match packed {
      Ok(packed) => self.reply(packed, place).await,
      Err(error) => self.fail(id, error.told()).await,
    }
  }

  async fn fail(&self, id: u64, why: Told) {
    if let Ok(packed) = wire::pack(&FromRunner::Unanswered::<(), ()> { id, why }) {
      self.reply(packed, None).await;
    }
  }

  async fn reply(&self, packed: Vec<u8>, place: Option<OwnedSemaphorePermit>) {
    tokio::select! {
      () = self.replies.add_after(weight(packed.len()), HALF) => {
        let _ = self.put(Message::Reply(packed, place));
      }
      () = self.gone.cancelled() => {}
    }
  }

  fn pack_news(&self, news: &T::News) -> Result<Vec<u8>, Untold> {
    if self.gone.is_cancelled() {
      return Err(Untold::Gone);
    }
    Ok(wire::pack(&FromRunner::News::<(), _>(news))?)
  }

  fn put(&self, message: Message) -> Result<(), Untold> {
    self.out.send(message).map_err(|_| Untold::Gone)
  }
}

/// Returns when everything that was asked is done, which can be after the window has gone.
pub async fn serve_one<S: Service>(mut way: Way, service: Arc<S>) {
  let host = Host::new(service);
  if let Parting::End = host.converse(&mut way.incoming, &mut way.outgoing).await {
    confirm_end(&mut way.incoming, &mut way.outgoing).await;
  }
  drop(way);
  host.asks.close();
  host.asks.wait().await;
}

/// The window shows this to the person, so there must be no secret in it.
pub async fn refuse_one<T: Talk>(mut way: Way, why: &Told) {
  refuse::<T>(&mut way.incoming, &mut way.outgoing, why).await;
}

pub(crate) async fn refuse<T: Talk>(
  incoming: &mut (impl AsyncRead + Unpin),
  outgoing: &mut (impl AsyncWrite + Unpin),
  why: &Told,
) {
  let refuse = async {
    wire::receive::<Hello>(incoming).await?;
    let mut hello = Hello::new(T::VERSION);
    hello.cannot_start = Some(why.sentence.clone());
    hello.told = serde_json::to_value(why).ok();
    wire::send(outgoing, &wire::pack(&hello)?).await?;
    until_it_goes(incoming).await;
    Ok::<_, WireError>(())
  };
  if let Ok(Err(error)) = timeout(PATIENCE, refuse).await {
    report(&error);
  }
}

pub(crate) struct Host<S> {
  service: Arc<S>,
  asks: TaskTracker,
  ending: Mutex<bool>,
  stalled: Duration,
}

pub(crate) enum Parting {
  Gone,
  /// The window waits for [`confirm_end`].
  End,
}

impl<S: Service> Host<S> {
  pub fn new(service: Arc<S>) -> Arc<Self> {
    Arc::new(Self {
      service,
      asks: TaskTracker::new(),
      ending: Mutex::new(false),
      stalled: STALLED,
    })
  }

  fn ending(&self) -> MutexGuard<'_, bool> {
    self.ending.lock().unwrap_or_else(PoisonError::into_inner)
  }

  pub fn is_idle(&self) -> bool {
    self.asks.is_empty() && !self.service.works()
  }

  #[cfg(any(windows, target_os = "macos"))]
  pub fn stays_for(&self) -> Option<String> {
    self.service.stays_for()
  }

  #[cfg(any(windows, target_os = "macos"))]
  pub fn ends_with_its_windows(&self) -> bool {
    self.service.ends_with_its_windows()
  }

  #[cfg(any(windows, target_os = "macos"))]
  pub fn hands_over(&self) -> bool {
    self.service.hands_over()
  }

  /// If this is true, the runner has to end: no ask is answered from now on.
  pub fn end_if_idle(&self) -> bool {
    let mut ending = self.ending();
    *ending = *ending || self.is_idle();
    *ending
  }

  /// Dropping this drops the window; its asks go on.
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
    let (out, mut said) = mpsc::unbounded_channel();
    let window = Window::<S::Talk> {
      out,
      news: Load::default(),
      replies: Load::default(),
      large: Arc::new(Semaphore::new(LARGE)),
      waiting: Load::default(),
      gone: CancellationToken::new(),
      _talk: PhantomData,
    };
    let _gone = window.gone.clone().drop_guard();
    let hear = async {
      // The other end is gone, so the first ask does not wait.
      let mut before = oneshot::channel().1;
      loop {
        // Otherwise a window that asks and never reads would fill the memory.
        window.replies.at_most(HALF).await;
        window.waiting.at_most(WAITING).await;
        let message = match wire::take(incoming).await {
          Ok(message) => message,
          Err(error) => break report(&error),
        };
        match wire::unpack(&message) {
          Ok(FromWindow::Ask { id, ask }) => before = self.begin(&window, id, ask, before),
          Ok(FromWindow::Took(weight)) => window.news.take(weight),
          // Two builds can have the same version and not the same asks.
          Err(error) => match wire::unpack(&message) {
            Ok(FromWindow::Ask { id, ask: IgnoredAny }) => {
              tracing::warn!(%error, "an ask of another build is refused");
              window.fail(id, told!("runner.unknown_ask")).await;
            }
            _ => break report(&error),
          },
        }
      }
    };
    let say = async {
      while let Some(message) = said.recv().await {
        let (packed, reply) = match message {
          Message::News(packed) => (packed, None),
          Message::Reply(packed, place) => (packed, Some(place)),
        };
        // Its asks count as work until they are answered, so a window that hangs would keep the runner for ever.
        if let Err(error) = wire::send_while_taken(outgoing, &packed, self.stalled).await {
          return report(&error.into());
        }
        if let Some(place) = reply {
          window.replies.take(weight(packed.len()));
          // Its memory is free before the next large one begins.
          drop(packed);
          drop(place);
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
    let (Hello { version, .. }, _) = wire::receive(incoming).await?;
    wire::send(outgoing, &wire::pack(&Hello::new(ours))?).await?;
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

  /// Begins once `before` says something or is dropped. What this gives back is the same for the next ask.
  fn begin(
    &self,
    window: &Window<S::Talk>,
    id: u64,
    ask: Ask<S>,
    before: oneshot::Receiver<()>,
  ) -> oneshot::Receiver<()> {
    let ending = self.ending();
    if *ending {
      return before;
    }
    let (service, window) = (self.service.clone(), window.clone());
    let (begun, next) = oneshot::channel();
    self.asks.spawn(async move {
      let answer = async {
        let _ = before.await;
        let mut answer = pin!(async {
          let place = match S::is_large(&ask) {
            true => Some(window.place().await?),
            false => None,
          };
          Some((service.answer(&window, ask).await, place))
        });
        // Runs it up to where it has to wait. Without `unconstrained` one that does a lot would also stop where the
        // runtime wants to let others work. After a panic the next one begins too, for `begun` is dropped with this.
        let at_once = unconstrained(answer.as_mut()).now_or_never();
        drop(begun);
        match at_once {
          Some(answer) => answer,
          None => answer.await,
        }
      };
      match AssertUnwindSafe(answer).catch_unwind().await {
        Ok(Some((reply, place))) => window.answer(id, reply, place).await,
        // Its window went before it had its turn.
        Ok(None) => {}
        Err(_) => window.fail(id, told!("runner.no_answer")).await,
      }
    });
    next
  }
}

enum Greeting {
  Same,
  Other,
  End,
}

/// Before this, whatever would let another window in has to be closed.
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

/// If we closed the connection first, what is on the way could be lost.
async fn until_it_goes(incoming: &mut (impl AsyncRead + Unpin)) {
  while wire::receive::<IgnoredAny>(incoming).await.is_ok() {}
}

fn report(error: &WireError) {
  match error {
    WireError::Way(way) if way.kind() == io::ErrorKind::TimedOut => {
      tracing::warn!("a window takes nothing any more and is dropped");
    }
    WireError::Closed | WireError::Way(_) => tracing::debug!(%error, "a window is gone"),
    _ => tracing::warn!(%error, "a window is dropped"),
  }
}

#[cfg(test)]
mod tests {
  use tokio::io::{AsyncReadExt, DuplexStream, duplex, split};
  use tokio::time::sleep;

  use super::*;

  struct Sizes;

  impl Talk for Sizes {
    const VERSION: &'static str = "1.0.0";
    type Ask = usize;
    type Reply = String;
    type News = ();
  }

  impl Service for Sizes {
    type Talk = Self;

    fn answer<'a>(&'a self, _: &'a Window<Self>, size: usize) -> BoxFuture<'a, String> {
      Box::pin(async move { "x".repeat(size) })
    }

    fn works(&self) -> bool {
      false
    }
  }

  const SOON: Duration = Duration::from_secs(60);

  fn host(stalled: Duration) -> Arc<Host<Sizes>> {
    let service = Arc::new(Sizes);
    let (asks, ending) = (TaskTracker::new(), Mutex::new(false));
    Arc::new(Host {
      service,
      asks,
      ending,
      stalled,
    })
  }

  fn connect(host: &Arc<Host<Sizes>>) -> (DuplexStream, tokio::task::JoinHandle<Parting>) {
    let (window, runner) = duplex(1024);
    let host = host.clone();
    let conversation = tokio::spawn(async move {
      let (mut incoming, mut outgoing) = split(runner);
      host.converse(&mut incoming, &mut outgoing).await
    });
    (window, conversation)
  }

  async fn say(window: &mut DuplexStream, message: &impl serde::Serialize) {
    wire::send(window, &wire::pack(message).unwrap()).await.unwrap();
  }

  async fn greet(window: &mut DuplexStream, version: &str) {
    say(window, &Hello::new(version)).await;
    wire::receive::<Hello>(window).await.unwrap();
  }

  #[tokio::test]
  async fn runner_makes_room_although_a_window_hangs() {
    let host = host(Duration::from_millis(300));
    let (mut hangs, conversation) = connect(&host);
    greet(&mut hangs, "1.0.0").await;
    for id in 0..3 {
      let ask = 40 * 1024 * 1024;
      say(&mut hangs, &FromWindow::Ask { id, ask }).await;
    }
    let parting = timeout(SOON, conversation).await.expect("it is dropped").unwrap();
    assert!(matches!(parting, Parting::Gone));
    host.asks.close();
    timeout(SOON, host.asks.wait()).await.expect("no ask is left");

    let (mut newer, conversation) = connect(&host);
    greet(&mut newer, "1.1.0").await;
    say(&mut newer, &Wish::EndIfIdle).await;
    let parting = timeout(SOON, conversation).await.unwrap().unwrap();
    assert!(matches!(parting, Parting::End));
  }

  #[tokio::test]
  async fn runner_keeps_a_window_that_is_only_slow() {
    let stalled = Duration::from_millis(400);
    let host = host(stalled);
    let (mut slow, _conversation) = connect(&host);
    greet(&mut slow, "1.0.0").await;
    let (id, ask) = (0, 150 * 1024);
    let began = std::time::Instant::now();
    say(&mut slow, &FromWindow::Ask { id, ask }).await;
    // Every piece that is sent takes longer than the limit, but something of it is taken all the time.
    let (mut heard, mut part) = (0, [0; 1024]);
    while heard < ask {
      sleep(Duration::from_millis(10)).await;
      heard += slow.read_exact(&mut part).await.expect("it is still connected");
    }
    assert!(began.elapsed() > 2 * stalled);
  }
}
