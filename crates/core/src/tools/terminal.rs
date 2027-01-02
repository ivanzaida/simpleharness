use std::num::NonZeroUsize;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::json;
use simpleharness_link::terminal::{KEPT_LINES, Runs, Shell, Terminal, TerminalId, Types};

use super::ToolDefinition;
use super::approval::Need;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use super::web_fetch::from_outside;
use crate::conversation::Cover;
use crate::prompts;
use crate::question::Who;
use crate::secrets::Covers;
use crate::tasks::{clean, cut};
use crate::terminal::keyboard::{NotTyped, Reached};
use crate::terminal::keys::{Key, Strokes};
use crate::terminal::screen::Passage;

const MOST_TYPED: usize = 8 * 1024;
const MOST_KEYS: usize = 50;

const TAKEN_OVER: &str = "The user has taken over the terminal: no agent can type there until they give it back, whatever they have \
                          allowed before. Do not try it again and do not look for another way. Go on without it, or tell them what \
                          you need.";
const MOVED: &str = "The user has put what runs there in the background, where no agent can type. Look with `terminal_output` what the chat has \
                     now before you type anything more.";
const GONE: &str =
  "Nothing was typed: that terminal is no longer there. Look with `terminal_output` what the chat has now.";
const ENDED: &str =
  "Nothing can be typed there any more, for the shell in the terminal has ended. Only the user can start it again.";

pub trait ChatTerminal: Send + Sync + 'static {
  fn terminal(&self) -> Result<Terminal, String>;

  fn reads(&self, terminal: TerminalId, lines: Option<usize>) -> BoxFuture<'static, Option<Passage>>;

  fn types(
    &self,
    terminal: TerminalId,
    who: Who,
    strokes: Strokes,
  ) -> BoxFuture<'static, Result<Option<Passage>, NotTyped>>;
}

impl NotTyped {
  fn told(self) -> String {
    let (reached, more) = match self {
      Self::Gone => return GONE.into(),
      Self::Ended => return ENDED.into(),
      Self::TakenOver(Reached::Nothing) => return TAKEN_OVER.into(),
      Self::TakenOver(reached) => (reached, TAKEN_OVER),
      Self::Moved(reached) => (reached, MOVED),
      Self::NotTaken(reached) => (
        reached,
        "The terminal does not take what is typed, maybe because a program there does not read it. Look with `terminal_output` what \
         stands there before you type anything more.",
      ),
    };
    let reached = match reached {
      Reached::Nothing => "Nothing of it was typed.",
      Reached::Beginning => "At most its beginning was typed.",
      Reached::MaybeAll => {
        "It is not known whether all of it was typed, also its last key. So it can have been carried out, now or later: do not type it \
         a second time."
      }
    };
    format!("{reached} {more}")
  }
}

pub struct TerminalOutput {
  pub of_chat: Arc<dyn ChatTerminal>,
  pub covers: Arc<Covers>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
  lines: Option<NonZeroUsize>,
}

impl Tool for TerminalOutput {
  fn definition(&self) -> ToolDefinition {
    prompts::told(
      "terminal_output",
      prompt!("tools/terminal_output"),
      json!({
        "type": "object",
        "properties": {
          "lines": {
            "type": "integer",
            "minimum": 1,
            "maximum": KEPT_LINES,
          },
        },
        "additionalProperties": false,
      }),
    )
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Read { lines } = arguments(call.arguments)?;
    let lines = lines.map(|lines| lines.get().min(KEPT_LINES));
    let terminal = with_a_screen(self.of_chat.terminal()?)?;
    let (of_chat, covers) = (self.of_chat.clone(), self.covers.clone());
    Ok(Plan {
      needs: Vec::new(),
      act: Act::run(async move {
        let Some(passage) = of_chat.reads(terminal.id, lines).await else {
          return Err("The terminal was closed meanwhile. Only the user can open one.".into());
        };
        let cover = covers.cover().await;
        let cover = cover.map_err(|why| format!("The terminal cannot be read now. {why}"))?;
        let said = format!(
          "The terminal of this chat, in `{}`.{}",
          cover(terminal.folder.clone()),
          stands(&terminal)
        );
        shown(&said, &passage, lines.is_some(), &cover).map(Into::into)
      }),
    })
  }
}

