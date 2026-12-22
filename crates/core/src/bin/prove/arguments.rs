//! What the person asked for on the command line.

pub const USAGE: &str = "usage: prove <claude|codex|deepseek> [--fake] [--model <name>]";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
  Claude,
  Codex,
  DeepSeek,
}

impl Who {
  /// As it stands in the tool log.
  pub fn name(self) -> &'static str {
    match self {
      Self::Claude => "Claude Code",
      Self::Codex => "Codex",
      Self::DeepSeek => "DeepSeek",
    }
  }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Arguments {
  pub who: Who,
  /// With a scripted model on this computer instead of the agent's own.
  pub fake: bool,
  pub model: Option<String>,
}

impl Arguments {
  pub fn parse(given: impl IntoIterator<Item = String>) -> Result<Self, String> {
    let (mut who, mut fake, mut model) = (None, false, None);
    let mut given = given.into_iter();
    while let Some(argument) = given.next() {
      let named = match argument.as_str() {
        "--fake" => {
          fake = true;
          continue;
        }
        "--model" => {
          let name = given.next().filter(|name| !name.starts_with("--"));
          model = Some(name.ok_or("`--model` needs a name.")?);
          continue;
        }
        "claude" => Who::Claude,
        "codex" => Who::Codex,
        "deepseek" => Who::DeepSeek,
        other => return Err(format!("`{other}` is not known here.")),
      };
      if who.replace(named).is_some() {
        return Err("One agent at a time.".into());
      }
    }
    let who = who.ok_or("Which agent?")?;
    Ok(Self { who, fake, model })
  }
}
