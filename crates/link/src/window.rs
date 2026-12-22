//! The window's end of the connection.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;

use crate::load::{Load, MOST, weight};
use crate::runner::{Runner, RunnerError, Talk, Way};
use crate::wire::{self, Fate, FromRunner, FromWindow, Hello, WireError, Wish};

/// How long a runner may take to say its version. One that has just started may first have to bring its database up to
/// date.
const PATIENCE: Duration = Duration::from_secs(30);
/// How often a runner is reached before we give up: each of them could just have been ending.
const ATTEMPTS: usize = 3;
/// How much news is taken before the runner is told. It has to stay well below what the runner waits for.
const TOLD_FROM: usize = MOST / 16;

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
        Ok(Ok(Greeting::CannotStart { why })) => return Err(RunnerError::NotStarted { name: name(), why }),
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
    // The runner sees to it that not too much is in here: it hears what was taken.
    let (sender, news) = mpsc::unbounded_channel();
    let carrying = tokio::spawn(carry(way, line.clone(), asked, sender));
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
    let packed = wire::pack(&FromWindow::Ask { id, ask }).map_err(|error| RunnerError::NotSent {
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

/// The news of a runner, in the order in which it told them. A reply can overtake the news that were told before it, and
/// the other way round. The news have to be taken: a window that leaves too many of them is dropped by the runner. Whoever
/// does not want any drops this.
pub struct Heard<T: Talk> {
  news: mpsc::UnboundedReceiver<(T::News, Untaken)>,
  open: Arc<Open<T>>,
}

/// Goes with each of the news. Once it is dropped, they count as taken.
struct Untaken {
  weight: usize,
  taken: Load,
}

impl Drop for Untaken {
  fn drop(&mut self) {
    self.taken.count(self.weight);
  }
}

impl<T: Talk> Heard<T> {
  /// The next one. Those that came before the connection was lost are still given out. It can be dropped and called again.
  pub async fn next(&mut self) -> Result<T::News, RunnerError> {
    let news = self.news.recv().await;
    news.map(|(news, _)| news).ok_or_else(|| self.open.line.lost())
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

/// Brings the asks out and the replies and news in, until the way is lost. It never waits for somebody to take the news:
/// the reply that they wait for first can be behind them.
async fn carry<T: Talk>(
  way: Way,
  line: Arc<Line<T>>,
  mut asks: mpsc::Receiver<Vec<u8>>,
  news: mpsc::UnboundedSender<(T::News, Untaken)>,
) {
  let line = LoseAtEnd(line);
  let Way {
    mut incoming,
    mut outgoing,
  } = way;
  let taken = Load::default();
  let hear = async {
    loop {
      match wire::receive::<FromRunner<T::Reply, T::News>>(&mut incoming).await {
        Ok((FromRunner::Reply { id, reply }, _)) => line.0.answer(id, Ok(reply)),
        Ok((FromRunner::Unanswered { id, why }, _)) => line.0.answer(id, Err(why)),
        Ok((FromRunner::News(said), size)) => {
          let untaken = Untaken {
            weight: weight(size),
            taken: taken.clone(),
          };
          // If nobody wants the news, they are dropped here and count as taken.
          let _ = news.send((said, untaken));
        }
        Err(error) => break error,
      }
    }
  };
  let say = async {
    loop {
      let packed = tokio::select! {
        // When nobody can ask any more, the news go on.
        Some(ask) = asks.recv() => ask,
        weight = taken.take_all_from(TOLD_FROM) => match wire::pack(&FromWindow::<()>::Took(weight)) {
          Ok(packed) => packed,
          Err(error) => break error,
        },
      };
      if let Err(error) = wire::send(&mut outgoing, &packed).await {
        break error.into();
      }
    }
  };
  let why = tokio::select! {
    why = hear => why,
    why = say => why,
  };
  line.0.lose(why.to_string());
}

enum Greeting {
  Same,
  CannotStart {
    why: String,
  },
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
  wire::send(&mut way.outgoing, &wire::pack(&Hello::new(ours))?).await?;
  let (Hello { version, cannot_start }, _) = wire::receive(&mut way.incoming).await?;
  if let Some(why) = cannot_start {
    return Ok(Greeting::CannotStart { why });
  }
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