pub struct SendToTerminal {
  pub of_chat: Arc<dyn ChatTerminal>,
  pub covers: Arc<Covers>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Typing {
  text: Option<String>,
  enter: Option<bool>,
  keys: Option<Vec<String>>,
}

impl Typing {
  fn strokes(self) -> Result<Strokes, String> {
    let named = self.keys.unwrap_or_default();
    if named.len() > MOST_KEYS {
      return Err(format!(
        "These are too many `keys` for one call. Press {MOST_KEYS} at most."
      ));
    }
    let keys = named.iter().map(|name| {
      Key::called(name).ok_or_else(|| {
        format!(
          "There is no key `{}`. The `keys` are {}, and Ctrl with a letter, such as `Ctrl+C`. Letters go into `text`.",
          super::path::shortened(name),
          Key::names()
        )
      })
    });
    let keys = keys.collect::<Result<Vec<_>, _>>()?;
    let mut text = self.text.unwrap_or_default();
    if self.enter.unwrap_or(!text.is_empty() && keys.is_empty()) {
      text.push('\n');
    }
    if text.len() > MOST_TYPED {
      return Err(format!(
        "That is too long to be typed: {} KB at most. Write it into a file, and type what uses that file.",
        MOST_TYPED / 1024
      ));
    }
    let strokes = Strokes::new(&text, keys);
    let strokes = strokes.map_err(|unknown| {
      format!(
        "The `text` has the character U+{:04X} in it, which no key types. Nothing was typed.",
        u32::from(unknown)
      )
    })?;
    match strokes.is_empty() {
      true => Err("There is nothing to type. Give a `text`, `keys`, or press `enter`.".into()),
      false => Ok(strokes),
    }
  }
}

impl Tool for SendToTerminal {
  fn definition(&self) -> ToolDefinition {
    prompts::told(
      "send_to_terminal",
      &prompt!("tools/send_to_terminal", names = Key::names()),
      json!({
        "type": "object",
        "properties": {
          "text": {"type": "string"},
          "enter": {"type": "boolean"},
          "keys": {
            "type": "array",
            "items": {"type": "string"},
            "maxItems": MOST_KEYS,
          },
        },
        "additionalProperties": false,
      }),
    )
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let strokes = arguments::<Typing>(call.arguments)?.strokes()?;
    let terminal = with_a_screen(self.of_chat.terminal()?)?;
    if matches!(terminal.shell, Shell::Ended(_)) {
      return Err(ENDED.into());
    }
    if terminal.types == Types::OnlyThePerson {
      return Err(TAKEN_OVER.into());
    }
    let (of_chat, covers, who) = (self.of_chat.clone(), self.covers.clone(), call.who.clone());
    Ok(Plan {
      needs: vec![Need::Terminal {
        terminal: terminal.id,
        strokes: strokes.clone(),
      }],
      act: Act::run(async move {
        let typed = of_chat.types(terminal.id, who, strokes).await;
        match typed.map_err(NotTyped::told)? {
          Some(passage) => {
            let said = "It is typed, and this is what the screen showed a moment later. `terminal_output` reads what comes after that.";
            match covers.cover().await {
              Ok(cover) => shown(said, &passage, false, &cover).map(Into::into),
              Err(why) => Ok(format!("It is typed. What the screen shows now cannot be told. {why}").into()),
            }
          }
          None => Ok("It is typed, and the terminal was closed right after that.".into()),
        }
      }),
    })
  }
}

fn with_a_screen(terminal: Terminal) -> Result<Terminal, String> {
  match terminal.shell {
    Shell::Works(_) | Shell::Ended(_) => Ok(terminal),
    Shell::FolderGone | Shell::NotStarted(_) => Err(
      "The terminal of this chat has no shell, for none could be started in its folder. Only the user can try that again.".into(),
    ),
  }
}

fn stands(terminal: &Terminal) -> String {
  let runs = match &terminal.shell {
    Shell::Works(Runs::Programs(_)) => " A program is running in it.",
    Shell::Ended(_) => " Its shell has ended, and only the user can start it again.",
    _ => "",
  };
  let types = match terminal.types {
    Types::OnlyThePerson => " The user has taken it over, so no agent can type there.",
    _ => "",
  };
  format!("{runs}{types}")
}

fn shown(said: &str, passage: &Passage, counts: bool, cover: &Cover) -> Result<String, String> {
  // Hidden before it is cut: of half a secret nobody knows what it was.
  let text = cover(clean(&passage.text));
  let text = text.trim_end();
  let above = match passage.goes_on_above {
    true if counts => " More lines are above these.",
    true => " More lines are above the screen: `terminal_output` reads them with `lines`.",
    false => "",
  };
  if text.trim().is_empty() {
    return Ok(format!("{said}{above} Nothing stands there."));
  }
  let text = cut(text, "Ask for fewer `lines` to get all of the last ones.");
  // The window takes the frame from around it, and for that it has to come first.
  Ok(format!(
    "{}\n\n[{said}{above}]",
    from_outside("the terminal of the user", &text)?
  ))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn terminal_that_was_taken_over_is_told_so_whatever_was_typed() {
    for reached in [Reached::Nothing, Reached::Beginning, Reached::MaybeAll] {
      let told = NotTyped::TakenOver(reached).told();
      assert!(told.contains(TAKEN_OVER), "{told}");
    }
    for told in [NotTyped::TakenOver, NotTyped::Moved, NotTyped::NotTaken] {
      let told = told(Reached::MaybeAll).told();
      assert!(told.contains("do not type it a second time"), "{told}");
    }
  }
}
