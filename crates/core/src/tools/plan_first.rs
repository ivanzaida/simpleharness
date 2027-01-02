use super::ToolCall;
use super::approval::Need;

/// One that is not here is refused, also one that is added later: some change something without needing anything, such as the
/// end of a task, or a press in a page that is open already.
pub const READING: [&str; 19] = [
  "read_file",
  "list_files",
  "search",
  "task_output",
  "list_tasks",
  "terminal_output",
  "web_search",
  "web_fetch",
  "ask_user",
  "update_plan",
  "present_plan",
  "skill",
  "use_command",
  // What the helper does comes through here as well.
  "delegate",
  "find_tools",
  "list_chats",
  "chat_history",
  "list_mcp_resources",
  "read_mcp_resource",
];

pub const REFUSED: &str = prompt!("plan/refused");

pub const ONLY_READS: &str = prompt!("plan/only-reads");
pub const REFUSED_FOR_A_SCRIPT: &str =
  "The chat waits for a plan, and until the person has said yes to one, everything in it can only read.";

pub fn only_reads(call: &ToolCall, needs: &[Need]) -> bool {
  let is_list = match call.tool.as_str() {
    "schedule" => call.arguments["action"] == "list",
    "helpers" => call.arguments["stop"].is_null(),
    "send_message" => call.arguments["chat"].is_null(),
    _ => false,
  };
  let reads = |need: &Need| {
    matches!(
      need,
      Need::Read(_) | Need::Search { .. } | Need::Page { .. } | Need::ServerResource { .. }
    )
  };
  (is_list || READING.contains(&call.tool.as_str())) && needs.iter().all(reads)
}
