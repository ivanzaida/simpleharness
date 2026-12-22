//! Which step of its turn a call is.
//!
//! What a call brings about, a question, a command, a helper or a change, names it by its id, and is shown with the step
//! that has the same one. Codex 0.164.0 tells us that id with no call, but it writes a line about each before it makes it.
//! So a call is known by its tool and its arguments.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Map, Value};
use tokio::sync::oneshot;
use tokio::time::timeout;

use crate::agent::Steps;
use crate::event::Step;
use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

/// So long a call waits for its line. That was written before, so it is here already or on its way through a pipe, and this
/// is enough for a computer that is busy.
const MOMENT: Duration = Duration::from_secs(2);
/// So long it waits after another one has waited in vain. A Codex that no longer writes such lines, or writes them in
/// another way, would else lose the moment with every call. It is not nothing, because the lines of 0.164.0 are often here
/// a tenth of a millisecond after the call.
const GLANCE: Duration = Duration::from_millis(20);

/// The tools of one turn, which get every call with the id of its step.
pub struct Calls {
  tools: Arc<dyn Toolbox>,
  single: Mutex<Single>,
}

/// What has not found its other half yet.
#[derive(Default)]
struct Single {
  /// The lines, in their order.
  lines: Vec<ToolCall>,
  /// The calls, in the order in which they came.
  calls: Vec<Unknown>,
  /// A call has waited in vain, and no line has found its call since.
  in_vain: bool,
}

/// A call without a line.
struct Unknown {
  call: ToolCall,
  /// Closed as soon as the call is over or was given up.
  id: oneshot::Sender<String>,
}

impl Calls {
  pub fn of(tools: Arc<dyn Toolbox>) -> Self {
    Self {
      tools,
      single: Mutex::default(),
    }
  }

  /// Hands a step on. Only after that a call can take the line that it was made of, so that the step stands in the chat
  /// before anything that the call brings about. `open` are the calls that have no answer yet.
  pub async fn hand_on(&self, step: Step, open: &[String], steps: &Steps) {
    let line = match &step {
      Step::ToolCall(call) if open.contains(&call.id) => Some(call.clone()),
      Step::ToolResult { id, .. } => {
        // If it is still here, Codex has refused the call itself. The next one that is the same is another one.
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
        // Without a receiver the call was given up just now. The line was its own all the same.
        let _ = single.calls.remove(first).id.send(line.id);
        single.in_vain = false;
      }
      None => single.lines.push(line),
    }
  }

  /// The id of the step that this call is, as soon as that is known, and how long to wait for it. The first line that fits
  /// belongs to it.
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
    (known, if single.in_vain { GLANCE } else { MOMENT })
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
