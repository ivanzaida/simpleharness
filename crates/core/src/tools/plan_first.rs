use super::ToolCall;
use super::approval::Need;

/// One that is not here is refused, also one that is added later: some change something without needing anything, such as the
/// end of a task, or a press in a page that is open already.
pub const READING: [&str; 18] = [
  "read_file",
  "list_files",
  "search",
  "task_output",
  "list_tasks",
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

pub const REFUSED: &str = "Nothing was done: the user wants to see a plan first, and until they have said yes to it you can only read \
                           files, tasks and the web. This holds for every other tool, and for a helper too, so do not try it in \
                           another way. If you have the tool `present_plan`, show the plan with it. If you do not, say in your \
                           last message what should be done.";

pub const ONLY_READS: &str = "Nothing was done: you can only read here, files, tasks and the web. This was asked for by the one who gave \
                              you the task, so do not try it in another way. Say in your last message what should be done.";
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
