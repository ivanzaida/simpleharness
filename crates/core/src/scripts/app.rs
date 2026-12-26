//! The module `"app"`, and the thread on which one command runs. What the command asks for goes out of here as plain values, and
//! whoever answers looks again at each of them: a script can do with its side of this what it likes.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc as blocking;
use std::thread::{self, JoinHandle};

use rquickjs::promise::PromiseState;
use rquickjs::{CaughtError, Ctx, Error, Exception, Function, Module, Object, Promise, Value};
use serde::Serialize;
use serde_json::{Value as Json, json};
use tokio::sync::{OwnedSemaphorePermit, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::engine::{APP, Broke, Engine, STACK_OF_ITS_THREAD, Source, Unhandled, broke, default_of, has_only};
use crate::process;

const PARTS: &str = include_str!("app.js");
/// Taken away before anything of the script runs.
const HANDED_OVER: &str = "parts of the module app";
const MOST_CALLS: usize = 5000;
/// Of what waits for its answer, and of answers that wait for the script.
const MOST_BYTES: usize = 64 * 1024 * 1024;
const NOTHING_KEEPS_IT: &str = "The command waits for a promise that nothing keeps, and would do so for ever.";

/// What fails has one of these, by which a script can tell it from the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Code {
  Denied,
  Stopped,
  NotInManifest,
  NotFound,
  Limit,
  Offline,
  /// The file is no text, what is to be replaced is not in it, and the like.
  Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AppError {
  pub code: Code,
  pub words: String,
}

impl AppError {
  pub fn new(code: Code, words: impl Into<String>) -> Self {
    let words = words.into();
    Self { code, words }
  }
}

pub type Answer = Result<Json, AppError>;

#[derive(Debug)]
pub struct Asked {
  id: u64,
  pub what: String,
  pub values: Vec<Json>,
  bytes: Taken,
}

/// Counts until it is dropped.
#[derive(Debug)]
struct Taken {
  all: Arc<AtomicUsize>,
  bytes: usize,
}

impl Taken {
  fn of(all: &Arc<AtomicUsize>, bytes: usize) -> Self {
    all.fetch_add(bytes, Ordering::Relaxed);
    Self {
      all: all.clone(),
      bytes,
    }
  }
}

impl Drop for Taken {
  fn drop(&mut self) {
    self.all.fetch_sub(self.bytes, Ordering::Relaxed);
  }
}

struct Answered {
  id: u64,
  json: String,
  _bytes: Taken,
  _place: Option<OwnedSemaphorePermit>,
}

#[derive(Clone, Debug)]
pub struct Command {
  /// The first one is the command itself.
  pub code: Vec<Source>,
  pub parts: Vec<&'static str>,
  /// `args`, `chat` and `project`, as `app.js` takes them.
  pub given: Json,
}

/// Dropping it ends the command.
pub struct Running {
  asks: mpsc::UnboundedReceiver<Asked>,
  answers: Option<blocking::Sender<Answered>>,
  ended: oneshot::Receiver<Result<(), Broke>>,
  stop: CancellationToken,
  thread: Option<JoinHandle<()>>,
}

pub enum News {
  Asks(Asked),
  Ended(Result<(), Broke>),
}

impl Running {
  pub fn begin(command: Command) -> std::io::Result<Self> {
    let (asks, asked) = mpsc::unbounded_channel();
    let (answers, answered) = blocking::channel();
    let (end, ended) = oneshot::channel();
    let stop = CancellationToken::new();
    let stopped = stop.clone();
    let thread = thread::Builder::new()
      .name("command in JavaScript".into())
      .stack_size(STACK_OF_ITS_THREAD);
    let thread = thread.spawn(move || {
      let line = Line {
        asks,
        answers: RefCell::new(Answers {
          coming: answered,
          here: VecDeque::new(),
        }),
        bytes: Arc::default(),
        calls: Cell::new(0),
        open: Cell::new(0),
        stop: stopped,
      };
      // Whoever was to hear it can be gone.
      let _ = end.send(play(&command, Rc::new(line)));
    })?;
    Ok(Self {
      asks: asked,
      answers: Some(answers),
      ended,
      stop,
      thread: Some(thread),
    })
  }

  pub async fn next(&mut self) -> News {
    tokio::select! {
      biased;
      Some(asked) = self.asks.recv() => News::Asks(asked),
      ended = &mut self.ended => News::Ended(ended.unwrap_or_else(|_| {
        Err(Broke::with("A fault in simpleharness has ended the command."))
      })),
    }
  }

  /// `place` is let go of once the command has the answer, so that not too many of them wait for it.
  pub fn answer(&self, asked: Asked, answer: Answer, place: Option<OwnedSemaphorePermit>) {
    let json = match answer {
      Ok(value) => json!({"value": value}),
      Err(error) => json!({"wrong": error}),
    };
    let json = json.to_string();
    let answered = Answered {
      id: asked.id,
      _bytes: Taken::of(&asked.bytes.all, json.len()),
      _place: place,
      json,
    };
    if let Some(answers) = &self.answers {
      let _ = answers.send(answered);
    }
  }
}

impl Drop for Running {
  /// The engine looks for this every few thousand steps, and one that waits for an answer wakes up at once. Within one long step
  /// of its own, such as a search in a text of 30 MB, it does not look, and nothing can end it there. It does no harm any more,
  /// for nobody hears it, and leaves the computer to all others.
  fn drop(&mut self) {
    self.stop.cancel();
    self.answers = None;
    if let Some(thread) = self.thread.take().filter(|thread| !thread.is_finished()) {
      process::let_others_go_first(&thread);
    }
  }
}

struct Answers {
  coming: blocking::Receiver<Answered>,
  here: VecDeque<Answered>,
}

struct Line {
  asks: mpsc::UnboundedSender<Asked>,
  answers: RefCell<Answers>,
  bytes: Arc<AtomicUsize>,
  calls: Cell<usize>,
  open: Cell<usize>,
  stop: CancellationToken,
}

impl Line {
  /// The error is the one of the script, as JSON.
  fn send(&self, id: u64, what: String, json: &str) -> Result<(), String> {
    let refused = |words: String| {
      let error = AppError::new(Code::Limit, words);
      Err(json!(error).to_string())
    };
    self.calls.set(self.calls.get() + 1);
    if self.calls.get() > MOST_CALLS {
      return refused(format!(
        "A command can use the parts of `app` {MOST_CALLS} times in one run."
      ));
    }
    if self.bytes.load(Ordering::Relaxed) + json.len() > MOST_BYTES {
      let megabytes = MOST_BYTES >> 20;
      return refused(format!(
        "More than {megabytes} MB are on their way at once. Wait for some of it first."
      ));
    }
    let Ok(values) = serde_json::from_str(json) else {
      let error = AppError::new(
        Code::Failed,
        "A text in this has half a character, and cannot be handed on.",
      );
      return Err(json!(error).to_string());
    };
    let bytes = Taken::of(&self.bytes, json.len());
    // Without a listener the command is over, and the next look for a stop ends it.
    let _ = self.asks.send(Asked {
      id,
      what,
      values,
      bytes,
    });
    Ok(())
  }

  /// `None` once nobody answers any more.
  fn next(&self) -> Option<Answered> {
    let mut answers = self.answers.borrow_mut();
    match answers.here.pop_front() {
      Some(answered) => Some(answered),
      None => answers.coming.recv().ok(),
    }
  }

  fn answer_to(&self, id: u64) -> Option<Answered> {
    let mut answers = self.answers.borrow_mut();
    loop {
      let answered = answers.coming.recv().ok()?;
      if answered.id == id {
        return Some(answered);
      }
      answers.here.push_back(answered);
    }
  }
}

/// Of a call for whose answer the script stands still. The others count from 1.
const AT_ONCE: u64 = 0;

fn play(command: &Command, line: Rc<Line>) -> Result<(), Broke> {
  let failed = |error: Error| Broke::with(format!("The engine for commands did not start: {error}."));
  let stop = line.stop.clone();
  let engine = Engine::new(move || stop.is_cancelled()).map_err(failed)?;
  let unhandled = Unhandled::of(&engine.runtime);
  has_only(&engine.runtime, &command.code);
  engine.context.with(|ctx| match run(&ctx, command, &line) {
    Err(Halt::Engine(error)) => Err(broke(&ctx, CaughtError::from_error(&ctx, error))),
    Err(Halt::Broke(broke)) => Err(broke),
    Ok(()) => unhandled.first().map_or(Ok(()), Err),
  })
}

enum Halt {
  Engine(Error),
  Broke(Broke),
}

impl From<Error> for Halt {
  fn from(error: Error) -> Self {
    Self::Engine(error)
  }
}

fn run<'js>(ctx: &Ctx<'js>, command: &Command, line: &Rc<Line>) -> Result<(), Halt> {
  let host = Object::new(ctx.clone())?;
  let asks = {
    let line = line.clone();
    move |id: f64, what: String, json: String| {
      let sent = line.send(id as u64, what, &json);
      line.open.set(line.open.get() + usize::from(sent.is_ok()));
      sent.err()
    }
  };
  host.set("asks", Function::new(ctx.clone(), asks)?)?;
  let now = {
    let line = line.clone();
    move |ctx: Ctx<'js>, what: String, json: String| -> rquickjs::Result<String> {
      if let Err(wrong) = line.send(AT_ONCE, what, &json) {
        return Ok(format!("{{\"wrong\":{wrong}}}"));
      }
      let answered = line.answer_to(AT_ONCE);
      answered
        .map(|answered| answered.json)
        .ok_or_else(|| Exception::throw_message(&ctx, "The command was stopped."))
    }
  };
  host.set("now", Function::new(ctx.clone(), now)?)?;

  let make: Function = ctx.eval(PARTS)?;
  let made: Object = make.call((host, ctx.json_parse(command.given.to_string())?))?;
  let settle: Function = made.get("settle")?;
  let globals = ctx.globals();
  globals.set(HANDED_OVER, made.get::<_, Object>("exports")?)?;
  let parts = command.parts.join(", ");
  let app = format!("const {{ {parts} }} = globalThis[\"{HANDED_OVER}\"]; export {{ {parts} }};");
  Module::evaluate(ctx.clone(), APP, app)?.finish::<()>()?;
  globals.remove(HANDED_OVER)?;

  let waits = Waits { ctx, line, settle };
  let Source { name, text } = &command.code[0];
  let (module, loaded) = Module::declare(ctx.clone(), name.as_str(), text.as_str())?.eval()?;
  waits.for_promise(&loaded)?;
  let Some(begins) = default_of(&module)? else {
    return Err(Halt::Broke(Broke {
      file: Some(name.clone()),
      ..Broke::with("Its `export default` is no function.")
    }));
  };
  let value: Value = begins.call(())?;
  if let Some(promise) = value.into_promise() {
    waits.for_promise(&promise)?;
  }
  waits.for_all_that_is_open()
}

