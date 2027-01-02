use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::terminal::Runs;
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use super::output::Output;
use super::{Entry, Inner, Outputs, Tasks, change, now};
use crate::question::Who;
use crate::terminal::live::Live;

const ADDS_EVERY: Duration = Duration::from_millis(200);
/// Between two programs of one line, `a; b`, nothing runs for a moment.
const MOMENT: Duration = Duration::from_secs(1);
const TRIES_AGAIN: Duration = Duration::from_secs(1);

impl Tasks {
  /// Whoever calls it has seen to it that the terminal does not end meanwhile. Has to be called inside tokio.
  pub(crate) async fn takes_in(&self, live: Arc<Live>, runs: &Runs) -> io::Result<Task> {
    self.0.covers.renew().await;
    let output = Arc::new(Output::new(self.0.covers.clone())?);
    let begins = {
      let live = live.clone();
      spawn_blocking(move || live.begins_transcript())
    };
    let transcript = begins.await.map_err(io::Error::other)?;
    self.make_room();
    let mut known = self.known();
    known.last += 1;
    let id = known.last;
    let (command, begun) = match runs {
      Runs::Programs(running) => (running.command.clone(), running.since),
      Runs::Nothing | Runs::Unknown => (live.shell.clone(), now()),
    };
    let covered = |text| self.0.covers.whole().text(text);
    let task = Task {
      id,
      who: Who {
        agent: String::new(),
        helper_of: None,
        helper: None,
        script: None,
      },
      call: String::new(),
      command: covered(command),
      shell: live.shell.clone(),
      folder: covered(live.folder.clone()),
      description: None,
      background: true,
      begun,
      state: TaskState::Running,
      from_terminal: true,
    };
    self.0.list.send_modify(|list| list.push(task.clone()));
    let stop = CancellationToken::new();
    let keeper = Keeper {
      id,
      live: live.clone(),
      output: output.clone(),
      transcript,
      stop: stop.clone(),
      list: self.0.list.clone(),
      chat: Arc::downgrade(&self.0),
      outputs: self.0.outputs.clone(),
    };
    known.entries.insert(
      id,
      Entry {
        output,
        stop,
        input: None,
        live: Some(live),
        heard: HashMap::new(),
        waker: None,
        let_go_in_turn: None,
        _keeper: AbortOnDropHandle::new(tokio::spawn(keeper.keep())),
      },
    );
    Ok(task)
  }

  /// `None` also for a task that did not come from there, and once it is over.
  pub(crate) fn terminal_of(&self, id: u32) -> Option<Arc<Live>> {
    self.known().entries.get(&id)?.live.clone()
  }

  /// The task is gone, and its terminal goes on. It has to be kept from ending meanwhile, as in [`Tasks::takes_in`].
  pub(crate) fn gives_back(&self, id: u32) {
    let entry = {
      let known = self.known();
      let entry = known.entries.get(&id);
      entry.and_then(|entry| Some((entry.live.clone()?, entry.output.clone())))
    };
    if let Some((live, output)) = entry {
      self.0.forget(&[id]);
      live.ends_transcript();
      // Or else whoever waits for more of it would wait for ever.
      output.close();
    }
  }
}

struct Keeper {
  id: u32,
  live: Arc<Live>,
  output: Arc<Output>,
  transcript: u64,
  stop: CancellationToken,
  list: watch::Sender<Vec<Task>>,
  chat: Weak<Inner>,
  outputs: Outputs,
}

impl Keeper {
  async fn keep(self) {
    let is_stopped = self.stop.run_until_cancelled(self.over()).await.is_none();
    while self.live.ends().await.is_err() {
      sleep(TRIES_AGAIN).await;
    }
    self.adds(true).await;
    self.output.close();
    self.outputs.keep(&self.chat, self.id);
    if let Some(chat) = self.chat.upgrade() {
      // Its lines take much more room than what they say.
      if let Some(entry) = chat.known().entries.get_mut(&self.id) {
        entry.live = None;
      }
      if let Some(notify) = chat.on_end.get() {
        notify.notify_one();
      }
    }
    let (at, code) = (now(), self.live.code().unwrap_or(0));
    change(&self.list, self.id, |task| {
      task.state = match is_stopped {
        true => TaskState::Stopped { at },
        false => TaskState::Ended { code, at },
      };
    });
  }

  async fn over(&self) {
    let runs = self.live.runs();
    let mut nothing_since = None;
    loop {
      self.adds(false).await;
      let is_empty = *runs.borrow() == Runs::Nothing;
      let since = nothing_since.filter(|_| is_empty);
      nothing_since = is_empty.then(|| since.unwrap_or_else(Instant::now));
      if nothing_since.is_some_and(|since| since.elapsed() >= MOMENT) && self.live.looks().await == Runs::Nothing {
        return;
      }
      sleep(ADDS_EVERY).await;
    }
  }

  async fn adds(&self, everything: bool) {
    let (live, output, transcript) = (self.live.clone(), self.output.clone(), self.transcript);
    let adds = move || {
      let told = live.told(transcript, everything);
      if !told.is_empty() {
        output.add(told.as_bytes());
      }
    };
    if spawn_blocking(adds).await.is_err() {
      tracing::error!(task = self.id, "what a terminal has printed is not kept");
    }
  }
}
