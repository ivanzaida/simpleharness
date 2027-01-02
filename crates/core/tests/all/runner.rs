mod back;
mod beside;
mod between;
mod breaks;
mod changes;
mod copy;
#[cfg(windows)]
mod crashes;
mod empty_pc;
mod ends;
mod goal;
mod hands;
mod helpers;
mod imports;
mod later;
mod limits;
mod made;
mod naming;
pub mod near;
mod notices;
mod on_screen;
mod origins;
mod pictures;
mod plans;
mod programs;
mod project;
mod projects;
pub mod screen;
mod scripts;
mod slash;
#[path = "../../../link/tests/all/runner/stage.rs"]
#[allow(dead_code, unused_imports)]
pub mod stage;
mod standstill;
mod storage;
mod switched;
mod updates;
mod usage;
mod waiting;
mod waking;
mod worktrees;

use crate::support::program::until_there;
use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::Arc;

use serde_json::{Value, json};
use simpleharness_core::browser;
use simpleharness_core::imports::Others;
use simpleharness_core::keys::Keys;
use simpleharness_core::tools::computer;
use simpleharness_core::work::notices::Nobody;
use simpleharness_core::work::room::{Agents, OfSettings};
use simpleharness_core::work::usage::NOT_TWICE_WITHIN;
use simpleharness_core::work::{Means, program};

use crate::support::keys::MemoryKeys;
use crate::support::model::Say;
use crate::support::searchers::Stage;

/// For [`Stage::local`](stage::Stage::local).
pub const WITH_PLAYED_SHELL: usize = 3;

pub fn means(agents: Arc<dyn Agents>) -> Means {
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
    // The accounts in the settings of these tests are those of the person.
    searchers: Some(Stage::that_finds("https://ferries.example/")),
    usage_not_twice_within: NOT_TWICE_WITHIN,
    notifier: Arc::new(Nobody),
    clock: crate::support::clock::Played::anywhere(),
    git: None,
    computer: used_by_nobody(),
    updates: None,
    storage: None,
    others: Others::default(),
    reports: None,
    shell: None,
  }
}

/// These tests must not look for the programs of whoever sits there.
fn used_by_nobody() -> computer::Means {
  let nobody = computer::Start {
    program: "nobody starts it".into(),
    arguments: Vec::new(),
  };
  computer::Means {
    hands: nobody.clone(),
    screen: nobody,
    ..computer::Means::default()
  }
}

pub fn project(folder: &Path) -> PathBuf {
  let project = folder.join("ferry-times");
  std::fs::create_dir_all(&project).unwrap();
  project
}

fn waits_for(file: &str, background: bool) -> Say {
  let command = format!("echo ready; {}; echo done", until_there(Path::new(file)));
  Say::call(
    "run_command",
    json!({"command": command, "run_in_background": background}),
  )
}

fn writes(file: &str, content: &str) -> Say {
  let arguments: Value = json!({"path": file, "content": content});
  Say::call("write_file", arguments)
}

#[test]
#[ignore = "started by other tests"]
fn runner_helper_that_serves() {
  let Some((port, version, folder)) = stage::told() else {
    return;
  };
  stage::hold_on_to_the_test(port);
  let mut means = breaks::means(version, &folder).unwrap_or_else(|| means(Arc::new(OfSettings)));
  means.shell = (version == WITH_PLAYED_SHELL).then(|| crate::terminal::played::shell(port));
  let code = program::run(&folder, means, Ok(()));
  exit(if code == std::process::ExitCode::SUCCESS { 0 } else { 1 });
}
