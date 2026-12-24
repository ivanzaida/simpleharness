use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde_json::Value;
use simpleharness_ui::step::State;

use crate::story::steps::words::text;
use crate::story::{Did, Line, Opens, Outcome, Step, Word};

pub enum Looks {
  At(String),
  Into(String),
  For,
}

impl Looks {
  pub fn of(tool: &str, arguments: &Value) -> Option<Self> {
    let path = || same(text(arguments, "path").unwrap_or_default());
    match tool {
      "read_file" => Some(Self::At(path())),
      "list_files" if text(arguments, "pattern").is_none() => Some(Self::Into(path())),
      "list_files" | "search" => Some(Self::For),
      _ => None,
    }
  }
}

/// Of `src\a.rs`, `./src/a.rs` and `src/a.rs` each is the same file.
fn same(path: &str) -> String {
  let parts = path.split(['/', '\\']).enumerate();
  let parts = parts.filter(|(at, part)| *part != "." && (*at == 0 || !part.is_empty()));
  parts.map(|(_, part)| part).collect::<Vec<_>>().join("/")
}

/// Is kept from one step to the next, for a chat can have thousands of them behind one another.
#[derive(Default)]
pub struct Explored {
  files: HashMap<String, usize>,
  folders: HashMap<String, usize>,
  searches: usize,
  running: BTreeMap<usize, u64>,
  stopped: BTreeMap<usize, Vec<Outcome>>,
}

impl Explored {
  pub fn add(&mut self, at: usize, looks: &Looks, step: &Step) {
    match looks {
      Looks::At(file) => *self.files.entry(file.clone()).or_default() += 1,
      Looks::Into(folder) => *self.folders.entry(folder.clone()).or_default() += 1,
      Looks::For => self.searches += 1,
    }
    self.stands(at, step);
  }

  pub fn take(&mut self, at: usize, looks: &Looks) {
    let less = |places: &mut HashMap<String, usize>, place: &String| {
      if let Some(many) = places.get_mut(place) {
        *many -= 1;
        if *many == 0 {
          places.remove(place);
        }
      }
    };
    match looks {
      Looks::At(file) => less(&mut self.files, file),
      Looks::Into(folder) => less(&mut self.folders, folder),
      Looks::For => self.searches -= 1,
    }
    self.running.remove(&at);
    self.stopped.remove(&at);
  }

  pub fn stands(&mut self, at: usize, step: &Step) {
    self.running.remove(&at);
    self.stopped.remove(&at);
    match step.state {
      State::Running { since } => _ = self.running.insert(at, since),
      State::Stopped { .. } => _ = self.stopped.insert(at, step.result.clone()),
      State::Done { .. } | State::Failed { .. } => {}
    }
  }

  pub fn is_running(&self) -> bool {
    !self.running.is_empty()
  }

  pub fn step(&self, inside: Arc<[Arc<Line>]>) -> Step {
    let mut counts = vec![
      ("steps.explored.files", self.files.len()),
      ("steps.explored.folders", self.folders.len()),
      ("steps.explored.searches", self.searches),
    ];
    counts.retain(|(_, many)| *many > 0);
    let runs = self.running.values().next();
    let stopped = self.stopped.values().next_back();
    let (state, key, result) = match (runs, stopped) {
      (Some(since), _) => (State::Running { since: *since }, "steps.explore.does", Vec::new()),
      (None, Some(how)) => (State::Stopped { after: None }, "steps.explore.did", how.clone()),
      (None, None) => (State::Done { after: None }, "steps.explore.did", Vec::new()),
    };
    Step {
      state,
      did: Did {
        key,
        key_of_helper: "steps.explore.helper",
        many: None,
        places: vec![("what", Word::Counts(counts))],
      },
      lines: None,
      result,
      opens: Opens::Steps(inside),
    }
  }
}
