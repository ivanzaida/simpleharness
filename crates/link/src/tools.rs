use serde::{Deserialize, Serialize};

use crate::approval::Mode;
use crate::settings::General;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltIn {
  pub name: &'static str,
  /// An ordinary call asks in this mode and in every stricter one, and never if this is `None`. What else can make a
  /// call ask is not in here.
  pub asks_up_to: Option<Mode>,
  uses_programs: bool,
}

/// The settings show them in this order. Not all of them are [on](on).
pub const BUILT_IN: [BuiltIn; 35] = [
  tool("read_file", None),
  tool("list_files", None),
  tool("search", None),
  tool("task_output", None),
  tool("list_tasks", None),
  tool("stop_task", None),
  tool("terminal_output", None),
  tool("ask_user", None),
  tool("present_plan", None),
  tool("update_plan", None),
  tool("skill", None),
  tool("delegate", None),
  tool("helpers", None),
  tool("chat_history", None),
  tool("list_chats", None),
  tool("start_chat", None),
  tool("hold_file", None),
  tool("worktree_add", None),
  tool("worktree_delete", None),
  tool("find_tools", None),
  tool("write_file", Some(Mode::Read)),
  tool("edit_file", Some(Mode::Read)),
  tool("apply_patch", Some(Mode::Read)),
  tool("run_command", Some(Mode::Write)),
  tool("send_to_task", Some(Mode::Write)),
  tool("send_to_terminal", Some(Mode::Write)),
  tool("web_search", Some(Mode::Write)),
  tool("web_fetch", Some(Mode::Write)),
  tool("browser", Some(Mode::Write)),
  tool("send_message", Some(Mode::Write)),
  BuiltIn {
    uses_programs: true,
    ..tool("computer", Some(Mode::Write))
  },
  tool("schedule", Some(Mode::Write)),
  tool("list_mcp_resources", Some(Mode::Write)),
  tool("read_mcp_resource", Some(Mode::Write)),
  tool("call_tool", Some(Mode::Write)),
];

const fn tool(name: &'static str, asks_up_to: Option<Mode>) -> BuiltIn {
  BuiltIn {
    name,
    asks_up_to,
    uses_programs: false,
  }
}

pub fn on(general: &General) -> impl Iterator<Item = BuiltIn> {
  BUILT_IN
    .into_iter()
    .filter(|tool| general.programs || !tool.uses_programs)
}

/// What a call of `computer` wanted of a program. Each program and each end of it is told once for a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfProgram {
  /// As in [`Changed::call`](crate::chat::Changed::call).
  pub call: String,
  #[serde(default)]
  pub helper: Option<u32>,
  /// Written out, as in an [`Approval`](crate::approval::Approval).
  pub name: String,
  pub became: Became,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Became {
  /// From here on.
  Used,
  Denied,
  /// Whatever the person says and in every mode, as a terminal or simpleharness itself.
  NeverAllowed,
  EndedBy(Refusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
  User,
  Rule,
  MouseAndKeyboard,
}
