//! Our own loop, for models behind an OpenAI-compatible API such as DeepSeek's.

use std::sync::Arc;

use futures_util::future::BoxFuture;

use super::{Agent, AgentError, Steps, Turn};
use crate::secret::Secret;
use crate::tools::Toolbox;

mod stream;

pub struct ChatApi {
  _name: String,
  _base_url: String,
  _key: Secret,
  _tools: Arc<dyn Toolbox>,
}

impl ChatApi {
  /// `name` is what the person calls it, `DeepSeek`; it goes into errors and the tool log. `base_url` is what comes
  /// before `/chat/completions`.
  pub fn new(name: &str, base_url: &str, key: Secret, tools: Arc<dyn Toolbox>) -> Self {
    Self {
      _name: name.into(),
      _base_url: base_url.into(),
      _key: key,
      _tools: tools,
    }
  }
}

impl Agent for ChatApi {
  fn run(&self, _turn: Turn, _steps: Steps) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async { Err(AgentError::Failed("The loop is task 5.".into())) })
  }
}
