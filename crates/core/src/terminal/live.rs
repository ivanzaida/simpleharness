use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use simpleharness_link::terminal::{Input, Look, Runs, Size, TerminalId, Types, View, marked};
use tokio::sync::{Notify, watch};
use tokio::task::spawn_blocking;
use tokio::time::{sleep, timeout};
use tokio_util::task::AbortOnDropHandle;

use super::keyboard::{Arrives, Keyboard, NotTyped, keyboard};
use super::keys::Strokes;
use super::screen::{Passage, Screen};
use super::{Console, Ending, Held, Program, Shell, StartError, Started, counted, environment, runs, start};

const LOOKS_EVERY: Duration = Duration::from_millis(500);
const LOOKS_AT_REST: Duration = Duration::from_secs(5);
/// A program that prints nothing is seen only if somebody still looks a while after the last key.
const IS_ACTIVE: Duration = Duration::from_secs(3);
const SETTLES_EVERY: Duration = Duration::from_millis(10);
const LAST_WORDS: Duration = Duration::from_secs(2);
/// What answers a key has mostly begun by then, and is over once nothing came for so long.
const IS_QUIET: Duration = Duration::from_millis(500);
/// Something that prints all the time is never quiet.
const LONGEST_MOMENT: Duration = Duration::from_secs(3);

pub type Leaves = Arc<dyn Fn(Vec<(u32, u64)>) -> BoxFuture<'static, ()> + Send + Sync>;

/// Dropping it ends it.
pub struct Live {
  pub id: TerminalId,
  pub shell: String,
  pub folder: String,
  console: Arc<Console>,
  shared: Arc<Shared>,
  wanted: Mutex<Size>,
  resizing: tokio::sync::Mutex<()>,
  looking: tokio::sync::Mutex<()>,
  runs: watch::Sender<Runs>,
  shown: Mutex<Option<Held>>,
  stands: watch::Sender<Stands>,
  leaves: Leaves,
  /// Sent after each try that fails, also with the same names.
  not_ended: watch::Sender<Option<String>>,
  is_only_for_the_person: AtomicBool,
  tasks: Mutex<Vec<AbortOnDropHandle<()>>>,
}

/// Not the console, for it ends only once nobody has it, and these wait for its end.
struct Shared {
  screen: Mutex<Screen>,
  changes: watch::Sender<()>,
  keyboard: Keyboard,
  active: Mutex<Instant>,
  stirs: Notify,
  settles: Notify,
  is_closed: watch::Sender<bool>,
  ended: watch::Sender<Option<Option<i32>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stands {
  Free,
  Moves,
  Ends,
}

/// For as long as it is there, nobody ends the terminal because what ran in it is over.
pub struct Move(Arc<Live>);

impl Drop for Move {
  fn drop(&mut self) {
    self.0.stands.send_replace(Stands::Free);
  }
}

impl Live {
  /// Blocks, and has to be called inside tokio.
  pub fn start(
    id: TerminalId,
    shell: Option<Shell>,
    folder: &str,
    size: Size,
    leaves: Leaves,
  ) -> Result<Arc<Self>, StartError> {
    let size = size.within_a_screen();
    let Started {
      console,
      shell,
      output,
      input,
      ending,
    } = start(shell, Path::new(folder), &environment(), size)?;
    let (keyboard, writes) = keyboard();
    let shared = Arc::new(Shared {
      screen: Mutex::new(Screen::new(size)),
      changes: watch::Sender::new(()),
      keyboard,
      active: Mutex::new(Instant::now()),
      stirs: Notify::new(),
      settles: Notify::new(),
      is_closed: watch::Sender::new(false),
      ended: watch::Sender::new(None),
    });
    let live = Arc::new(Self {
      id,
      shell,
      folder: folder.into(),
      console: Arc::new(console),
      shared: shared.clone(),
      wanted: Mutex::new(size),
      resizing: tokio::sync::Mutex::default(),
      looking: tokio::sync::Mutex::default(),
      runs: watch::Sender::new(Runs::Unknown),
      shown: Mutex::default(),
      stands: watch::Sender::new(Stands::Free),
      leaves,
      not_ended: watch::Sender::default(),
      is_only_for_the_person: AtomicBool::new(false),
      tasks: Mutex::default(),
    });
    let (reads, waits) = (shared.clone(), shared.clone());
    begin("what a terminal prints", move || reads.read(output))?;
    begin("what is typed into a terminal", move || writes.write(input))?;
    begin("the end of a shell", move || waits.wait(ending))?;
    let tasks = [
      tokio::spawn(keep_looking(Arc::downgrade(&live), shared.clone())),
      tokio::spawn(async move { shared.settle().await }),
    ];
    locked(&live.tasks).extend(tasks.map(AbortOnDropHandle::new));
    Ok(live)
  }

