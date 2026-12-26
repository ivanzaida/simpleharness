use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use rquickjs::context::intrinsic::{
  Date, Eval, Json, MapSet, Promise as Promises, Proxy, RegExp, RegExpCompiler, TypedArrays, WeakRef,
};
use rquickjs::function::Function;
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{CaughtError, Coerced, Context, Ctx, Error, Exception, Module, Runtime, Value};
use simpleharness_link::told;
use simpleharness_link::told::Told;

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

const MOST_MEMORY: usize = 64 * 1024 * 1024;
const MOST_STACK: usize = 256 * 1024;
/// The engine takes more than its own stack: what it calls of ours stands on top of that.
pub const STACK_OF_ITS_THREAD: usize = 4 * 1024 * 1024;
const LONGEST_ERROR: usize = 1000;
pub const APP: &str = "app";

const LANGUAGE: &str = include_str!("language.js");
/// Each place of a list takes 16 bytes.
const MOST_PLACES: usize = MOST_MEMORY / 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
  pub name: String,
  pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Broke {
  pub file: Option<String>,
  pub line: Option<u32>,
  pub code: Option<String>,
  pub words: String,
}

pub struct Engine {
  pub context: Context,
  pub runtime: Runtime,
}

impl Engine {
  /// `is_over` is asked every few thousand steps, and within some functions of the language not at all.
  pub fn new(is_over: impl Fn() -> bool + Clone + Send + 'static) -> rquickjs::Result<Self> {
    let runtime = Runtime::new()?;
    runtime.set_memory_limit(MOST_MEMORY);
    runtime.set_max_stack_size(MOST_STACK);
    runtime.set_interrupt_handler(Some(Box::new(is_over.clone())));
    let context = Context::builder().with::<Language>().build(&runtime)?;
    context.with(|ctx| {
      let is_over = Function::new(ctx.clone(), is_over)?;
      let is_list = Function::new(ctx.clone(), |value: Value| value.is_array())?;
      let narrow: Function = ctx.eval(LANGUAGE)?;
      narrow.call::<_, ()>((is_over, is_list, MOST_PLACES as f64))
    })?;
    Ok(Self { context, runtime })
  }
}

type Read = dyn FnMut(&str) -> Result<String, Told>;

#[derive(Clone)]
struct Shelf(Rc<RefCell<OnShelf>>);

struct OnShelf {
  files: Vec<Source>,
  read: Option<Box<Read>>,
  wrong: Option<Told>,
}

impl Shelf {
  fn refuses(&self, why: Told, base: &str, name: &str) -> Error {
    self.0.borrow_mut().wrong.get_or_insert(why);
    Error::new_resolving(base, name)
  }
}

impl Resolver for Shelf {
  fn resolve<'js>(
    &mut self,
    _: &Ctx<'js>,
    base: &str,
    name: &str,
    _: Option<ImportAttributes<'js>>,
  ) -> rquickjs::Result<String> {
    if name == APP {
      return Ok(name.into());
    }
    let shown: String = name.chars().take(100).collect();
    let is_beside = name.starts_with("./") || name.starts_with("../");
    if !is_beside || !name.ends_with(".js") || name.contains(['\\', ':', '\0']) {
      let why = told!("script.foreign_import", file = base, name = shown);
      return Err(self.refuses(why, base, name));
    }
    let mut path: Vec<_> = base.split('/').collect();
    path.pop();
    for part in name.split('/') {
      match part {
        "." => {}
        ".." => {
          if path.pop().is_none() {
            let why = told!("script.import_leads_out", file = base, name = shown);
            return Err(self.refuses(why, base, name));
          }
        }
        part => path.push(part),
      }
    }
    Ok(path.join("/"))
  }
}

