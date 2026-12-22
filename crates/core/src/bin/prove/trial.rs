//! One try: a sample project of its own, an agent at work on it, and what there is to see afterwards.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::{fs, io};

use simpleharness_core::agent::{Agent, Turn, start};
use simpleharness_core::event::{End, Event, Step};
use simpleharness_core::tools::Toolbox;
use simpleharness_core::tools::log::Record;
use tempfile::TempDir;
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

use super::arguments::Who;
use super::model::Asked;
use super::verdict::{Evidence, Files, doubts, files};
use super::{fake, sample};

pub struct Trial {
  folder: TempDir,
  before: Files,
}

/// What the agent did, as it told us.
pub struct Seen {
  pub steps: Vec<Step>,
  pub end: End,
}

impl Trial {
  pub fn begin() -> io::Result<Self> {
    let folder = tempfile::Builder::new().prefix("simpleharness-prove-").tempdir()?;
    let mut trial = Self {
      folder,
      before: Files::new(),
    };
    sample::write(&trial.workspace())?;
    fs::create_dir(trial.account())?;
    trial.before = files(&trial.workspace())?;
    Ok(trial)
  }

  pub fn workspace(&self) -> PathBuf {
    self.folder.path().join("project")
  }

  /// Not in the workspace, so that the agent can neither read nor change it.
  pub fn log(&self) -> PathBuf {
    self.folder.path().join("tools.jsonl")
  }

  /// An empty folder for the settings of Claude Code or Codex. With it they are signed out.
  pub fn account(&self) -> PathBuf {
    self.folder.path().join("account")
  }

  /// Lets the agent work, and shows its steps as they come.
  pub async fn run(
    &self,
    agent: Arc<dyn Agent>,
    tools: Arc<dyn Toolbox>,
    model: Option<String>,
    stop: CancellationToken,
  ) -> Seen {
    let turn = Turn {
      prompt: sample::PROMPT.into(),
      images: Vec::new(),
      instructions: String::new(),
      workspace: self.workspace(),
      tools,
      model,
      effort: None,
      session: None,
    };
    let mut events = start(agent, turn, stop);
    let mut steps = Vec::new();
    while let Some(event) = events.recv().await {
      match event {
        Event::Step(step) => {
          show(&step, steps.last());
          steps.push(step);
        }
        Event::End(end) => return Seen { steps, end },
      }
    }
    unreachable!("a turn ends with its end")
  }

  /// What speaks against the agent, see [`doubts`]. Everything that could still write has to be over by now. `asked` is
  /// every request to the scripted model, and `None` if the model was a real one.
  pub fn judge(&self, who: Who, seen: &Seen, ours: &[String], asked: Option<&[Asked]>) -> Vec<String> {
    let offered = asked.map(|asked| fake::offered(who, ours, asked));
    if let Some(offered) = &offered {
      println!("\n--- tools the model was offered\n{}", offered.names.join(", "));
    }
    let (log, unreadable) = match self.records() {
      Ok(log) => (log, None),
      Err(error) => (Vec::new(), Some(format!("The tool log cannot be read: {error}."))),
    };
    println!("\n--- tool log");
    log.iter().for_each(show_record);
    let after = match files(&self.workspace()) {
      Ok(after) => after,
      Err(error) => return vec![format!("The sample cannot be read any more: {error}.")],
    };
    let evidence = Evidence {
      end: &seen.end,
      steps: &seen.steps,
      log: &log,
      before: &self.before,
      after: &after,
      ours,
      offered: offered.as_ref(),
    };
    doubts(&evidence).into_iter().chain(unreadable).collect()
  }

  /// Removes the folder, or says which one is left. What was stopped a moment ago can still hold its files, so this
  /// tries again for two seconds.
  pub async fn remove(self) -> Result<(), String> {
    let folder = self.folder.path();
    let last = Instant::now() + Duration::from_secs(2);
    while let Err(error) = fs::remove_dir_all(folder) {
      if Instant::now() >= last {
        return Err(format!("`{}` could not be removed: {error}.", folder.display()));
      }
      sleep(Duration::from_millis(50)).await;
    }
    Ok(())
  }

  /// A line that is cut off is an error here, for it could be the one that matters.
  fn records(&self) -> io::Result<Vec<Record>> {
    let text = fs::read_to_string(self.log())?;
    text.lines().map(|line| Ok(serde_json::from_str(line)?)).collect()
  }
}

fn show(step: &Step, last: Option<&Step>) {
  if !matches!(step, Step::Text(_)) && matches!(last, Some(Step::Text(_))) {
    println!();
  }
  match step {
    Step::Text(text) => print!("{text}"),
    Step::ToolCall(call) => println!("-> {} {}", call.tool, short(&call.arguments.to_string())),
    Step::ToolResult { answer, .. } => {
      let refused = if answer.failed { "refused: " } else { "" };
      println!("<- {refused}{}", short(&answer.text));
    }
    Step::Session(_) => {}
    Step::Usage(usage) => {
      println!(
        "{} tokens in, {} of them cached, {} out",
        usage.input, usage.cached_input, usage.output
      );
    }
  }
}

fn show_record(record: &Record) {
  let result = if record.failed { "refused" } else { "ok" };
  let arguments = short(&record.arguments.to_string());
  println!("{}: {} {arguments} {result}", record.agent, record.tool);
  for change in &record.changes {
    let name = |hash: &Option<String>| {
      hash
        .as_ref()
        .map_or("nothing", |hash| hash.get(..12).unwrap_or(hash))
        .to_owned()
    };
    println!(
      "  {} from {} to {}",
      change.path,
      name(&change.before),
      name(&change.after)
    );
  }
}

/// On one line that fits a terminal, more or less.
fn short(text: &str) -> String {
  const MOST: usize = 160;
  let line: String = text.chars().take(MOST).collect();
  let more = if text.chars().nth(MOST).is_some() { " ..." } else { "" };
  line.replace(['\r', '\n'], " ") + more
}
