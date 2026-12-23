//! A tool exists for Claude Code only with what it puts in front of the name, and the model takes the name that it has
//! read. So it has to read the whole name wherever we name a tool.

use std::fmt::Write;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde_json::Value;
use simpleharness_link::tools::BUILT_IN;

use crate::agent::ToolAccess;
use crate::instructions::with_names;
use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

/// Its description has the words of whoever wrote the skills, and names no tool of ours.
const SKILL: &str = "skill";

pub fn whole(tool: &str) -> String {
  format!("{}{tool}", ToolAccess::IN_FRONT)
}

pub fn own(name: &str) -> Option<&str> {
  name.strip_prefix(ToolAccess::IN_FRONT)
}

pub fn told(tools: &dyn Toolbox) -> String {
  let mut told = format!(
    "Where one of your tools is named without `{}` in front, such as in the rules of the project, in a skill or in the \
     answer of a tool, call it by its whole name all the same: `{}`, not `read_file`.",
    ToolAccess::IN_FRONT,
    whole("read_file")
  );
  // Claude Code does not know those, and our server would not find them under a whole name.
  if tools.definitions().iter().any(|tool| tool.name == "find_tools") {
    let _ = write!(
      told,
      " Only a tool that `{}` finds has nothing in front of its name, wherever you read it: give that name to `{}` as \
       it is.",
      whole("find_tools"),
      whole("call_tool")
    );
  }
  told
}

pub struct Described(pub Arc<dyn Toolbox>);

impl Toolbox for Described {
  fn definitions(&self) -> Vec<ToolDefinition> {
    let mut tools = self.0.definitions();
    let offered: Vec<_> = tools.iter().map(|tool| tool.name.clone()).collect();
    let is_ours = |tool: &&mut ToolDefinition| BUILT_IN.iter().any(|ours| ours.name == tool.name);
    for tool in tools.iter_mut().filter(is_ours).filter(|tool| tool.name != SKILL) {
      tool.description = with_names(&tool.description, &offered, &whole);
      describe(&mut tool.parameters, &offered);
    }
    tools
  }

  fn call<'a>(&'a self, agent: &'a str, call: ToolCall) -> BoxFuture<'a, ToolAnswer> {
    self.0.call(agent, call)
  }
}

/// An argument can itself be called `description`.
fn describe(schema: &mut Value, offered: &[String]) {
  match schema {
    Value::Object(fields) => {
      for (name, field) in fields {
        match field {
          Value::String(text) if name == "description" => *text = with_names(text, offered, &whole),
          field => describe(field, offered),
        }
      }
    }
    Value::Array(items) => items.iter_mut().for_each(|item| describe(item, offered)),
    _ => {}
  }
}
