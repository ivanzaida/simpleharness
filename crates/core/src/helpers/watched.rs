//! The tools of one helper, and what it did with them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures_util::future::BoxFuture;

use crate::tools::approval::Need;
use crate::tools::delegate::NAME;
use crate::tools::tool::{Act, Call, Plan, Shelf, Tool};
use crate::tools::{Desk, Door, ToolAnswer, ToolCall, ToolDefinition, Toolbox};

/// So many files are named when a helper has changed more.
const MOST_FILES: usize = 50;

/// The door of one helper. It is kept for as long as the helper is known, and with it which files the helper has read.
pub(super) struct Watched {
  door: Door,
  shelf: Arc<Watching>,
  helper_of: String,
}

/// What the door finds the helper's tools on. It leaves out `delegate`: a helper that waited for another one would hold
/// the place that this one waits for.
#[derive(Default)]
struct Watching {
  shelves: Mutex<Vec<Arc<dyn Shelf>>>,
  did: Arc<Mutex<Did>>,
}

/// What the calls of one task did.
#[derive(Default)]
struct Did {
  /// The files that a call under way will change, by its id. None are named as long as it is not known which, or whether
  /// it changes any.
  planned: HashMap<String, Vec<Touched>>,
  /// Each file once, in the order they were first changed.
  changed: Vec<Touched>,
  /// It used something that can change files without telling us which.
  unseen: bool,
}

struct Touched {
  path: String,
  /// Whether there was a file before the task.
  was: bool,
  /// And whether there is one now.
  is: bool,
}

impl Watched {
  pub fn new(desk: Arc<Desk>, number: u32, helper_of: &str) -> Self {
    let shelf = Arc::<Watching>::default();
    Self {
      door: Door::for_helper(desk, vec![shelf.clone()], number, helper_of),
      shelf,
      helper_of: helper_of.into(),
    }
  }

  pub fn helper_of(&self) -> &str {
    &self.helper_of
  }

  /// Begins a new task, with these tools.
  pub fn begin(&self, shelves: Vec<Arc<dyn Shelf>>) {
    *self.shelf.shelves.lock().unwrap_or_else(PoisonError::into_inner) = shelves;
    *lock(&self.shelf.did) = Did::default();
  }

  /// What became of the files in this task, as a sentence for the model.
  pub fn did(&self) -> String {
    lock(&self.shelf.did).told()
  }
}

impl Toolbox for Watched {
  fn definitions(&self) -> Vec<ToolDefinition> {
    self.door.definitions()
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    Box::pin(async move {
      let id = call.id.clone();
      // Before the door has it: once a thread there works on it, it goes on also when this call is given up.
      lock(&self.shelf.did).planned.insert(id.clone(), Vec::new());
      let answer = self.door.call(agent, call).await;
      lock(&self.shelf.did).over(&id, answer.failed);
      answer
    })
  }
}

impl Shelf for Watching {
  fn tools(&self) -> Vec<Arc<dyn Tool>> {
    let shelves = self.shelves.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let tools = shelves.iter().flat_map(|shelf| shelf.tools());
    let offered = tools.filter(|tool| tool.definition().name != NAME);
    let watched = offered.map(|tool| {
      let did = self.did.clone();
      Arc::new(WatchedTool { tool, did }) as Arc<dyn Tool>
    });
    watched.collect()
  }
}

struct WatchedTool {
  tool: Arc<dyn Tool>,
  did: Arc<Mutex<Did>>,
}

impl Tool for WatchedTool {
  fn definition(&self) -> ToolDefinition {
    self.tool.definition()
  }

  fn on_demand(&self) -> bool {
    self.tool.on_demand()
  }

