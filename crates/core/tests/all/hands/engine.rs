use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use rquickjs::context::intrinsic::{
  Date, Eval, Json, MapSet, Promise, Proxy, RegExp, RegExpCompiler, TypedArrays, WeakRef,
};
use rquickjs::{CatchResultExt, CaughtError, Context, Ctx, Exception, Function, Runtime, Value};

type Language = (
  Date,
  Eval,
  RegExpCompiler,
  RegExp,
  Json,
  Proxy,
  MapSet,
  TypedArrays,
  Promise,
  WeakRef,
);

const MOST_MEMORY: usize = 64 * 1024 * 1024;
const MOST_STACK: usize = 256 * 1024;
const SOON: Duration = Duration::from_millis(100);
const MINUTE: Duration = Duration::from_secs(60);

pub const NAMES: &str = "AggregateError Array ArrayBuffer AsyncDisposableStack Atomics BigInt BigInt64Array BigUint64Array \
                     Boolean DataView Date DisposableStack Error EvalError FinalizationRegistry Float16Array Float32Array \
                     Float64Array Function Infinity Int16Array Int32Array Int8Array InternalError Iterator JSON Map Math \
                     NaN Number Object Promise Proxy RangeError ReferenceError Reflect RegExp Set SharedArrayBuffer \
                     String SuppressedError Symbol SyntaxError TypeError URIError Uint16Array Uint32Array Uint8Array \
                     Uint8ClampedArray WeakMap WeakRef WeakSet decodeURI decodeURIComponent encodeURI encodeURIComponent \
                     escape eval globalThis isFinite isNaN parseFloat parseInt queueMicrotask undefined unescape";

struct Engine {
  context: Context,
  until: Rc<Cell<Instant>>,
}

impl Engine {
  fn new() -> Self {
    let runtime = Runtime::new().unwrap();
    runtime.set_memory_limit(MOST_MEMORY);
    runtime.set_max_stack_size(MOST_STACK);
    let until = Rc::new(Cell::new(Instant::now()));
    let ends = until.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= ends.get())));
    let context = Context::builder().with::<Language>().build(&runtime).unwrap();
    Self { context, until }
  }

  fn run(&self, script: &str, limit: Duration) -> Result<String, String> {
    self.until.set(Instant::now() + limit);
    self.context.with(|ctx| {
      let body = format!("(async () => {{\n{script}\n}})()");
      let value = ctx.eval::<rquickjs::Promise, _>(body);
      let value = value.and_then(|promise| promise.finish::<Value>()).catch(&ctx);
      let json = ctx.json_stringify(value.map_err(said)?).unwrap();
      Ok(json.map_or_else(String::new, |json| json.to_string().unwrap()))
    })
  }

  fn give(&self, name: &str, function: impl Fn(Ctx) -> rquickjs::Result<i32> + 'static) {
    self.context.with(|ctx| {
      let function = Function::new(ctx.clone(), function).unwrap();
      ctx.globals().set(name, function).unwrap();
    });
  }

  #[track_caller]
  fn goes_on(&self) {
    assert_eq!(self.run("return await 1 + 1", MINUTE).as_deref(), Ok("2"));
  }
}

fn said(error: CaughtError) -> String {
  match error {
    CaughtError::Exception(error) => {
      let (message, place) = (error.message(), error.stack());
      message.unwrap_or_default() + "\n" + &place.unwrap_or_default()
    }
    other => other.to_string(),
  }
}

#[test]
fn hands_engine_ends_every_loop_from_outside() {
  let engine = Engine::new();
  for script in [
    "while (true) {}",
    "for (;;) await 1",
    "try { while (true) {} } catch { return 'caught' } finally { while (true) {} }",
    "const loops = async () => { while (true) {} }; try { await loops() } catch { return 'caught' }",
    "/(a+)+$/.test('a'.repeat(40) + 'b')",
  ] {
    let began = Instant::now();
    let ended = engine.run(script, SOON);
    assert!(
      ended.as_ref().is_err_and(|why| why.starts_with("interrupted")),
      "{script}: {ended:?}"
    );
    assert!(began.elapsed() < MINUTE / 4, "{script}");
    engine.goes_on();
  }
}

#[test]
fn hands_engine_ends_a_script_that_waits_for_nothing() {
  let engine = Engine::new();
  assert!(engine.run("await new Promise(() => {})", MINUTE).is_err());
  engine.goes_on();
}

#[test]
fn hands_engine_limits_the_memory() {
  let engine = Engine::new();
  for script in [
    "let text = 'x'; while (true) text += text",
    "const all = []; while (true) all.push(new Array(1000).fill(0))",
    "return 'x'.repeat(500000000)",
  ] {
    let began = Instant::now();
    let ended = engine.run(script, MINUTE);
    assert!(ended.is_err(), "{script}: {ended:?}");
    assert!(began.elapsed() < MINUTE / 2, "{script}");
    let used = engine.context.runtime().memory_usage().malloc_size;
    assert!(used <= MOST_MEMORY as i64, "{script}: {used}");
    engine.goes_on();
  }
}

#[test]
fn hands_engine_limits_the_recursion() {
  let engine = Engine::new();
  for script in [
    "const deeper = () => deeper() + 1; return deeper()",
    "return JSON.parse('['.repeat(1000000))",
  ] {
    let ended = engine.run(script, MINUTE);
    let is_so = |why: &String| why.starts_with("Maximum call stack size exceeded");
    assert!(ended.as_ref().is_err_and(is_so), "{script}: {ended:?}");
    engine.goes_on();
  }
}

#[test]
fn hands_engine_has_nothing_but_the_language() {
  let engine = Engine::new();
  let names = engine.run("return Object.getOwnPropertyNames(globalThis).sort().join(' ')", MINUTE);
  assert_eq!(names, Ok(format!("\"{NAMES}\"")));
  for module in ["fs", "node:fs", "std", "os", "./a.js"] {
    assert!(engine.run(&format!("return await import('{module}')"), MINUTE).is_err());
  }
}

#[test]
fn hands_engine_waits_for_a_function_of_ours() {
  let engine = Engine::new();
  engine.give("waits", |_| {
    thread::sleep(SOON * 2);
    Ok(1)
  });
  assert_eq!(engine.run("return waits() + await waits()", MINUTE).as_deref(), Ok("2"));
  let late = engine.run("waits(); while (true) {}", SOON);
  assert!(late.is_err_and(|why| why.starts_with("interrupted")));
}

#[test]
fn hands_engine_lets_a_script_catch_what_a_function_of_ours_refuses() {
  let engine = Engine::new();
  engine.give("refuses", |ctx| Err(Exception::throw_message(&ctx, "Look again.")));
  let caught = engine.run("try { refuses() } catch (error) { return error.message }", MINUTE);
  assert_eq!(caught.as_deref(), Ok("\"Look again.\""));
  let refused = engine.run("const one = 1;\nrefuses();", MINUTE).unwrap_err();
  // The line that wraps the script counts as well.
  assert!(
    refused.starts_with("Look again.\n") && refused.contains(":3:"),
    "{refused}"
  );
  engine.goes_on();
}

#[test]
fn hands_engine_hands_on_what_breaks_unless_the_script_catches_it() {
  let engine = Engine::new();
  engine.give("breaks", |_| panic!("on purpose"));
  assert!(catch_unwind(AssertUnwindSafe(|| engine.run("breaks()", MINUTE))).is_err());
  engine.goes_on();
  let caught = engine.run("try { breaks() } catch { return 'caught' }", MINUTE);
  assert_eq!(caught.as_deref(), Ok("\"caught\""));
  engine.goes_on();
}