impl Loader for Shelf {
  fn load<'js>(
    &mut self,
    ctx: &Ctx<'js>,
    name: &str,
    _: Option<ImportAttributes<'js>>,
  ) -> rquickjs::Result<Module<'js, Declared>> {
    let here = |shelf: &OnShelf| shelf.files.iter().find(|file| file.name == name).cloned();
    let found = here(&self.0.borrow());
    let file = match found {
      Some(file) => file,
      None => {
        let mut shelf = self.0.borrow_mut();
        let read = match &mut shelf.read {
          Some(read) => read(name),
          None => Err(told!("script.not_imported_above", name)),
        };
        match read {
          Ok(text) => {
            let name = name.to_owned();
            let file = Source { name, text };
            shelf.files.push(file.clone());
            file
          }
          Err(why) => {
            shelf.wrong.get_or_insert(why);
            return Err(Error::new_loading(name));
          }
        }
      }
    };
    Module::declare(ctx.clone(), file.name, file.text)
  }
}

/// Also an `import()` in the middle gets no other.
pub fn has_only(runtime: &Runtime, files: &[Source]) {
  let shelf = Shelf(Rc::new(RefCell::new(OnShelf {
    files: files.to_vec(),
    read: None,
    wrong: None,
  })));
  runtime.set_loader(shelf.clone(), shelf);
}

#[derive(Debug, PartialEq, Eq)]
pub struct Looked {
  pub files: Vec<Source>,
  pub has_default: bool,
  pub has_manifest: bool,
}

/// No name of a script can be so.
const NOTHING: &str = "nothing$";

/// Nothing of the script runs: the module that is to be evaluated always asks for something that is not there, and the engine links
/// all before it runs any.
pub fn look(
  main: Source,
  parts: &[&str],
  read: impl FnMut(&str) -> Result<String, Told> + 'static,
) -> Result<Looked, Told> {
  let failed = |error: Error| told!("script.no_engine", why = error.to_string());
  let engine = Engine::new(|| false).map_err(failed)?;
  let shelf = Shelf(Rc::new(RefCell::new(OnShelf {
    files: vec![main.clone()],
    read: Some(Box::new(read)),
    wrong: None,
  })));
  engine.runtime.set_loader(shelf.clone(), shelf.clone());
  let looked = engine.context.with(|ctx| {
    let app = format!("export let {};", parts.join(", "));
    let declared = Module::declare(ctx.clone(), APP, app).and_then(|_| {
      let Source { name, text } = main.clone();
      Module::declare(ctx.clone(), name, text)
    });
    if let Err(error) = declared {
      return Err(said(&ctx, error));
    }
    let lacks = |number: u32, wanted: &str| {
      let probe = format!(
        "import {wanted}\"./{}\"; import {{ {NOTHING} }} from \"{APP}\";",
        main.name
      );
      let linked = Module::evaluate(ctx.clone(), format!("probe-{number}"), probe);
      match linked.map(drop).map_err(|error| said(&ctx, error)) {
        Err(broke) => match missing_name_and_module(&broke.words) {
          Some((NOTHING, _)) => Ok(None),
          Some((name, module)) => Ok(Some((name.to_owned(), module.to_owned()))),
          None => Err(broke),
        },
        Ok(()) => Err(Broke::default()),
      }
    };
    if let Some((name, module)) = lacks(1, "")? {
      return Ok(Err(match &*module {
        APP => told!("script.not_named", name),
        _ => told!("script.no_such_export", file = module, name),
      }));
    }
    Ok(Ok((
      lacks(2, "a from ")?.is_none(),
      lacks(3, "{ manifest } from ")?.is_none(),
    )))
  });
  let OnShelf { files, wrong, .. } = &mut *shelf.0.borrow_mut();
  if let Some(why) = wrong.take() {
    return Err(why);
  }
  let (has_default, has_manifest) = looked.map_err(|broke| broke.told())??;
  Ok(Looked {
    files: std::mem::take(files),
    has_default,
    has_manifest,
  })
}

fn missing_name_and_module(words: &str) -> Option<(&str, &str)> {
  let rest = words.split_once("Could not find export '")?.1;
  let (name, rest) = rest.split_once("' in module '")?;
  Some((name, rest.split_once('\'')?.0))
}

fn said(ctx: &Ctx, error: Error) -> Broke {
  broke(ctx, CaughtError::from_error(ctx, error))
}

