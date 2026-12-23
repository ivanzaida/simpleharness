use std::sync::Arc;

use serde_json::Value;
use simpleharness_link::turn::ToolAnswer;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
  pub sent: Arc<Value>,
  /// `None` while it is awaited.
  pub back: Option<Arc<ToolAnswer>>,
}
