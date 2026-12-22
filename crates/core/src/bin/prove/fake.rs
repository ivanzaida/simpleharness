//! The scripted models of `--fake`: how they call a tool, and what they were offered.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use simpleharness_core::agent::ToolAccess;

use super::arguments::Who;
use super::model::{Asked, Say};
use super::verdict::Offered;

/// Has the model of this agent call one of our tools.
pub fn call(who: Who, tool: &str, arguments: Value) -> Say {
  Say::call(&name(who, tool), arguments)
}

/// Has to come first in the script of an agent, for [`offered`] to know all. Codex offers our tools beside its `exec`, and
/// what the JavaScript in there can call is in no request, so it is asked for.
pub fn look(who: Who) -> Option<Say> {
  let look = format!("text('{LIST}' + ALL_TOOLS.map(tool => tool.name).join(' '))");
  (who == Who::Codex).then_some(Say::Code(look))
}

/// What the model of this agent knows our tool as.
fn name(who: Who, tool: &str) -> String {
  match who {
    Who::Claude | Who::Codex => format!("mcp__{}__{tool}", ToolAccess::SERVER),
    Who::DeepSeek => tool.into(),
  }
}

const LIST: &str = "tools: ";

/// What the model could have called, as far as the requests say it. What they say in a way that is not known here is
/// told as well: nobody may take a tool for absent because it was not understood.
pub fn offered(who: Who, ours: &[&str], asked: &[Asked]) -> Offered {
  let mut seen = Reader::default();
  asked.iter().for_each(|request| seen.request(&request.body));
  let ours: Vec<String> = ours.iter().map(|tool| name(who, tool)).collect();
  // Inside `exec` is not enough: a list that is found there says nothing about the one beside it.
  let missing = ours
    .iter()
    .filter(|name| !seen.names.contains(*name))
    .cloned()
    .collect();
  // Codex's `exec` runs JavaScript, so it can do what the tools inside it can, and is replaced by those. Ours are always
  // among them: a list without them is not the whole one, so `exec` stays.
  if ours.iter().all(|name| seen.inside_exec.contains(name)) {
    seen.names.remove("exec");
  }
  seen.names.extend(seen.inside_exec);
  Offered {
    foreign: seen.names.iter().filter(|name| !ours.contains(name)).cloned().collect(),
    names: seen.names.into_iter().collect(),
    missing,
    unread: seen.unread.into_iter().collect(),
  }
}

/// What the model got to read of the answers of our tools: the name of each tool that it called, and a text. A request
/// repeats what was said before, also the calls, and those have only what the script made the model say.
pub fn told(who: Who, asked: &[Asked]) -> BTreeSet<(String, String)> {
  let mut told = BTreeSet::new();
  for request in asked {
    let parts = parts(who, &request.body);
    let called: BTreeMap<&str, String> = parts.iter().filter_map(|part| call_in(part)).collect();
    let answers = parts.iter().filter_map(|part| answer_in(part));
    told.extend(answers.filter_map(|(id, answer)| {
      let tool = called.get(id)?.strip_prefix(&name(who, ""))?;
      Some((tool.to_owned(), text(answer)))
    }));
  }
  told
}

/// Where the calls and their answers are, among others. Claude Code's are parts of a message, and so are the calls of our
/// own loop.
fn parts(who: Who, body: &Value) -> Vec<&Value> {
  let (all, inside) = match who {
    Who::Claude => ("messages", "content"),
    Who::Codex => ("input", ""),
    Who::DeepSeek => ("messages", "tool_calls"),
  };
  let items = body[all].as_array().into_iter().flatten();
  let with_parts = items.flat_map(|item| [item].into_iter().chain(item[inside].as_array().into_iter().flatten()));
  with_parts.collect()
}

/// The id of a call, and the whole name of its tool.
fn call_in(part: &Value) -> Option<(&str, String)> {
  let name = |tool: &Value| tool["name"].as_str().map(str::to_owned);
  match part["type"].as_str()? {
    "tool_use" => Some((part["id"].as_str()?, name(part)?)),
    "function" => Some((part["id"].as_str()?, name(&part["function"])?)),
    "function_call" => {
      let server = part["namespace"].as_str()?;
      Some((part["call_id"].as_str()?, format!("{server}__{}", name(part)?)))
    }
    _ => None,
  }
}