impl Broke {
  fn told(self) -> Told {
    let why = self.words.trim_end_matches('.');
    match (self.file, self.line) {
      (Some(file), Some(line)) => told!("script.wrong_line", file, line = u64::from(line), why),
      _ => told!("script.wrong", why),
    }
  }

  pub fn with(words: impl Into<String>) -> Self {
    Self {
      words: words.into(),
      ..Self::default()
    }
  }
}

pub fn broke<'js>(ctx: &Ctx<'js>, error: CaughtError<'js>) -> Broke {
  let megabytes = MOST_MEMORY >> 20;
  let mut broke = match error {
    CaughtError::Exception(error) => of_exception(&error),
    // Without any memory left the engine cannot make an error either.
    CaughtError::Value(value) if value.is_null() => Broke::with(format!(
      "The script threw `null`, as it also does once it has used up its {megabytes} MB of memory"
    )),
    CaughtError::Value(value) => {
      let text = as_text(ctx, &value);
      Broke::with(text.unwrap_or_else(|| "The script threw something that is no error".into()))
    }
    CaughtError::Error(error) => Broke::with(error.to_string()),
  };
  broke.words.truncate(broke.words.floor_char_boundary(LONGEST_ERROR));
  if !broke.words.ends_with(['.', '!', '?']) {
    broke.words.push('.');
  }
  broke
}

fn of_exception(error: &Exception) -> Broke {
  let megabytes = MOST_MEMORY >> 20;
  let (file, line) = error.stack().as_deref().and_then(place_in).unzip();
  let name: Option<String> = error.get("name").ok();
  let message = error.message().unwrap_or_default();
  let words = match (name.as_deref(), &*message) {
    (_, "out of memory") => format!("The script needs more than its {megabytes} MB of memory"),
    (_, "Maximum call stack size exceeded" | "stack overflow") => {
      "The functions of the script call each other too deeply".into()
    }
    (None | Some("Error" | "AppError" | "SyntaxError" | ""), _) => message,
    (Some(name), _) => format!("{name}: {message}"),
  };
  Broke {
    file,
    line,
    code: error.get("code").ok(),
    words,
  }
}

/// The first place in a file of the script: what stands before it can be a function of ours.
fn place_in(stack: &str) -> Option<(String, u32)> {
  stack.lines().find_map(|line| {
    let line = line.trim().strip_prefix("at ")?;
    let place = line
      .rsplit_once('(')
      .map_or(line, |(_, place)| place.trim_end_matches(')'));
    let mut parts = place.rsplitn(3, ':');
    let (_, line, file) = (parts.next()?, parts.next()?, parts.next()?);
    let is_of_the_script = file.ends_with(".js");
    Some((file.to_owned(), line.parse().ok()?)).filter(|_| is_of_the_script)
  })
}

fn as_text<'js>(ctx: &Ctx<'js>, value: &Value<'js>) -> Option<String> {
  let text = value.get::<Coerced<String>>();
  if text.is_err() {
    // Or the next one that asks would get this error.
    ctx.catch();
  }
  text.ok().map(|text| text.0)
}

/// A function that nobody waited for can fail without a word.
#[derive(Clone, Default)]
pub struct Unhandled(Rc<RefCell<Vec<(u64, Broke)>>>);

impl Unhandled {
  const MOST: usize = 100;

  pub fn of(runtime: &Runtime) -> Self {
    let unhandled = Self::default();
    let hears = unhandled.clone();
    runtime.set_host_promise_rejection_tracker(Some(Box::new(move |_, promise, reason, is_handled| {
      hears.hear(&promise, reason, is_handled);
    })));
    unhandled
  }

  pub fn first(&self) -> Option<Broke> {
    self.0.borrow().first().map(|(_, broke)| broke.clone())
  }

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
    let broke = broke(&ctx, error);
    let mut all = self.0.borrow_mut();
    if all.len() < Self::MOST {
      all.push((id, broke));
    }
  }
}

pub fn default_of<'js>(module: &Module<'js, rquickjs::module::Evaluated>) -> rquickjs::Result<Option<Function<'js>>> {
  let value: Value = module.namespace()?.get("default")?;
  Ok(value.into_function())
}
