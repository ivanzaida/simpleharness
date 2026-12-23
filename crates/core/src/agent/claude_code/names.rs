//! What Claude Code calls our tools.
//!
//! A tool that is called without what it puts in front of the name does not exist there. The model then calls again, and the
//! person sees a step that failed. It takes the name that it has read: with 2.1.312 that went wrong in 8 of 16 chats that
//! began with an answer without a tool, in 2 of 16 with the whole names in our instructions, and in none with those in the
//! descriptions as well. So it reads the whole name wherever we name a tool before it has called one.

use std::fmt::Write;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde_json::Value;
use simpleharness_link::tools::BUILT_IN;

use crate::agent::ToolAccess;
use crate::instructions::with_names;
use crate::tools::{ToolAnswer, ToolCall, ToolDefinition, Toolbox};

/// Its description lists the skills in the words of whoever wrote them, and names no tool of ours.
const SKILL: &str = "skill";

/// `mcp__harness__read_file` for `read_file`.
pub fn whole(tool: &str) -> String {
  format!("{}{tool}", ToolAccess::IN_FRONT)
}

/// And back. `None` if it is not one of ours.
pub fn own(name: &str) -> Option<&str> {
  name.strip_prefix(ToolAccess::IN_FRONT)
}

/// For the texts that we leave as they are, and for what others wrote. `tools` are those of the turn.
pub fn told(tools: &dyn Toolbox) -> String {
  let mut told = format!(
    "Where one of your tools is named without `{}` in front, such as in the rules of the project, in a skill or in the \
     answer of a tool, call it by its whole name all the same: `{}`, not `read_file`.",
    ToolAccess::IN_FRONT,
    whole("read_file")
  );
  // Claude Code does not know those, so it puts nothing in front of them. Under a whole name our door would not find them.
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

/// The tools of one turn, whose descriptions name each other as the model has to call them.
pub struct Described(pub Arc<dyn Toolbox>);

impl Toolbox for Described {
  fn definitions(&self) -> Vec<ToolDefinition> {
    let mut tools = self.0.definitions();
    let offered: Vec<_> = tools.iter().map(|tool| tool.name.clone()).collect();
    // What a server of the person's says of its tools is not ours. The name of such a tool is never that of one of these.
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

/// The same for all that a schema says about its arguments. One of them can itself be called `description`.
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
