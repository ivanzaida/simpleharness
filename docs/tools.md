# The built-in tools

Every agent gets these tools and no others: Claude Code, Codex, DeepSeek and whatever is added later. Their own tools for
files and commands are switched off. So a tool means the same whoever calls it, asks the same way and lands in the same log.

| Tool | Does | State |
|---|---|---|
| [`read_file`](#read_file) | reads a text file, whole or in part | step 1 |
| [`edit_file`](#edit_file) | replaces text in a file | step 1 |
| `write_file` | writes a whole file, new or not | planned, step 2 |
| `list_files` | lists the files of a folder | planned, step 2 |
| `search` | searches the contents of files, with ripgrep | planned, step 2 |
| `run_command` | runs a command, also in the background | planned, step 2 |
| `task_output` | reads what a background command has printed | planned, step 2 |
| `stop_task` | ends a background command | planned, step 2 |
| `delegate` | gives a task to another agent and returns its answer | planned, step 2 |

The tools of your own MCP servers come on top. They pass the same door, but are not described here.

## What is true for every tool

- **One door.** Claude Code and Codex reach the tools through a server on this computer, under the names
  `mcp__harness__read_file` and so on. Our own loop calls them directly. Both end in the same function, `Toolbox::call`.
- **A refusal is an answer.** The model gets a sentence that says what was wrong and what to do instead, and the turn goes
  on.
- **Everything is logged**, refused calls too: when, which agent, which tool, the arguments and the first 2 KB of the answer.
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
| `edit_file`, `write_file` | asks | runs | runs |
| `run_command` | asks | asks | runs |
| `task_output`, `stop_task`, `delegate` | runs | runs | runs |
| any file outside the workspace | asks | asks | runs |

## `read_file`

| Argument | | |
|---|---|---|
| `path` | text | the file |
| `offset` | number, optional | the first line to read, counted from 1 |
| `limit` | number, optional | how many lines to read |

Each line comes with its number and a tab. One answer holds at most 2,000 lines or 256 KB; if there is more, it ends by saying
how to read on:

```
1	name,price
2	apple,3

[This is line 1 to 2 of 40. To read on, call `read_file` with offset 3.]
```

It refuses a folder, a file that does not exist, a file over 128 MB, and a file that is not UTF-8 text, such as an image or a
program. A single line over 256 KB is shown only as far as that.

## `edit_file`

| Argument | | |
|---|---|---|
| `path` | text | the file |
| `old_string` | text | what to replace, exactly as it is in the file, without the line numbers |
| `new_string` | text | what takes its place; empty to remove it |
| `replace_all` | yes or no, optional | replace it everywhere; otherwise it has to be there exactly once |

It changes only the text that differs. Line ends and a byte order mark stay as they were, also in a file that mixes both kinds
of line ends. It replaces the file in one move, so a crash leaves the old file or the new one.

It changes nothing and says why when

- this agent has not read the file yet; reading a part of it is enough;
- the file has changed since then, for example because you saved it in your editor;
- `old_string` is not in the file, or there more than once without `replace_all`;
- `old_string` and `new_string` are the same;
- the file is one that `read_file` refuses, or would grow beyond 128 MB.

It cannot create a file. That is what `write_file` is for.

## Planned

What is settled so far; the arguments are decided when they are built.

- **`run_command`** always runs in our app, not in an agent's own sandbox. An approved command can do whatever you can. It can
  run in the background, for a server or a file watcher, and then returns at once with a task number.
- **`task_output`** and **`stop_task`** take that number. A background command belongs to its chat. It ends when you stop it or
  close the app.
- **`delegate`** takes the name of an agent and a task. That agent works in the mode of your chat and cannot delegate again.
  Only one works at a time, so two agents never edit at once.

## Adding or changing a tool

- Its description and its arguments are written for the model, in `definition()` beside the tool in `crates/core/src/tools/`.
  That text is what an agent sees; this page is for people.
- Keep names and arguments close to what Claude Code and Codex know from their own tools. Models use those better.
- A refusal says what to do instead, and never repeats a long argument back to the model.
- Change this page in the same commit.