  pub fn size(&self) -> Size {
    *locked(&self.wanted)
  }

  /// Of several at the same time only the last one is done.
  pub async fn resize(&self, size: Size) {
    let size = size.within_a_screen();
    *locked(&self.wanted) = size;
    let _one = self.resizing.lock().await;
    {
      let mut screen = self.shared.screen();
      if self.size() != size || screen.size() == size {
        return;
      }
      // With the screen in hand, so that nothing printed in the new size is taken for the old one.
      match self.console.resize(size) {
        Ok(prints_again) => screen.resize(size, prints_again),
        Err(error) => {
          tracing::warn!(%error, "a terminal keeps its size");
          *locked(&self.wanted) = screen.size();
          return;
        }
      }
    }
    self.shared.changed();
    self.shared.settles.notify_one();
    while self.shared.screen().is_waiting() {
      sleep(SETTLES_EVERY).await;
    }
  }

  pub fn types(&self, input: Input) {
    let text = match input {
      Input::Typed(text) => text,
      Input::Pasted(text) => marked(&text, self.shared.screen().marks_pasted()),
    };
    self.shared.types(text);
    self.shared.stir();
  }

  pub fn presses(&self, strokes: &Strokes) -> Result<Arrives, NotTyped> {
    let codes = strokes.codes(self.shared.screen().arrows_of_program());
    let arrives = self.shared.keyboard.types_for_agent(codes)?;
    self.shared.stir();
    Ok(arrives)
  }

  /// From here on no key of an agent gets in, not even one that waits already.
  pub fn goes_to_background(&self) {
    self.shared.keyboard.goes_to_background();
  }

  pub fn is_back(&self) {
    self.shared.keyboard.is_back();
  }

  pub fn changes(&self) -> watch::Receiver<()> {
    self.shared.changes.subscribe()
  }

  /// `changes` from before what is waited for.
  pub async fn until_quiet(&self, mut changes: watch::Receiver<()>) {
    let quiet = async { while let Ok(Ok(())) = timeout(IS_QUIET, changes.changed()).await {} };
    let _ = timeout(LONGEST_MOMENT, quiet).await;
  }

  /// With the codes for its colours. Without `lines` it is what the screen shows.
  pub async fn reads(&self, lines: Option<usize>) -> Passage {
    while self.shared.screen().is_waiting() {
      sleep(SETTLES_EVERY).await;
    }
    self.shared.screen().passage(lines)
  }

  pub async fn view(&self, look: Look) -> View {
    let mut changes = self.shared.changes.subscribe();
    loop {
      changes.borrow_and_update();
      let view = self.shared.screen().view(look);
      if let Some(view) = view {
        return view;
      }
      // The sender is in here, so this cannot fail.
      let _ = changes.changed().await;
    }
  }

  pub fn runs(&self) -> watch::Receiver<Runs> {
    self.runs.subscribe()
  }

  /// What is so now, and not what was so at the last look.
  pub async fn looks(&self) -> Runs {
    let _one = self.looking.lock().await;
    let console = self.console.clone();
    let found = spawn_blocking(move || console.running()).await;
    let now = match found {
      Ok(Ok(programs)) => {
        if let Some(first) = counted(&programs).first() {
          *locked(&self.shown) = Some(first.held.clone());
        }
        runs(&programs)
      }
      // A shell that is gone can no longer be asked for its console, and nothing was left of it.
      _ if self.shared.ended.borrow().is_some() && *self.stands.borrow() == Stands::Ends => Runs::Nothing,
      _ => Runs::Unknown,
    };
    self.runs.send_if_modified(|runs| {
      let is_new = *runs != now;
      runs.clone_from(&now);
      is_new
    });
    now
  }

  pub fn code(&self) -> Option<i32> {
    locked(&self.shown).as_ref()?.code()
  }

  pub fn is_shell_over(&self) -> bool {
    self.shared.ended.borrow().is_some()
  }

  pub async fn shell_ended(&self) -> Option<i32> {
    let mut ended = self.shared.ended.subscribe();
    // As above.
    let ended = ended.wait_for(Option::is_some).await;
    ended.ok().and_then(|code| code.flatten())
  }

  /// `None` if it ends, or somebody else moves it.
  pub fn moves(self: &Arc<Self>) -> Option<Move> {
    self.passes_to(Stands::Moves, Stands::Free).then(|| Move(self.clone()))
  }

