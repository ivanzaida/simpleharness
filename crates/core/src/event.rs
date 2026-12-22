//! What happens during a turn, the same for every agent.

use crate::agent::AgentError;
use crate::tools::{ToolAnswer, ToolCall};

/// A turn is any number of steps and then exactly one end. [`crate::agent::start`] sees to that.
#[derive(Debug)]
pub enum Event {
  Step(Step),
  End(End),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
  /// The next piece of the answer. Pieces are joined as they are, so an agent that says two whole messages without a
  /// tool call between them begins the second one with an empty line.
  Text(String),
  /// The agent wants a tool. Its name is ours, `read_file`, whatever the agent calls it.
  ToolCall(ToolCall),
  /// What came back, for the call with this `id`. The calls of one turn have different ids.
  ToolResult { id: String, answer: ToolAnswer },
  /// Sent once, before the end, by an agent that knows it.
  Usage(Usage),
  /// The name of this conversation, for [`Turn::session`](crate::agent::Turn::session) of the next turn. Sent once, as
  /// soon as the agent can go on from it.
  Session(String),
}

/// The tokens of a whole turn, all its requests to the model added up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage {
  /// Everything sent, also what the model still had in its cache.
  pub input: u64,
  pub cached_input: u64,
  pub output: u64,
  /// How much fits into the model's context, if the agent says so.
  pub context_window: Option<u64>,
}

#[derive(Debug)]
pub enum End {
  Done,
  Failed(AgentError),
  Stopped,
}
