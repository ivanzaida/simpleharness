use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread;
use std::time::{Duration, SystemTime};

use futures_util::future::join_all;
pub use simpleharness_link::task::{Printed, Task, TaskState};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::woken::OfTask;
use tokio::io::AsyncWriteExt;
use tokio::process::ChildStdin;
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use self::output::Output;
pub(crate) use self::output::cut;
pub(crate) use self::terminal::clean;
use self::wake::{Listener, Pace, Wake, Waker};
use crate::conversation::Cover;
use crate::process::{Launch, ProcessError, Watched};
use crate::question::Who;
use crate::secrets::Covers;
use crate::terminal::live::Live;
use crate::tools::steered::Steered;

mod of_terminal;
mod output;
mod terminal;
pub mod wake;

/// What still runs this long after its command is a task of its own. On a busy computer even the console of a plain
/// `echo` has taken a second to go.
const MOMENT: Duration = Duration::from_secs(2);
const LINGER: Duration = Duration::from_secs(5);
const PATIENCE: Duration = Duration::from_secs(5);
const LONGEST_END_OF_TERMINAL: Duration = Duration::from_secs(10);
const TYPED_AHEAD: usize = 16;
const BURST: Duration = Duration::from_millis(200);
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
  #[error("nothing can be typed into this task")]
  NoInput,
  /// It stays typed, and the task may still read it.
  #[error("the task has not read what was typed")]
  NotRead,
  #[error("it does not read what was typed before")]
  Full,
  #[error("its input is closed")]
  Closed,
  #[error("the task does not read any more: {0}")]
  Deaf(io::Error),
  /// Only for a terminal. The names are empty if they are not known.
  #[error("not everything in the task has ended: {0}")]
  NotEnded(String),
}

pub struct Order {
  pub who: Who,
  pub call: String,
  pub command: String,
  pub shell: String,
  pub folder: String,
  pub description: Option<String>,
  pub background: bool,
  pub ends_what_it_leaves: bool,
}

/// Once the last of its copies is gone, every command in it ends.
#[derive(Clone, Default)]
pub struct Tasks(Arc<Inner>);

#[derive(Default)]
struct Inner {
  list: watch::Sender<Vec<Task>>,
  known: Mutex<Known>,
  outputs: Outputs,
  covers: Arc<Covers>,
  listener: OnceLock<Arc<dyn Listener>>,
  on_end: OnceLock<Arc<Notify>>,
}

impl Inner {
  fn known(&self) -> MutexGuard<'_, Known> {
    self.known.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn forget(&self, tasks: &[u32]) {
    self.known().entries.retain(|id, _| !tasks.contains(id));
    self
      .list
      .send_modify(|list| list.retain(|task| !tasks.contains(&task.id)));
  }
}

#[derive(Clone)]
pub struct Outputs(Arc<Over>);

struct Over {
  most: u64,
  tasks: Mutex<VecDeque<(Weak<Inner>, u32)>>,
}

impl Default for Outputs {
  fn default() -> Self {
    Self::with_room(KEPT_BYTES)
  }
}

impl Outputs {
  pub fn with_room(most: u64) -> Self {
    Self(Arc::new(Over {
      most,
      tasks: Mutex::default(),
    }))
  }

  /// The newest stays even if it is too long by itself, for somebody waits to read it.
  fn keep(&self, chat: &Weak<Inner>, id: u32) {
    let mut tasks = self.0.tasks.lock().unwrap_or_else(PoisonError::into_inner);
    let size = |(chat, id): &(Weak<Inner>, u32)| Some(chat.upgrade()?.known().entries.get(id)?.output.size());
    tasks.push_back((chat.clone(), id));
    tasks.retain(|task| size(task).is_some());
    let mut bytes: u64 = tasks.iter().filter_map(size).sum();
    while bytes > self.0.most && tasks.len() > 1 {
      let Some(first) = tasks.pop_front() else { break };
      bytes -= size(&first).unwrap_or(0).min(bytes);
      if let Some(chat) = first.0.upgrade() {
        chat.forget(&[first.1]);
      }
    }
  }
}

#[derive(Default)]
struct Known {
  last: u32,
  entries: BTreeMap<u32, Entry>,
}

