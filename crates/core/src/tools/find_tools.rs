//! Tools that are not told to the model with every request.

use super::ToolCall;

/// The call that is meant. A tool that `find_tools` has found is not among those the agent's program knows, so the model
/// calls it through another one. What is asked about and logged is the tool itself.
pub fn meant(call: ToolCall) -> Result<ToolCall, String> {
  Ok(call)
}
