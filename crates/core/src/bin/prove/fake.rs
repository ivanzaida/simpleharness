//! The model of `--fake`: what it says to each agent, and what it was offered.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use simpleharness_core::agent::ToolAccess;

use super::arguments::Who;
use super::model::{Asked, Say};
use super::sample::{BROKEN, RIGHT_LINES, WRONG_LINE};
use super::verdict::Offered;

/// Reads the broken file, corrects it and says so.
pub fn script(who: Who) -> Vec<Say> {
  let read = json!({"path": BROKEN});
  let edit = json!({"path": BROKEN, "old_string": WRONG_LINE, "new_string": RIGHT_LINES[0]});
  let calls = [("read_file", read), ("edit_file", edit)];
  let calls = calls.map(|(tool, arguments)| Say::call(&name(who, tool), arguments));
  // Codex offers our tools beside its `exec`. What the JavaScript in there can call is in no request, so it is asked for.
  let look = format!("text('{LIST}' + ALL_TOOLS.map(tool => tool.name).join(' '))");
  let look = (who == Who::Codex).then_some(Say::Code(look));
  let said = Say::text("The separator was a semicolon, and the data has commas.");
  look.into_iter().chain(calls).chain([said]).collect()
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
pub fn offered(who: Who, ours: &[String], asked: &[Asked]) -> Offered {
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
