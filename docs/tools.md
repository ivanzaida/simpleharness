# The built-in tools

Every agent works with these tools: Claude Code, Codex, DeepSeek and whatever is added later. Their own tools for files and
commands are switched off. What Codex keeps of its own, such as `exec` for small scripts that call our tools, can neither read
or write a file nor run a program. So a tool means the same whoever calls it, asks the same way and lands in the same log.

Together they cover what the popular harnesses offer their models; [the comparison](#compared-with-other-harnesses) is at the
end. "Step" is the step of `PLAN.md` that builds the tool; "later" is not in the first version.

| Tool | Does | Step |
|---|---|---|
| **Files** | | |
| `read_file` | reads a text file, whole or in part, and images, PDFs and notebooks | 1, 2 |
| `edit_file` | replaces text in a file | 1 |
| `write_file` | writes a whole file, new or not | 2 |
| `apply_patch` | changes, adds, renames, moves and deletes files with one patch | 2 |
| `list_files` | lists a folder, or finds files by a pattern such as `**/*.rs` | 2 |
| `search` | searches the contents of files, with ripgrep | 2 |
| `edit_notebook` | changes the cells of a Jupyter notebook | later |
| `code_info` | errors, definitions and uses, from the language's own server | later |
| **Commands and tasks** | | |
| `run_command` | runs a command, also in the background, and tells the agent when that has ended | 2 |
| `task_output` | reads what a task has printed, and can wait for more | 2 |
| `send_to_task` | types into a running command | 2 |
| `list_tasks` | lists what runs in the background | 2 |
| `stop_task` | ends a task | 2 |
| `terminal_output` | reads the terminal that you have open beside the chat | 4 |
| `send_to_terminal` | types into it, and asks you each time | 4 |
| **Web** | | |
| `web_search` | searches the web | 2 |
| `web_fetch` | reads one page as text | 2 |
| `browser` | opens a page, clicks, types and takes screenshots | 4 |
| `computer` | works in an app on your computer with a script: looks at its window, clicks, types. Off until you switch it on | 4 |
| `generate_image` | makes or changes an image | later |
| **You** | | |
| `ask_user` | asks you a question, with answers to choose from | 2 |
| `update_plan` | keeps the list of steps you see in the chat | 2 |
| `present_plan` | shows a plan and waits for your yes before anything is changed | 4 |
| **Agents** | | |
| `delegate` | gives a task to another agent or continues with a helper, optionally choosing its account by name, model and effort, and returns its answer. Several work side by side, and one in the background answers when it is done | 2 |
| `helpers` | lists the helpers of the chat, stops one, or lists models and efforts for an agent’s accounts | 4 |
| `send_message` | writes to a helper, or to the agent of another chat of the project. A helper asks its agent with it | 4 |
| `list_chats` | lists the chats of the project: who works there, on what, and which files each holds | 4 |
| `start_chat` | suggests a new chat with a brief. It begins if you say so | 4 |
| `hold_file` | keeps files for this chat, so that no other one changes them, and releases them | 4 |
| `worktree_add` | makes [a worktree](worktrees.md#one-that-an-agent-makes) beside the chat, on a new branch, and says where it is. The chat stays in its folder | 4 |
| `worktree_delete` | deletes one that was made so in the same chat, and asks you first if something would be lost | 4 |
| `run_script` | runs a small script that calls the other tools, for many calls at once | later |
| **Knowledge and time** | | |
| `skill` | loads the instructions of a skill | 2 |
| `use_command` | runs one of your [commands](scripts.md#when-an-agent-calls-a-command) that allows agents, found through `find_tools` | 4 |
| `chat_history` | looks up what was said and done earlier in the same chat, also what an agent no longer has because the chat was compacted | 4 |
| `remember` | keeps a note on the project for later chats | later |
| `goal` | lets an agent set a goal for itself and go on until it is reached. You set one [with `/goal`](tools/later.md#a-goal), and that needs no tool | later |
| `schedule` | sends a message to its chat later, once or again and again | 4 |
| **Your MCP servers** | | |
| `list_mcp_resources` | lists the documents your servers offer | 2 |
| `read_mcp_resource` | reads one of them | 2 |
| `find_tools` | finds tools that are not in the request, and describes them | 2 |
| `call_tool` | calls one of those | 2 |

The tools of your own MCP servers come on top. They pass the same door, but are not described here.

Over thirty descriptions in every request would cost tokens and make the choice harder for a model. So the everyday tools, up to
step 4, are always offered, `computer` while it is switched on, and `schedule` and those that come later are found through `find_tools`, like the tools of a server that has
very many, and called through `call_tool`. So is `chat_history`, until the chat was compacted. If nothing is left out, neither of the two
is offered. That is so for a helper, which has no `schedule`, and `chat_history` from the beginning.

## What is true for every tool

- **One door.** Claude Code and Codex reach the tools through a server on this computer, under the names
  `mcp__harness__read_file` and so on. Our own loop calls them directly. Both end in the same function, `Toolbox::call`.
- **A refusal is an answer.** The model gets a sentence that says what was wrong and mostly what to do instead, and the turn
  goes on. An argument that the tool does not know is refused too. Of a long path or name it repeats only both ends.
- **Every call that reaches a tool is logged**, refused ones too: when, which agent, which tool, the arguments and the first 2
  KB of the answer. For `computer` the log keeps the decisions and actions and leaves out the answer, which can contain
  window titles and text from the screen. A call stopped before it begins, such as one still waiting for approval, leaves no record.
  A call through `call_tool` is logged as one of the tool that is meant, with `through_call_tool` beside it. A step of a command that an
  agent has called is logged as one of that agent, with the command in `through_command`, as in `/image`.
  Of [`chat_history`](tools/history.md) neither the words nor the answer are logged.
  An edit is logged with the file's hash (SHA-256) before and after.
- **No answer holds a secret.** What a command was given as one of your [secrets](tools/commands.md#secrets) is `[hidden]` in every answer
  to an agent of that chat, and so in the log. What it is told of a chat, of a helper or of another chat has none of them at all, also
  none that no command was given yet.
- **One change at a time in a folder.** Two calls that can change files there never work at the same moment, whether they are of two
  chats, of an agent and its helper or of two helpers. Reading goes on beside them, and so do commands in the background. Whoever has a
  [worktree](worktrees.md) waits for none of those outside of it. And no agent changes a file that somebody has changed since it read it,
  or that [another chat holds](tools/chats.md#hold_file).
- **Stop.** A call that has not begun when you press Stop never begins. An edit already under way is finished and logged,
  so a file is never left half written.
- **A crash hides no change.** What a call has done to files when simpleharness itself crashes is in the chat after the next start,
  see [writing files](tools/writing.md#what-is-true-for-all-three).

### Paths

A path is relative to the project's folder, `src/main.rs`, or absolute. Links, junctions and `..` are followed before it is
compared, so the real place of the file counts and not how it was written.

- **In the workspace**, which is the project's folder and those that you trust, the mode of the chat says whether a call asks.
- **Anywhere else on this computer** the call asks you first, except in Autopilot.
- **Refused** in every mode are a network share, unless it is part of the workspace, and what names no file: `C:a.txt`, which
  depends on the current folder of a drive, `a.txt:notes`, a stream inside a file, and devices such as `NUL` or `CON`. So is a
  path that leads deeper than 1,000 folders below its drive, the name of the file counted with them.

More about this is under [trusted folders](tools/approval.md#trusted-folders).

## Each tool

What a tool takes, does and refuses is on the page of its kind:

- [Reading files](tools/reading.md): `read_file`
- [Writing files](tools/writing.md): `edit_file`, `write_file`, `apply_patch`
- [Listing and searching files](tools/finding.md): `list_files`, `search`
- [Commands and background tasks](tools/commands.md): `run_command`, `task_output`, `send_to_task`, `list_tasks`, `stop_task`
- [The terminal of a chat](tools/terminal.md): `terminal_output`, `send_to_terminal`
- [The web](tools/web.md): `web_search`, `web_fetch`, `browser`
- [Using the apps on your computer](tools/computer.md): `computer`
- [Questions and plans](tools/questions.md): `ask_user`, `update_plan`, `present_plan`
- [Helpers](tools/helpers.md): `delegate`, `helpers`, and `send_message` between an agent and its helpers
- [Other chats](tools/chats.md): `list_chats`, `send_message`, `start_chat`, `hold_file`
- [Worktrees](worktrees.md#one-that-an-agent-makes): `worktree_add`, `worktree_delete`
- [Skills, and what every agent is told](tools/skills.md): `skill`, `use_command`
- [What was said earlier in the chat](tools/history.md): `chat_history`
- [Messages sent later](tools/later.md): `schedule`, and what a goal of yours is
- [Your MCP servers](tools/servers.md): their tools, `list_mcp_resources`, `read_mcp_resource`
- [Tools that are found when they are needed](tools/finding-tools.md): `find_tools`, `call_tool`
- [Modes, approvals and trusted folders](tools/approval.md): which calls ask you

## Compared with other harnesses

As of 2026-12-22. Claude Code 2.1.312 and Codex 0.164.0 were started to see what they offer. Claude Code's documentation has a
few more, and OpenCode, Gemini CLI, Copilot CLI, Cline and VS Code are from their documentation alone. Cursor's documentation
leads to that of Grok Build, which describes tools without naming them; each kind it has is in the table.

| Ours | Theirs, for example |
|---|---|
| `read_file` | Claude Code `Read`, Codex `view_image`, Gemini `read_many_files`, Copilot `view` |
| `write_file`, `edit_file` | Claude Code `Write`, `Edit`; Gemini `replace`; Copilot `create`, `edit` |
| `apply_patch` | Codex, Copilot and Cline `apply_patch`; OpenCode `patch` |
| `list_files`, `search` | Claude Code `Glob`, `Grep`; Gemini `list_directory`, `grep_search`; Cline `search_codebase` |
| `edit_notebook`, `code_info` | Claude Code `NotebookEdit`, `LSP`; VS Code `editNotebook`, `problems`, `usages` |
| `run_command` and the four for tasks | Claude Code `Bash`, `Monitor`, `TaskStop`; Codex `exec_command`, `write_stdin`; Copilot `read_powershell` |
| `web_search`, `web_fetch` | Claude Code `WebSearch`, `WebFetch`; Codex `web_search`; Gemini `google_web_search` |
| `browser`, `generate_image` | OpenCode has both; VS Code has a browser, Grok Build both |
| `computer` | DeepSeek Harness `cua_run_code`; the desktop apps of Codex and Claude have it as well |
| `ask_user`, `update_plan`, `present_plan` | Codex `request_user_input`; Gemini `write_todos`, `exit_plan_mode`; Claude Code `TaskCreate` |
| `delegate`, `helpers`, `send_message`, `send_to_task` | Claude Code `Agent`, `SendMessage`; Codex `spawn_agent`, `send_message`, `wait_agent` |
| `worktree_add`, `worktree_delete` | Claude Code `EnterWorktree`; OpenCode `worktree_create` |
| `run_script` | Codex `exec`; OpenCode `execute`; Copilot `run_program`; Claude Code `REPL` and `Workflow` |
| `skill`, `remember` | `skill` nearly everywhere; Copilot has a permission for memory, Claude Code and Codex keep memory files |
| `goal`, `schedule` | Codex `create_goal`; Claude Code `CronCreate`, `ScheduleWakeup` |
| `read_mcp_resource`, `find_tools` | Codex and Gemini `read_mcp_resource`; Claude Code `ToolSearch` |

Theirs that get no tool here:

- **Done by the app itself:** naming a chat, telling you that a turn is finished, showing a file, the date and time, and the
  project's rules (`AGENTS.md`).
- **Signals inside their own program:** Cline `submit_and_exit`, Gemini `complete_task`, Claude Code `EndConversation` and the
  like.
- **Parts of a maker's own service or editor:** publishing to claude.ai, its connectors and cloud schedules, the extensions and
  commands of VS Code. Searching GitHub comes with GitHub's own MCP server.

## Adding or changing a tool

- Its description and what is said of its arguments are written for the model, in `crates/core/prompts/tools/<name>.md`; `definition()`
  beside the tool in `crates/core/src/tools/` has their types.
  That text is what an agent sees; these pages are for people.
- Keep names and arguments close to what Claude Code and Codex know from their own tools. Models use those better.
- A refusal should say what to do instead, and not repeat a long argument back to the model. A path or a name goes into it through
  `shortened`, which leaves both ends of a long one.
- A new one gets its place in the list that the settings show, `crates/link/src/tools.rs`. A test fails without it.
- Change its page in `docs/tools/` in the same commit.
