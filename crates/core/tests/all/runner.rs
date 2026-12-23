//! The runner's program, as its windows see it.

mod changes;
mod ends;
mod limits;
mod near;
mod pictures;
mod programs;
mod project;
mod projects;
mod screen;
#[path = "../../../link/tests/all/runner/stage.rs"]
#[allow(dead_code)]
mod stage;

use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::Arc;

use serde_json::{Value, json};
use simpleharness_core::browser;
use simpleharness_core::keys::Keys;
use simpleharness_core::tools::web_search::Engine;
use simpleharness_core::work::room::Agents;
use simpleharness_core::work::{Means, program};

use crate::support::keys::MemoryKeys;
use crate::support::model::Say;

/// Nothing of the person's: no key, no skill and no browser.
fn means(agents: Arc<dyn Agents>) -> Means {
  means_with(agents, Arc::new(MemoryKeys::default()))
}

fn means_with(agents: Arc<dyn Agents>, keys: Arc<dyn Keys>) -> Means {
  Means {
    keys,
    home: None,
    agents,
    browser: browser::Options {
      program: Some("no-browser-in-this-test".into()),
      ..browser::Options::default()
    },
    engine: Engine::google(),
  }
}

/// A project beside the data of the runner.
fn project(folder: &Path) -> PathBuf {
  let project = folder.join("ferry-times");
  std::fs::create_dir_all(&project).unwrap();
  project
}

/// Prints `ready` and then waits until there is a file of this name in the project.
fn waits_for(file: &str, background: bool) -> Say {
  let command = format!("'ready'; while (!(Test-Path {file})) {{ Start-Sleep -Milliseconds 50 }}; 'done'");
  Say::call(
    "run_command",
    json!({"command": command, "run_in_background": background}),
  )
}

fn writes(file: &str, content: &str) -> Say {
  let arguments: Value = json!({"path": file, "content": content});
  Say::call("write_file", arguments)
}

/// Not a test: the program of the runner that a stage starts, with nothing of the person's.
#[test]
#[ignore = "started by other tests"]
fn runner_helper_that_serves() {
  let Some((port, _, folder)) = stage::told() else { return };
  stage::hold_on_to_the_test(port);
  let code = program::run(&folder, means(Arc::new(simpleharness_core::work::room::OfSettings)));
  exit(if code == std::process::ExitCode::SUCCESS { 0 } else { 1 });
}
