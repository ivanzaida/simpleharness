//! Claude Code takes what is written to it while it works right behind the answers of a step. So it is written while the
//! last of these is still held back here.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep, timeout};

use crate::agent::{Mail, Meanwhile};
use crate::event::Step;
use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

/// It is written at once, unless Claude Code no longer reads.
const WRITTEN: Duration = Duration::from_secs(10);
/// Claude Code gets our answer on another way than its input, and never says that it has read the one before the other.
const AHEAD: Duration = Duration::from_millis(100);
/// Its line about a call is mostly here before the call.
const LINE_WAIT: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Calls {
  /// Claude Code tells of all that a step has, and can make them one after the other.
  open: HashSet<String>,
  /// Its lines can come after our answer.
  over: HashSet<String>,
  running: usize,
  told: HashSet<String>,
}

pub enum Posted {
  Handed(Handed),
  Ended(EndedStep),
}

pub struct Handed {
  pub messages: Vec<Meanwhile>,
  pub written: oneshot::Sender<()>,
}

/// Its last answer is held back until somebody says that it goes on.
pub struct EndedStep {
  pub id: String,
  pub answer: ToolAnswer,
  pub until: Instant,
  pub goes_on: oneshot::Sender<()>,
}

pub struct Handing {
  tools: Arc<dyn Toolbox>,
  mail: Mail,
  calls: Arc<Mutex<Calls>>,
  posted: mpsc::UnboundedSender<Posted>,
}

pub struct Post {
  calls: Arc<Mutex<Calls>>,
  posted: mpsc::UnboundedReceiver<Posted>,
}

pub fn before(tools: Arc<dyn Toolbox>, mail: Mail) -> (Handing, Post) {
  let (sender, posted) = mpsc::unbounded_channel();
  let calls = Arc::<Mutex<Calls>>::default();
  let handing = Handing {
    tools,
    mail,
    calls: calls.clone(),
    posted: sender,
  };
  (handing, Post { calls, posted })
}

impl Post {
  pub async fn next(&mut self) -> Option<Posted> {
    self.posted.recv().await
  }

  pub fn has_told_of(&self, call: &str) -> bool {
    locked(&self.calls).told.contains(call)
  }

  pub fn sees(&self, step: &Step) {
    let mut calls = locked(&self.calls);
    if let Step::ToolCall(call) = step {
      calls.told.insert(call.id.clone());
    }
    match step {
      Step::ToolCall(call) if !calls.over.contains(&call.id) => _ = calls.open.insert(call.id.clone()),
      // Claude Code answers some itself, and those never come to us.
      Step::ToolResult { id, .. } => _ = calls.open.remove(id),
      _ => {}
    }
  }
}

impl Handing {
  async fn keep_room(&self, id: String, answer: &ToolAnswer) {
    if !self.mail.can_make_room() {
      return;
    }
    let (goes_on, held) = oneshot::channel();
    let step = EndedStep {
      id,
      answer: ToolAnswer {
        text: answer.text.clone(),
        images: Vec::new(),
        failed: answer.failed,
      },
      until: Instant::now() + LINE_WAIT,
      goes_on,
    };
    if self.posted.send(Posted::Ended(step)).is_ok() {
      let _ = held.await;
    }
  }

  async fn hand_over(&self) {
    let messages = self.mail.waiting().await;
    if messages.is_empty() {
      return;
    }
    let (written, is_written) = oneshot::channel();
    if self.posted.send(Posted::Handed(Handed { messages, written })).is_ok()
      && let Ok(Ok(())) = timeout(WRITTEN, is_written).await
    {
      sleep(AHEAD).await;
    }
  }
}

impl Toolbox for Handing {
  fn definitions(&self) -> Vec<ToolDefinition> {
    self.tools.definitions()
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      let id = call.id.clone();
      let runs = Runs::begin(&self.calls);
      let answer = self.tools.call(agent, call).await;
      if runs.ends_the_step(id.clone()) {
        self.keep_room(id, &answer).await;
        self.hand_over().await;
      }
      answer
    })
  }
}

struct Runs<'a> {
  calls: &'a Mutex<Calls>,
  is_over: bool,
}

impl<'a> Runs<'a> {
  fn begin(calls: &'a Mutex<Calls>) -> Self {
    locked(calls).running += 1;
    Self { calls, is_over: false }
  }

  fn ends_the_step(mut self, id: String) -> bool {
    self.is_over = true;
    let mut calls = locked(self.calls);
    calls.running -= 1;
    calls.open.remove(&id);
    calls.over.insert(id);
    calls.running == 0 && calls.open.is_empty()
  }
}

impl Drop for Runs<'_> {
  fn drop(&mut self) {
    if !self.is_over {
      locked(self.calls).running -= 1;
    }
  }
}

fn locked(calls: &Mutex<Calls>) -> MutexGuard<'_, Calls> {
  calls.lock().unwrap_or_else(PoisonError::into_inner)
}
