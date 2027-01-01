use std::collections::HashSet;
use std::sync::Arc;

use serde_json::Value;
use simpleharness_link::changes::Lines;
use simpleharness_ui::step::State;

use super::words::{agent_of_helper, one_line, said, text, wanted};
use super::{Call, sum};
use crate::story::{Brought, Did, Line, Opens, Outcome, Says, Step, Word};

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

#[derive(Default)]
pub struct Summary {
  steps: usize,
  helpers: usize,
  helped_by: Vec<Word>,
  edits: HashSet<String>,
  made: usize,
  deleted: usize,
  commands: usize,
  files: HashSet<String>,
  folders: HashSet<String>,
  searches: usize,
  outputs: usize,
  other: usize,
  servers: Vec<String>,
  lines: Option<Lines>,
  millis: u64,
  span: Option<(u64, u64)>,
  failed: usize,
  last_back: u64,
  last_failed: bool,
  stopped: Option<Vec<Outcome>>,
  pictures: Vec<Brought>,
}

impl Call {
  pub fn tool_name(&self) -> &str {
    if self.is("call_tool")
      && let Some(name) = text(&self.arguments, "name")
    {
      return name;
    }
    &self.tool
  }

  pub(super) fn server(&self) -> Option<&str> {
    if let Some((server, _)) = &self.permit.server_tool {
      return Some(server);
    }
    if matches!(&*self.tool, "list_mcp_resources" | "read_mcp_resource") {
      return text(&self.arguments, "server");
    }
    let (server, tool) = self.tool_name().split_once("__")?;
    (!server.is_empty() && !tool.is_empty()).then_some(server)
  }

  fn span(&self) -> (u64, u64) {
    let back = self.back.as_ref().map(|(at, _)| *at);
    let (since, until) = match &self.handed {
      Some(handed) => (handed.since, handed.over.as_ref().map(|(at, _)| *at).or(back)),
      None => (self.since(), back),
    };
    (since, until.unwrap_or(since).max(since))
  }

  pub fn same_tool(&self, other: &Call) -> bool {
    if self.looks.is_some() && other.looks.is_some() {
      return true;
    }
    self.tool_name() == other.tool_name()
      && !self.is("delegate")
      && (!matches!(&*self.tool, "list_mcp_resources" | "read_mcp_resource") || self.server() == other.server())
      && (!self.is("use_command") || self.arguments.get("name") == other.arguments.get("name"))
      && (!self.is("run_command") || self.arguments.get("command") == other.arguments.get("command"))
      && (!self.is("task_output") || self.reads_the_same_task(other))
      && said(self).map(|said| said.says) == said(other).map(|said| said.says)
  }

  /// A runner that starts again counts its tasks from 1, so the number alone can be that of another command.
  fn reads_the_same_task(&self, other: &Call) -> bool {
    self.arguments.get("task") == other.arguments.get("task") && self.aims == other.aims
  }
}

impl Summary {
  pub fn len(&self) -> usize {
    self.steps
  }

  fn only_looks(&self) -> bool {
    self.helpers == 0
      && self.edits.is_empty()
      && self.made == 0
      && self.deleted == 0
      && self.commands == 0
      && self.other == 0
      && self.servers.is_empty()
  }

  fn only_reads(&self) -> bool {
    self.only_looks() && self.outputs == 0
  }

  /// Its words say how many steps there were, so nothing has to say "3 times" as well.
  pub fn counts_each_step(&self) -> bool {
    self.only_reads() || [self.made, self.deleted].contains(&self.steps)
  }

  pub fn only_reads_outputs(&self) -> bool {
    self.only_looks() && self.files.is_empty() && self.folders.is_empty() && self.searches == 0
  }

  pub fn add(&mut self, call: &Call, step: &Step) {
    self.steps += 1;
    self.pictures.extend(step.pictures.iter().cloned());
    self.lines = sum([self.lines, step.lines]);
    let has_failed = matches!(step.state, State::Failed { .. });
    self.failed += usize::from(has_failed);
    // One that began earlier can be over later.
    let back = call.came_back.unwrap_or(u64::MAX);
    if back >= self.last_back {
      (self.last_back, self.last_failed) = (back, has_failed);
    }
    let after = match step.state {
      State::Done { after } | State::Failed { after } => after,
      State::Stopped { after } => {
        self.stopped = Some(step.result.clone());
        after
      }
      State::Running { .. } | State::LastSeen { .. } => unreachable!(),
    };
    let elapsed = after.or_else(|| call.back.as_ref().map(|(at, _)| at.saturating_sub(call.since())));
    self.millis = self.millis.saturating_add(elapsed.unwrap_or_default());
    let (since, until) = call.span();
    let (first, last) = self.span.unwrap_or((since, until));
    self.span = Some((first.min(since), last.max(until)));
    match &call.looks {
      Some(Looks::At(file)) => _ = self.files.insert(file.clone()),
      Some(Looks::Into(folder)) => _ = self.folders.insert(folder.clone()),
      Some(Looks::For) => self.searches += 1,
      None if call.is_edit() => {
        if !call.changes.is_empty() {
          self.edits.extend(call.changes.iter().map(|file| same(&file.path)));
        } else {
          let paths = wanted(call);
          if paths.is_empty() || has_failed || matches!(step.state, State::Stopped { .. }) {
            self.other += 1;
          } else {
            self.edits.extend(paths.iter().map(|(path, _)| same(path)));
          }
        }
      }
      None if call.is("delegate") => {
        self.helpers += 1;
        let agent = agent_of_helper(call);
        if !self.helped_by.contains(&agent) {
          self.helped_by.push(agent);
        }
      }
      None if call.is("worktree_add") && matches!(step.state, State::Done { .. }) => self.made += 1,
      None if call.is("worktree_delete") && matches!(step.state, State::Done { .. }) => self.deleted += 1,
      None if call.is("run_command") => self.commands += 1,
      None if call.is("task_output") => self.outputs += 1,
      None => match call.server() {
        Some(server) => {
          let name = one_line(server);
          if !self.servers.contains(&name) {
            self.servers.push(name);
          }
        }
        None => self.other += 1,
      },
    }
  }

