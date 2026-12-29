use simpleharness_link::goal::{By, Checked};

use crate::tools::commands::long;
use crate::tools::web_fetch::from_outside;

const APP: &str = "[This comes from the app that you are in, and not from the user.]";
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
      format!("{APP}\n\nThe goal of the user is reached, and nobody works on it any more:\n\n{condition}\n\n{result}")
    }
    false => format!(
      "{APP}\n\nThe goal of the user is not reached yet:\n\n{condition}\n\n{result}\n\nGo on working on it, unless the user \
       has said something else since. If you cannot go on without the user, ask them."
    ),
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
