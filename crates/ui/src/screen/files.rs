use std::path::Path;

use lurq::mcp::{FileDialogBroker, McpConfig, McpHandle, Scope};
use serde_json::{Value, json};

use super::Screen;

impl Screen {
  /// Without it lurq would open the dialog of Windows, in front of whoever works at this computer.
  pub(super) fn opens_no_dialog_of_the_system(&mut self) -> McpHandle {
    let files = McpConfig::new()
      .hosted()
      .scope(Scope::custom("file_dialogs"))
      .file_dialogs(FileDialogBroker::new());
    self.tree.enable_mcp(files)
  }

  #[track_caller]
  pub fn asked_for_a_file(&mut self) -> Option<Value> {
    let tools = self.files.clone().expect("only a window asks for files");
    let mut asked = self.asks_lurq(&tools, "lurq_file_dialogs", json!({}));
    asked["requests"].get_mut(0).map(Value::take)
  }

  #[track_caller]
  pub fn chooses(&mut self, asked: &Value, file: &Path) {
    let tools = self.files.clone().expect("only a window asks for files");
    let mut chosen = json!({"action": "select", "paths": [file]});
    for same in ["request_id", "window", "operation"] {
      chosen[same] = asked[same].clone();
    }
    let said = self.asks_lurq(&tools, "lurq_file_dialog_respond", chosen);
    assert_eq!(said["completed"], true, "{said}");
    self.turn();
  }
}
