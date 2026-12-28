use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use rquickjs::context::EvalOptions;
use rquickjs::context::intrinsic::{
  Date, Eval, Json, MapSet, Promise as Promises, Proxy, RegExp, RegExpCompiler, TypedArrays, WeakRef,
};
use rquickjs::function::{Constructor, Rest, This};
use rquickjs::{
  Array, CatchResultExt, CaughtError, Context, Ctx, Error, Exception, Function, IntoJs, Object, Promise, Runtime, Value,
};
use serde_json::Value as Given;

use super::answer::Failure;
use super::session::{Gave, Session};
use super::words::{Reader, STEPS};
use crate::hands::look::text::what_fits;
use crate::hands::{Trouble, Why};

/// Without what reaches out of the engine or tells the time to the nanosecond.
type Language = (
  Date,
  Eval,
  RegExpCompiler,
  RegExp,
  Json,
  Proxy,
  MapSet,
  TypedArrays,
  Promises,
  WeakRef,
);
type Shared = Rc<RefCell<Session>>;
type Memory = Result<Option<Given>, String>;

const MOST_MEMORY: usize = 64 * 1024 * 1024;
const MOST_STACK: usize = 256 * 1024;
/// It travels with every call.
const MOST_KEPT: usize = 256 * 1024;
const FILE: &str = "script.js";
/// With all that stands near a control that has another number.
const LONGEST_ERROR: usize = 4000;

enum Halt {
  Trouble(Trouble),
  Engine(Error),
}

impl From<Trouble> for Halt {
  fn from(trouble: Trouble) -> Self {
    Self::Trouble(trouble)
  }
}

impl From<Error> for Halt {
  fn from(error: Error) -> Self {
    Self::Engine(error)
  }
}

pub fn run(session: &Shared, code: &str, memory: &Given) -> (Option<Failure>, Memory) {
  play(session, code, memory).unwrap_or_else(|error| {
    let failure = Failure {
      at: None,
      refusal: None,
      why: format!("The engine for scripts did not start: {error}."),
    };
    (Some(failure), Ok(None))
  })
}

/// Each script has an engine of its own, so nothing is left in it for another agent.
fn play(session: &Shared, code: &str, memory: &Given) -> rquickjs::Result<(Option<Failure>, Memory)> {
  let unhandled = Rc::new(Unhandled::default());
  let runtime = Runtime::new()?;
  runtime.set_memory_limit(MOST_MEMORY);
  runtime.set_max_stack_size(MOST_STACK);
  let stop = session.borrow().call.stop.clone();
  runtime.set_interrupt_handler(Some(Box::new(move || stop.check().is_err())));
  let context = Context::builder().with::<Language>().build(&runtime)?;
  let hears = unhandled.clone();
  runtime.set_host_promise_rejection_tracker(Some(Box::new(move |_, promise, reason, is_handled| {
    hears.hear(&promise, reason, is_handled);
  })));
  context.with(|ctx| {
    offer(&ctx, session, memory)?;
    // Keep the original methods private even if a script replaces WeakMap.prototype.get or set.
    let new: Constructor = ctx.globals().get("WeakMap")?;
    let ids: Object = new.construct(())?;
    for method in ["get", "set"] {
      ids.set(method, ids.get::<_, Function>(method)?)?;
    }
    ctx.store_userdata(ids).expect("no script is running yet");
    let ended = eval(&ctx, code).and_then(|value| {
      if !value.is_undefined() && !value.is_null() {
        show(&ctx, session, value).map_err(|halt| match halt {
          Halt::Engine(error) => error,
          Halt::Trouble(trouble) => Exception::throw_message(&ctx, &trouble.to_string()),
        })?;
      }
      Ok(())
    });
    let failure = match ended.catch(&ctx) {
      Err(error) => Some(failure(&ctx, error)),
      Ok(()) => unhandled.0.borrow_mut().drain(..).next().map(|(_, failure)| failure),
    };
    ctx.remove_userdata::<Object>().expect("the script has ended");
    Ok((failure, kept(&ctx)))
  })
}

