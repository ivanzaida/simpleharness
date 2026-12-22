//! A project with our tools on it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use serde_json::{Value, json};
use simpleharness_core::tools::log::{Change, Record};
use simpleharness_core::tools::tool::Tool;
use simpleharness_core::tools::{Door, EditFile, ReadFile, ToolAnswer, ToolCall, Toolbox};
use tempfile::TempDir;

/// A workspace `app` and a log beside it.
pub struct Project {
  pub tools: Door,
  pub folder: TempDir,
}

impl Project {
  /// With `read_file` and `edit_file`, and an empty folder `src`.
  pub fn new() -> Self {
    Self::with_tools(vec![Arc::new(ReadFile), Arc::new(EditFile)])
  }

  /// In Autopilot, so that nothing asks.
  pub fn with_tools(tools: Vec<Arc<dyn Tool>>) -> Self {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("app/src")).unwrap();
    let tools = super::door(&folder.path().join("app"), &folder.path().join("log.jsonl"), tools);
    Self { tools, folder }
  }

  pub fn with(files: &[(&str, &str)]) -> Self {
    let project = Self::new();
    for (path, contents) in files {
      fs::write(project.path(path), contents).unwrap();
    }
    project
  }

  pub fn path(&self, path: &str) -> PathBuf {
    self.folder.path().join("app").join(path)
  }

  pub fn on_disk(&self, path: &str) -> String {
    fs::read_to_string(self.path(path)).unwrap()
  }

  /// What is in the workspace, so that a file of ours that was left there shows.
  pub fn names(&self) -> Vec<String> {
    let names = fs::read_dir(self.path(".")).unwrap();
    let mut names: Vec<_> = names
      .map(|entry| entry.unwrap().file_name().into_string().unwrap())
      .collect();
    names.sort();
    names
  }

  pub fn log(&self) -> Vec<Record> {
    let log = fs::read_to_string(self.folder.path().join("log.jsonl")).unwrap();
    log.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
  }

  pub fn changes(&self) -> Vec<Change> {
    self.log().into_iter().flat_map(|record| record.changes).collect()
  }

  pub async fn call(&self, tool: &str, arguments: Value) -> ToolAnswer {
    self.tools.call("tester", call(tool, arguments)).await
  }

  pub async fn read(&self, path: &str) -> ToolAnswer {
    self.call("read_file", json!({"path": path})).await
  }

  pub async fn edit(&self, path: &str, old: &str, new: &str) -> ToolAnswer {
    self.call("edit_file", edit(path, old, new)).await
  }

  /// Reads the file and edits it, which has to work.
  pub async fn change(&self, path: &str, old: &str, new: &str) {
    succeeds(self.read(path).await);
    succeeds(self.edit(path, old, new).await);
  }
}

pub fn call(tool: &str, arguments: Value) -> ToolCall {
  ToolCall {
    id: "1".into(),
    tool: tool.into(),
    arguments,
  }
}

pub fn edit(path: &str, old: &str, new: &str) -> Value {
  json!({"path": path, "old_string": old, "new_string": new})
}

#[track_caller]
pub fn succeeds(answer: ToolAnswer) -> String {
  assert!(!answer.failed, "{}", answer.text);
  answer.text
}

#[track_caller]
pub fn refused(answer: ToolAnswer, because: &str) {
  assert!(answer.failed, "{}", answer.text);
  assert!(answer.text.contains(because), "{}", answer.text);
}

pub fn junction(link: &Path, target: &Path) {
  let made = Command::new("cmd")
    .args(["/c", "mklink", "/J"])
    .args([link, target])
    .output()
    .unwrap();
  assert!(made.status.success(), "{made:?}");
}
