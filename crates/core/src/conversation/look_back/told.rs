use rusqlite::Connection;
use serde_json::Value;
use simpleharness_link::chat::{ChatId, Compacted, Entry, Picture, What};
use simpleharness_link::turn::{Helped, HelperNews, Step, ToolCall, take_back};
use simpleharness_link::woken::Became;

use super::places::{Kind, Place};
use crate::conversation::database::one;
use crate::conversation::goal::words as goal;
use crate::conversation::history::{answered, how_it_ended};
use crate::conversation::memory::{self, Cover, cover_what_the_app_tells};
use crate::conversation::woken::words;
use crate::tools::chat_history::NAME;

const APP: &str = "the app, and not the user";
const NOT_REPEATED: &str = "(What it answered is not repeated here, because it was from this chat itself.)";

pub(crate) struct Said {
  pub number: usize,
  pub who: String,
  /// The tool, command or helper that `who` names, for a search finds it by that too.
  pub named: Option<String>,
  pub at: u64,
  pub parts: Vec<Part>,
  pub pictures: Vec<Picture>,
}

pub(crate) struct Part {
  pub from: Option<String>,
  pub text: String,
}

impl Said {
  pub fn cover(&mut self, cover: &Cover) {
    self.who = cover(std::mem::take(&mut self.who));
    self.named = self.named.take().map(|named| cover(named));
    for part in &mut self.parts {
      part.text = cover(std::mem::take(&mut part.text));
    }
  }

  pub fn words(&self) -> String {
    let parts = self.parts.iter().map(|part| part.text.as_str());
    self
      .named
      .as_deref()
      .into_iter()
      .chain(parts)
      .collect::<Vec<_>>()
      .join("\n")
  }
}

pub(super) fn said(
  look: &Connection,
  chat: ChatId,
  number: usize,
  place: &Place,
  to_helper: bool,
  cover: &Cover,
) -> rusqlite::Result<Said> {
  let mut entries = Vec::new();
  for row in &place.rows {
    entries.extend(one(look, chat, *row)?);
  }
  for entry in &mut entries {
    cover_what_the_app_tells(&mut entry.what, cover);
  }
  let mut said = Said {
    number,
    who: name(place, to_helper),
    named: None,
    at: entries.first().map_or(0, |entry| entry.at),
    parts: Vec::new(),
    pictures: entries.iter().flat_map(|entry| entry.pictures.clone()).collect(),
  };
  match place.kind {
    Kind::Text => said.parts.push(own(text(entries, place))),
    Kind::Call => call(&mut said, entries),
    Kind::Whole => whole(&mut said, entries, place, to_helper),
  }
  Ok(said)
}

fn name(place: &Place, to_helper: bool) -> String {
  match place.helper {
    Some(helper) if !to_helper => format!("helper {helper}, {}", place.agent),
    _ => place.agent.clone(),
  }
}

fn own(text: String) -> Part {
  Part { from: None, text }
}

fn step(what: What) -> Option<Step> {
  match what {
    What::Step(step)
    | What::Helped(Helped {
      what: HelperNews::Step(step),
      ..
    }) => Some(step),
    _ => None,
  }
}

fn text(entries: Vec<Entry>, place: &Place) -> String {
  let mut text = String::new();
  for entry in entries {
    if let Some(bytes) = place.taken_back.get(&entry.number) {
      take_back(&mut text, &mut { *bytes });
    } else if let Some(Step::Text(more)) = step(entry.what) {
      text.push_str(&more);
    }
  }
  text
}

fn call(said: &mut Said, entries: Vec<Entry>) {
  let mut tool = String::new();
  let mut has_answer = false;
  for step in entries.into_iter().filter_map(|entry| step(entry.what)) {
    match step {
      Step::ToolCall(call) => {
        said.who = format!("{} called `{}`", said.who, call.tool);
        said.parts.push(own(arguments(&call)));
        said.named = Some(call.tool.clone());
        tool = call.tool;
      }
      Step::ToolResult { answer, .. } => {
        has_answer = true;
        if tool == NAME {
          said.parts.push(own(NOT_REPEATED.into()));
          continue;
        }
        let failed = if answer.failed {
          ", it was refused or failed"
        } else {
          ""
        };
        said.parts.push(Part {
          from: Some(format!("{}{failed}", origin(&tool))),
          text: answer.text,
        });
      }
      _ => {}
    }
  }
  if !has_answer {
    said.parts.push(own("(It has no answer.)".into()));
  }
}

