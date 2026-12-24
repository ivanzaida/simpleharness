//! Codex 0.164.0 names no step with a call, but it writes a line about each before it makes it. So a call is known by
//! its tool and its arguments.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Map, Value};
use tokio::sync::oneshot;
use tokio::time::timeout;

use crate::agent::Steps;
use crate::event::Step;
use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

pub const LINE_WAIT: Duration = Duration::from_secs(2);
/// The wait after another call has waited in vain, as with a Codex that no longer writes such lines. It is not nothing,
/// because the lines of 0.164.0 are often here a tenth of a millisecond after the call.
const GLANCE: Duration = Duration::from_millis(20);

pub struct Calls {
  tools: Arc<dyn Toolbox>,
  line_wait: Duration,
  single: Mutex<Single>,
}

#[derive(Default)]
struct Single {
  lines: Vec<ToolCall>,
  calls: Vec<Unknown>,
  in_vain: bool,
}

struct Unknown {
  call: ToolCall,
  id: oneshot::Sender<String>,
}

impl Calls {
  pub fn of(tools: Arc<dyn Toolbox>, line_wait: Duration) -> Self {
    Self {
      tools,
      line_wait,
      single: Mutex::default(),
    }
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

  fn id_of(&self, call: &ToolCall) -> (oneshot::Receiver<String>, Duration) {
    let (id, known) = oneshot::channel();
    let mut single = self.single();
    match single.lines.iter().position(|line| is_same(line, call)) {
      Some(first) => {
        let _ = id.send(single.lines.remove(first).id);
        single.in_vain = false;
      }
      None => single.calls.push(Unknown { call: call.clone(), id }),
    }
    (known, if single.in_vain { GLANCE } else { self.line_wait })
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
      let (mut id, patience) = self.id_of(&call);
      if let Ok(Ok(id)) = timeout(patience, &mut id).await {
        call.id = id;
      } else {
        tracing::warn!(tool = call.tool, "Codex has not said which of its steps this call is");
        self.single().in_vain = true;
      }
      self.tools.call(agent, call).await
    })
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
