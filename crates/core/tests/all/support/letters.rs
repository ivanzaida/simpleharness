use std::mem;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::json;
use simpleharness_core::agent::{Fullness, Letters, Mail, Meanwhile};
use simpleharness_core::event::{End, Event, Step};
use simpleharness_core::tools::{Image, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use tokio::sync::{Semaphore, mpsc};
use tokio::time::timeout;

const SOON: Duration = Duration::from_secs(60);

#[derive(Clone, Default)]
pub struct Letterbox(Arc<Mutex<Vec<Meanwhile>>>);

impl Letterbox {
  pub fn put(&self, number: u64, text: &str, images: Vec<Image>) {
    let text = text.into();
    self.0.lock().unwrap().push(Meanwhile {
      number,
      text,
      images,
      is_from_app: false,
    });
  }

  pub fn put_from_app(&self, number: u64, text: &str) {
    self.0.lock().unwrap().push(Meanwhile {
      number,
      text: text.into(),
      images: Vec::new(),
      is_from_app: true,
    });
  }

  pub fn mail(&self) -> Mail {
    Mail::new(self.clone())
  }
}

impl Letters for Letterbox {
  fn is_empty(&self) -> bool {
    self.0.lock().unwrap().is_empty()
  }

  fn give(&self) -> BoxFuture<'_, Vec<Meanwhile>> {
    let all = mem::take(&mut *self.0.lock().unwrap());
    Box::pin(async { all })
  }
}

/// Wants room once, and none can be made.
#[derive(Clone)]
pub struct NoRoom {
  pub letters: Letterbox,
  steps_before: Arc<AtomicU32>,
  tried: Arc<AtomicU32>,
}

impl NoRoom {
  pub fn after(steps: u32) -> Self {
    Self {
      letters: Letterbox::default(),
      steps_before: Arc::new(steps.into()),
      tried: Arc::default(),
    }
  }

  pub fn mail(&self) -> Mail {
    Mail::new(self.clone())
  }

  pub fn tried(&self) -> u32 {
    self.tried.load(Ordering::SeqCst)
  }
}

impl Letters for NoRoom {
  fn is_empty(&self) -> bool {
    self.letters.is_empty()
  }

  fn give(&self) -> BoxFuture<'_, Vec<Meanwhile>> {
    self.letters.give()
  }

  fn can_make_room(&self) -> bool {
    true
  }

  fn wants_room(&self, _: Fullness) -> BoxFuture<'_, bool> {
    Box::pin(async {
      let before = |steps: u32| steps.checked_sub(1);
      let is_there = self
        .steps_before
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, before);
      is_there.is_err() && self.tried() == 0
    })
  }

  fn make_room(&self) -> BoxFuture<'_, ()> {
    Box::pin(async {
      self.tried.fetch_add(1, Ordering::SeqCst);
    })
  }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Told {
  Step(Step),
  Took(u64),
}

pub async fn to_the_end(events: &mut mpsc::Receiver<Event>) -> (Vec<Told>, End) {
  let mut told = Vec::new();
  loop {
    let event = timeout(SOON, events.recv()).await.expect("an event in time");
    match event.expect("an end") {
      Event::Step(step) => told.push(Told::Step(step)),
      Event::Took(message) => told.push(Told::Took(message)),
      Event::End(end) => return (told, end),
    }
  }
}

/// Whoever sends more stands still, for nobody hears it.
pub async fn is_full(events: &mpsc::Receiver<Event>) {
  let is_full = async {
    while events.len() < events.max_capacity() {
      tokio::task::yield_now().await;
    }
  };
  timeout(SOON, is_full).await.expect("it is full in time");
}

pub struct Hold {
  came: Semaphore,
  goes: Semaphore,
  calls: Mutex<Vec<String>>,
}

impl Hold {
  pub fn new() -> Arc<Self> {
    Arc::new(Self {
      came: Semaphore::new(0),
      goes: Semaphore::new(0),
      calls: Mutex::default(),
    })
  }

  pub async fn has_come(&self) {
    let came = timeout(SOON, self.came.acquire()).await;
    came.expect("a call in time").unwrap().forget();
  }

  pub fn let_go(&self) {
    self.goes.add_permits(1);
  }

  pub fn calls(&self) -> Vec<String> {
    self.calls.lock().unwrap().clone()
  }
}

impl Toolbox for Hold {
  fn definitions(&self) -> Vec<ToolDefinition> {
    vec![ToolDefinition {
      name: "hold".into(),
      description: "Waits.".into(),
      parameters: json!({"type": "object", "properties": {}}),
    }]
  }

  fn call<'a>(&'a self, _agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      self.calls.lock().unwrap().push(call.id);
      self.came.add_permits(1);
      self.goes.acquire().await.unwrap().forget();
      ToolAnswer::ok("held")
    })
  }
}