struct Entry {
  output: Arc<Output>,
  stop: CancellationToken,
  input: Option<mpsc::Sender<Typed>>,
  /// For as long as it is not over.
  live: Option<Arc<Live>>,
  heard: HashMap<(String, Option<u32>), Heard>,
  waker: Option<AbortOnDropHandle<()>>,
  let_go_in_turn: Option<u64>,
  /// Dropping it ends the program.
  _keeper: AbortOnDropHandle<()>,
}

#[derive(Clone, Copy, Default)]
struct Heard {
  next: u64,
  end: bool,
}

struct Typed {
  text: String,
  close: bool,
  done: oneshot::Sender<io::Result<()>>,
}

impl Tasks {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn keeping_in(outputs: &Outputs) -> Self {
    Self::hiding(outputs, Arc::default())
  }

  /// Also a secret that is added later, when a command runs already.
  pub fn hiding(outputs: &Outputs, covers: Arc<Covers>) -> Self {
    Self(Arc::new(Inner {
      outputs: outputs.clone(),
      covers,
      ..Inner::default()
    }))
  }

  pub(crate) fn notify_on_end(&self, notify: Arc<Notify>) {
    let _ = self.0.on_end.set(notify);
  }

  pub fn watch(&self) -> watch::Receiver<Vec<Task>> {
    self.0.list.subscribe()
  }

  /// Only the first one hears of anything.
  pub fn tell(&self, listener: Arc<dyn Listener>) {
    let _ = self.0.listener.set(listener);
  }

