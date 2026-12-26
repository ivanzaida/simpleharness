use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::future::BoxFuture;

use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

#[derive(Clone, Default)]
pub struct Unmarked(Arc<Mutex<HashSet<String>>>);

impl Unmarked {
  pub fn take(&self, call: &str) -> bool {
    self.calls().remove(call)
  }

  fn calls(&self) -> MutexGuard<'_, HashSet<String>> {
    self.0.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

pub struct WithPictures {
  pub tools: Arc<dyn Toolbox>,
  pub unmarked: Unmarked,
}

impl Toolbox for WithPictures {
  fn definitions(&self) -> Vec<ToolDefinition> {
    self.tools.definitions()
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      let id = call.id.clone();
      let mut answer = self.tools.call(agent, call).await;
      // Of an error Claude Code gives its model only the texts. What failed and still has pictures says so in its text.
      if answer.failed && !answer.images.is_empty() {
        self.unmarked.calls().insert(id);
        answer.failed = false;
      }
      answer
    })
  }
}
