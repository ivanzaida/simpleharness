use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use simpleharness_devices::{Updates, Wanted};
use simpleharness_link::devices::Updating;
use simpleharness_link::messages::{Ask, Messages, News};
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::update::Stands;
use simpleharness_link::window::Link;
use tokio::sync::watch;
use tokio::time::{Instant, sleep};
use tokio_util::task::AbortOnDropHandle;

/// An update that goes well ends this program long before.
const ENDS_WITHIN: Duration = Duration::from_secs(180);

/// Longer than the runner needs to end. After that the installer has ended this program as well.
const GIVES_WAY: Duration = Duration::from_secs(20);

/// The runner here, which nobody from another device starts again while it ends for an update.
pub struct GivesWay {
  runner: Arc<dyn Runner>,
  until: Mutex<Option<Instant>>,
}

impl GivesWay {
  pub fn new(runner: Arc<dyn Runner>) -> Arc<Self> {
    Arc::new(Self {
      runner,
      until: Mutex::default(),
    })
  }

  pub fn is_updated(&self) {
    *self.until.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now() + GIVES_WAY);
  }
}

impl Runner for GivesWay {
  fn name(&self) -> &str {
    self.runner.name()
  }

  fn is_on_this_computer(&self) -> bool {
    self.runner.is_on_this_computer()
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    let until = *self.until.lock().unwrap_or_else(PoisonError::into_inner);
    if until.is_none_or(|until| until <= Instant::now()) {
      return self.runner.reach();
    }
    let (name, why) = (self.name().to_owned(), told!("update.goes_on"));
    Box::pin(async { Err(RunnerError::NotStarted { name, why }) })
  }
}

/// Has the runner here update itself when another computer wants it. Nothing but the wish comes from there.
pub struct UpdatesHere {
  runner: Arc<GivesWay>,
  stands: watch::Sender<Updating>,
  task: Mutex<Option<Task>>,
}

struct Task {
  version: String,
  goes: AbortOnDropHandle<()>,
}

impl UpdatesHere {
  pub fn new(runner: Arc<GivesWay>) -> Arc<Self> {
    Arc::new(Self {
      runner,
      stands: watch::Sender::new(Updating::AtRest),
      task: Mutex::default(),
    })
  }
}

impl Updates for UpdatesHere {
  fn to(&self, wanted: Wanted) {
    let mut task = self.task.lock().unwrap_or_else(PoisonError::into_inner);
    let version = wanted.version.clone();
    if wanted.by_itself {
      let is_for_nothing = match &*self.stands.borrow() {
        Updating::AtRest => false,
        Updating::Failed { .. } => task.as_ref().is_some_and(|task| task.version == version),
        Updating::Waits | Updating::Goes => true,
      };
      if is_for_nothing {
        return;
      }
    }
    let before = task.take().map(|task| task.goes);
    let (runner, stands) = (self.runner.clone(), self.stands.clone());
    stands.send_replace(Updating::Goes);
    let goes = tokio::spawn(async move {
      let updated = updates(&*runner, wanted, &stands, before).await;
      if updated.is_ok() {
        // The answer can be faster than the news of it.
        stands.send_replace(Updating::Goes);
        runner.is_updated();
        sleep(ENDS_WITHIN).await;
      }
      let why = updated.err().unwrap_or_else(|| told!("update.broken_off"));
      tracing::warn!(%why, "this computer is not updated for another one");
      stands.send_replace(Updating::Failed { why: why.sentence });
    });
    let goes = AbortOnDropHandle::new(goes);
    *task = Some(Task { version, goes });
  }

  fn stands(&self) -> watch::Receiver<Updating> {
    self.stands.subscribe()
  }
}

/// Lets go of the runner at the end, which closes only once nobody is there any more.
async fn updates(
  runner: &dyn Runner,
  Wanted {
    version,
    stops_everything,
    by_itself,
  }: Wanted,
  stands: &watch::Sender<Updating>,
  before: Option<AbortOnDropHandle<()>>,
) -> Result<(), Told> {
  let (link, mut heard) = Link::<Messages>::open(runner).await.map_err(|error| error.told())?;
  let asks = async |ask| match link.ask(ask).await {
    Ok(reply) => reply.map(drop).map_err(|refusal| refusal.told),
    Err(error) => Err(error.told()),
  };
  asks(Ask::Follow).await?;
  let ask = Ask::UpdateTo {
    version,
    stops_everything,
    by_itself,
  };
  let mut asked = std::pin::pin!(asks(ask));
  // The one before keeps the runner there until this one does.
  let mut before = before;
  loop {
    tokio::select! {
      done = &mut asked => return done,
      news = heard.next() => if let News::Update(update) = news.map_err(|error| error.told())? {
        drop(before.take());
        let now = match update.stands {
          Stands::WhenDone { .. } => Updating::Waits,
          _ => Updating::Goes,
        };
        stands.send_if_modified(|stands| {
          let is_new = *stands != now;
          *stands = now;
          is_new
        });
      },
    }
  }
}
