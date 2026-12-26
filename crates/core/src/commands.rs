use std::path::{Path, PathBuf};

use simpleharness_link::changes::{Edited, How};
use simpleharness_link::commands::{Command, Offered};
use simpleharness_link::told;
use simpleharness_link::told::Told;

use crate::scripts::find::{self, Folder, Loaded};
use crate::skills;

const MOST_NAMED: usize = 200;

const PLAN: &str = "The user wants to see a plan first. Until they have said yes to one that you show with `present_plan`, you can only \
                    read, whatever you were told about what runs without asking: a change to a file, a command, the browser and \
                    the tools of the user's servers are refused, and so they are for a helper. So look at all that the plan \
                    depends on, show it, and wait for the answer. After the yes you carry it out. None of this counts any more for \
                    what the user writes after this turn.";
const APPROVED: &str = "The user wanted to see a plan first, and has said yes to the one that you find in <begun>. So carry it out from \
                        where it stands, and do not show it again. What you were told about what runs without asking counts again.";

const REVIEW: &str = "The user wants you to review what was changed in this chat, by whichever agent. Read each of these files as \
                      it is now, and what depends on it. Look for faults first: what does not work, what was forgotten, what \
                      breaks something else. Then for what can be simpler. Change nothing. Name for each thing the file, the \
                      line and when it goes wrong, the worst first, and say so if there is nothing.";
const NOTHING_CHANGED: &str = "The user wants you to review what was changed in this chat, but no file was changed here with the \
                               tools for that. A command can have changed some. If it is not clear from the chat what is meant, \
                               ask the user.";

/// As the message is told, which can be long after it was sent: it can be tried again.
#[derive(Debug, Default)]
pub struct SoFar {
  pub changed_files: Vec<Edited>,
  pub plan: PlanFirst,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PlanFirst {
  Wanted,
  Approved,
  #[default]
  NotWanted,
}

pub trait Commands: Send + Sync + 'static {
  /// The error can stand within another sentence. It blocks.
  fn told(&self, command: &Command, message: &str, chat: &SoFar) -> Result<String, Told>;
}

pub struct InWorktree {
  pub repository: PathBuf,
  pub top: PathBuf,
}

pub struct OfProject {
  pub project: PathBuf,
  pub trusted: Vec<PathBuf>,
  pub data: PathBuf,
  pub home: Option<PathBuf>,
  pub worktree: Option<InWorktree>,
}

impl OfProject {
  /// The message with which a chat begins names a file of the project, for the worktree is not there yet.
  fn here(&self, file: &str) -> PathBuf {
    let moved = self.worktree.as_ref().and_then(|InWorktree { repository, top }| {
      let file = Path::new(file);
      let below = file.strip_prefix(repository).ok().filter(|_| !file.starts_with(top))?;
      Some(top.join(below))
    });
    moved.unwrap_or_else(|| file.into())
  }

  /// It blocks, like the next one.
  pub fn offered(&self) -> Vec<Offered> {
    let skills = self.all().into_iter().map(|own| own.offered);
    let scripts = find::offered(&self.project, Some(&self.data), self.home.as_deref());
    skills.chain(scripts).collect()
  }

  /// Only one that is offered now: a window could name any file.
  pub fn script(&self, name: &str, file: &str) -> Result<Loaded, Told> {
    let folders = [
      Folder::of_project(&self.project, Some(&self.data)),
      self.home.as_deref().and_then(Folder::of_person),
    ];
    let here = self.here(file);
    let mut folders = folders.into_iter().flatten();
    let folder = folders.find(|folder| Path::new(&folder.shown(&format!("{name}.js"))) == here);
    let folder = folder.ok_or_else(|| told!("command.gone", name, file))?;
    folder.load(name).map_err(|why| match &*why.key {
      "script.not_there" => told!("command.gone", name, file),
      _ => told!("command.unusable", name, why),
    })
  }

  fn all(&self) -> Vec<skills::Own> {
    skills::offered(&self.project, &self.trusted, Some(&self.data), self.home.as_deref())
  }
}

impl Commands for OfProject {
  fn told(&self, command: &Command, message: &str, chat: &SoFar) -> Result<String, Told> {
    let words = command.words(message).unwrap_or_default();
    match command {
      Command::Plan => Ok(match chat.plan {
        PlanFirst::Wanted => format!("{words}\n\n{PLAN}"),
        PlanFirst::Approved => format!("{words}\n\n{APPROVED}"),
        PlanFirst::NotWanted => words.into(),
      }),
      Command::Review => Ok(review(message, &chat.changed_files)),
      Command::Compact | Command::Script { .. } => Ok(message.into()),
      // Only one that is offered now: a window could name any file.
      Command::Skill { name, file } => {
        let here = self.here(file);
        let own = self.all().into_iter().find(|own| Path::new(&own.offered.file) == here);
        own
          .ok_or_else(|| told!("command.gone", name, file))?
          .told(message, words)
      }
    }
  }
}

fn review(message: &str, changed: &[Edited]) -> String {
  if changed.is_empty() {
    return format!("{message}\n\n{NOTHING_CHANGED}");
  }
  let named = changed.iter().take(MOST_NAMED).map(|file| {
    let how = match (&file.from, file.how) {
      (Some(from), _) => format!("moved from `{from}`"),
      (None, How::New) => "new".into(),
      (None, How::Deleted) => "deleted".into(),
      (None, How::Changed) => "changed".into(),
    };
    let lines = file
      .lines
      .map(|lines| format!(", {} lines added and {} removed", lines.added, lines.removed));
    format!("\n- `{}`, {how}{}", file.path, lines.unwrap_or_default())
  });
  let named: String = named.collect();
  let more = match changed.len().saturating_sub(MOST_NAMED) {
    0 => String::new(),
    more => format!("\n- and {more} more"),
  };
  format!("{message}\n\n{REVIEW}\n{named}{more}")
}
