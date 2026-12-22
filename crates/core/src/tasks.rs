//! The commands of one chat: those an agent waits for, and those that go on in the background.
//!
//! They belong to the chat and not to a turn or a window. Whoever wants to see them follows [`Tasks::watch`] and
//! [`Tasks::output`]: both say how it is now, so that nothing is missed by who comes late or is slow, and no command
//! waits for anybody who looks.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

pub use simpleharness_link::task::{Printed, Task, TaskState};
use tokio::io::AsyncWriteExt;
use tokio::process::ChildStdin;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use self::output::Output;
use crate::process::{Launch, ProcessError, Watched};
use crate::question::Who;

mod output;
mod terminal;

/// What a command started mostly ends with it. What still runs after this is a task of its own.
const MOMENT: Duration = Duration::from_secs(1);
/// How long the rest of a command may take to go once it was ended.
const LINGER: Duration = Duration::from_secs(5);
/// How long somebody who types waits for the command to read it.
const PATIENCE: Duration = Duration::from_secs(5);
/// How many texts can wait for a command to read them.
const TYPED_AHEAD: usize = 16;
/// What comes shortly after the first new output still belongs to it.
const BURST: Duration = Duration::from_millis(200);
/// Of the commands that are over, so many stay in the list with their output, and no more than so much of it.
const KEPT_TASKS: usize = 100;
const KEPT_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum TaskError {
  #[error(transparent)]
  Process(#[from] ProcessError),
  #[error("there is no place to keep its output: {0}")]
  NoRoom(io::Error),
  #[error("there is no such task")]
  Unknown,
  #[error("the task is over")]
  Over,
  /// It was not started for that.
  #[error("nothing can be typed into this task")]
  NoInput,
  /// It is typed, and waits for the task to read it.
  #[error("the task has not read what was typed")]
  NotRead,
  /// Nothing more can be typed.
  #[error("it does not read what was typed before")]
  Full,
  #[error("its input is closed")]
  Closed,
  #[error("the task does not read any more: {0}")]
  Deaf(io::Error),
}

/// What is to run, for the person to see.
pub struct Order {
  pub who: Who,
  pub command: String,
  pub shell: String,
  pub folder: String,
  pub description: Option<String>,
  /// It can then be typed into as well.
  pub background: bool,
}

/// All commands of a chat. Once the last of its copies is gone, everything in it ends.
#[derive(Clone, Default)]
pub struct Tasks(Arc<Inner>);

#[derive(Default)]
struct Inner {
  /// In the order of their numbers.
  list: watch::Sender<Vec<Task>>,
  known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
  last: u32,
  /// The same ones as in the list.
  entries: BTreeMap<u32, Entry>,
}

struct Entry {
  output: Arc<Output>,
  /// Ends the task.
  stop: CancellationToken,
  input: Option<mpsc::Sender<Typed>>,
  /// What each agent knows of it.
  heard: HashMap<(String, Option<String>), Heard>,
  /// Holds the program, which ends with this.
  _keeper: AbortOnDropHandle<()>,
}

#[derive(Clone, Copy, Default)]
struct Heard {
  /// Up to here it has read the output.
  next: u64,
  /// It was told that the command has ended, though something of it may still run.
  end: bool,
}

struct Typed {
  text: String,
  /// It is the last one, and whoever reads finds the end after it.
  close: bool,
  done: oneshot::Sender<io::Result<()>>,
}

impl Tasks {
  pub fn new() -> Self {
    Self::default()
  }

  /// The list as it is, and each change of it. Those that are over leave it at some time, the oldest first.
  pub fn watch(&self) -> watch::Receiver<Vec<Task>> {
    self.0.list.subscribe()
  }

  pub fn get(&self, id: u32) -> Option<Task> {
    find(&self.0.list.borrow(), id).cloned()
  }

  /// The next piece of an output from this position on. It waits until there is one, or until the task is over. `None`
  /// if the task is not in the list.
  pub async fn output(&self, id: u32, from: u64) -> Option<Printed> {
    // Only this and nothing else, or whoever follows a server would keep it running once the chat is gone.
    let output = self.known().entries.get(&id)?.output.clone();
    let piece = output.next(from).await;
    piece
      .inspect_err(|error| tracing::error!(%error, "the output of a command cannot be read"))
      .ok()
  }

  /// Ends a task with everything it started, and waits until it is gone.
  pub async fn stop(&self, id: u32) -> Result<Task, TaskError> {
    let stop = self.known().entries.get(&id).ok_or(TaskError::Unknown)?.stop.clone();
    stop.cancel();
    self.settled(id, TaskState::is_over).await;
    self.get(id).ok_or(TaskError::Unknown)
  }

  /// Starts a command. Has to be called inside tokio.
  pub(crate) fn start(&self, launch: Launch, order: Order) -> Result<Front, TaskError> {
    let output = Arc::new(Output::new().map_err(TaskError::NoRoom)?);
    let (mut program, pipe) = launch.start_watched(order.background)?;
    let collected = output.clone();
    // A thread of its own: it waits for as long as the command runs.
    thread::Builder::new()
      .name("output of a command".into())
      .spawn(move || collected.collect(pipe))
      .map_err(TaskError::NoRoom)?;
    let (input, typed) = mpsc::channel(TYPED_AHEAD);
    let input = program.input.take().map(|stdin| {
      let typing = tokio::spawn(type_in(stdin, typed));
      (input, AbortOnDropHandle::new(typing))
    });
    let (input, typing) = input.unzip();

    let mut known = self.known();
    self.make_room(&mut known);
    known.last += 1;
    let id = known.last;
    let task = Task {
      id,
      who: order.who,
      command: order.command,
      shell: order.shell,
      folder: order.folder,
      description: order.description,
      background: order.background,
      begun: now(),
      state: TaskState::Running,
    };
    self.0.list.send_modify(|list| list.push(task.clone()));
    let stop = CancellationToken::new();
    let keeper = Keeper {
      id,
      program,
      _typing: typing,
      output: output.clone(),
      stop: stop.clone(),
      list: self.0.list.clone(),
    };
    known.entries.insert(
      id,
      Entry {
        output,
        stop,
        input,
        heard: HashMap::new(),
        _keeper: AbortOnDropHandle::new(tokio::spawn(keeper.keep())),
      },
    );
    Ok(Front {
      tasks: self.clone(),
      task,
    })
  }

  /// Types into a task, closes its input after that if `close` says so, and waits until the task has read it.
  pub(crate) async fn type_into(&self, id: u32, text: String, close: bool) -> Result<(), TaskError> {
    if self.get(id).ok_or(TaskError::Unknown)?.state.is_over() {
      return Err(TaskError::Over);
    }
    let input = self.known().entries.get(&id).ok_or(TaskError::Unknown)?.input.clone();
    let input = input.ok_or(TaskError::NoInput)?;
    let (done, read) = oneshot::channel();
    input
      .try_send(Typed { text, close, done })
      .map_err(|error| match error {
        mpsc::error::TrySendError::Full(_) => TaskError::Full,
        mpsc::error::TrySendError::Closed(_) => TaskError::Closed,
      })?;
    let read = timeout(PATIENCE, read).await.map_err(|_| TaskError::NotRead)?;
    read.map_err(|_| TaskError::Closed)?.map_err(TaskError::Deaf)
  }

  /// Waits until a task has printed something that this agent has not read. That may never be.
  pub(crate) async fn news(&self, id: u32, who: &Who, from_start: bool) {
    if let Some((output, heard)) = self.heard(id, who, from_start) {
      output.more(heard.next).await;
      sleep(BURST).await;
    }
  }

  /// Waits until a command has ended. For an agent that was told so already, until what it left running is over too.
  pub(crate) async fn end(&self, id: u32, who: &Who, from_start: bool) {
    if let Some((_, heard)) = self.heard(id, who, from_start) {
      let news = |state: &TaskState| state.is_over() || !heard.end && *state != TaskState::Running;
      self.settled(id, news).await;
    }
  }

  /// What a task has printed since this agent last read it, or since it began: the beginning and the end of it, if that
  /// is much. The agent is told of this state together with it.
  pub(crate) async fn read(&self, task: &Task, who: &Who, from_start: bool) -> io::Result<String> {
    let Some((output, heard)) = self.heard(task.id, who, from_start) else {
      return Ok(String::new());
    };
    let told = tokio::task::spawn_blocking(move || output.told(heard.next));
    let (told, next) = told.await.map_err(io::Error::other)??;
    if let Some(entry) = self.known().entries.get_mut(&task.id) {
      let heard = entry.heard.entry(reader(who)).or_default();
      heard.next = next;
      heard.end |= task.state != TaskState::Running;
    }
    Ok(told)
  }

  /// What this agent knows, or another one of its kind. With `from_start` it is as if it knew nothing.
  fn heard(&self, id: u32, who: &Who, from_start: bool) -> Option<(Arc<Output>, Heard)> {
    let known = self.known();
    let entry = known.entries.get(&id)?;
    let heard = entry.heard.get(&reader(who)).filter(|_| !from_start);
    Some((entry.output.clone(), heard.copied().unwrap_or_default()))
  }

  /// Waits until this is true of a task, or it is no longer in the list.
  async fn settled(&self, id: u32, settled: impl Fn(&TaskState) -> bool) {
    let mut list = self.watch();
    // The sender is in here, so this cannot fail.
    let _ = list
      .wait_for(|list| find(list, id).is_none_or(|task| settled(&task.state)))
      .await;
  }

  /// Before another one is added.
  fn make_room(&self, known: &mut Known) {
    let list = self.0.list.borrow().clone();
    let (mut kept, mut bytes) = (0, 0);
    let too_much = list.iter().rev().filter(|task| task.state.is_over()).filter(|task| {
      kept += 1;
      bytes += known.entries.get(&task.id).map_or(0, |entry| entry.output.size());
      kept >= KEPT_TASKS || bytes > KEPT_BYTES
    });
    let too_much: Vec<_> = too_much.map(|task| task.id).collect();
    if !too_much.is_empty() {
      known.entries.retain(|id, _| !too_much.contains(id));
      self
        .0
        .list
        .send_modify(|list| list.retain(|task| !too_much.contains(&task.id)));
    }
  }

  fn known(&self) -> MutexGuard<'_, Known> {
    self.0.known.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

/// A command that was just started. Dropping it ends the command, unless that is in the background.
pub(crate) struct Front {
  tasks: Tasks,
  /// As it was when it began.
  pub task: Task,
}

impl Front {
  /// Waits for the command, but no longer than this. If it still runs then, it goes to the background, and so does
  /// what it leaves running.
  pub async fn wait(&self, at_most: Duration) -> Task {
    let id = self.task.id;
    let settled = self.tasks.settled(id, |state| *state != TaskState::Running);
    let in_time = timeout(at_most, settled).await.is_ok();
    if !in_time {
      change(&self.tasks.0.list, id, |task| task.background |= !task.state.is_over());
    }
    self.tasks.get(id).unwrap_or_else(|| self.task.clone())
  }
}

impl Drop for Front {
  fn drop(&mut self) {
    let in_front = self.tasks.get(self.task.id).is_some_and(|task| !task.background);
    if in_front && let Some(entry) = self.tasks.known().entries.get(&self.task.id) {
      entry.stop.cancel();
    }
  }
}

/// Stays with a program until it and everything it started is gone.
struct Keeper {
  id: u32,
  program: Watched,
  _typing: Option<AbortOnDropHandle<()>>,
  output: Arc<Output>,
  stop: CancellationToken,
  list: watch::Sender<Vec<Task>>,
}

impl Keeper {
  async fn keep(mut self) {
    let stop = self.stop.clone();
    let code = stop.run_until_cancelled(self.over()).await;
    if code.is_none() {
      self.program.end();
      // Whatever has a hand on the pipe from outside does not keep the task alive.
      if timeout(LINGER, self.all_over()).await.is_err() {
        tracing::warn!(task = self.id, "something of a command that was ended is still there");
      }
      self.output.close();
    }
    let at = now();
    change(&self.list, self.id, |task| {
      task.state = match code {
        Some(code) => TaskState::Ended { code, at },
        None => TaskState::Stopped { at },
      }
    });
  }

  /// Waits for everything to be over by itself, and says how the command ended.
  async fn over(&mut self) -> i32 {
    let code = match self.program.ended().await {
      // Windows always has one.
      Ok(status) => status.code().unwrap_or(-1),
      Err(error) => {
        tracing::error!(%error, "how a command ended is not known");
        -1
      }
    };
    let at = now();
    if timeout(MOMENT, self.all_over()).await.is_err() {
      change(&self.list, self.id, |task| {
        task.state = TaskState::LeftRunning { code, at };
        task.background = true;
      });
      self.all_over().await;
    }
    code
  }

  async fn all_over(&mut self) {
    if let Err(error) = self.program.all_ended().await {
      tracing::error!(%error, "whether a command has left something running is not known");
    }
    self.output.closed().await;
  }
}

async fn type_in(mut stdin: ChildStdin, mut typed: mpsc::Receiver<Typed>) {
  while let Some(Typed { text, close, done }) = typed.recv().await {
    let written = match stdin.write_all(text.as_bytes()).await {
      Ok(()) => stdin.flush().await,
      failed => failed,
    };
    if close {
      drop((stdin, typed));
      let _ = done.send(written);
      return;
    }
    // Nobody waits any more if it took too long.
    let _ = done.send(written);
  }
}

fn find(list: &[Task], id: u32) -> Option<&Task> {
  list.iter().find(|task| task.id == id)
}

fn change(list: &watch::Sender<Vec<Task>>, id: u32, change: impl FnOnce(&mut Task)) {
  list.send_modify(|list| {
    if let Some(task) = list.iter_mut().find(|task| task.id == id) {
      change(task);
    }
  });
}

fn reader(who: &Who) -> (String, Option<String>) {
  (who.agent.clone(), who.helper_of.clone())
}

/// In milliseconds since 1970.
pub(crate) fn now() -> u64 {
  let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
  now.unwrap_or_default().as_millis() as u64
}

#[cfg(test)]
mod tests {
  use std::path::Path;

  use super::*;
  use crate::process::find;

  /// A chat goes on for days. What still runs is never dropped from the list, however old it is.
  #[tokio::test]
  async fn commands_that_are_over_make_room_for_others() {
    let tasks = Tasks::new();
    let start = |script: &str, background| {
      let launch = Launch::new(find("cmd").unwrap(), Path::new("C:\\")).args(["/c", script]);
      let order = Order {
        who: Who {
          agent: "tester".into(),
          helper_of: None,
        },
        command: script.into(),
        shell: "cmd".into(),
        folder: "C:\\".into(),
        description: None,
        background,
      };
      tasks.start(launch, order).unwrap()
    };
    let server = start("pause", true).task.id;
    let more = KEPT_TASKS as u32 + 5;
    for _ in 0..more {
      let task = start("echo x", false).wait(Duration::from_secs(60)).await;
      assert!(matches!(task.state, TaskState::Ended { code: 0, .. }), "{task:?}");
    }
    let kept: Vec<_> = tasks.watch().borrow().iter().map(|task| task.id).collect();
    let last = server + more;
    let expected: Vec<_> = [server]
      .into_iter()
      .chain(last - KEPT_TASKS as u32 + 1..=last)
      .collect();
    assert_eq!(kept, expected);
    assert!(tasks.output(2, 0).await.is_none());
    assert_eq!(tasks.output(last, 0).await.unwrap().text, "x\r\n");
    tasks.stop(server).await.unwrap();
  }
}
