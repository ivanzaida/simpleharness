//! The window's end of the connection.

use std::collections::HashMap;
use std::future::pending;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;

use crate::queue::{Inlet, Outlet, queue};
use crate::runner::{Runner, RunnerError, Talk, Way};
use crate::wire::{self, Asked, Fate, Hello, Said, WireError, Wish};

/// How long a runner may take to say its version. One that has just started may first have to bring its database up to
/// date.
const PATIENCE: Duration = Duration::from_secs(30);
/// How often a runner is reached before we give up: each of them could just have been ending.
const ATTEMPTS: usize = 3;

/// An open connection to a runner. It closes when every copy and its [`Heard`] are gone.
pub struct Link<T: Talk>(Arc<Open<T>>);

impl<T: Talk> Clone for Link<T> {
  fn clone(&self) -> Self {
    Self(self.0.clone())
  }
}

struct Open<T: Talk> {
  line: Arc<Line<T>>,
  asks: mpsc::Sender<Vec<u8>>,
  next: AtomicU64,
  _carrying: AbortOnDropHandle<()>,
}

/// What the task that reads shares with those that ask.
struct Line<T: Talk> {
  name: String,
  waiting: Mutex<Waiting<T::Reply>>,
}

enum Waiting<R> {
  /// Who waits for the reply to which ask. The error is why there is none.
  Open(HashMap<u64, oneshot::Sender<Result<R, String>>>),
  Lost {
    why: String,
  },
}

impl<T: Talk> Link<T> {
  /// Reaches the runner, which starts it if none is there, and agrees with it on the version. An older runner that does
  /// nothing is replaced. Once the connection is lost, this opens a new one.
  pub async fn open(runner: &dyn Runner) -> Result<(Self, Heard<T>), RunnerError> {
    let name = || runner.name().to_owned();
    let mut attempt = 1;
    loop {
      let mut way = runner.reach().await?;
      let greeting = timeout(PATIENCE, greet(&mut way, T::VERSION)).await;
      let failed = match greeting {
        Ok(Ok(Greeting::Same)) => return Ok(Self::over(name(), way)),
        Ok(Ok(Greeting::Newer { version })) => {
          return Err(RunnerError::NewerVersion { name: name(), version });
        }
        Ok(Ok(Greeting::Works { version })) => {
          return Err(RunnerError::OtherVersion { name: name(), version });
        }
        // The next one is of our version, unless the wrong program is installed beside us.
        Ok(Ok(Greeting::Ends { version })) => RunnerError::NotStarted {
          name: name(),
          why: format!("its program has version {version} and this window {}", T::VERSION),
        },
        // It was ending when we came. The next one is started for us.
        Ok(Err(error)) => RunnerError::Lost {
          name: name(),
          why: error.to_string(),
        },
        Err(_) => {
          return Err(RunnerError::Lost {
            name: name(),
            why: format!("it has not answered for {} seconds", PATIENCE.as_secs()),
          });
        }
      };
      if attempt == ATTEMPTS {
        return Err(failed);
      }
      attempt += 1;
    }
  }

  fn over(name: String, way: Way) -> (Self, Heard<T>) {
    let line = Arc::new(Line {
      name,
      waiting: Mutex::new(Waiting::Open(HashMap::new())),
    });
    // More of them wait outside until the runner has taken these.
    let (asks, asked) = mpsc::channel(8);
    let (inlet, news) = queue();
    let carrying = tokio::spawn(carry(way, line.clone(), asked, inlet));
    let open = Arc::new(Open {
      line,
      asks,
      next: AtomicU64::new(0),
      _carrying: AbortOnDropHandle::new(carrying),
    });
    (Self(open.clone()), Heard { news, open })
  }

  /// Asks and waits for the reply. Others can ask meanwhile, and the replies come in any order: whoever needs one thing
  /// done before another waits for the first reply. Dropping this gives up the reply, not what was asked.
  pub async fn ask(&self, ask: T::Ask) -> Result<T::Reply, RunnerError> {
    let Open { line, asks, next, .. } = &*self.0;
    let id = next.fetch_add(1, Ordering::Relaxed);
    let packed = wire::pack(&Asked { id, ask }).map_err(|error| RunnerError::NotSent {
      name: line.name.clone(),
      why: error.to_string(),
    })?;
    // The place comes first. Whoever gives up while waiting for one then leaves nothing behind.
    let place = asks.reserve().await.map_err(|_| line.lost())?;
    let reply = line.expect(id)?;
    place.send(packed);
    match reply.await {
      Ok(Ok(reply)) => Ok(reply),
      Ok(Err(why)) => Err(RunnerError::Unanswered {
        name: line.name.clone(),
        why,
      }),
      Err(_) => Err(line.lost()),
    }
  }
}

