# Modes, approvals and trusted folders

Part of [the built-in tools](../tools.md).

## When you are asked

From step 2 on, the mode of the chat decides. In step 1 nothing asks.

| | Workspace read | Workspace write | Autopilot |
|---|---|---|---|
| `read_file`, `list_files`, `search` | runs | runs | runs |
| `edit_file`, `write_file`, `apply_patch` | asks | runs | runs |
| `run_command`, `send_to_task` to a command | asks | asks | runs |
| `web_search`, `web_fetch` | asks | asks | runs |
| `list_mcp_resources`, `read_mcp_resource` | asks | asks | runs |
| any file outside the workspace | asks | asks | runs |

The other tools of step 2 never ask: they change nothing by themselves, and what a helper does goes through the same check. The
web asks because an address or a search can carry something out of your project. For the tools of step 4 this is decided when
they are built.
