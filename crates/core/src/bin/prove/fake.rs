//! The model of `--fake`: what it says to each agent, and what it was offered.

use serde_json::{Value, json};

use crate::arguments::Who;
use crate::model::{Asked, Say};
use crate::sample::{BROKEN, RIGHT_LINES, WRONG_LINE};

/// Reads the broken file, corrects it and says so.
pub fn script(who: Who) -> Vec<Say> {
  let read = ("read_file", json!({"path": BROKEN}));
  let edit = (
    "edit_file",
    json!({"path": BROKEN, "old_string": WRONG_LINE, "new_string": RIGHT_LINES[0]}),
  );
  let calls = [read, edit].map(|(tool, arguments)| match who {
    Who::Claude => Say::call(&format!("mcp__harness__{tool}"), arguments),
    Who::Codex => Say::Code(format!("text(await tools.mcp__harness__{tool}({arguments}))")),
    Who::DeepSeek => Say::call(tool, arguments),
  });
  // The request itself does not say what JavaScript can call inside Codex's `exec`.
  let look = format!("text('{LIST}' + ALL_TOOLS.map(tool => tool.name).join(' '))");
  let look = (who == Who::Codex).then_some(Say::Code(look));
  let said = Say::text("The separator was a semicolon, and the data has commas.");
  look.into_iter().chain(calls).chain([said]).collect()
}

const LIST: &str = "tools: ";

/// The names of all tools the model could have called.
///
/// Codex's `exec` runs JavaScript, so it can do what the tools inside it can. It is replaced by those, and stays in the
/// list only if they are not known.
pub fn offered(asked: &[Asked]) -> Vec<String> {
  let mut names = Vec::new();
  let mut inside_exec = None;
  for request in asked {
    collect(&request.body["tools"], &mut names);
    for item in request.body["input"].as_array().into_iter().flatten() {
      match item["type"].as_str() {
        Some("additional_tools") => collect(&item["tools"], &mut names),
        Some("custom_tool_call_output") => {
          let texts = item["output"].as_array().into_iter().flatten();
          let mut texts = texts.filter_map(|part| part["text"].as_str());
          if let Some(list) = texts.find_map(|text| text.strip_prefix(LIST)) {
            inside_exec = Some(list.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
          }
        }
        _ => {}
      }
    }
  }
  if let Some(inside) = inside_exec {
    names.retain(|name| name != "exec");
    names.extend(inside);
  }
  names.sort();
  names.dedup();
  names
}

/// The three APIs write a tool as `{name}`, `{function: {name}}` or `{type: "namespace", tools: [...]}`. One that has no
/// name, like a search of the provider's own, goes by its type.
fn collect(tools: &Value, names: &mut Vec<String>) {
  for tool in tools.as_array().into_iter().flatten() {
    if tool["tools"].is_array() {
      collect(&tool["tools"], names);
      continue;
    }
    let name = [&tool["name"], &tool["function"]["name"], &tool["type"]]
      .into_iter()
      .find_map(Value::as_str);
    names.push(name.unwrap_or("a tool without a name").to_owned());
  }
}
