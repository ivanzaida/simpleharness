//! Claude Code takes what is written to it while it works right behind the answers of a step. So it is written while the
//! last of these is still held back here.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep, timeout};

use crate::agent::{Mail, Meanwhile};
use crate::event::Step;
use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

/// It is written at once, unless Claude Code no longer reads.
const WRITTEN: Duration = Duration::from_secs(10);
/// Claude Code gets our answer on another way than its input, and never says that it has read the one before the other.
const AHEAD: Duration = Duration::from_millis(100);

#[derive(Default)]
struct Calls {
  /// Claude Code tells of all that a step has, and can make them one after the other.
  open: HashSet<String>,
  /// Its lines can come after our answer.
  over: HashSet<String>,
  running: usize,
}

pub struct Handed {
  pub messages: Vec<Meanwhile>,
  pub written: oneshot::Sender<()>,
}

pub struct Handing {
  tools: Arc<dyn Toolbox>,
  mail: Mail,
  calls: Arc<Mutex<Calls>>,
  handed: mpsc::UnboundedSender<Handed>,
}

pub struct Post {
  calls: Arc<Mutex<Calls>>,
  handed: mpsc::UnboundedReceiver<Handed>,
}

pub fn before(tools: Arc<dyn Toolbox>, mail: Mail) -> (Handing, Post) {
  let (sender, handed) = mpsc::unbounded_channel();
  let calls = Arc::<Mutex<Calls>>::default();
  let handing = Handing {
    tools,
    mail,
    calls: calls.clone(),
    handed: sender,
  };
  (handing, Post { calls, handed })
}

impl Post {
  pub async fn next(&mut self) -> Option<Handed> {
    self.handed.recv().await
  }

  pub fn sees(&self, step: &Step) {
    let mut calls = locked(&self.calls);
    match step {
      Step::ToolCall(call) if !calls.over.contains(&call.id) => _ = calls.open.insert(call.id.clone()),
      // Claude Code answers some itself, and those never come to us.
      Step::ToolResult { id, .. } => _ = calls.open.remove(id),
      _ => {}
    }
  }
}

impl Handing {
  async fn hand_over(&self) {
    let messages = self.mail.waiting().await;
    if messages.is_empty() {
      return;
    }
    let (written, is_written) = oneshot::channel();
    if self.handed.send(Handed { messages, written }).is_ok()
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
      if runs.end_the_step(id) {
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

  /// `false` if other calls of the step still run or are to come.
  fn end_the_step(mut self, id: String) -> bool {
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
