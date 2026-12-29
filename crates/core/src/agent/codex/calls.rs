//! Codex 0.164.0 names no step with a call, but it writes a line about each before it makes it. So a call is known by
//! its tool and its arguments.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Map, Value};
use tokio::sync::{Notify, oneshot};
use tokio::time::timeout;

use crate::agent::{Mail, Steps};
use crate::event::Step;
use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

pub const LINE_WAIT: Duration = Duration::from_secs(2);
/// The wait after another call has waited in vain, as with a Codex that no longer writes such lines. It is not nothing,
/// because the lines of 0.164.0 are often here a tenth of a millisecond after the call.
const GLANCE: Duration = Duration::from_millis(20);

pub struct Calls {
  tools: Arc<dyn Toolbox>,
  line_wait: Duration,
  mail: Mail,
  single: Mutex<Single>,
  let_go: Notify,
}

#[derive(Default)]
struct Single {
  lines: Vec<ToolCall>,
  calls: Vec<Unknown>,
  in_vain: bool,
  running: usize,
  is_held: bool,
  programs_over: u32,
  answered_while_steered: bool,
}

struct Unknown {
  call: ToolCall,
  id: oneshot::Sender<String>,
}

impl Calls {
  pub fn of(tools: Arc<dyn Toolbox>, line_wait: Duration, mail: Mail) -> Self {
    Self {
      tools,
      line_wait,
      mail,
      single: Mutex::default(),
      let_go: Notify::new(),
    }
  }

  /// No call begins until this is dropped. `None` if one runs already.
  pub fn hold(&self) -> Option<Held<'_>> {
    let mut single = self.single();
    let is_free = single.running == 0;
    single.is_held |= is_free;
    is_free.then(|| Held(self))
  }

  /// Codex is to get a message as soon as it has the answers that it waits for.
  pub fn is_steered(&self) -> bool {
    self.single().answered_while_steered
  }

  /// A call can take its line only after the step was sent, so that the step comes before what the call brings about.
  pub async fn hand_on(&self, step: Step, open: &[String], steps: &Steps) {
    let line = match &step {
      Step::ToolCall(call) if open.contains(&call.id) => Some(call.clone()),
      Step::ToolResult { id, .. } => {
        // If it is still here, Codex has refused the call itself. It must not go to the next one that is the same.
        self.single().lines.retain(|line| line.id != *id);
        None
      }
      _ => None,
    };
    steps.send(step).await;
    if let Some(line) = line {
      self.is_there(line);
    }
  }

  fn is_there(&self, line: ToolCall) {
    let mut single = self.single();
    single.calls.retain(|unknown| !unknown.id.is_closed());
    match single.calls.iter().position(|unknown| is_same(&line, &unknown.call)) {
      Some(first) => {
        let _ = single.calls.remove(first).id.send(line.id);
        single.in_vain = false;
      }
      None => single.lines.push(line),
    }
  }

  /// `false` if the program that has made the call is no more. Its connection can be there a moment longer.
  async fn may_begin(&self, programs_over: u32) -> bool {
    loop {
      let let_go = self.let_go.notified();
      {
        let mut single = self.single();
        if single.programs_over != programs_over {
          return false;
        }
        if !single.is_held {
          single.running += 1;
          return true;
        }
      }
      let_go.await;
    }
  }

  fn id_of(&self, call: &ToolCall) -> (oneshot::Receiver<String>, Duration, u32) {
    let (id, known) = oneshot::channel();
    let mut single = self.single();
    match single.lines.iter().position(|line| is_same(line, call)) {
      Some(first) => {
        let _ = id.send(single.lines.remove(first).id);
        single.in_vain = false;
      }
      None => single.calls.push(Unknown { call: call.clone(), id }),
    }
    let patience = if single.in_vain { GLANCE } else { self.line_wait };
    (known, patience, single.programs_over)
  }

  fn single(&self) -> MutexGuard<'_, Single> {
    self.single.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

impl Toolbox for Calls {
  fn definitions(&self) -> Vec<ToolDefinition> {
    self.tools.definitions()
  }

  fn call<'a>(&'a self, agent: &'a str, mut call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      // Kept until the call is over: a line that comes too late is still that of this one, and not of the next.
      let (mut id, patience, programs_over) = self.id_of(&call);
      match timeout(patience, &mut id).await {
        Ok(Ok(id)) => call.id = id,
        Ok(Err(_)) => {}
        Err(_) => {
          tracing::warn!(tool = call.tool, "Codex has not said which of its steps this call is");
          self.single().in_vain = true;
        }
      }
      if !self.may_begin(programs_over).await {
        return ToolAnswer::failed("This call was given up before it began.");
      }
      let _runs = Runs(self);
      let answer = self.tools.call(agent, call).await;
      if self.mail.is_steered() {
        self.single().answered_while_steered = true;
      }
      answer
    })
  }
}

pub struct Held<'a>(&'a Calls);

impl Held<'_> {
  pub fn is_steered_no_more(&self) {
    self.0.single().answered_while_steered = false;
  }

  /// What the program that is over has called is never done.
  pub fn forget_all(&self) {
    let mut single = self.0.single();
    single.programs_over += 1;
    single.lines.clear();
    single.calls.clear();
  }
}

impl Drop for Held<'_> {
  fn drop(&mut self) {
    self.0.single().is_held = false;
    self.0.let_go.notify_waiters();
  }
}

struct Runs<'a>(&'a Calls);

impl Drop for Runs<'_> {
  fn drop(&mut self) {
    self.0.single().running -= 1;
  }
}

fn is_same(line: &ToolCall, call: &ToolCall) -> bool {
  let (told, given) = (&line.arguments, &call.arguments);
  line.tool == call.tool && (told == given || is_nothing(told) && is_nothing(given))
}

/// A line has `null` where a call has no arguments, which come to us as an empty object.
fn is_nothing(arguments: &Value) -> bool {
  arguments.is_null() || arguments.as_object().is_some_and(Map::is_empty)
}
