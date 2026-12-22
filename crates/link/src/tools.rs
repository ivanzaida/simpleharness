//! The built-in tools, as the person sees them.

use crate::approval::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltIn {
  pub name: &'static str,
  /// An ordinary call, which stays inside the project and its trusted folders, asks in this mode and in every stricter
  /// one. `None` if it never does. What makes any call ask, such as a file elsewhere, is not in here.
  pub asks_up_to: Option<Mode>,
}

/// All of them in the order of the settings: those that ask in the same modes stand together, the quiet ones first.
///
/// `find_tools` and `call_tool` are only offered to an agent while there is something to find. What `call_tool` calls is
/// asked about as if it had been called itself, and that is a tool of a server.
pub const BUILT_IN: [BuiltIn; 21] = [
  tool("read_file", None),
  tool("list_files", None),
  tool("search", None),
  tool("task_output", None),
  tool("list_tasks", None),
  tool("stop_task", None),
  tool("ask_user", None),
  tool("update_plan", None),
  tool("skill", None),
  tool("delegate", None),
  tool("find_tools", None),
  tool("write_file", Some(Mode::Read)),
  tool("edit_file", Some(Mode::Read)),
  tool("apply_patch", Some(Mode::Read)),
  tool("run_command", Some(Mode::Write)),
  tool("send_to_task", Some(Mode::Write)),
  tool("web_search", Some(Mode::Write)),
  tool("web_fetch", Some(Mode::Write)),
  tool("list_mcp_resources", Some(Mode::Write)),
  tool("read_mcp_resource", Some(Mode::Write)),
  tool("call_tool", Some(Mode::Write)),
];

const fn tool(name: &'static str, asks_up_to: Option<Mode>) -> BuiltIn {
  BuiltIn { name, asks_up_to }
}