fn eval<'js>(ctx: &Ctx<'js>, code: &str) -> rquickjs::Result<Value<'js>> {
  let mut options = EvalOptions::default();
  // Models leave out a `let` now and then.
  options.strict = false;
  options.filename = Some(FILE.into());
  // On the first line of the script, so that its lines keep their numbers.
  let promise: Promise = ctx.eval_with_options(format!("(async () => {{{code}\n}})()"), options)?;
  let value = promise.finish::<Value>()?;
  // Of a script that ends with `main()` and does not wait for it.
  match ctx.drain_jobs() {
    Ok(()) => Ok(value),
    Err(error) => Err(ctx.throw(error.into_value(ctx)?)),
  }
}

/// A function that nobody waited for can fail without a word.
#[derive(Default)]
struct Unhandled(RefCell<Vec<(u64, Failure)>>);

impl Unhandled {
  const MOST: usize = 100;

  fn hear<'js>(&self, promise: &Value<'js>, reason: Value<'js>, is_handled: bool) {
    let mut id = DefaultHasher::new();
    promise.hash(&mut id);
    let id = id.finish();
    if is_handled {
      let mut all = self.0.borrow_mut();
      // The last, for the place of a promise that is gone is taken by another.
      if let Some(at) = all.iter().rposition(|(other, _)| *other == id) {
        all.remove(at);
      }
      return;
    }
    let ctx = reason.ctx().clone();
    let error = match reason.as_object().cloned().and_then(Exception::from_object) {
      Some(error) => CaughtError::Exception(error),
      None => CaughtError::Value(reason),
    };
    let failure = failure(&ctx, error);
    let mut all = self.0.borrow_mut();
    if all.len() < Self::MOST {
      all.push((id, failure));
    }
  }
}

fn failure<'js>(ctx: &Ctx<'js>, error: CaughtError<'js>) -> Failure {
  let megabytes = MOST_MEMORY >> 20;
  let mut refusal = None;
  let (at, why) = match error {
    CaughtError::Exception(error) => {
      // A fresh error with the same message has no entry here.
      if let Some(ids) = ctx.userdata::<Object>()
        && let Ok(get) = ids.get::<_, Function>("get")
      {
        refusal = get.call((This(ids.clone()), error.clone())).unwrap_or_default();
      }
      let at = error.stack().as_deref().and_then(line_in);
      let name: Option<String> = error.get("name").ok();
      let message = error.message().unwrap_or_default();
      let why = match (name.as_deref(), &*message) {
        (_, "out of memory") => format!("The script needs more than its {megabytes} MB of memory"),
        (_, "Maximum call stack size exceeded") => "The functions of the script call each other too deeply".into(),
        (None | Some("Error" | ""), _) => message,
        (Some("ReferenceError"), _) => format!(
          "{message}. The script has `computer`, `show`, `memory` and the language, but no console, files, network, \
           modules or timers"
        ),
        (Some(name), _) => format!("{name}: {message}"),
      };
      (at, why)
    }
    // Without any memory left the engine cannot make an error either.
    CaughtError::Value(value) if value.is_null() => (
      None,
      format!("The script threw `null`, as it also does once it has used up its {megabytes} MB of memory"),
    ),
    CaughtError::Value(value) => {
      let text = written(ctx, &value).ok().flatten();
      (None, text.unwrap_or_else(|| "The script threw something that is no error".into()))
    }
    CaughtError::Error(Error::WouldBlock) => (
      None,
      "The script waits for a promise that nothing keeps. No function here takes its time: each gives its value at once"
        .into(),
    ),
    CaughtError::Error(error) => (None, error.to_string()),
  };
  let kept = what_fits(&why, LONGEST_ERROR);
  let why = match why.len() - kept.len() {
    0 if why.ends_with(['.', '!', '?']) => why,
    0 => why + ".",
    left_out => format!(
      "{kept} [Here {} KB more of the error are left out. `show` has more room.]",
      left_out.div_ceil(1024)
    ),
  };
  Failure { at, why, refusal }
}

