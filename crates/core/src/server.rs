//! Our tools over MCP, for the agents that are programs of their own.

use std::io;
use std::sync::Arc;

use crate::agent::ToolAccess;
use crate::secret::Secret;
use crate::tools::Toolbox;

/// Serves one agent's run on `127.0.0.1`. Dropping it closes it.
pub struct ToolServer {
  access: ToolAccess,
}

impl ToolServer {
  /// `agent` is who will be calling, for the tool log.
  pub async fn start(_tools: Arc<dyn Toolbox>, _agent: &str) -> io::Result<Self> {
    let access = ToolAccess {
      url: String::new(),
      token: Secret::new(""),
    };
    Ok(Self { access })
  }

  pub fn access(&self) -> &ToolAccess {
    &self.access
  }
}
