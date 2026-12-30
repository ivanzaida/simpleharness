use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use simpleharness_core::tools::log::{Change, Record};
use simpleharness_core::tools::steered::Steered;
use simpleharness_core::tools::tool::Tool;
use simpleharness_core::tools::{Door, EditFile, ReadFile, ToolAnswer, ToolCall, Toolbox};
use tempfile::TempDir;

use super::files::either_slash;

pub struct Project {
  pub tools: Door,
  pub folder: TempDir,
}

impl Project {
  pub fn new() -> Self {
    Self::with_tools(vec![Arc::new(ReadFile), Arc::new(EditFile)])
  }

  pub fn with_tools(tools: Vec<Arc<dyn Tool>>) -> Self {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("app/src")).unwrap();
    let tools = super::door(&folder.path().join("app"), &folder.path().join("log.jsonl"), tools);
    Self { tools, folder }
  }

  pub fn that_hears(tools: Vec<Arc<dyn Tool>>, steered: Steered) -> Self {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("app")).unwrap();
    let desk = super::desk(&folder.path().join("app"), &folder.path().join("log.jsonl"));
    desk.hears_steering(steered);
    let tools = Door::new(desk, vec![Arc::new(tools)]);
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
    self.folder.path().join("app").join(either_slash(path))
  }

  pub fn on_disk(&self, path: &str) -> String {
    fs::read_to_string(self.path(path)).unwrap()
  }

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