  /// Does not keep them, unlike a copy.
  pub fn when_told(&self) -> impl Fn(&Who, &OfTask) + Send + Sync + 'static {
    let tasks = Arc::downgrade(&self.0);
    move |who, of| {
      let Some(tasks) = tasks.upgrade() else { return };
      let mut known = tasks.known();
      let is_it = |task: &Task| (task.id, task.begun) == (of.task, of.begun);
      if let Some(end) = of.ended
        && tasks.list.borrow().iter().any(is_it)
        && let Some(entry) = known.entries.get_mut(&of.task)
      {
        let printed = entry.output.printed();
        let heard = entry.heard.entry(reader(who)).or_default();
        heard.end = true;
        // Nobody knows how far it had come if something in it still prints.
        if !end.left_running {
          heard.next = printed;
        }
      }
    }
  }

  pub(crate) fn wakes(&self, id: u32, wake: Wake) -> bool {
    let pattern = match wake {
      Wake::Never => return false,
      Wake::AtItsEnd => None,
      Wake::With(pattern) => Some(pattern),
    };
    let (Some(listener), Some(task)) = (self.0.listener.get(), self.get(id)) else {
      return false;
    };
    let Some(to) = listener.hears_of_tasks_of(&task.who) else {
      return false;
    };
    let mut known = self.known();
    let Some(entry) = known.entries.get_mut(&id) else {
      return false;
    };
    let from = entry.heard.get(&reader(&task.who)).map_or(0, |heard| heard.next);
    let waker = Waker {
      task,
      to,
      output: entry.output.clone(),
      list: self.0.list.subscribe(),
      chat: Arc::downgrade(&self.0),
      listener: listener.clone(),
      pace: Pace::default(),
    };
    entry.waker = Some(AbortOnDropHandle::new(tokio::spawn(waker.wake(pattern, from))));
    true
  }

  /// Also for the moment between the end of a command and the word that somebody gets of it.
  pub fn are_about_to_wake(&self) -> bool {
    let known = self.known();
    let list = self.0.list.borrow();
    let is_stopped = |id: u32| {
      let task = find(&list, id);
      task.is_none_or(|task| matches!(task.state, TaskState::Stopped { .. }))
    };
    let mut wakers = known
      .entries
      .iter()
      .filter_map(|(id, entry)| Some((*id, entry.waker.as_ref()?)));
    wakers.any(|(id, waker)| !waker.is_finished() && !is_stopped(id))
  }

  pub fn get(&self, id: u32) -> Option<Task> {
    find(&self.0.list.borrow(), id).cloned()
  }

  pub async fn output(&self, id: u32, from: u64) -> Option<Printed> {
    // Only this and nothing else, or whoever follows a server would keep it running once the chat is gone.
    let output = self.known().entries.get(&id)?.output.clone();
    let piece = output.next(from).await;
    piece
      .inspect_err(|error| tracing::error!(%error, "the output of a command cannot be read"))
      .ok()
  }

  pub async fn stop(&self, id: u32) -> Result<Task, TaskError> {
    let (stop, not_ended) = {
      let known = self.known();
      let entry = known.entries.get(&id).ok_or(TaskError::Unknown)?;
      (entry.stop.clone(), entry.live.as_deref().map(Live::not_ended))
    };
    stop.cancel();
    let is_over = self.settled(id, TaskState::is_over);
    match not_ended {
      Some(mut not_ended) => tokio::select! {
        biased;
        () = is_over => {}
        Ok(()) = not_ended.changed() => {
          return Err(TaskError::NotEnded(not_ended.borrow().clone().unwrap_or_default()));
        }
        () = sleep(LONGEST_END_OF_TERMINAL) => {
          return Err(TaskError::NotEnded(not_ended.borrow().clone().unwrap_or_default()));
        }
      },
      None => is_over.await,
    }
    self.get(id).ok_or(TaskError::Unknown)
  }

  /// Once all were stopped, for until then a terminal that only works is taken for one that does not end.
  pub(crate) fn terminals_not_ended(&self) -> Option<NotEnded> {
    let known = self.known();
    let left = known.entries.iter().filter_map(|(id, entry)| {
      let names = entry.live.as_ref()?.not_ended().borrow().clone();
      Some((*id, names.unwrap_or_default()))
    });
    NotEnded::of(left)
  }

  pub(crate) async fn stop_let_go(&self, turn: u64) {
    let of_turn: Vec<_> = {
      let known = self.known();
      let entries = known.entries.iter();
      let of_turn = entries.filter(|(_, entry)| entry.let_go_in_turn == Some(turn));
      of_turn.map(|(id, _)| *id).collect()
    };
    join_all(of_turn.into_iter().map(|id| self.stop(id))).await;
  }

  /// Has to be called inside tokio.
  pub(crate) fn start(&self, launch: Launch, order: Order) -> Result<Front, TaskError> {
    let output = Arc::new(Output::new(self.0.covers.clone()).map_err(TaskError::NoRoom)?);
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

    self.make_room();
    let mut known = self.known();
    known.last += 1;
    let id = known.last;
    let covered = |text| self.0.covers.whole().text(text);
    let task = Task {
      id,
      who: order.who,
      call: order.call,
      command: covered(order.command),
      shell: order.shell,
      folder: covered(order.folder),
      description: order.description.map(covered),
      background: order.background,
      begun: now(),
      state: TaskState::Running,
      from_terminal: false,
    };
    self.0.list.send_modify(|list| list.push(task.clone()));
    let stop = CancellationToken::new();
    let keeper = Keeper {
      id,
      program,
      _typing: typing,
      output: output.clone(),
      stop: stop.clone(),
      ends_what_it_leaves: order.ends_what_it_leaves,
      list: self.0.list.clone(),
      chat: Arc::downgrade(&self.0),
      outputs: self.0.outputs.clone(),
    };
    known.entries.insert(
      id,
      Entry {
        output,
        stop,
        input,
        live: None,
        heard: HashMap::new(),
        waker: None,
        let_go_in_turn: None,
        _keeper: AbortOnDropHandle::new(tokio::spawn(keeper.keep())),
      },
    );
    Ok(Front {
      tasks: self.clone(),
      task,
    })
  }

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

  pub(crate) async fn news(&self, id: u32, who: &Who, from_start: bool) {
    if let Some((output, heard)) = self.heard(id, who, from_start) {
      output.more(heard.next).await;
      sleep(BURST).await;
    }
  }

  /// An agent that was told of the end already waits until what the command left running is over too.
  pub(crate) async fn end(&self, id: u32, who: &Who, from_start: bool) {
    if let Some((_, heard)) = self.heard(id, who, from_start) {
      let news = |state: &TaskState| state.is_over() || !heard.end && *state != TaskState::Running;
      self.settled(id, news).await;
    }
  }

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
    if let Some(listener) = self.0.listener.get() {
      listener.needs_no_word(task, Some(who));
    }
    Ok(told)
  }

  /// What was printed or typed in a terminal can hold any secret, also one that could not be read by then.
  pub(crate) async fn cover(&self) -> Result<Cover, String> {
    self.0.covers.cover().await
  }

  pub(crate) async fn read_for_script(&self, id: u32) -> io::Result<String> {
    let output = self.known().entries.get(&id).map(|entry| entry.output.clone());
    match output {
      Some(output) => tokio::task::spawn_blocking(move || output.told_to_a_script())
        .await
        .map_err(io::Error::other)?,
      None => Ok(String::new()),
    }
  }

  fn heard(&self, id: u32, who: &Who, from_start: bool) -> Option<(Arc<Output>, Heard)> {
    let known = self.known();
    let entry = known.entries.get(&id)?;
    let heard = entry.heard.get(&reader(who)).filter(|_| !from_start);
    Some((entry.output.clone(), heard.copied().unwrap_or_default()))
  }

  async fn settled(&self, id: u32, settled: impl Fn(&TaskState) -> bool) {
    let mut list = self.watch();
    // The sender is in here, so this cannot fail.
    let _ = list
      .wait_for(|list| find(list, id).is_none_or(|task| settled(&task.state)))
      .await;
  }

  fn make_room(&self) {
    let too_many: Vec<_> = {
      let list = self.0.list.borrow();
      let over = list.iter().rev().filter(|task| task.state.is_over());
      over.skip(KEPT_TASKS - 1).map(|task| task.id).collect()
    };
    if !too_many.is_empty() {
      self.0.forget(&too_many);
    }
  }

  fn known(&self) -> MutexGuard<'_, Known> {
    self.0.known()
  }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct NotEnded {
  programs: Vec<String>,
  tasks_of_unknown: Vec<u32>,
}

