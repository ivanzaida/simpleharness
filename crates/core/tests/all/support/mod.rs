//! What several tests need. Each test file takes a part of it, hence the `allow`.
#![allow(dead_code)]

pub mod keys;
pub mod limits;
pub mod mcp;
pub mod model;
pub mod project;
pub mod share;

use std::env;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use simpleharness_core::agent::Turn;
use simpleharness_core::question::Questions;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::change::{Changes, News};
use simpleharness_core::tools::log::ToolLog;
use simpleharness_core::tools::tool::Tool;
use simpleharness_core::tools::{Desk, Door, Setup, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use tokio::net::TcpSocket;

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

/// An address where nobody listens. It is taken for as long as this is there: a port that was only given back could be that
/// of another test in the next moment.
pub struct Nobody {
  pub url: String,
  _port: TcpSocket,
}

impl Nobody {
  pub fn new() -> Self {
    let port = TcpSocket::new_v4().unwrap();
    port.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    Self {
      url: format!("http://{}", port.local_addr().unwrap()),
      _port: port,
    }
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

/// Runs one of our tests, named with its module, in a process of its own: an environment belongs to a whole process.
pub async fn passes_with(test: &str, variable: &str, value: &str) {
  let mut again = Command::new(env::current_exe().unwrap());
  again
    .args(["--exact", "--include-ignored", test])
    .env_remove("NO_PROXY")
    .env(variable, value);
  let ran = tokio::task::spawn_blocking(move || again.output().unwrap())
    .await
    .unwrap();
  let said = String::from_utf8_lossy(&ran.stdout);
  assert!(ran.status.success() && said.contains("1 passed"), "{said}");
}

/// These tools behind the real door, in Autopilot, so that nothing asks.
pub fn door(workspace: &Path, log: &Path, tools: Vec<Arc<dyn Tool>>) -> Door {
  let setup = Setup {
    workspace: workspace.into(),
    trusted: Vec::new(),
    data: None,
    mode: Mode::Autopilot,
    log: ToolLog::open(log).unwrap(),
    questions: Questions::new().0,
    changes: no_chat(),
  };
  Door::new(Desk::open(setup).unwrap(), vec![Arc::new(tools)])
}

/// For tools without a chat, which would take note of what they change: whoever asks for that hears that it is done.
pub fn no_chat() -> Changes {
  let (changes, mut news) = Changes::new();
  // It ends with the last who could tell it something.
  std::thread::spawn(move || {
    while let Some(news) = news.blocking_recv() {
      if let News::Begins { noted, .. } = news {
        let _ = noted.send(Ok(0));
      }
    }
  });
  changes
}
