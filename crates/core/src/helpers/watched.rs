use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use crate::tools::log::By;
use futures_util::future::BoxFuture;
use simpleharness_link::worktree::Names;

use super::Helpers;
use super::rights::{Allowed, Rights};
use crate::tools::approval::Need;
use crate::tools::delegate::NAME;
use crate::tools::path::plain;
use crate::tools::send_message::AskAgent;
use crate::tools::tool::{Act, Call, Plan, Shelf, Tool};
use crate::tools::{Desk, Door, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use crate::worktrees::is_place;

const MOST_FILES: usize = 50;
const MOST_NAMED: usize = 20;

pub(super) struct Watched {
  desk: Arc<Desk>,
  door: Door,
  /// A helper that goes on can do so with another one.
  with: Mutex<Option<By>>,
  shelf: Arc<Watching>,
  helper_of: String,
  asks: Option<Arc<dyn Tool>>,
}

/// It leaves out `delegate`: helpers that waited for others could hold all places that those wait for.
#[derive(Default)]
struct Watching {
  shelves: Mutex<Vec<Arc<dyn Shelf>>>,
  did: Arc<Mutex<Did>>,
}

#[derive(Default)]
struct Did {
  /// By the id of the call. The list is empty as long as it is not known which files, or whether any at all.
  planned: HashMap<String, Vec<Touched>>,
  changed: Vec<Touched>,
  unseen: bool,
  been_in: BTreeSet<PathBuf>,
}

struct Touched {
  path: String,
  was: bool,
  is: bool,
}

impl Watched {
  pub fn new(desk: Arc<Desk>, number: u32, helper_of: &str, helpers: Option<Weak<Helpers>>) -> Self {
    let shelf = Arc::<Watching>::default();
    Self {
      door: Door::for_helper(desk.clone(), vec![shelf.clone()], number, helper_of),
      desk,
      with: Mutex::default(),
      shelf,
      helper_of: helper_of.into(),
      asks: helpers.map(|helpers| Arc::new(AskAgent { helpers, number }) as Arc<dyn Tool>),
    }
  }

  /// Which files the helper has read is known only for this one.
  pub fn is_for(&self, desk: &Arc<Desk>, helper_of: &str) -> bool {
    Arc::ptr_eq(&self.desk, desk) && self.helper_of == helper_of
  }

  pub fn desk(&self) -> &Arc<Desk> {
    &self.desk
  }

  pub fn begin(&self, mut shelves: Vec<Arc<dyn Shelf>>, with: By, rights: &Rights) {
    self.door.only_reads(rights.read_only);
    if let Some(asks) = &self.asks {
      shelves.push(Arc::new(Allowed {
        shelf: Arc::new(vec![asks.clone()]),
        // Whatever tools its role names: it changes nothing.
        rights: rights.only_without(),
      }));
    }
    *self.with.lock().unwrap_or_else(PoisonError::into_inner) = Some(with);
    *self.shelf.shelves.lock().unwrap_or_else(PoisonError::into_inner) = shelves;
    self.has_done_nothing();
  }

  pub fn has_done_nothing(&self) {
    *lock(&self.shelf.did) = Did::default();
  }

  pub fn did(&self) -> String {
    lock(&self.shelf.did).told()
  }

  pub fn has_been_in(&self, worktree: &Path) -> bool {
    lock(&self.shelf.did).been_in.contains(&small(worktree))
  }

  /// Also whether there may be more that nobody can tell.
  pub fn changed(&self) -> (Names, bool) {
    lock(&self.shelf.did).names()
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
      let door = self
        .door
        .for_helper_turn(self.with.lock().unwrap_or_else(PoisonError::into_inner).clone());
      let answer = door.call(agent, call).await;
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

  fn why_not(&self, name: &str) -> Option<String> {
    let shelves = self.shelves.lock().unwrap_or_else(PoisonError::into_inner).clone();
    shelves.iter().find_map(|shelf| shelf.why_not(name))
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

  fn names_in_roles(&self) -> Vec<String> {
    self.tool.names_in_roles()
  }

  fn on_demand(&self) -> bool {
    self.tool.on_demand()
  }

  fn changes_files(&self) -> bool {
    self.tool.changes_files()
  }

  fn named_keys(&self, call: &Call) -> Vec<String> {
    self.tool.named_keys(call)
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    if !self.tool.changes_files() {
      lock(&self.did).planned.remove(call.id);
    }
    let plan = self.tool.plan(call);
    let mut did = lock(&self.did);
    if let Ok(plan) = &plan {
      did.been_in.extend(worktrees_of(plan));
    }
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
    let unseen = self.tool.definition().name == "use_command"
      || needs.iter().any(|need| {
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

fn worktrees_of(plan: &Plan) -> Vec<PathBuf> {
  let changed = match &plan.act {
    Act::Change { changes, .. } => &changes[..],
    _ => &[],
  };
  let changed = changed.iter().map(|change| change.place.full.as_path());
  let named = plan.needs.iter().filter_map(|need| match need {
    Need::Read(place) | Need::Change(place) | Need::Program { folder: place, .. } => Some(place.full.as_path()),
    Need::Command { folder, .. } => Some(folder.as_path()),
    _ => None,
  });
  let tops = named.chain(changed).filter_map(|path| {
    let mut around = path.ancestors();
    around.find(|folder| folder.parent().is_some_and(is_place))
  });
  tops.map(small).collect()
}

fn small(path: &Path) -> PathBuf {
  plain(path).to_lowercase().into()
}

impl Did {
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

  /// One that was made and deleted again was never there.
  fn changed(&self) -> Vec<&Touched> {
    self.changed.iter().filter(|file| file.was || file.is).collect()
  }

  fn names(&self) -> (Names, bool) {
    let changed = self.changed();
    let first = changed.iter().take(MOST_NAMED).map(|file| file.path.clone());
    let names = Names {
      count: changed.len() as u64,
      first: first.collect(),
    };
    (names, self.unseen || !self.planned.is_empty())
  }

  fn told(&self) -> String {
    let changed = self.changed();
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
