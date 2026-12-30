use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use simpleharness_link::changes::{Edited, How};
use simpleharness_link::commands::{Command, Offered};
use simpleharness_link::told;
use simpleharness_link::told::Told;

use crate::scripts::find::{self, Folder, Loaded};
use crate::skills;
use crate::tools::path::OwnData;
use crate::worktrees::committed::Committed;

const MOST_NAMED: usize = 200;

const PLAN: &str = "The user wants to see a plan first. Until they have said yes to one that you show with `present_plan`, you can only \
                    read, whatever you were told about what runs without asking: a change to a file, a command, the browser and \
                    the tools of the user's servers are refused, and so they are for a helper. So look at all that the plan \
                    depends on, show it, and wait for the answer. After the yes you carry it out. None of this counts any more for \
                    what the user writes after this turn.";
const APPROVED: &str = "The user wanted to see a plan first, and has said yes to the one that you find in <begun>, or in <memory> if it is not there. So carry it out from \
                        where it stands, and do not show it again. What you were told about what runs without asking counts again.";

const REVIEW: &str = "The user wants you to review what was changed in this chat, by whichever agent. Read each of these files as \
                      it is now, and what depends on it. Look for faults first: what does not work, what was forgotten, what \
                      breaks something else. Then for what can be simpler. Change nothing. Name for each thing the file, the \
                      line and when it goes wrong, the worst first, and say so if there is nothing.";
const NOTHING_CHANGED: &str = "The user wants you to review what was changed in this chat, but no file was changed here with the \
                               tools for that. A command can have changed some. If it is not clear from the chat what is meant, \
                               ask the user.";

const GOAL: &str = "This is a goal of the user, and you work on by yourself until it holds. After each of your turns the app checks whether it \
                    does, with a command that the user has chosen or by asking a model that reads this chat. If it does not, you are told what \
                    the check has said and go on. So do as much as you can in this turn, and end it when you think that the goal is reached: \
                    say then what shows that it is. You cannot declare it reached, nor change it or how it is checked. Reach what is meant, and \
                    never by weakening what the check looks at, such as a test. It allows nothing: what needs a yes still does. If you cannot go \
                    on without the user, ask them.";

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
  pub data: OwnData,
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
    let folders: Vec<_> = folders.into_iter().flatten().collect();
    let here = self.here(file);
    // The folder of the person can be the repository around the project, and their own command is where it says it is.
    let named = folders.iter().find(|folder| has_it(folder, name, file.as_ref()));
    let folder = named.or_else(|| folders.iter().find(|folder| has_it(folder, name, &here)));
    let folder = folder.ok_or_else(|| gone(name, &here))?;
    let path = folder.shown(&format!("{name}.js"));
    folder.load(name).map_err(|why| cannot_run(name, path.as_ref(), why))
  }

  /// Asked in the project, before the worktree is made in which the command is to run. It blocks.
  pub fn comes_along(&self, command: &Command, committed: &Arc<Committed>) -> Result<(), Told> {
    let (Command::Script { name, file } | Command::Skill { name, file }) = command else {
      return Ok(());
    };
    let path = Path::new(file);
    let not_there = || match (path.exists(), &committed.begins_at) {
      (false, _) => gone(name, path),
      (true, Some(commit)) => told!("command.not_in_commit", name, commit),
      (true, None) => told!("command.not_committed", name, file),
    };
    if let Command::Skill { .. } = command {
      return (self.own_skill(file).is_some() || committed.has(path))
        .then_some(())
        .ok_or_else(not_there);
    }
    let own = self.home.as_deref().and_then(Folder::of_person);
    if let Some(own) = own.filter(|folder| has_it(folder, name, path)) {
      return own.load(name).map(drop).map_err(|why| cannot_run(name, path, why));
    }
    let folder = Folder::of_project(&self.project, Some(&self.data));
    let folder = folder.filter(|folder| has_it(folder, name, path));
    let folder = folder.ok_or_else(|| gone(name, path))?;
    if !committed.has(folder.shown(&format!("{name}.js")).as_ref()) {
      return Err(not_there());
    }
    let is_unclear = Rc::new(Cell::new(false));
    let read = {
      let (folder, committed, is_unclear) = (folder.clone(), committed.clone(), is_unclear.clone());
      move |file: &str| match committed.read(folder.shown(file).as_ref()) {
        Some(read) => read.map_err(|error| {
          is_unclear.set(true);
          error.told()
        }),
        None => Err(match &committed.begins_at {
          Some(commit) => told!("script.not_in_commit", file, commit),
          None => told!("script.not_committed", file),
        }),
      }
    };
    match folder.load_as_read_by(name, read) {
      // Then it comes out once the worktree is there.
      Err(why) if !is_unclear.get() => Err(cannot_run(name, path, why)),
      _ => Ok(()),
    }
  }

  fn own_skill(&self, file: &str) -> Option<skills::Own> {
    let mut own = skills::of_person(self.home.as_deref()?).into_iter();
    own.find(|own| own.offered.file == file)
  }

  fn all(&self) -> Vec<skills::Own> {
    skills::offered(&self.project, &self.trusted, Some(&self.data), self.home.as_deref())
  }
}

fn has_it(folder: &Folder, name: &str, file: &Path) -> bool {
  let small = |path: &Path| path.to_string_lossy().to_lowercase();
  small(folder.shown(&format!("{name}.js")).as_ref()) == small(file)
}

fn gone(name: &str, file: &Path) -> Told {
  told!("command.gone", name, file = file.display().to_string())
}

fn cannot_run(name: &str, file: &Path, why: Told) -> Told {
  match &*why.key {
    "script.not_there" => gone(name, file),
    _ => told!("command.unusable", name, why),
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
      Command::Goal => Ok(format!("{words}\n\n{GOAL}")),
      Command::Compact | Command::Script { .. } => Ok(message.into()),
      // Only one that is offered now: a window could name any file.
      Command::Skill { name, file } => {
        let here = self.here(file);
        // In a worktree of the repository that the person's own folder is, a copy of their skill has its name and comes first.
        let own = self.own_skill(file).or_else(|| {
          let mut all = self.all().into_iter();
          all.find(|own| Path::new(&own.offered.file) == here)
        });
        own.ok_or_else(|| gone(name, &here))?.told(message, words)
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
