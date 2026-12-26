use std::sync::Mutex;
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::json;
use simpleharness_core::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use tokio::sync::Barrier;
use tokio::time::timeout;

const LONGEST: Duration = Duration::from_secs(20);

/// `delegate` answers once two of them are there. The rest is for one at a time.
pub struct Meeting {
  both: Barrier,
  calls: Mutex<Vec<String>>,
}

impl Meeting {
  pub fn new() -> Self {
    Self {
      both: Barrier::new(2),
      calls: Mutex::default(),
    }
  }

  pub fn calls(&self) -> Vec<String> {
    self.calls.lock().unwrap().clone()
  }
}

impl Toolbox for Meeting {
  fn definitions(&self) -> Vec<ToolDefinition> {
    let tool = |name: &str, description: &str| ToolDefinition {
      name: name.into(),
      description: description.into(),
      parameters: json!({"type": "object", "properties": {"task": {"type": "string"}}}),
    };
    vec![
      tool("delegate", "Gives a task away."),
      tool("edit_file", "Changes a file."),
    ]
  }

  fn call<'a>(&'a self, _: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      let name = format!("{} {}", call.tool, call.arguments["task"].as_str().unwrap_or_default());
      self.calls.lock().unwrap().push(format!("{name} begins"));
      if call.tool == "delegate" && timeout(LONGEST, self.both.wait()).await.is_err() {
        return ToolAnswer::failed(format!("{name} was alone"));
      }
      self.calls.lock().unwrap().push(format!("{name} ends"));
      ToolAnswer::ok(format!("{name} is done"))
    })
  }
}