fn origin(tool: &str) -> &'static str {
  match tool {
    "web_search" | "web_fetch" | "browser" => "the web",
    "read_file" | "list_files" | "search" => "files",
    "run_command" | "task_output" | "send_to_task" => "a command",
    "terminal_output" | "send_to_terminal" => "the terminal of the user",
    "delegate" | "helpers" => "a helper",
    "list_chats" | "start_chat" => "other chats",
    "list_mcp_resources" | "read_mcp_resource" => "a server",
    tool if tool.contains("__") => "a server",
    _ => "the tool",
  }
}

fn arguments(call: &ToolCall) -> String {
  let Some(arguments) = call.arguments.as_object() else {
    return match &call.arguments {
      Value::Null => String::new(),
      other => other.to_string(),
    };
  };
  let lines = arguments.iter().map(|(name, value)| match value {
    Value::String(text) if text.contains('\n') => format!("{name}:\n{text}"),
    Value::String(text) => format!("{name}: {text}"),
    other => format!("{name}: {other}"),
  });
  lines.collect::<Vec<_>>().join("\n")
}

fn whole(said: &mut Said, entries: Vec<Entry>, place: &Place, to_helper: bool) {
  let mut question = None;
  for entry in entries {
    let (at, planned_by) = (entry.at, entry.planned_by);
    let (who, text) = match entry.what {
      What::Said(text) | What::SaidMeanwhile(text) => match planned_by {
        Some(by) => (
          format!("a message that {} had planned, and not the user", by.agent),
          text,
        ),
        None => ("the user".into(), text),
      },
      What::SentBy { script, text } => {
        let who = format!("the command `/{}`, and not the user", script.name);
        said.named = Some(script.name);
        (who, text)
      }
      What::Woken(all) | What::WokenMeanwhile(all) => (APP.into(), app_said(all, false)),
      What::Checked(checked) => (APP.into(), goal::told(&checked)),
      What::Asked { question: asked, .. } => {
        question = Some(asked);
        continue;
      }
      What::Answered { reply, .. } => (
        "the user, in answer to an agent, whose own words are quoted with it".into(),
        answered(question.take(), reply).unwrap_or_default(),
      ),
      What::Compacted(Compacted::Memory(memory)) => (
        format!("the app, with what {} has written of all that was before", place.agent),
        memory::told(&memory),
      ),
      What::Compacted(Compacted::Done { summary }) => (
        format!("{}, who has summed up all that was before", place.agent),
        summary,
      ),
      What::Ended(ended) => (said.who.clone(), how_it_ended(&ended).unwrap_or_default()),
      What::Helped(Helped { helper, what }) => match what {
        HelperNews::Begun { name, task, .. } => {
          let who = match to_helper {
            true => "your task, from the agent that has given it".into(),
            false => format!("the task that helper {helper}, `{name}`, was given"),
          };
          said.named = (!to_helper).then_some(name);
          (who, task)
        }
        HelperNews::Woken(all) => (APP.into(), app_said(all.into_iter().map(Became::from).collect(), true)),
        HelperNews::Read(all) => {
          let all = all.into_iter().map(Became::from);
          let who = match to_helper {
            true => "a message to you, through the app".into(),
            false => format!("a message to helper {helper}, through the app"),
          };
          (who, app_said(all.collect(), true))
        }
        HelperNews::Ended(ended) => (said.who.clone(), how_it_ended(&ended).unwrap_or_default()),
        _ => continue,
      },
      _ => continue,
    };
    (said.who, said.at) = (who, at);
    said.parts.push(own(text));
  }
}

fn app_said(all: Vec<Became>, to_helper: bool) -> String {
  words::told(&all.iter().collect::<Vec<_>>(), to_helper)
}
