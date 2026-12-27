use std::any::Any;
use std::io::{self, Write};
use std::panic::{self, AssertUnwindSafe, catch_unwind};
use std::process::exit;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use simpleharness_link::on_screen;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::UI::HiDpi::{
  AreDpiAwarenessContextsEqual, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetThreadDpiAwarenessContext,
  SetProcessDpiAwarenessContext,
};

use super::script::Scripts;
use super::{Act, Call, Did, End, Look, News, Order, Refused, Run, Runner, Stop, Trouble, Why, Wish, World, act, look};
use crate::process::leave_no_crash_report;

const STACK: usize = 8 * 1024 * 1024;
/// For the last key to be lifted. An action looks at [`Stop`] before each one.
const FAREWELL: Duration = Duration::from_secs(2);

pub type Play = Box<dyn FnMut(Run, &Call) -> End>;

struct ThisComputer;

impl World for ThisComputer {
  fn look(&self) -> Result<Box<dyn Look>, Trouble> {
    look::begin()
  }

  fn act(&self, call: &Call) -> Result<Box<dyn Act>, Trouble> {
    act::begin(call)
  }
}

pub fn serve() -> ! {
  serve_with(|| {
    let mut scripts = Scripts::new(Box::new(ThisComputer));
    Box::new(move |run, call| scripts.run(run, call))
  })
}

/// `begin` is called on the thread on which everything then stays.
pub fn serve_with(begin: impl FnOnce() -> Play + Send + 'static) -> ! {
  leave_no_crash_report();
  // What broke may be a piece of what a window shows, and it is nobody's to see.
  panic::set_hook(Box::new(|info| {
    if let Some(place) = info.location() {
      eprintln!("It broke in {place}.");
    }
  }));
  if let Err(why) = prepare() {
    end_with(&why);
  }

  let talk = Arc::new(Talk::default());
  let (runs, orders) = mpsc::channel();
  let player = talk.clone();
  let playing = thread::Builder::new().stack_size(STACK).spawn(move || {
    let done: Result<(), Box<dyn Any + Send>> = catch_unwind(AssertUnwindSafe(|| play(begin(), &player, &orders)));
    exit(if done.is_ok() { 0 } else { 1 });
  });
  if let Err(error) = playing {
    end_with(&format!("It got no thread for the scripts: {error}."));
  }
  for line in io::stdin().lines() {
    let Ok(line) = line else { break };
    match serde_json::from_str(&line) {
      Ok(Order::Run(run)) => drop(runs.send(*run)),
      Ok(Order::Answer(answer)) => talk.answer(answer),
      Ok(Order::Watched(is_watched)) => talk.watched(is_watched),
      Err(error) => end_with(&format!("It got an order that it does not know: {error}.")),
    }
  }
  drop(runs);
  talk.hang_up();
  thread::sleep(FAREWELL);
  exit(0)
}

fn end_with(why: &str) -> ! {
  eprintln!("{why}");
  exit(1)
}

fn prepare() -> Result<(), String> {
  // SAFETY: both only set how this process works, and nothing was asked of Windows before that would depend on it.
  unsafe {
    let set = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    if !AreDpiAwarenessContextsEqual(
      GetThreadDpiAwarenessContext(),
      DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    )
    .as_bool()
    {
      let why = set.err().map(|error| error.to_string()).unwrap_or_default();
      return Err(format!("It cannot see each monitor in its own scale: {why}"));
    }
    // With this every thread that says nothing of COM is in the apartment for many threads, as UI Automation wants it.
    CoIncrementMTAUsage().map_err(|error| format!("Windows does not let it use COM: {error}"))?;
  }
  Ok(())
}

fn play(mut play: Play, talk: &Arc<Talk>, runs: &Receiver<Run>) {
  talk.say(&News::Ready);
  for run in runs {
    let stop = Stop::after(run.limit);
    if !talk.begin(&stop) {
      return;
    }
    let call = Call::new(stop, Rc::new(Line(talk.clone())));
    let end = play(run, &call);
    talk.say(&News::End(end));
  }
}

struct Line(Arc<Talk>);

impl Runner for Line {
  fn may(&self, wish: &Wish) -> Result<(), Trouble> {
    let Some(answer) = self.0.ask() else {
      return Err(Trouble::Stopped(Why::Gone));
    };
    self.0.say(&News::Asks(wish.clone()));
    match answer.recv() {
      Ok(answer) => answer.map_err(|Refused { why, decision }| match decision {
        Some(decision) => Trouble::Denied { why, decision },
        None => Trouble::Refused(why),
      }),
      Err(_) => Err(Trouble::Stopped(Why::Gone)),
    }
  }

  fn did(&self, did: &Did) {
    self.0.say(&News::Did(did.clone()));
  }

  fn parts_us(&self, parts: &std::collections::BTreeMap<String, u64>) {
    self.0.say(&News::PartsUs(parts.clone()));
  }

  fn does(&self, act: &on_screen::Act) {
    self.0.say(&News::Does(act.clone()));
  }

  fn is_watched(&self) -> bool {
    self.0.state().is_watched == Some(true)
  }

  fn has_lost_sight(&self) -> bool {
    self.0.state().is_watched == Some(false)
  }
}

#[derive(Default)]
struct Talk(Mutex<State>);

#[derive(Default)]
struct State {
  hung_up: bool,
  /// `None` until the runner has said anything about it.
  is_watched: Option<bool>,
  stop: Option<Stop>,
  /// Only while somebody waits for an answer. So one that nobody has asked for is not taken for that to the next question.
  waits: Option<Sender<Result<(), Refused>>>,
}

impl Talk {
  fn say(&self, news: &News) {
    let line = serde_json::to_string(news).expect("what we say has only texts for keys");
    let mut out = io::stdout().lock();
    if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
      drop(out);
      self.hang_up();
    }
  }

  fn begin(&self, stop: &Stop) -> bool {
    let mut state = self.state();
    stop.watched(state.is_watched != Some(false));
    state.stop = Some(stop.clone());
    !state.hung_up
  }

  fn watched(&self, watched: bool) {
    let mut state = self.state();
    if let Some(stop) = &state.stop {
      stop.watched(watched);
    }
    state.is_watched = Some(watched);
  }

  fn ask(&self) -> Option<Receiver<Result<(), Refused>>> {
    let mut state = self.state();
    let (waits, answer) = mpsc::channel();
    state.waits = Some(waits);
    (!state.hung_up).then_some(answer)
  }

  fn answer(&self, answer: Result<(), Refused>) {
    if let Some(waits) = self.state().waits.take() {
      let _ = waits.send(answer);
    }
  }

  fn hang_up(&self) {
    let mut state = self.state();
    state.hung_up = true;
    state.waits = None;
    if let Some(stop) = &state.stop {
      stop.now(Why::Gone);
    }
  }

  fn state(&self) -> MutexGuard<'_, State> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}
