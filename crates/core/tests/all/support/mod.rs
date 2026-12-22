//! What several tests need. Each test file takes a part of it, hence the `allow`.
#![allow(dead_code)]

pub mod keys;
pub mod mcp;
pub mod model;
pub mod project;

use std::path::Path;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use simpleharness_core::agent::Turn;
use simpleharness_core::question::Questions;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::log::ToolLog;
use simpleharness_core::tools::tool::Tool;
use simpleharness_core::tools::{Desk, Door, Setup, ToolAnswer, ToolCall, ToolDefinition, Toolbox};

/// For an agent that calls no tool.
pub struct NoTools;

impl Toolbox for NoTools {
  fn definitions(&self) -> Vec<ToolDefinition> {
    Vec::new()
  }

  fn call<'a>(&'a self, _agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    panic!("nobody was to call `{}`", call.tool)
  }
}

/// A turn with these words and nothing else.
pub fn turn(prompt: &str, workspace: &Path) -> Turn {
  Turn {
    prompt: prompt.into(),
    images: Vec::new(),
    instructions: String::new(),
    workspace: workspace.into(),
    tools: Arc::new(NoTools),
    model: None,
    effort: None,
    session: None,
  }
}

/// These tools behind the real door, in Autopilot, so that nothing asks.
pub fn door(workspace: &Path, log: &Path, tools: Vec<Arc<dyn Tool>>) -> Door {
  let setup = Setup {
    workspace: workspace.into(),
    trusted: Vec::new(),
    mode: Mode::Autopilot,
    log: ToolLog::open(log).unwrap(),
    questions: Questions::new().0,
  };
  Door::new(Desk::open(setup).unwrap(), vec![Arc::new(tools)])
}