/// A look at the stack is the only way to learn it.
fn line(ctx: &Ctx) -> Option<u32> {
  Exception::throw_message(ctx, "");
  let error = Exception::from_object(ctx.catch().into_object()?)?;
  line_in(&error.stack()?)
}

fn line_in(stack: &str) -> Option<u32> {
  let (_, place) = stack.split_once(&format!("{FILE}:"))?;
  let end = place.find(|digit: char| !digit.is_ascii_digit())?;
  place[..end].parse().ok()
}

/// `None` for what JSON does not know, such as a function.
fn written<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> rquickjs::Result<Option<String>> {
  if let Some(text) = value.as_string() {
    return text.to_string_lossy().map(Some);
  }
  let json = ctx.json_stringify(value.clone())?;
  json.map(|json| json.to_string_lossy()).transpose()
}

fn given<'js>(ctx: &Ctx<'js>, values: Vec<Value<'js>>) -> rquickjs::Result<Vec<Given>> {
  let mut given = Vec::with_capacity(values.len());
  for value in values {
    let json = ctx.json_stringify(value)?;
    let json = json.map(|json| json.to_string_lossy()).transpose()?;
    let read = json.map_or(Ok(Given::Null), |json| serde_json::from_str(&json));
    given.push(read.map_err(|_| Exception::throw_message(ctx, "This value is nested too deeply."))?);
  }
  while given.last().is_some_and(Given::is_null) {
    given.pop();
  }
  Ok(given)
}

fn kept(ctx: &Ctx) -> Memory {
  let stays = "So it stays as it was before this call.";
  let json = ctx
    .globals()
    .get("memory")
    .and_then(|memory: Value| ctx.json_stringify(memory));
  let json = json.and_then(|json| json.map(|json| json.to_string_lossy()).transpose());
  let Ok(json) = json else {
    // Or the next one that asks would get this error.
    ctx.catch();
    return Err(format!("`memory` cannot be written as JSON. {stays}"));
  };
  let json = json.unwrap_or_default();
  if json.len() > MOST_KEPT {
    return Err(format!(
      "`memory` holds {} KB, and only {} KB are kept. {stays}",
      json.len().div_ceil(1024),
      MOST_KEPT / 1024
    ));
  }
  match serde_json::from_str(&json) {
    Ok(memory @ Given::Object(_)) => Ok(Some(memory)),
    _ => Err(format!("`memory` is no longer an object. {stays}")),
  }
}

fn offer<'js>(ctx: &Ctx<'js>, session: &Shared, memory: &Given) -> rquickjs::Result<()> {
  let globals = ctx.globals();
  let memory = match memory {
    Given::Object(_) => ctx.json_parse(memory.to_string())?,
    _ => Object::new(ctx.clone())?.into_value(),
  };
  globals.set("memory", memory)?;
  put(&globals, session, "show", |ctx, session, values| {
    if values.is_empty() {
      return Err(super::words::refused("`show` takes what is to be in the answer.".into()).into());
    }
    for value in values {
      show(ctx, session, value)?;
    }
    Ok(Value::new_undefined(ctx.clone()))
  })?;

  let computer = Object::new(ctx.clone())?;
  put(&computer, session, "apps", |ctx, session, values| {
    reader(session, "apps").nothing(&given(ctx, values)?)?;
    let names = session.borrow_mut().running()?;
    Ok(names.into_js(ctx)?)
  })?;
  put(&computer, session, "open", |ctx, session, values| {
    let name = reader(session, "open").name(&given(ctx, values)?, "the name of an app, a string")?;
    let at = line(ctx);
    let app = session.borrow_mut().open(at, &name)?;
    Ok(app_object(ctx, session, app)?)
  })?;
  globals.set("computer", computer)
}

fn app_object<'js>(ctx: &Ctx<'js>, session: &Shared, app: usize) -> rquickjs::Result<Value<'js>> {
  let object = Object::new(ctx.clone())?;
  let name = session.borrow().apps[app].app.name.clone();
  object.set("name", name)?;
  put(&object, session, "window", move |ctx, session, values| {
    reader(session, "window").nothing(&given(ctx, values)?)?;
    let window = session.borrow_mut().window(app, None)?;
    Ok(window_object(ctx, session, window)?)
  })?;
  put(&object, session, "windows", move |ctx, session, values| {
    reader(session, "windows").nothing(&given(ctx, values)?)?;
    let windows = session.borrow_mut().windows(app)?;
    let all = Array::new(ctx.clone())?;
    for (at, window) in windows.into_iter().enumerate() {
      all.set(at, window_object(ctx, session, window)?)?;
    }
    Ok(all.into_value())
  })?;
  Ok(object.into_value())
}

