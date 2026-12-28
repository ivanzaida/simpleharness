use crate::approval::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltIn {
  pub name: &'static str,
  /// An ordinary call asks in this mode and in every stricter one, and never if this is `None`. What else can make a
  /// call ask is not in here.
  pub asks_up_to: Option<Mode>,
}

/// The settings show them in this order.
pub const BUILT_IN: [BuiltIn; 30] = [
  tool("read_file", None),
  tool("list_files", None),
  tool("search", None),
  tool("task_output", None),
  tool("list_tasks", None),
  tool("stop_task", None),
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
  tool("find_tools", None),
  tool("write_file", Some(Mode::Read)),
  tool("edit_file", Some(Mode::Read)),
  tool("apply_patch", Some(Mode::Read)),
  tool("run_command", Some(Mode::Write)),
  tool("send_to_task", Some(Mode::Write)),
  tool("web_search", Some(Mode::Write)),
  tool("web_fetch", Some(Mode::Write)),
  tool("browser", Some(Mode::Write)),
  tool("send_message", Some(Mode::Write)),
  tool("schedule", Some(Mode::Write)),
  tool("list_mcp_resources", Some(Mode::Write)),
  tool("read_mcp_resource", Some(Mode::Write)),
  tool("call_tool", Some(Mode::Write)),
];

const fn tool(name: &'static str, asks_up_to: Option<Mode>) -> BuiltIn {
  BuiltIn { name, asks_up_to }
}
