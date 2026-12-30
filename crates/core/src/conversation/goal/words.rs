use simpleharness_link::goal::{By, Checked};

use crate::tools::commands::long;
use crate::tools::web_fetch::from_outside;

const APP: &str = prompt!("from-the-app");
pub(super) const LONGEST_RETOLD: usize = 300;

pub fn told(checked: &Checked) -> String {
  let Checked {
    condition,
    by,
    holds,
    said,
    took,
  } = checked;
  let took = long(*took);
  let result = match by {
    By::Command { command, folder, code } => {
      let ran = format!(
        "Checked with the command `{command}`{}: exit code {code} after {took}.",
        place(folder)
      );
      match (holds, said.trim()) {
        (true, _) | (false, "") => ran,
        (false, printed) => match from_outside("the command", printed) {
          Ok(marked) => format!("{ran} This is what it has printed:\n\n{marked}"),
          Err(why) => format!("{ran} What it has printed cannot be told here: {why} Run it yourself to see it."),
        },
      }
    }
    By::Model { name, .. } => format!(
      "{name} has judged that from what stands in the chat, and can be wrong. This is why it thinks so: {}",
      said.trim()
    ),
  };
  match holds {
    true => {
      prompt!("goal/reached", app = APP, condition, result)
    }
    false => prompt!("goal/not-reached", app = APP, condition, result),
  }
}

fn place(folder: &Option<String>) -> String {
  folder
    .as_ref()
    .map(|folder| format!(" in `{folder}`"))
    .unwrap_or_default()
}

pub fn retold(checked: &Checked) -> String {
  let with = match &checked.by {
    By::Command { command, folder, code } => format!("with `{command}`{}, exit code {code}", place(folder)),
    By::Model { name, .. } => {
      let why: String = checked.said.trim().chars().take(LONGEST_RETOLD).collect();
      format!("by {name}, who said: {why}")
    }
  };
  let stands = if checked.holds {
    "is reached"
  } else {
    "is not reached yet"
  };
  format!("(the app has checked the goal of the user {with}. It {stands})")
}
