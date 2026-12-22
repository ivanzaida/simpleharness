# The built-in tools

Every agent works with these tools: Claude Code, Codex, DeepSeek and whatever is added later. Their own tools for files and
commands are switched off. What Codex keeps of its own, such as `exec` for small scripts that call our tools, can neither read
or write a file nor run a program. So a tool means the same whoever calls it, asks the same way and lands in the same log.

Together they cover what the popular harnesses offer their models; [the comparison](#compared-with-other-harnesses) is at the
end. "Step" is the step of `PLAN.md` that builds the tool.

| Tool | Does | Step |
|---|---|---|
| **Files** | | |
| [`read_file`](#read_file) | reads a text file, whole or in part; images, PDFs and notebooks follow in step 2 | 1 |
| [`edit_file`](#edit_file) | replaces text in a file | 1 |
| `write_file` | writes a whole file, new or not | 2 |
| `apply_patch` | changes, adds, moves and deletes several files with one patch | 2 |
| `list_files` | lists a folder, or finds files by a pattern such as `**/*.rs` | 2 |
| `search` | searches the contents of files, with ripgrep | 2 |
| `edit_notebook` | changes the cells of a Jupyter notebook | 4 |
| `code_info` | errors, definitions and uses, from the language's own server | 4 |
| **Commands and tasks** | | |
| `run_command` | runs a command, also in the background | 2 |
| `task_output` | reads what a task has printed, and can wait for more | 2 |
| `send_to_task` | types into a running command, or writes to a helper | 2 |
| `list_tasks` | lists what runs in the background | 2 |
| `stop_task` | ends a task | 2 |
| **Web** | | |
| `web_search` | searches the web | 2 |
| `web_fetch` | reads one page as text | 2 |
| `browser` | opens a page, clicks, types and takes screenshots | 4 |
| `generate_image` | makes or changes an image | 4 |
| **You** | | |
| `ask_user` | asks you a question, with answers to choose from | 2 |
| `update_plan` | keeps the list of steps you see in the chat | 2 |
| `present_plan` | shows a plan and waits for your yes before anything is changed | 4 |
| **Agents** | | |
| `delegate` | gives a task to another agent and returns its answer | 2 |
| `worktree` | makes, enters and leaves a separate copy of the project, so that helpers can work side by side | 4 |
| `run_script` | runs a small script that calls the other tools, for many calls at once | 4 |
| **Knowledge and time** | | |
| `skill` | loads the instructions of a skill | 2 |
| `remember` | keeps a note on the project for later chats | 4 |
| `goal` | sets a goal and goes on until it is reached | 4 |
| `schedule` | starts a message later or again and again, while the app is open | 4 |
| **Your MCP servers** | | |
| `list_mcp_resources` | lists the documents your servers offer | 2 |
| `read_mcp_resource` | reads one of them | 2 |
| `find_tools` | finds tools that are not in the request, and loads them | 2 |

The tools of your own MCP servers come on top. They pass the same door, but are not described here.

Thirty descriptions in every request would cost tokens and make the choice harder for a model. So the everyday tools are always
offered, and those of step 4 are found through `find_tools`, like the tools of a server that has very many.

## What is true for every tool

- **One door.** Claude Code and Codex reach the tools through a server on this computer, under the names
  `mcp__harness__read_file` and so on. Our own loop calls them directly. Both end in the same function, `Toolbox::call`.
- **A refusal is an answer.** The model gets a sentence that says what was wrong and mostly what to do instead, and the turn
  goes on. An argument that the tool does not know is refused too.
- **Every call that reaches a tool is logged**, refused ones too: when, which agent, which tool, the arguments and the first 2
  KB of the answer.
  An edit is logged with the file's hash (SHA-256) before and after.
- **One at a time.** Two calls never work on the files at the same moment, not even from two agents.
- **Stop.** A call that has not begun when you press Stop never begins. An edit already under way is finished and logged,
  so a file is never left half written.

### Paths

A path is relative to the workspace, `src/main.rs`, or absolute. Links and `..` are resolved before it is compared, so the
real place of the file counts and not how it was written. Refused are:

- anything that ends up outside the workspace, also through a link or a junction;
- `C:a.txt`, which depends on the current folder of a drive;
- `a.txt:notes`, a stream inside a file;
- names of devices, such as `NUL` or `CON`.

In step 1 the workspace is the project folder. Trusted folders come in step 2; a file outside then asks you instead of being
refused.

### When you are asked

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

## `read_file`

| Argument | | |
|---|---|---|
| `path` | text | the file |
| `offset` | number, optional | the first line to read, counted from 1 |
| `limit` | number, optional | how many lines to read |

Each line comes with its number and a tab. One answer holds at most 2,000 lines or 256 KB of the file; if there is more, it ends
by saying
how to read on:

```
1	name,price
2	apple,3

[This is line 1 to 2 of 40. To read on, call `read_file` with offset 3.]
```

It refuses a folder, a file that does not exist, a file over 128 MB, and a file that is not UTF-8 text, such as an image or a
program. A single line over 256 KB is shown only as far as that.

When Codex calls the tool from inside one of its scripts, Codex itself cuts a long answer in the middle, at about 40,000
characters, and says so. Called directly, the answer arrives whole.

## `edit_file`

| Argument | | |
|---|---|---|
| `path` | text | the file |
| `old_string` | text | what to replace, exactly as it is in the file, without the line numbers |
| `new_string` | text | what takes its place; empty to remove it |
| `replace_all` | yes or no, optional | replace it everywhere; otherwise it has to be there exactly once |

It changes only the text that differs. Line ends and a byte order mark stay as they were, also in a file that mixes both kinds
of line ends. It replaces the file in one move, so a crash leaves the old file or the new one. If the file has a second
name (a hard link), that one keeps the old text.

It changes nothing and says why when

- this agent has not read the file yet; reading a part of it is enough;
- the file has changed since then, for example because you saved it in your editor;
- `old_string` is empty, so an empty file cannot be filled with this tool;
- `old_string` is not in the file, or there more than once without `replace_all`;
- `old_string` and `new_string` are the same;
- the file is one that `read_file` refuses, or would grow beyond 128 MB;
- the file is write-protected, or its access rights cannot be carried over;
- another program has the file open and does not share it, which can happen even if it only reads.

It cannot create a file. That is what `write_file` is for.

## Planned

What is settled so far; the arguments are decided when they are built.

- **`apply_patch`** takes the patch format of Codex, which GPT models are trained on. Each file in it has to be read first, as
  with `edit_file`, and either the whole patch is applied or nothing.
- **`run_command`** always runs in our app, not in an agent's own sandbox. An approved command can do whatever you can. It can
  run in the background, for a server or a file watcher, and then returns at once with a task number.
- **`task_output`**, **`send_to_task`** and **`stop_task`** take that number. A background command belongs to its chat. It ends
  when you stop it or close the app.
- **`delegate`** takes the name of an agent and a task. That agent works in the mode of your chat and cannot delegate again.
  Only one works at a time, so two agents never edit at once. Several at once come with `worktree`.
- **`web_search`** needs a search service with a key. The searches of Claude Code and Codex run at their makers and are switched
  off with their other tools. Which service it is, is still open; the same holds for `generate_image`.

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
| `ask_user`, `update_plan`, `present_plan` | Codex `request_user_input`; Gemini `write_todos`, `exit_plan_mode`; Claude Code `TaskCreate` |
| `delegate`, `send_to_task` | Claude Code `Agent`, `SendMessage`; Codex `spawn_agent`, `send_message`, `wait_agent` |
| `worktree` | Claude Code `EnterWorktree`; OpenCode `worktree_create` |
| `run_script` | Codex `exec`; OpenCode `execute`; Copilot `run_program`; Claude Code `REPL` and `Workflow` |
| `skill`, `remember` | `skill` nearly everywhere; Copilot has a permission for memory, Claude Code and Codex keep memory files |
| `goal`, `schedule` | Codex `create_goal`; Claude Code `CronCreate`, `ScheduleWakeup` |
| the three for MCP | Codex and Gemini `read_mcp_resource`; Claude Code `ToolSearch` |

Theirs that get no tool here:

- **Done by the app itself:** naming a chat, telling you that a turn is finished, showing a file, the date and time, and the
  project's rules (`AGENTS.md`).
- **Signals inside their own program:** Cline `submit_and_exit`, Gemini `complete_task`, Claude Code `EndConversation` and the
  like.
- **Parts of a maker's own service or editor:** publishing to claude.ai, its connectors and cloud schedules, the extensions and
  commands of VS Code. Searching GitHub comes with GitHub's own MCP server.
- **Control of the whole desktop:** VS Code has it as an experiment, off by default. An MCP server can add it.

## Adding or changing a tool

- Its description and its arguments are written for the model, in `definition()` beside the tool in `crates/core/src/tools/`.
  That text is what an agent sees; this page is for people.
- Keep names and arguments close to what Claude Code and Codex know from their own tools. Models use those better.
- A refusal should say what to do instead, and not repeat a long argument back to the model.
- Change this page in the same commit.