  /// Whoever moves it goes before. An error names what is still there, and then it is as if nobody had asked.
  pub async fn ends(&self) -> Result<(), Vec<Program>> {
    while !self.passes_to(Stands::Ends, Stands::Free) && *self.stands.borrow() != Stands::Ends {
      let _ = self
        .stands
        .subscribe()
        .wait_for(|stands| *stands != Stands::Moves)
        .await;
    }
    let console = self.console.clone();
    let ended = spawn_blocking(move || console.end()).await;
    let ended = ended.unwrap_or_else(|_| Err(Vec::new()));
    match &ended {
      Ok(()) => {
        let mut is_closed = self.shared.is_closed.subscribe();
        let _ = timeout(LAST_WORDS, is_closed.wait_for(|closed| *closed)).await;
        self.runs.send_replace(Runs::Nothing);
      }
      Err(left) => {
        let names = names(left);
        tracing::error!(left = names, "programs of a terminal do not end");
        (self.leaves)(left.iter().map(|program| (program.number, program.since)).collect()).await;
        self.stands.send_replace(Stands::Free);
        self.not_ended.send_replace(Some(names));
      }
    }
    ended
  }

  pub fn not_ended(&self) -> watch::Receiver<Option<String>> {
    self.not_ended.subscribe()
  }

  pub fn who_types(&self) -> Types {
    match self.is_only_for_the_person.load(Ordering::Relaxed) {
      true => Types::OnlyThePerson,
      false => Types::All,
    }
  }

  pub fn lets(&self, types: &Types) {
    let is_only_for_the_person = *types == Types::OnlyThePerson;
    self
      .is_only_for_the_person
      .store(is_only_for_the_person, Ordering::Relaxed);
    if is_only_for_the_person {
      self.shared.keyboard.is_taken_over();
    }
  }

  pub fn begins_transcript(&self) -> u64 {
    self.shared.screen().begins_transcript()
  }

  pub fn told(&self, transcript: u64, everything: bool) -> String {
    self.shared.screen().told(transcript, everything)
  }

  pub fn ends_transcript(&self) {
    self.shared.screen().ends_transcript();
  }

  fn passes_to(&self, to: Stands, from: Stands) -> bool {
    self.stands.send_if_modified(|stands| {
      let passes = *stands == from;
      if passes {
        *stands = to;
      }
      passes
    })
  }
}

impl Drop for Live {
  fn drop(&mut self) {
    // It can take seconds, and this can be a thread on which others work.
    let console = self.console.clone();
    thread::spawn(move || drop(console));
  }
}

impl Shared {
  fn screen(&self) -> MutexGuard<'_, Screen> {
    locked(&self.screen)
  }

  fn changed(&self) {
    self.changes.send_replace(());
  }

  fn types(&self, text: String) {
    self.keyboard.types(text);
  }

  fn stir(&self) {
    *locked(&self.active) = Instant::now();
    self.stirs.notify_one();
  }

  fn read(&self, mut output: File) {
    let mut buffer = vec![0; 64 * 1024];
    loop {
      match output.read(&mut buffer) {
        Ok(0) => break,
        Ok(read) => {
          let (answers, is_waiting) = {
            let mut screen = self.screen();
            (screen.print(&buffer[..read]), screen.is_waiting())
          };
          if !answers.is_empty() {
            self.types(answers);
          }
          if is_waiting {
            self.settles.notify_one();
          }
          self.changed();
          self.stir();
        }
        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
        Err(error) => {
          tracing::warn!(%error, "what a terminal prints cannot be read any more");
          break;
        }
      }
    }
    self.is_closed.send_replace(true);
  }

  fn wait(&self, ending: Ending) {
    let code = ending.wait();
    self.ended.send_replace(Some(code));
    self.stir();
  }

  async fn settle(&self) {
    loop {
      self.settles.notified().await;
      while self.screen().is_waiting() {
        sleep(SETTLES_EVERY).await;
        let answers = self.screen().settle();
        if !answers.is_empty() {
          self.types(answers);
        }
      }
      self.changed();
    }
  }
}

async fn keep_looking(live: Weak<Live>, shared: Arc<Shared>) {
  loop {
    let now = match live.upgrade() {
      Some(live) => live.looks().await,
      None => return,
    };
    match now == Runs::Nothing && locked(&shared.active).elapsed() > IS_ACTIVE {
      true => _ = timeout(LOOKS_AT_REST, shared.stirs.notified()).await,
      false => sleep(LOOKS_EVERY).await,
    }
  }
}

fn begin(name: &str, what: impl FnOnce() + Send + 'static) -> io::Result<()> {
  thread::Builder::new().name(name.into()).spawn(what).map(drop)
}

/// Without what was given to them, for that can be a secret.
pub fn names(programs: &[Program]) -> String {
  let name = |program: &Program| {
    let command = program.command.trim_start();
    let file = match command.strip_prefix('"') {
      Some(quoted) => quoted.split('"').next(),
      None => command.split_whitespace().next(),
    };
    let name = file.unwrap_or_default().rsplit(['/', '\\']).next().unwrap_or_default();
    format!("{name} ({})", program.number)
  };
  programs.iter().map(name).collect::<Vec<_>>().join(", ")
}

fn locked<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
  what.lock().unwrap_or_else(PoisonError::into_inner)
}