  fn changes_files(&self) -> bool {
    self.tool.changes_files()
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    if !self.tool.changes_files() {
      lock(&self.did).planned.remove(call.id);
    }
    let plan = self.tool.plan(call);
    let mut did = lock(&self.did);
    if let Ok(Plan {
      act: Act::Change { changes, .. },
      ..
    }) = &plan
    {
      let touched = changes.iter().map(|change| Touched {
        path: change.place.shown.clone(),
        was: change.before.is_some(),
        is: change.after.is_some(),
      });
      // It is no longer there if the helper has got its next task meanwhile.
      if let Some(planned) = did.planned.get_mut(call.id) {
        *planned = touched.collect();
      }
    } else {
      // A command counts as a tool that changes files, but which ones is never known.
      did.planned.remove(call.id);
    }
    drop(did);
    let Plan { needs, act } = plan?;
    let unseen = needs.iter().any(|need| {
      matches!(
        need,
        Need::Command { .. } | Need::Input { .. } | Need::ServerTool { .. }
      )
    });
    let act = match act {
      // Only once it begins: the person may still say no.
      Act::Run(work) if unseen => {
        let did = self.did.clone();
        Act::run(async move {
          lock(&did).unseen = true;
          work.await
        })
      }
      act => act,
    };
    Ok(Plan { needs, act })
  }
}

impl Did {
  /// A call is answered. Only now it is known whether what it planned was done.
  fn over(&mut self, id: &str, failed: bool) {
    let planned = self.planned.remove(id).unwrap_or_default();
    if failed {
      return;
    }
    for file in planned {
      match self.changed.iter_mut().find(|changed| changed.path == file.path) {
        Some(changed) => changed.is = file.is,
        None => self.changed.push(file),
      }
    }
  }

  fn told(&self) -> String {
    // One that was made and deleted again was never there.
    let changed: Vec<_> = self.changed.iter().filter(|file| file.was || file.is).collect();
    let mut told = match changed.is_empty() {
      true => "It changed no files.".into(),
      false => format!("It changed {}.", listed(&changed)),
    };
    // Their calls were given up. A change that has begun is still finished, and nobody learns of it here.
    if !self.planned.is_empty() {
      let files: Vec<_> = self.planned.values().flatten().collect();
      // Changes wait for each other, so one without names beside one with names has not begun.
      let what = match files.is_empty() {
        true => "files".into(),
        false => listed(&files),
      };
      told += &format!(" It ended while it was about to change {what}; look whether that was done.");
    }
    if self.unseen {
      told += " It also used commands or the user's servers, and those may have changed more.";
    }
    told
  }
}

fn listed(files: &[&Touched]) -> String {
  let name = |file: &&Touched| {
    let what = match (file.was, file.is) {
      (false, _) => " (new)",
      (true, false) => " (deleted)",
      (true, true) => "",
    };
    format!("`{}`{what}", file.path)
  };
  let mut names: Vec<_> = files.iter().take(MOST_FILES).map(name).collect();
  if files.len() > MOST_FILES {
    names.push(format!("and {} more", files.len() - MOST_FILES));
  }
  names.join(", ")
}

fn lock(did: &Mutex<Did>) -> MutexGuard<'_, Did> {
  did.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
  use super::*;

  fn touched(path: &str, was: bool, is: bool) -> Vec<Touched> {
    vec![Touched {
      path: path.into(),
      was,
      is,
    }]
  }

  #[test]
  fn delegate_tells_what_became_of_each_file() {
    let mut did = Did::default();
    assert_eq!(did.told(), "It changed no files.");
    for (path, was, is, failed) in [
      ("made", false, true, false),
      ("made", true, true, false),
      ("changed", true, true, false),
      ("gone", true, true, false),
      ("gone", true, false, false),
      ("never there", false, true, false),
      ("never there", true, false, false),
      ("refused", true, true, true),
    ] {
      did.planned.insert("1".into(), touched(path, was, is));
      did.over("1", failed);
    }
    assert_eq!(did.told(), "It changed `made` (new), `changed`, `gone` (deleted).");

    did.planned.insert("2".into(), Vec::new());
    assert!(did.told().contains("It ended while it was about to change files;"));
    did.planned.insert("3".into(), touched("open", true, true));
    did.unseen = true;
    let told = did.told();
    assert!(told.contains("It ended while it was about to change `open`;"), "{told}");
    assert!(told.ends_with("those may have changed more."), "{told}");
  }

  #[test]
  fn delegate_names_only_so_many_files() {
    let mut did = Did::default();
    for number in 0..MOST_FILES + 3 {
      did.changed.extend(touched(&number.to_string(), true, true));
    }
    let told = did.told();
    assert!(told.contains("`49`, and 3 more.") && !told.contains("`50`"), "{told}");
  }
}
