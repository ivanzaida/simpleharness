use serde_json::{Value, json};

use crate::agent::ToolAccess;
use crate::process::{Launch, ProcessError, Running};

const GREETING: u64 = 1;
/// The answer has it, but so can a request that the app server has to us. That one has a `method`.
pub const ASKED: u64 = 2;

/// The app server goes on for ever, until it is dropped.
pub fn ask(launch: Launch, method: &str, params: Value) -> Result<Running, ProcessError> {
  // OpenAI hears this name.
  let client = json!({"name": ToolAccess::SERVER, "version": env!("CARGO_PKG_VERSION")});
  let requests = [
    json!({"id": GREETING, "method": "initialize", "params": {"clientInfo": client}}),
    json!({"method": "initialized"}),
    json!({"id": ASKED, "method": method, "params": params}),
  ];
  let requests: String = requests.iter().map(|request| format!("{request}\n")).collect();
  launch.input(requests).keep_input_open().start()
}