/// The id of the call that it answers, and the answer.
fn answer_in(part: &Value) -> Option<(&str, &Value)> {
  match part["type"].as_str().or(part["role"].as_str())? {
    "tool_result" => Some((part["tool_use_id"].as_str()?, &part["content"])),
    "function_call_output" => Some((part["call_id"].as_str()?, &part["output"])),
    "tool" => Some((part["tool_call_id"].as_str()?, &part["content"])),
    _ => None,
  }
}

/// All of an answer. Each API takes it as one text or in parts.
fn text(answer: &Value) -> String {
  let parts = answer.as_array().into_iter().flatten();
  let parts = parts.filter_map(|part| part["text"].as_str());
  let whole = answer.as_str().into_iter();
  whole.chain(parts).collect::<Vec<_>>().join("\n")
}

#[derive(Default)]
struct Reader {
  names: BTreeSet<String>,
  inside_exec: BTreeSet<String>,
  /// What may be tools and was not understood.
  unread: BTreeSet<String>,
}

impl Reader {
  fn request(&mut self, body: &Value) {
    let Some(parts) = body.as_object() else {
      self.unread.insert("a request that is not a JSON object".into());
      return;
    };
    for (name, part) in parts {
      match (name.as_str(), part) {
        ("tools", Value::Null) => {}
        ("tools", _) => self.tools(part, ""),
        ("input", Value::Array(items)) => items.iter().for_each(|item| self.item(item)),
        _ if is_tools(name, part) => {
          self.unread.insert(format!("`{name}`"));
        }
        _ => {}
      }
    }
  }

  /// A part of what OpenAI's Responses take as input. These are all that Codex 0.164.0 sends in a turn like ours.
  fn item(&mut self, item: &Value) {
    match item["type"].as_str() {
      Some("additional_tools") => self.tools(&item["tools"], ""),
      Some("custom_tool_call_output") => {
        let texts = item["output"].as_array().into_iter().flatten();
        let mut texts = texts.filter_map(|part| part["text"].as_str());
        if let Some(list) = texts.find_map(|text| text.strip_prefix(LIST)) {
          self.inside_exec.extend(list.split_whitespace().map(str::to_owned));
        }
      }
      Some("message" | "reasoning" | "custom_tool_call" | "function_call" | "function_call_output")
        if !holds_tools(item) => {}
      kind => {
        self.unread.insert(format!("`{}`", kind.unwrap_or("input")));
      }
    }
  }

  /// The three APIs write a tool as `{name}`, `{function: {name}}` or `{type: "namespace", name, tools: [...]}`. One that
  /// has no name, like a search of the provider's own, goes by its type.
  fn tools(&mut self, tools: &Value, server: &str) {
    let Some(tools) = tools.as_array() else {
      self.unread.insert("`tools`".into());
      return;
    };
    for tool in tools {
      if let Some(inner) = tool.get("tools") {
        // Codex gives each MCP server a namespace, and keeps its own tools in this one.
        let server = tool["name"].as_str().filter(|name| *name != "functions");
        let server = server.map(|name| format!("{name}__")).unwrap_or_default();
        self.tools(inner, &server);
        continue;
      }
      let names = [&tool["name"], &tool["function"]["name"], &tool["type"]];
      match names.into_iter().find_map(Value::as_str) {
        Some(name) => self.names.insert(format!("{server}{name}")),
        None => self.unread.insert("a tool without a name".into()),
      };
    }
  }
}

fn is_tools(name: &str, part: &Value) -> bool {
  let empty = part.is_null() || part.as_array().is_some_and(Vec::is_empty);
  (name.contains("tools") && !empty) || holds_tools(part)
}

/// Whether there is something called tools anywhere in here.
fn holds_tools(value: &Value) -> bool {
  match value {
    Value::Object(parts) => parts.iter().any(|(name, part)| is_tools(name, part)),
    Value::Array(parts) => parts.iter().any(holds_tools),
    _ => false,
  }
}
