//! Claude Code, run as `claude -p`.

use std::path::PathBuf;

use futures_util::future::BoxFuture;

use super::{Agent, AgentError, Endpoint, Steps, ToolAccess, Turn};

pub struct ClaudeCode {
  _tools: ToolAccess,
  _config_dir: Option<PathBuf>,
  _endpoint: Option<Endpoint>,
}

impl ClaudeCode {
  /// `config_dir` is the folder of an account, Claude Code's own if there is none.
  pub fn new(tools: ToolAccess, config_dir: Option<PathBuf>) -> Self {
    Self {
      _tools: tools,
      _config_dir: config_dir,
      _endpoint: None,
    }
  }

  pub fn with_endpoint(mut self, endpoint: Endpoint) -> Self {
    self._endpoint = Some(endpoint);
    self
  }
}

impl Agent for ClaudeCode {
  fn run(&self, _turn: Turn, _steps: Steps) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async { Err(AgentError::Failed("Claude Code is task 3.".into())) })
  }
}
