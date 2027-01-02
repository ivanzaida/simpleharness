use std::sync::Arc;

use crate::words::agent_symbol;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
  You,
  YouAndAgents,
  Agent(Arc<str>),
}

impl Who {
  pub fn symbol(&self) -> &'static str {
    match self {
      Self::You => "user",
      Self::YouAndAgents => "users",
      Self::Agent(agent) => agent_symbol(agent),
    }
  }
}
