use serde::{Deserialize, Serialize};

pub const USAGE: &str = "\
usage: prove <agent> [--fake | --search]                   it uses every tool
       prove delegate <agent> <helper> [--late] [--fake]   it hands work on, and the window is killed meanwhile
       prove switch <agent> <agent> [--fake]               the second goes on where the first was

An agent is `claude`, `codex` or `deepseek`, with a model of your choice behind it if you like: `claude:haiku`.
With `--fake` a scripted model takes the place of the real ones.
What the search finds is made up. With `--search` the agent's own account searches the web, for DeepSeek has no search.
With `--late` the next window of `delegate` comes only when all is done and the runner has ended.";

const FAKE: &str = "--fake";
const SEARCH: &str = "--search";
const LATE: &str = "--late";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Who {
  Claude,
  Codex,
  DeepSeek,
}

impl Who {
  /// Has to be the name that the settings and the tool log have.
  pub fn name(self) -> &'static str {
    match self {
      Self::Claude => "Claude Code",
      Self::Codex => "Codex",
      Self::DeepSeek => "DeepSeek",
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
  pub who: Who,
  pub model: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum What {
  Tools { agent: Actor, searches: bool },
  Delegate { agent: Actor, helper: Actor, late: bool },
  Switch { first: Actor, second: Actor },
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
  pub fake: bool,
}

impl Arguments {
  pub fn parse(given: impl IntoIterator<Item = String>) -> Result<Self, String> {
    let (options, words): (Vec<_>, Vec<_>) = given.into_iter().partition(|word| word.starts_with("--"));
    let is_known = |option: &&String| [FAKE, SEARCH, LATE].contains(&option.as_str());
    if let Some(unknown) = options.iter().find(|option| !is_known(option)) {
      return Err(not_known(unknown));
    }
    let has = |option: &str| options.iter().any(|given| given == option);
    let (fake, searches, late) = (has(FAKE), has(SEARCH), has(LATE));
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
        searches,
      },
      [_, more, ..] => return Err(format!("One agent at a time, so what is `{more}` for?")),
    };
    let can_search = |what: &What| matches!(what, What::Tools { agent, .. } if agent.who != Who::DeepSeek);
    if searches && !can_search(&what) {
      return Err(format!(
        "Only `prove claude` and `prove codex` search the web, so `{SEARCH}` does not go with this."
      ));
    }
    if searches && fake {
      return Err(format!(
        "With `{FAKE}` nothing leaves this computer, so `{SEARCH}` does not go with it."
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
  // They would share an account.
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