struct Waits<'a, 'js> {
  ctx: &'a Ctx<'js>,
  line: &'a Line,
  settle: Function<'js>,
}

impl<'js> Waits<'_, 'js> {
  fn for_promise(&self, promise: &Promise<'js>) -> Result<(), Halt> {
    loop {
      self.do_what_is_due()?;
      if promise.state() != PromiseState::Pending {
        return Ok(promise.result::<Value>().transpose().map(drop)?);
      }
      if self.line.open.get() == 0 {
        return Err(Halt::Broke(Broke::with(NOTHING_KEEPS_IT)));
      }
      self.for_one()?;
    }
  }

  /// Of what the command has begun and has not waited for itself, such as a last `chat.send`.
  fn for_all_that_is_open(&self) -> Result<(), Halt> {
    self.do_what_is_due()?;
    while self.line.open.get() > 0 {
      self.for_one()?;
      self.do_what_is_due()?;
    }
    Ok(())
  }

  fn for_one(&self) -> Result<(), Halt> {
    let answered = self.line.next();
    let answered = answered.ok_or_else(|| Halt::Broke(Broke::with("The command was stopped.")))?;
    self.line.open.set(self.line.open.get() - 1);
    Ok(self.settle.call((answered.id as f64, &*answered.json))?)
  }

  fn do_what_is_due(&self) -> Result<(), Halt> {
    match self.ctx.drain_jobs() {
      Ok(()) => Ok(()),
      Err(error) => Err(Halt::Engine(self.ctx.throw(error.into_value(self.ctx)?))),
    }
  }
}
