//! Codex, run as `codex exec`.

use std::path::PathBuf;

use futures_util::future::BoxFuture;

use super::{Agent, AgentError, Endpoint, Steps, ToolAccess, Turn};

mod catalogue;

pub struct Codex {
  _tools: ToolAccess,
  _codex_home: Option<PathBuf>,
  _endpoint: Option<Endpoint>,
}

impl Codex {
  /// `codex_home` is the folder of an account, Codex's own if there is none.
  pub fn new(tools: ToolAccess, codex_home: Option<PathBuf>) -> Self {
    Self {
      _tools: tools,
      _codex_home: codex_home,
      _endpoint: None,
    }
  }

  pub fn with_endpoint(mut self, endpoint: Endpoint) -> Self {
    self._endpoint = Some(endpoint);
    self
  }
}

impl Agent for Codex {
  fn run(&self, _turn: Turn, _steps: Steps) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async { Err(AgentError::Failed("Codex is task 4.".into())) })
  }
}