fn window_object<'js>(ctx: &Ctx<'js>, session: &Shared, window: usize) -> rquickjs::Result<Value<'js>> {
  let object = Object::new(ctx.clone())?;
  let title = session.borrow().windows[window].window.title.clone();
  object.set("title", title)?;
  for word in STEPS {
    put(&object, session, word, move |ctx, session, values| {
      let step = reader(session, word).step(&given(ctx, values)?)?;
      let at = line(ctx);
      let gave = session.borrow_mut().does(at, window, step)?;
      Ok(match gave {
        Gave::Nothing => Value::new_undefined(ctx.clone()),
        Gave::Number(number) => number.into_js(ctx)?,
        Gave::Look {
          text,
          picture_in_shown: None,
        } => text.into_js(ctx)?,
        Gave::Look {
          text,
          picture_in_shown: Some(picture),
        } => with_picture(ctx, &text, picture)?,
      })
    })?;
  }
  Ok(object.into_value())
}

fn with_picture<'js>(ctx: &Ctx<'js>, text: &str, picture: usize) -> rquickjs::Result<Value<'js>> {
  let new: Constructor = ctx.globals().get("String")?;
  let look: Object = new.construct((text,))?;
  look.set("picture", picture)?;
  Ok(look.into_value())
}

fn show<'js>(ctx: &Ctx<'js>, session: &Shared, value: Value<'js>) -> Result<(), Halt> {
  let picture = value
    .as_object()
    .map(|look| look.get::<_, Value>("picture"))
    .transpose()?;
  let picture = picture.and_then(|picture| picture.as_int());
  let mut text = written(ctx, &value)?.unwrap_or_else(|| value.type_name().into());
  if picture.is_some()
    && let Ok(look) = serde_json::from_str(&text)
  {
    text = look;
  }
  let picture = picture.and_then(|picture| usize::try_from(picture).ok());
  session.borrow_mut().shown.look(&text, picture);
  Ok(())
}

fn reader(session: &Shared, word: &'static str) -> Reader<'static> {
  let sees = session.borrow().sees.is_some();
  Reader { word, sees }
}

/// The values of the script are read before the session is borrowed: to read them can run the script again.
fn put<'js>(
  on: &Object<'js>,
  session: &Shared,
  name: &'static str,
  does: impl Fn(&Ctx<'js>, &Shared, Vec<Value<'js>>) -> Result<Value<'js>, Halt> + 'js,
) -> rquickjs::Result<()> {
  let session = session.clone();
  let function = move |ctx: Ctx<'js>, values: Rest<Value<'js>>| {
    let halt = match catch_unwind(AssertUnwindSafe(|| does(&ctx, &session, values.0))) {
      Ok(Ok(value)) => return Ok(value),
      Ok(Err(Halt::Engine(error))) => return Err(error),
      Ok(Err(Halt::Trouble(trouble))) => trouble,
      // To the script it would be an error that says nothing, and it could go on.
      Err(broken) => {
        let mut session = session.borrow_mut();
        session.broken = Some(broken);
        session.call.stop.now(Why::Gone);
        Trouble::Stopped(Why::Gone)
      }
    };
    session.borrow_mut().heed(&halt);
    let error = Exception::from_message(ctx.clone(), &halt.to_string())?;
    if let Some(decision) = halt.refusal()
      && let Some(ids) = ctx.userdata::<Object>()
    {
      let set: Function = ids.get("set")?;
      set.call::<_, ()>((This(ids.clone()), error.clone(), decision))?;
    }
    Err(error.throw())
  };
  on.set(name, Function::new(on.ctx().clone(), function)?.with_name(name)?)
}