impl NotEnded {
  fn of(left: impl Iterator<Item = (u32, String)>) -> Option<Self> {
    let mut all = Self::default();
    for (task, names) in left {
      match names.is_empty() {
        true => all.tasks_of_unknown.push(task),
        false => all.programs.push(names),
      }
    }
    (all != Self::default()).then_some(all)
  }

  /// The numbers of tasks are told only if all are of one chat, for each chat counts its own.
  pub fn told_of_all(chats: &[Self]) -> Option<Told> {
    if let [one] = chats {
      return Some(one.told());
    }
    let programs: Vec<_> = chats.iter().flat_map(|chat| &chat.programs).cloned().collect();
    let programs = programs.join(", ");
    let are_all_known = chats.iter().all(|chat| chat.tasks_of_unknown.is_empty());
    match (programs.is_empty(), are_all_known) {
      (true, true) => None,
      (true, false) => Some(told!("terminal.not_ended_unknown")),
      (false, true) => Some(told!("terminal.not_ended", programs)),
      (false, false) => Some(told!("terminal.not_ended_and_others", programs)),
    }
  }

  pub fn told(&self) -> Told {
    let programs = self.programs.join(", ");
    let tasks: Vec<_> = self.tasks_of_unknown.iter().map(u32::to_string).collect();
    let tasks = tasks.join(", ");
    match (programs.is_empty(), tasks.is_empty()) {
      (false, true) => told!("terminal.not_ended", programs),
      (false, false) => told!("terminal.not_ended_partly_unknown", programs, tasks),
      (true, _) => told!("terminal.not_ended_in_tasks", tasks),
    }
  }
}

/// Dropping it ends the command, unless that is in the background.
pub(crate) struct Front {
  tasks: Tasks,
  /// As it was when it began.
  pub task: Task,
}

impl Front {
  /// A command that takes longer goes to the background.
  pub async fn wait(&self, at_most: Duration) -> Task {
    self.wait_until_steered(at_most, Steered::default()).await.0
  }

