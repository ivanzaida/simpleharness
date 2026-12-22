//! The runner's end of the connection, the same however the windows reach it.

use std::io;
use std::marker::PhantomData;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use serde::de::IgnoredAny;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::load::{HALF, Load, MOST, weight};
use crate::runner::{Talk, Way};
use crate::wire::{self, Fate, FromRunner, FromWindow, Hello, WireError, Wish};

/// How long a window may take to say its version, and one of another version to go.
const PATIENCE: Duration = Duration::from_secs(10);
/// How long a window may take nothing at all while there is something for it. One that lives reads all the time.
const STALLED: Duration = Duration::from_secs(60);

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
  out: mpsc::UnboundedSender<Message>,
  /// What it was told and has not taken yet. It says itself what it has taken.
  news: Load,
  /// The replies that are not sent yet.
  replies: Load,
  gone: CancellationToken,
  _talk: PhantomData<fn() -> T>,
}

impl<T: Talk> Clone for Window<T> {
  fn clone(&self) -> Self {
    Self {
      out: self.out.clone(),
      news: self.news.clone(),
      replies: self.replies.clone(),
      gone: self.gone.clone(),
      _talk: PhantomData,
    }
  }
}

enum Message {
  News(Vec<u8>),
  Reply(Vec<u8>),
}

#[derive(Debug, thiserror::Error)]
pub enum Untold {
  /// It will hear nothing more. The person may have closed it, or it did not take its news and was dropped.
  #[error("the window is gone")]
  Gone,
  /// Only this one cannot be sent.
  #[error(transparent)]
  NotSent(#[from] WireError),
}

impl<T: Talk> Window<T> {
  /// Tells the window something without waiting for it. News arrive in the order in which they were told. Between news
  /// and replies there is no order: who sends a state sends it as news, or gives it a number by which the window can tell
  /// what is older.
  ///
  /// A window that leaves 128 MB of news is dropped. It can come back and ask for what it missed.
  pub fn tell(&self, news: &T::News) -> Result<(), Untold> {
    let packed = self.pack_news(news)?;
    if !self.news.add(weight(packed.len())) {
      tracing::warn!("a window does not take its news and is dropped");
      self.gone.cancel();
      return Err(Untold::Gone);
    }
    self.put(Message::News(packed))
  }

  /// The same, but waits first until the window has taken most of what it was told. For a lot at once, such as a long
  /// chat: with [`Window::tell`] a window would be dropped that is only slower than we are.
  ///
  /// Not before the reply to an ask: the window may wait for that before it takes any news.
  pub async fn tell_at_its_pace(&self, news: &T::News) -> Result<(), Untold> {
    let packed = self.pack_news(news)?;
    tokio::select! {
      () = self.news.add_after(weight(packed.len()), MOST / 4) => self.put(Message::News(packed)),
      () = self.gone.cancelled() => Err(Untold::Gone),
    }
  }

  /// Comes back once the window is gone.
  pub async fn gone(&self) {
    self.gone.cancelled().await;
  }

  /// Whether both are the same connection. A window that has come back is another one.
  pub fn is(&self, other: &Self) -> bool {
    self.out.same_channel(&other.out)
  }

  /// Waits while too many replies are in front of this one, however fast the window reads them.
  async fn answer(&self, id: u64, reply: T::Reply) {
    let packed = wire::pack(&FromRunner::Reply::<_, ()> { id, reply: &reply });
    drop(reply);
    match packed {
      Ok(packed) => self.reply(packed).await,
      Err(error) => self.fail(id, error.to_string()).await,
    }
  }

  async fn fail(&self, id: u64, why: String) {
    if let Ok(packed) = wire::pack(&FromRunner::Unanswered::<(), ()> { id, why }) {
      self.reply(packed).await;
    }
  }

  async fn reply(&self, packed: Vec<u8>) {
    tokio::select! {
      () = self.replies.add_after(weight(packed.len()), HALF) => {
        // If it is gone, nobody waits for it either.
        let _ = self.put(Message::Reply(packed));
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

/// Tells a single window why the runner cannot work, in place of [`serve_one`]. The window then says so to the person, so
/// there is no secret in it.
pub async fn refuse_one<T: Talk>(mut way: Way, why: &str) {
  refuse::<T>(&mut way.incoming, &mut way.outgoing, why).await;
}

pub(crate) async fn refuse<T: Talk>(
  incoming: &mut (impl AsyncRead + Unpin),
  outgoing: &mut (impl AsyncWrite + Unpin),
  why: &str,
) {
  let refuse = async {
    wire::receive::<Hello>(incoming).await?;
    let mut hello = Hello::new(T::VERSION);
    hello.cannot_start = Some(why.into());
    wire::send(outgoing, &wire::pack(&hello)?).await?;
    until_it_goes(incoming).await;
    Ok::<_, WireError>(())
  };
  if let Ok(Err(error)) = timeout(PATIENCE, refuse).await {
    report(&error);
  }
}

/// The service with all that its windows have asked.
pub(crate) struct Host<S> {
  service: Arc<S>,
  /// Those that are not answered yet.
  asks: TaskTracker,
  /// The runner is about to end. No ask begins any more: it would be cut off in the middle.
  ending: Mutex<bool>,
  stalled: Duration,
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
      stalled: STALLED,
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
    let (out, mut said) = mpsc::unbounded_channel();
    let window = Window::<S::Talk> {
      out,
      news: Load::default(),
      replies: Load::default(),
      gone: CancellationToken::new(),
      _talk: PhantomData,
    };
    let _gone = window.gone.clone().drop_guard();
    let hear = async {
      loop {
        // While replies have to wait, it has asked enough. Otherwise one that never reads them would fill the memory.
        window.replies.at_most(HALF).await;
        match wire::receive(incoming).await {
          Ok((FromWindow::Ask { id, ask }, _)) => self.begin(&window, id, ask),
          Ok((FromWindow::Took(weight), _)) => window.news.take(weight),
          Err(error) => break report(&error),
        }
      }
    };
    let say = async {
      while let Some(message) = said.recv().await {
        let (Message::News(packed) | Message::Reply(packed)) = &message;
        // Its asks count as work until their replies are on the way, so a window that hangs would keep the runner for ever.
        if let Err(error) = wire::send_while_taken(outgoing, packed, self.stalled).await {
          return report(&error.into());
        }
        if let Message::Reply(packed) = &message {
          window.replies.take(weight(packed.len()));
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

  fn begin(&self, window: &Window<S::Talk>, id: u64, ask: Ask<S>) {
    let ending = self.ending();
    if *ending {
      return;
    }
    let (service, window) = (self.service.clone(), window.clone());
    // Nobody has to wait for this task: a panic is caught in it, and the window is told.
    self.asks.spawn(async move {
      let answer = async { service.answer(&window, ask).await };
      match AssertUnwindSafe(answer).catch_unwind().await {
        Ok(reply) => window.answer(id, reply).await,
        Err(_) => {
          window
            .fail(id, "a fault in simpleharness kept it from answering".into())
            .await
        }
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
    /// How many bytes the reply is to have.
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

  /// A window's end of a way that holds only a little, and what the host says when the window has gone.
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
    // The third reply waits for the first two, and nobody reads those.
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
