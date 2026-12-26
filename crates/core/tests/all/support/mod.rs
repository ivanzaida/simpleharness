#![allow(dead_code)]

pub mod clock;
pub mod computer;
pub mod keys;
pub mod letters;
pub mod limits;
pub mod mcp;
pub mod meeting;
pub mod model;
pub mod program;
pub mod project;
pub mod repository;
pub mod searchers;
pub mod share;
pub mod windows;

use std::env;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use simpleharness_core::agent::Turn;
use simpleharness_core::commands::{Commands, SoFar};
use simpleharness_core::question::Questions;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::change::{Changes, News};
use simpleharness_core::tools::log::ToolLog;
use simpleharness_core::tools::tool::Tool;
use simpleharness_core::tools::{Desk, Door, Setup, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use simpleharness_link::commands;
use simpleharness_link::told::Told;
use tokio::net::TcpSocket;

pub struct NoTools;

impl Toolbox for NoTools {
  fn definitions(&self) -> Vec<ToolDefinition> {
    Vec::new()
  }

  fn call<'a>(&'a self, _agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    panic!("nobody was to call `{}`", call.tool)
  }
}

pub struct NoCommands;

impl Commands for NoCommands {
  fn told(&self, command: &commands::Command, _: &str, _: &SoFar) -> Result<String, Told> {
    panic!("nobody was to use {command:?}")
  }
}

/// Taken as long as this is there: a port that was given back could be that of another test in the next moment.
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
    leaves_no_trace: false,
    in_words: None,
    parts: Vec::new(),
  }
}

/// An environment belongs to a whole process, so the test runs in one of its own.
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

pub fn no_chat() -> Changes {
  let (changes, mut news) = Changes::new();
  std::thread::spawn(move || {
    while let Some(news) = news.blocking_recv() {
      if let News::Begins { noted, .. } = news {
        let _ = noted.send(Ok(0));
      }
    }
  });
  changes
}