  /// And whether it was let go because the person has steered.
  pub async fn wait_until_steered(&self, at_most: Duration, steered: Steered) -> (Task, bool) {
    let id = self.task.id;
    let (is_settled, turn) = tokio::select! {
      biased;
      () = self.tasks.settled(id, |state| *state != TaskState::Running) => (true, None),
      turn = steered.lets_go_of_command() => (false, Some(turn)),
      () = sleep(at_most) => (false, None),
    };
    if !is_settled {
      if let Some(entry) = self.tasks.known().entries.get_mut(&id) {
        entry.let_go_in_turn = turn;
      }
      change(&self.tasks.0.list, id, |task| task.background |= !task.state.is_over());
    }
    let task = self.tasks.get(id).unwrap_or_else(|| self.task.clone());
    (task, turn.is_some())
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

struct Keeper {
  id: u32,
  program: Watched,
  _typing: Option<AbortOnDropHandle<()>>,
  output: Arc<Output>,
  stop: CancellationToken,
  ends_what_it_leaves: bool,
  list: watch::Sender<Vec<Task>>,
  chat: Weak<Inner>,
  outputs: Outputs,
}

impl Keeper {
  async fn keep(mut self) {
    let stop = self.stop.clone();
    let code = stop.run_until_cancelled(self.over()).await;
    if code.is_none() {
      self.ends().await;
    }
    // Before anybody hears that it is over.
    self.outputs.keep(&self.chat, self.id);
    if let Some(chat) = self.chat.upgrade()
      && let Some(notify) = chat.on_end.get()
    {
      notify.notify_one();
    }
    let at = now();
    change(&self.list, self.id, |task| {
      task.state = match code {
        Some(code) => TaskState::Ended { code, at },
        None => TaskState::Stopped { at },
      }
    });
  }

  async fn ends(&mut self) {
    self.program.end();
    // Whatever has a hand on the pipe from outside does not keep the task alive.
    if timeout(LINGER, self.all_over()).await.is_err() {
      tracing::warn!(task = self.id, "something of a command that was ended is still there");
    }
    self.output.close();
  }

  async fn over(&mut self) -> i32 {
    let code = match self.program.ended().await {
      Ok(status) => status.code().unwrap_or(-1),
      Err(error) => {
        tracing::error!(%error, "how a command ended is not known");
        -1
      }
    };
    let at = now();
    if timeout(MOMENT, self.all_over()).await.is_ok() {
      return code;
    }
    if self.ends_what_it_leaves {
      self.ends().await;
    } else {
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

fn reader(who: &Who) -> (String, Option<u32>) {
  (who.agent.clone(), who.helper)
}

pub(crate) fn now() -> u64 {
  let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
  now.unwrap_or_default().as_millis() as u64
}

#[cfg(test)]
mod tests {
  use std::path::Path;

  use super::*;

  const TOP: &str = if cfg!(windows) { r"C:\" } else { "/" };
  /// It prints three bytes.
  const ECHO: &str = if cfg!(windows) { "echo x" } else { "echo xy" };
  const WAIT: &str = if cfg!(windows) { "pause" } else { "sleep 600" };
  const LINE_END: &str = if cfg!(windows) { "\r\n" } else { "\n" };

  fn shell(script: &str) -> Launch {
    #[cfg(windows)]
    let (shell, runs) = (crate::process::find("cmd").unwrap(), "/c");
    #[cfg(not(windows))]
    let (shell, runs) = ("/bin/sh".into(), "-c");
    Launch::new(shell, Path::new(TOP)).args([runs, script])
  }

  fn start(tasks: &Tasks, script: &str, background: bool) -> Front {
    let launch = shell(script);
    let order = Order {
      who: Who {
        agent: "tester".into(),
        helper_of: None,
        helper: None,
        script: None,
      },
      call: "1".into(),
      command: script.into(),
      shell: "cmd".into(),
      folder: TOP.into(),
      description: None,
      background,
      ends_what_it_leaves: false,
    };
    tasks.start(launch, order).unwrap()
  }

  /// On a busy computer the console goes so late that the command first counts as one that has left something running.
  async fn run(tasks: &Tasks, script: &str) -> u32 {
    let front = start(tasks, script, false);
    let id = front.task.id;
    let over = tasks.settled(id, TaskState::is_over);
    timeout(Duration::from_secs(60), over).await.unwrap();
    let task = tasks.get(id).unwrap();
    assert!(matches!(task.state, TaskState::Ended { code: 0, .. }), "{task:?}");
    id
  }

  fn kept(tasks: &Tasks) -> Vec<u32> {
    tasks.watch().borrow().iter().map(|task| task.id).collect()
  }

  #[test]
  fn terminal_tasks_that_do_not_end_are_told_of_also_if_their_programs_are_not_known() {
    for (left, said) in [
      (
        vec![(1, "a.exe (7)"), (2, "b.exe (8)")],
        "still running: a.exe (7), b.exe (8).",
      ),
      (
        vec![(1, "a.exe (7)"), (2, ""), (4, "")],
        "still running: a.exe (7). What is still running is not known in these background tasks: 2, 4.",
      ),
      (
        vec![(1, ""), (2, "")],
        "Not everything has ended in these background tasks: 1, 2. Which programs are still running is not known.",
      ),
    ] {
      let left = left.into_iter().map(|(task, names)| (task, names.to_owned()));
      let told = NotEnded::of(left).unwrap().told().whole().sentence;
      assert!(told.ends_with(said), "{told}");
    }
    assert_eq!(NotEnded::of(std::iter::empty()), None);

    let chat = |names: &str| NotEnded::of([(1, names.to_owned())].into_iter()).unwrap();
    for (chats, said) in [
      (vec![], None),
      (
        vec![chat("")],
        Some("in these background tasks: 1. Which programs are still running is not known."),
      ),
      (
        vec![chat("a.exe (7)"), chat("b.exe (8)")],
        Some("still running: a.exe (7), b.exe (8)."),
      ),
      (
        vec![chat(""), chat("b.exe (8)")],
        Some("still running: b.exe (8), and others that are not known."),
      ),
      (
        vec![chat(""), chat("")],
        Some("which programs are still running is not known."),
      ),
    ] {
      let told = NotEnded::told_of_all(&chats).map(|told| told.whole().sentence);
      assert_eq!(told.is_some(), said.is_some(), "{told:?}");
      assert!(told.is_none_or(|told| told.ends_with(said.unwrap())), "{said:?}");
    }
  }

  #[tokio::test]
  async fn commands_of_all_chats_keep_so_much_output_together() {
    let outputs = Outputs::with_room(9);
    let [one, other] = [(); 2].map(|()| Tasks::keeping_in(&outputs));
    let runs = start(&one, &format!("{ECHO} && {WAIT}"), true).task.id;
    let echo = async |tasks: &Tasks| _ = run(tasks, ECHO).await;
    for tasks in [&other, &one, &other] {
      echo(tasks).await;
    }
    assert_eq!((kept(&one), kept(&other)), (vec![runs, 2], vec![1, 2]));
    echo(&one).await;
    assert_eq!((kept(&one), kept(&other)), (vec![runs, 2, 3], vec![2]));
    echo(&one).await;
    assert_eq!((kept(&one), kept(&other)), (vec![runs, 3, 4], vec![2]));
    assert!(one.output(2, 0).await.is_none());

    drop(other);
    echo(&one).await;
    assert_eq!(kept(&one), [runs, 3, 4, 5]);
    echo(&one).await;
    assert_eq!(kept(&one), [runs, 4, 5, 6]);
    let long = run(&one, "echo 0123456789").await;
    assert_eq!(kept(&one), [runs, long]);
    assert_eq!(one.output(long, 0).await.unwrap().text, format!("0123456789{LINE_END}"));
    echo(&one).await;
    assert_eq!(kept(&one), [runs, long + 1]);
    one.stop(runs).await.unwrap();
  }

  #[tokio::test]
  async fn commands_that_are_over_make_room_for_others() {
    let tasks = Tasks::new();
    let server = start(&tasks, WAIT, true).task.id;
    let more = KEPT_TASKS as u32 + 5;
    for _ in 0..more {
      run(&tasks, ECHO).await;
    }
    let last = server + more;
    let expected: Vec<_> = [server]
      .into_iter()
      .chain(last - KEPT_TASKS as u32 + 1..=last)
      .collect();
    assert_eq!(kept(&tasks), expected);
    assert!(tasks.output(2, 0).await.is_none());
    assert_eq!(tasks.output(last, 0).await.unwrap().text.trim_end(), &ECHO[5..]);
    tasks.stop(server).await.unwrap();
  }
}
