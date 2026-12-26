use serde::{Deserialize, Serialize};

pub const USAGE: &str = "\
usage: prove <agent> [--fake | --search]                   it uses every tool
       prove delegate <agent> <helper> [--late] [--fake]   it hands work on, and the window is killed meanwhile
       prove switch <agent> <agent> [--fake]               the second goes on where the first was
       prove computer <agent> [<task> ...] [--list] [--times <number>] [--yes] [--fake]
                                                           it does ten tasks in real apps, or those with these numbers
       prove computer by-hand <task> [--times <number>]    the same for an app of somebody else, which you give the task

An agent is `claude`, `codex` or `deepseek`, with a model of your choice behind it if you like: `claude:haiku`.
With `--fake` a scripted model takes the place of the real ones.
What the search finds is made up. With `--search` the agent's own account searches the web, for DeepSeek has no search.
With `--late` the next window of `delegate` comes only when all is done and the runner has ended.
With `--list` the agent of `computer` writes a list of actions and not a script. With `--fake` it does the tasks 1, 6 and 7.
`computer` takes the mouse and the keyboard, so it waits for Enter first. `--yes` leaves that out.";

const FAKE: &str = "--fake";
const SEARCH: &str = "--search";
const LATE: &str = "--late";
const LIST: &str = "--list";
const TIMES: &str = "--times";
const YES: &str = "--yes";
const MOST_TIMES: usize = 20;

pub const TASKS: usize = 10;
pub const SCRIPTED: [usize; 3] = [1, 6, 7];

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
  Computer(Trials),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Trials {
  pub by: By,
  pub numbers: Vec<usize>,
  pub times: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum By {
  Agent { agent: Actor, list: bool, asks_first: bool },
  Hand,
}

impl What {
  pub fn actors(&self) -> Vec<&Actor> {
    match self {
      Self::Tools { agent, .. } => vec![agent],
      Self::Delegate { agent, helper, .. } => vec![agent, helper],
      Self::Switch { first, second } => vec![first, second],
      Self::Computer(Trials {
        by: By::Agent { agent, .. },
        ..
      }) => vec![agent],
      Self::Computer(_) => Vec::new(),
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
    let (mut options, mut words, mut times) = (Vec::new(), Vec::new(), None);
    let mut given = given.into_iter();
    while let Some(word) = given.next() {
      match &*word {
        TIMES => {
          let number = given.next().and_then(|number| number.parse().ok());
          let number = number.filter(|number| (1..=MOST_TIMES).contains(number));
          times = Some(number.ok_or_else(|| format!("`{TIMES}` needs a number from 1 to {MOST_TIMES} behind it."))?);
        }
        FAKE | SEARCH | LATE | LIST | YES => options.push(word),
        option if option.starts_with("--") => return Err(not_known(option)),
        _ => words.push(word),
      }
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
      ["computer", ref words @ ..] => What::Computer(trials(words, times, &has)?),
      [what @ ("delegate" | "switch"), ..] => return Err(format!("`{what}` needs two agents.")),
      [agent] => What::Tools {
        agent: actor(agent)?,
        searches,
      },
      [_, more, ..] => return Err(format!("One agent at a time, so what is `{more}` for?")),
    };
    let of_computer = [(LIST, has(LIST)), (YES, has(YES)), (TIMES, times.is_some())];
    if let (false, Some((option, _))) = (
      matches!(what, What::Computer(_)),
      of_computer.iter().find(|(_, is_there)| *is_there),
    ) {
      return Err(format!("Only `prove computer` has `{option}`."));
    }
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

fn trials(words: &[&str], times: Option<usize>, has: &dyn Fn(&str) -> bool) -> Result<Trials, String> {
  let [by, numbers @ ..] = words else {
    return Err("Which agent? Or is it `by-hand`?".into());
  };
  let fake = has(FAKE);
  let mut wanted = Vec::new();
  for word in numbers {
    let number = word.parse().ok().filter(|number| (1..=TASKS).contains(number));
    let number = number.ok_or_else(|| format!("The tasks have the numbers 1 to {TASKS}, so what is `{word}` for?"))?;
    if fake && !SCRIPTED.contains(&number) {
      return Err(format!(
        "With `{FAKE}` there are only the tasks {}.",
        SCRIPTED.map(|number| number.to_string()).join(", ")
      ));
    }
    if !wanted.contains(&number) {
      wanted.push(number);
    }
  }
  let by = match *by {
    "by-hand" => {
      if let Some(option) = [FAKE, LIST, YES].into_iter().find(|option| has(option)) {
        return Err(format!(
          "`by-hand` has no agent of ours, so `{option}` does not go with it."
        ));
      }
      if wanted.len() != 1 {
        return Err("Which task? `by-hand` takes one at a time.".into());
      }
      By::Hand
    }
    agent => By::Agent {
      agent: actor(agent)?,
      list: has(LIST),
      asks_first: !has(YES),
    },
  };
  if fake && has(LIST) {
    // The numbers of the controls are known only once somebody has looked, and what it says is written before that.
    return Err(format!(
      "The scripted model writes scripts only, so `{LIST}` does not go with `{FAKE}`."
    ));
  }
  if wanted.is_empty() {
    wanted = match fake {
      true => SCRIPTED.into(),
      false => (1..=TASKS).collect(),
    };
  }
  Ok(Trials {
    by,
    numbers: wanted,
    times: times.unwrap_or(1),
  })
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