/// The news of a runner, in the order in which it told them. They have to be taken: when too many wait here, the
/// connection ends.
pub struct Heard<T: Talk> {
  news: Outlet<T::News>,
  open: Arc<Open<T>>,
}

impl<T: Talk> Heard<T> {
  /// The next one. Those that came before the connection was lost are still given out. It can be dropped and called again.
  pub async fn next(&mut self) -> Result<T::News, RunnerError> {
    self.news.take().await.ok_or_else(|| self.open.line.lost())
  }
}

impl<T: Talk> Line<T> {
  fn waiting(&self) -> MutexGuard<'_, Waiting<T::Reply>> {
    self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn expect(&self, id: u64) -> Result<oneshot::Receiver<Result<T::Reply, String>>, RunnerError> {
    let (sender, receiver) = oneshot::channel();
    if let Waiting::Open(waiting) = &mut *self.waiting() {
      waiting.insert(id, sender);
      return Ok(receiver);
    }
    Err(self.lost())
  }

  fn answer(&self, id: u64, reply: Result<T::Reply, String>) {
    let asked = match &mut *self.waiting() {
      Waiting::Open(waiting) => waiting.remove(&id),
      Waiting::Lost { .. } => None,
    };
    if let Some(asked) = asked {
      // Without a receiver nobody wants to know any more.
      let _ = asked.send(reply);
    }
  }

  /// Everybody who waits is told. Only the first reason counts.
  fn lose(&self, why: String) {
    let mut waiting = self.waiting();
    if let Waiting::Open(_) = *waiting {
      *waiting = Waiting::Lost { why };
    }
  }

  fn lost(&self) -> RunnerError {
    let why = match &*self.waiting() {
      Waiting::Lost { why } => why.clone(),
      Waiting::Open(_) => "it was closed".into(),
    };
    RunnerError::Lost {
      name: self.name.clone(),
      why,
    }
  }
}

/// Leaves nobody waiting, also after a panic.
struct LoseAtEnd<T: Talk>(Arc<Line<T>>);

impl<T: Talk> Drop for LoseAtEnd<T> {
  fn drop(&mut self) {
    self.0.lose("of a fault in simpleharness".into());
  }
}

/// Brings the asks out and the replies and news in, until the way is lost.
async fn carry<T: Talk>(way: Way, line: Arc<Line<T>>, mut asks: mpsc::Receiver<Vec<u8>>, news: Inlet<T::News>) {
  let line = LoseAtEnd(line);
  let Way {
    mut incoming,
    mut outgoing,
  } = way;
  let hear = async {
    loop {
      match wire::receive::<Said<T::Reply, T::News>>(&mut incoming).await {
        Ok((Said::Reply { id, reply }, _)) => line.0.answer(id, Ok(reply)),
        Ok((Said::Unanswered { id, why }, _)) => line.0.answer(id, Err(why)),
        Ok((Said::News(said), size)) => {
          if news.put(said, size).is_err() {
            break "the window did not take its news".into();
          }
        }
        Err(error) => break error.to_string(),
      }
    }
  };
  let ask = async {
    while let Some(ask) = asks.recv().await {
      if let Err(error) = wire::send(&mut outgoing, &ask).await {
        return error.to_string();
      }
    }
    // Nobody can ask any more, but the news go on.
    pending().await
  };
  let why = tokio::select! {
    why = hear => why,
    why = ask => why,
  };
  line.0.lose(why);
}

enum Greeting {
  Same,
  Newer {
    version: String,
  },
  /// Older, and at work.
  Works {
    version: String,
  },
  /// It was older and makes room.
  Ends {
    version: String,
  },
}

async fn greet(way: &mut Way, ours: &str) -> Result<Greeting, WireError> {
  let hello = Hello { version: ours.into() };
  wire::send(&mut way.outgoing, &wire::pack(&hello)?).await?;
  let (Hello { version }, _) = wire::receive(&mut way.incoming).await?;
  if version == ours {
    return Ok(Greeting::Same);
  }
  if wire::is_newer(&version, ours) {
    return Ok(Greeting::Newer { version });
  }
  wire::send(&mut way.outgoing, &wire::pack(&Wish::EndIfIdle)?).await?;
  let (fate, _) = wire::receive(&mut way.incoming).await?;
  Ok(match fate {
    Fate::Ends => Greeting::Ends { version },
    Fate::Works => Greeting::Works { version },
  })
}
