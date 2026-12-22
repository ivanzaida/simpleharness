//! `read_file` and `edit_file` on one workspace.

use std::io;
use std::path::Path;

use futures_util::future::BoxFuture;

use super::log::ToolLog;
use super::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

pub struct FileTools {}

impl FileTools {
  pub fn new(_workspace: &Path, _log: ToolLog) -> io::Result<Self> {
    Ok(Self {})
  }
}

impl Toolbox for FileTools {
  fn definitions(&self) -> Vec<ToolDefinition> {
    Vec::new()
  }

  fn call<'a>(&'a self, _agent: &'a str, _call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async { ToolAnswer::failed("The file tools are task 1.") })
  }
}