  fn did(&self) -> Did {
    let mut counts = Vec::new();
    let mut key = "steps.group.used";
    if self.helpers > 0 {
      key = "steps.group.delegated";
      counts.push(("steps.counts.tasks", self.helpers));
    }
    if !self.edits.is_empty() {
      if counts.is_empty() {
        key = "steps.group.edited";
        counts.push(("steps.counts.files", self.edits.len()));
      } else {
        counts.push(("steps.counts.edited", self.edits.len()));
      }
    }
    for (many, alone, phrase) in [
      (self.made, "steps.group.made", "steps.counts.made"),
      (self.deleted, "steps.group.deleted", "steps.counts.deleted"),
    ] {
      if many == 0 {
        continue;
      }
      if counts.is_empty() {
        key = alone;
        counts.push(("steps.counts.worktrees", many));
      } else {
        counts.push((phrase, many));
      }
    }
    if self.commands > 0 {
      if counts.is_empty() {
        key = "steps.group.ran";
        counts.push(("steps.counts.commands", self.commands));
      } else {
        counts.push(("steps.counts.ran", self.commands));
      }
    }
    let mut first = true;
    for (many, noun, phrase) in [
      (self.files.len(), "steps.counts.files", "steps.counts.explored_files"),
      (
        self.folders.len(),
        "steps.counts.folders",
        "steps.counts.explored_folders",
      ),
      (self.searches, "steps.counts.searches", "steps.counts.explored_searches"),
    ] {
      if many == 0 {
        continue;
      }
      if counts.is_empty() {
        key = "steps.group.explored";
      }
      counts.push((if first && !counts.is_empty() { phrase } else { noun }, many));
      first = false;
    }
    if self.outputs > 0 {
      if counts.is_empty() {
        key = "steps.group.read";
        counts.push(("steps.counts.output", self.outputs));
      } else {
        counts.push(("steps.counts.read_output", self.outputs));
      }
    }
    if self.other > 0 {
      counts.push((
        if counts.is_empty() {
          "steps.counts.tools"
        } else {
          "steps.counts.used"
        },
        self.other,
      ));
    }
    let mut places = Vec::new();
    if let [agent] = &*self.helped_by {
      places.push(("tasks", Word::Counts(vec![counts.remove(0)])));
      places.push(("agent", agent.clone()));
      key = match counts.is_empty() {
        true => "steps.group.delegated_to",
        false => "steps.group.delegated_to_and",
      };
    }
    places.push(("what", Word::Counts(counts)));
    places.push(("servers", Word::Servers(self.servers.clone())));
    Did {
      key,
      key_of_helper: key,
      places,
      has_chat: false,
    }
  }

  pub fn step(&self, inside: Arc<[Arc<Line>]>, repeated: Option<(&Call, &Step)>) -> Step {
    // Helpers work at the same time, so a sum would say more than has passed.
    let millis = match self.span {
      Some((since, until)) if self.helpers > 0 => until.saturating_sub(since),
      _ => self.millis,
    };
    let after = (millis > 0).then_some(millis);
    let (state, mut result) = if self.last_failed {
      (State::Failed { after }, vec![Outcome::StepsFailed(self.failed)])
    } else if let Some(result) = &self.stopped {
      (State::Stopped { after }, result.clone())
    } else {
      (State::Done { after }, Vec::new())
    };
    if repeated.is_some() && !self.counts_each_step() {
      result.push(Outcome::Times(self.steps));
    }
    let did = match repeated {
      Some((call, first)) if !self.counts_each_step() && self.edits.is_empty() => {
        if inside
          .iter()
          .all(|line| !matches!(&line.says, Says::Step(step) if step.did != first.did))
        {
          first.did.clone()
        } else {
          Did::used(call)
        }
      }
      _ => self.did(),
    };
    Step {
      state,
      did,
      lines: self.lines,
      result,
      pictures: self.pictures.as_slice().into(),
      opens: Opens::Steps(inside),
      is_joined: true,
    }
  }
}
