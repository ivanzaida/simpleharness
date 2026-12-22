//! What the person asked for on the command line.

use serde::{Deserialize, Serialize};

pub const USAGE: &str = "\
usage: prove <agent> [--fake | --google]                   it uses every tool
       prove delegate <agent> <helper> [--late] [--fake]   it hands work on, and the window is killed meanwhile
       prove switch <agent> <agent> [--fake]               the second goes on where the first was

An agent is `claude`, `codex` or `deepseek`, with a model of your choice behind it if you like: `claude:haiku`.
With `--fake` a scripted model takes the place of the real ones.
The search asks a page of the proof. With `--google` it asks Google, which often does not let a program search.
With `--late` the next window of `delegate` comes only when all is done and the runner has ended.";

const FAKE: &str = "--fake";
const GOOGLE: &str = "--google";
const LATE: &str = "--late";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Who {
  Claude,
  Codex,
  DeepSeek,
}

impl Who {
  /// As it stands in the settings and in the tool log.
  pub fn name(self) -> &'static str {
    match self {
      Self::Claude => "Claude Code",
      Self::Codex => "Codex",
      Self::DeepSeek => "DeepSeek",
    }
  }
}

/// An agent and what it thinks with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
  pub who: Who,
  pub model: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum What {
  Tools {
    agent: Actor,
    /// Whether Google is asked when it searches, and not the page that stands in for a search engine.
    google: bool,
  },
  Delegate {
    agent: Actor,
    helper: Actor,
    /// Whether the next window comes only when the runner has ended.
    late: bool,
  },
  Switch {
    first: Actor,
    second: Actor,
  },
}

impl What {
  pub fn actors(&self) -> Vec<&Actor> {
    match self {
      Self::Tools { agent, .. } => vec![agent],
      Self::Delegate { agent, helper, .. } => vec![agent, helper],
      Self::Switch { first, second } => vec![first, second],
    }
  }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Arguments {
  pub what: What,
  /// With scripted models on this computer instead of the agents' own.
  pub fake: bool,
}

impl Arguments {
  pub fn parse(given: impl IntoIterator<Item = String>) -> Result<Self, String> {
    let (options, words): (Vec<_>, Vec<_>) = given.into_iter().partition(|word| word.starts_with("--"));
    let is_known = |option: &&String| [FAKE, GOOGLE, LATE].contains(&option.as_str());
    if let Some(unknown) = options.iter().find(|option| !is_known(option)) {
      return Err(not_known(unknown));
    }
    let has = |option: &str| options.iter().any(|given| given == option);
    let (fake, google, late) = (has(FAKE), has(GOOGLE), has(LATE));
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let what = match words[..] {
      [] => return Err("Which agent?".into()),
      ["delegate", agent, helper] => {
        let (agent, helper) = two(agent, helper)?;
        What::Delegate { agent, helper, late }
      }
      ["switch", first, second] => {
        let (first, second) = two(first, second)?;
        What::Switch { first, second }
      }
      [what @ ("delegate" | "switch"), ..] => return Err(format!("`{what}` needs two agents.")),
      [agent] => What::Tools {
        agent: actor(agent)?,
        google,
      },
      [_, more, ..] => return Err(format!("One agent at a time, so what is `{more}` for?")),
    };
    if google && !matches!(what, What::Tools { .. }) {
      return Err(format!(
        "Only `prove <agent>` searches the web, so `{GOOGLE}` does not go with this."
      ));
    }
    if google && fake {
      return Err(format!(
        "With `{FAKE}` nothing leaves this computer, so `{GOOGLE}` does not go with it."
      ));
    }
    if late && !matches!(what, What::Delegate { .. }) {
      return Err(format!(
        "Only `prove delegate` ends a window, so `{LATE}` does not go with this."
      ));
    }
    Ok(Self { what, fake })
  }
}

fn two(one: &str, other: &str) -> Result<(Actor, Actor), String> {
  let (one, other) = (actor(one)?, actor(other)?);
  // They would share an account, and nobody could tell which of them did what.
  if one.who == other.who {
    return Err("Take two different agents.".into());
  }
  Ok((one, other))
}

fn actor(word: &str) -> Result<Actor, String> {
  let (name, model) = word
    .split_once(':')
    .map_or((word, None), |(name, model)| (name, Some(model)));
  let who = match name {
    "claude" => Who::Claude,
    "codex" => Who::Codex,
    "deepseek" => Who::DeepSeek,
    other => return Err(not_known(other)),
  };
  if model == Some("") {
    return Err(format!("`{word}` lacks the name of the model."));
  }
  Ok(Actor {
    who,
    model: model.map(str::to_owned),
  })
}

fn not_known(word: &str) -> String {
  format!("`{word}` is not known here.")
}
