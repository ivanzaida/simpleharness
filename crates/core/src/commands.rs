//! What an agent is told in place of a message that begins with a command.

use std::path::PathBuf;

use simpleharness_link::changes::{Edited, How};
use simpleharness_link::commands::{Command, Offered};
use simpleharness_link::told;
use simpleharness_link::told::Told;

use crate::skills;

const MOST_NAMED: usize = 200;

const PLAN: &str = "The user wants to see a plan first. Until they have said yes to one that you show with `present_plan`, you can only \
                    read, whatever you were told about what runs without asking: a change to a file, a command, the browser and \
                    the tools of the user's servers are refused, and so they are for a helper. So look at all that the plan \
                    depends on, show it, and wait for the answer. After the yes you carry it out.";

const REVIEW: &str = "The user wants you to review what was changed in this chat, by whichever agent. Read each of these files as \
                      it is now, and what depends on it. Look for faults first: what does not work, what was forgotten, what \
                      breaks something else. Then for what can be simpler. Change nothing. Name for each thing the file, the \
                      line and when it goes wrong, the worst first, and say so if there is nothing.";
const NOTHING_CHANGED: &str = "The user wants you to review what was changed in this chat, but no file was changed here with the \
                               tools for that. A command can have changed some. If it is not clear from the chat what is meant, \
                               ask the user.";

pub trait Commands: Send + Sync + 'static {
  /// `changed` are the files of the chat. The error is for the person, and can stand within another sentence. It blocks.
  fn told(&self, command: &Command, text: &str, changed: &[Edited]) -> Result<String, Told>;
}

pub struct OfProject {
  pub project: PathBuf,
  pub trusted: Vec<PathBuf>,
  pub data: PathBuf,
  pub home: Option<PathBuf>,
}

impl OfProject {
  /// It blocks.
  pub fn offered(&self) -> Vec<Offered> {
    self.all().into_iter().map(|own| own.offered).collect()
  }

  fn all(&self) -> Vec<skills::Own> {
    skills::offered(&self.project, &self.trusted, Some(&self.data), self.home.as_deref())
  }
}

impl Commands for OfProject {
  fn told(&self, command: &Command, text: &str, changed: &[Edited]) -> Result<String, Told> {
    let words = command.words(text).unwrap_or_default();
    match command {
      Command::Plan => Ok(format!("{words}\n\n{PLAN}")),
      Command::Review => Ok(review(text, changed)),
      Command::Compact => Ok(text.into()),
      // Only one that is offered now: a window could name any file.
      Command::Skill { name, file } => {
        let own = self.all().into_iter().find(|own| own.offered.file == *file);
        own.ok_or_else(|| told!("command.gone", name, file))?.told(text, words)
      }
    }
  }
}

fn review(text: &str, changed: &[Edited]) -> String {
  if changed.is_empty() {
    return format!("{text}\n\n{NOTHING_CHANGED}");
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
  format!("{text}\n\n{REVIEW}\n{named}{more}")
}
