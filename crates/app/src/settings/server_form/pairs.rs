use std::iter;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use lurq::core::{ElementRef, Ref, Signal};
use simpleharness_link::server::{self, Field};
use simpleharness_ui::name_value::{Pair, Press, Value};
use simpleharness_ui::signals::set;

use crate::settings::server_form::form::Fault;

pub struct Locked {
  pub typed: Signal<String>,
  pub value: Signal<Value>,
  saved: Option<String>,
}

impl Locked {
  pub fn empty(value: Value) -> Self {
    Self {
      typed: Signal::new(String::new()),
      value: Signal::new(value),
      saved: None,
    }
  }

  pub fn saved(name: &str) -> Self {
    Self {
      saved: Some(name.to_owned()),
      ..Self::empty(Value::Saved)
    }
  }

  fn open(text: &str) -> Self {
    Self {
      typed: Signal::new(text.to_owned()),
      ..Self::empty(Value::Open)
    }
  }

  pub fn kept(&self, moved: Option<&Fault>) -> Result<String, Fault> {
    match (moved, &self.saved) {
      (None, Some(name)) => Ok(name.clone()),
      (moved, _) => Err(moved.cloned().unwrap_or(Fault::Gone)),
    }
  }

  pub fn is_emptied(&self) -> bool {
    self.saved.is_some() && self.value.get() != Value::Saved && self.typed.with(String::is_empty)
  }

  /// Another one also when nothing is typed yet in the place of what was saved.
  pub fn text(&self) -> String {
    format!("{:?} {}", self.value.get(), self.typed.get())
  }

  pub fn turns(&self) -> impl Fn(Press) + Send + Sync + use<> {
    let value = self.value.clone();
    move |press| match press {
      Press::Lock | Press::Replace => set(&value, Value::Locked),
      Press::Unlock => set(&value, Value::Open),
      Press::Remove => {}
    }
  }
}

pub struct One {
  pub id: Arc<str>,
  pub name: Signal<String>,
  pub locked: Locked,
  pub is_new: Ref<bool>,
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
  pub place: ElementRef,
}

pub struct Pairs {
  pub pair: Pair,
  pub all: Signal<Arc<[Arc<One>]>>,
  made: AtomicUsize,
  on_removed: Arc<dyn Fn() + Send + Sync>,
}

impl Pairs {
  pub fn new(pair: Pair, on_removed: Arc<dyn Fn() + Send + Sync>) -> Arc<Self> {
    Arc::new(Self {
      pair,
      all: Signal::new(Arc::default()),
      made: AtomicUsize::new(0),
      on_removed,
    })
  }

  pub fn begin(self: &Arc<Self>, fields: &[Field]) {
    let all = fields.iter().map(|field| {
      let locked = match &field.value {
        server::Value::Open(text) => Locked::open(text),
        server::Value::Locked(name) => Locked::saved(name),
      };
      self.one_of(&field.name, locked, false)
    });
    self.all.set(all.collect());
  }

  pub fn add(self: &Arc<Self>) {
    let new = self.one_of("", Locked::empty(Value::Open), true);
    let all = self.all.get_untracked();
    self.all.set(all.iter().cloned().chain(iter::once(new)).collect());
  }

  /// A pair is made anew each time the server comes back to where it runs, and one that is new takes the focus.
  pub fn are_known(&self) {
    let all = self.all.get_untracked();
    all.iter().for_each(|one| one.is_new.set(false));
  }

  pub fn one(&self, id: &str) -> Option<Arc<One>> {
    self.all.with(|all| all.iter().find(|one| *one.id == *id).cloned())
  }

  fn one_of(self: &Arc<Self>, name: &str, locked: Locked, is_new: bool) -> Arc<One> {
    let number = self.made.fetch_add(1, Ordering::Relaxed) + 1;
    let id: Arc<str> = match self.pair {
      Pair::Header => format!("header-{number}"),
      Pair::Variable => format!("variable-{number}"),
    }
    .into();
    let on_press = {
      let (id, turns) = (id.clone(), locked.turns());
      // The list holds this one, and with an `Arc` nobody would ever free them and what was typed.
      let pairs = Arc::downgrade(self);
      move |press| match press {
        Press::Remove => remove(&pairs, &id),
        press => turns(press),
      }
    };
    Arc::new(One {
      id,
      name: Signal::new(name.to_owned()),
      locked,
      is_new: Ref::new(is_new),
      on_press: Arc::new(on_press),
      place: ElementRef::new(),
    })
  }
}

fn remove(pairs: &Weak<Pairs>, id: &str) {
  if let Some(pairs) = pairs.upgrade() {
    let all = pairs.all.get_untracked();
    pairs
      .all
      .set(all.iter().filter(|one| *one.id != *id).cloned().collect());
    (pairs.on_removed)();
  }
}
