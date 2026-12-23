# Finish the core

State: done on 2026-12-23
Branch: worktree-module-finish-core

Step 2 of `PLAN.md`: everything that works, without the window. Seventeen tasks were built side by side, then put together and
proven in a second wave. What the proofs, the testers and those who read all of it found became the other tasks, 38 in all.

## Done when

- The headless program connects to a runner like a window and gives it a real task, in which one agent delegates to another. It
  is ended in the middle, the work goes on, and when it connects again it finds the finished task, nothing missing.
- Claude Code, Codex and DeepSeek each use every one of the twenty-one tools behind the same door, and the log shows every call.
- Ten chats work at the same time, and none ever finds the database locked.
- In "Workspace read" and "Workspace write" the calls of the table in `docs/tools/approval.md` ask; in Autopilot none does.
- A chat goes on with another agent, and the new one knows what was said.
- What the drawn screens show can be learned from the runner: the files that a chat has changed, how full its conversation is, the
  branch and the instructions of a project, a file, the accounts at their limit.

## Ground

Read these first; they are the contract between the tasks:

- `crates/link/src/`: plain data that the window gets, `turn.rs`, `question.rs`, `approval.rs`, `agent.rs`, `server.rs`, and
  `runner.rs` with what a runner is. The core uses the same types under its own paths, `tools::ToolCall`, `event::Step`.
- `crates/core/src/tools/tool.rs`: `Tool`. A tool **plans** a call and says what it needs; the door asks the person, acts and
  logs. `tools/door.rs` is the door, `tools/approval.rs` holds `Need`, `Request`, `Grant`, `tools/change.rs` a change of files.
- `tools/text.rs`: `arguments`, `Text`. `tools/path.rs`: `Workspace::find`, `Place`, `open`, `holds_keys`, `plain`.
- `question.rs`: how a question reaches the person. `agent/mod.rs`: `Agent`, `Turn`, `start`, `AgentError`.
- `store.rs`: the database. `keys.rs`: where secrets are. `process.rs`: programs we start.
- `crates/core/tests/all/support/`: `project::Project` (files, log and tools behind the real door in Autopilot), `door`, `turn`,
  `model` (a scripted model), `keys::MemoryKeys`.

New dependencies, all built already: base64, globset, grep-regex, grep-searcher, htmd, ignore, image, jiff, pdf-extract, rusqlite,
url, rmcp's `auth`, more of windows-sys.

## For every task

- **Your files** are named in your task, exist already, empty or not, and have their `mod` lines. Change no others. You may add
  files in a folder named after one of yours, such as `tools/commands/` or `tests/all/support/web.rs` only if no other task
  names it. `Cargo.toml` stays as it is: if a library is missing, stop and report.
- **Nobody puts a tool into a list.** Make the type public with the name given here; it is put together after the merge.
- Your tests go into the test files named, and their names begin like the file (`search_...`), so that
  `python scripts/dev.py test search` runs just them. Up to three builds run at once and the others wait for their turn, so
  give a build ten minutes.
- Write the description and the arguments of a tool for a model, close to what Claude Code and Codex know from their own
  tools. A refusal says what to do instead. An unknown argument is refused, through `text::arguments`.
- Write the page in `docs/tools/` named in your task for people, in the style of `docs/tools/reading.md`.
- **The computer belongs to a person who works on it.** Nothing touches their `~/.claude`, `~/.codex`, their sign-ins, their
  entries in Credential Manager or their files. Never send the name of the project or the person anywhere. A real Claude Code
  or Codex runs only against the scripted model, with an empty settings folder of its own, in tests named `live_...` that
  are `#[ignore]`. No real API is called and no browser window opened. Reading documentation on the web is welcome.
- Ask nobody. Decide as a careful person would, and name it in your report.
- If the contract keeps you from doing your task, stop and report what is missing instead of changing it.

## Tasks

| # | Task | Agent | State |
|---|---|---|---|
| 1 | Modes, approvals, trusted folders | approvals | merged |
| 2 | Writing files and patches | writing | merged |
| 3 | Listing and searching files | finding | merged |
| 4 | Commands and background tasks | commands | merged |
| 5 | Reading images, PDFs and notebooks | reading | merged |
| 6 | Claude Code: go on, models, sign-in, limits | claude-agent | merged |
| 7 | Codex: go on, models, sign-in, limits | codex-agent | merged |
| 8 | DeepSeek and other APIs: go on, models, limits | api-agent | merged |
| 9 | Saved chats and switching agents | chats | merged |
| 10 | Settings, accounts and keys | settings | merged |
| 11 | The person's MCP servers | servers | merged |
| 12 | Signing in to an MCP server | sign-in | merged |
| 13 | Reading pages and searching the web | web-browser | merged |
| 14 | Questions, plans and finding tools | questions | merged |
| 15 | Instructions and skills | skills | merged |
| 16 | Delegating to a helper | helpers | merged |
| 17 | The connection between window and runner | runner | merged |
| 18 | Loose ends | loose-ends | merged |
| 19 | A chat with all its tools | room | merged |
| 20 | The runner's program | program | merged |
| 21 | The proof: every tool | proof-tools | merged |
| 22 | The ends of the web and the MCP servers | ends | merged |
| 23 | The proof: handing on and switching | proof-hands | merged |
| 24 | The changed files of a chat | changes | merged |
| 25 | What an agent knows of itself | limits | merged |
| 26 | What a window can look at | looking | merged |
| 27 | The calls of Codex find their step | codex-ids | merged |
| 28 | What runs later, and what holds keys | later | merged |
| 29 | What trips a person up | trips | merged |
| 30 | After a crash the chat knows every change | changes | merged |
| 31 | What a window has to know | known | merged |
| 32 | Finding files in real projects | finding | merged |
| 33 | What asks, and how long a refusal is | asking | merged |
| 34 | An agent that waits, is stopped, or gets half a letter | waiting | merged |
| 35 | What nobody sees, and what the browser leaves | unseen | merged |
| 36 | Claude calls our tools by their whole names | names | merged |
| 37 | What the last round brought with it | aftermath | merged |
| 38 | Half an emoji from a page or a server, and names nobody sees | halves | merged |

### 1. Modes, approvals, trusted folders

- **Goal.** The mode of the chat decides what runs and what asks, a person can allow more for the rest of a chat, and files
  outside the workspace ask instead of being refused.
- **Files.** `crates/core/src/tools/approval.rs`, `path.rs`, `door.rs`, `log.rs`; `crates/link/src/approval.rs`; tests `approval.rs`,
  `paths.rs`, `door.rs`; `docs/tools/approval.md`.
- **Given.** "Modes and trusted folders" and "Approval" under "Window" in `PLAN.md`; the table in `docs/tools/approval.md`. In the ground
  `Approval::verdict` lets everything run, `Workspace::open` ignores the trusted folders, a path outside is refused, and
  `Request::offers` is empty. `ask`, `Request::shown` and `Request::decided` are done. The signatures other tasks use stay:
  `Tool`, `Call`, `Plan`, `Need`, `Setup`, `Desk::open`, `Door::new`, `Door::for_helper`, `Workspace::find`, `path::open`,
  `holds_keys`, `plain`, `Toolbox`.
- **Done when.**
  - Every kind of `Need` in every mode does what the table says, tested through the door. A call asks if one of its needs
    asks, and the person sees all of them.
  - A grant holds for the rest of the chat, for helpers too, and for no more than it says: exactly this command in this
    folder and shell, this file, this tool, this tool of a server, all of a server, this site (host and port), this folder. What is
    offered fits the call; a folder is offered only for something outside, and never a whole drive or the person's own
    folder. Whoever keeps the settings can ask which folders were trusted in a chat.
  - A file in a trusted folder is like one in the project. A path outside the project is shown whole, without `\\?\`.
  - A path on a network share that is neither in the project nor in a trusted folder is refused in every mode and without
    looking at it: Windows would send the person's sign-in to that server. All else outside asks, and runs in Autopilot.
  - Reading a file for which `holds_keys` is true asks in Read and Write, also inside the project.
  - Added after the task began: changing, making, moving or deleting something in a folder named `.git`, or such a `.git` itself, asks in Write
    as well, in the project and in trusted folders. Git runs what lies in `hooks` and what `config` names, so writing there is like running a
    command. "This tool" does not cover it.
  - `path::open` opens what the place says and nothing else, also when a folder on the way became a link after the person
    said yes (`GetFinalPathNameByHandleW` on the opened file).
  - Each record in the log says who let the call run: the mode, an earlier yes, or the person now. A no is in the log too. Old
    records without it can still be read.
  - The mode can change while a chat runs and counts from the next call. A question that waits when the turn is stopped is
    withdrawn, and its call never runs. While a change waits for the person, reading goes on, and a second change waits.
  - What was allowed is what is done: if the plan of a call is another one after the yes, nothing happens.
- **Not here.** Saving grants or folders, the window.

### 2. Writing files and patches

- **Goal.** `write_file` and `apply_patch`, and changes that make, delete and move files, all of a call or nothing.
- **Files.** `crates/core/src/tools/write_file.rs` (`WriteFile`), `apply_patch.rs` (`ApplyPatch`), `edit_file.rs`, `change.rs`, `replacement.rs`,
  `text.rs`; tests `write_file.rs`, `apply_patch.rs`, `edit_file.rs`; `docs/tools/writing.md`.
- **Given.** `FileChange` and `Ready`, which so far only change files that exist. `Text::open_known` for a file that is to be changed.
  The door adds the needs of an `Act::Change` by itself. Keep what `text.rs` offers to others.
- **Done when.**
  - `write_file` takes `path` and `content`. It makes a new file with the folders on the way, or replaces one that this agent has read
    and that has not changed since. A file with Windows line ends or a byte order mark keeps them. The same content again
    changes nothing and says so.
  - `apply_patch` takes `patch` in the format of Codex: add, delete, update, move, `@@` with context, end of file. Take the
    grammar from Codex's own source (`codex-rs/apply-patch`), and the leniency it has towards what models get wrong. Whatever is changed,
    moved or deleted has to have been read. A piece that is not found, or is found in several places without anything to
    tell them apart, is refused with its number and first line. A file named twice is refused.
  - All or nothing: if the third file cannot be put in place, the first two are as before, new files and new folders are gone,
    and the log has no record of it. A file that appeared meanwhile where a new one was to go is not written over.
  - Everything step 1 settled for `edit_file` holds for all three: one move, rights and attributes kept, no link followed that
    appeared meanwhile, nobody can save in between.
  - Only text; the limit of 128 MB stays.
- **Not here.** Notebooks, the recycle bin, a history to undo.

### 3. Listing and searching files

- **Goal.** `list_files` and `search`, as fast and as useful as `Glob` and `Grep` of Claude Code.
- **Files.** `crates/core/src/tools/list_files.rs` (`ListFiles`), `search.rs` (`Search`); tests `list_files.rs`, `search.rs`; `docs/tools/finding.md`.
- **Given.** The crates `ignore`, `globset`, `grep-regex`, `grep-searcher`. `Need::Read` with the place of the folder. `Act::look` gets a
  token that is cancelled when nobody waits any more.
- **Done when.**
  - `list_files` lists a folder, folders first and marked, or finds files below it by a pattern such as `**/*.rs`, those changed last
    first. `search` finds a regular expression and answers with the lines and their numbers, the files, or counts, with
    context, a filter for files, letter case and several lines as options.
  - What `.gitignore` names is left out, also in a folder without git, unless asked for; `.git` always. Hidden files are found.
    Links and junctions are not followed. Binary files are skipped.
  - `search` never shows a line of a file for which `path::holds_keys` is true, and says that it left it out.
  - The answer has a limit that fits a model, says how much there was and how to narrow it. A line of a megabyte is cut.
  - Files that others change, lock or delete meanwhile do not end the search. A stop ends it within a moment, also in a tree of
    100,000 files. A wrong pattern is refused with what is wrong about it.
  - What was found does not count as read: before an edit the file still has to be read.
- **Not here.** An index, searching by meaning.

### 4. Commands and background tasks

- **Goal.** `run_command`, `task_output`, `send_to_task`, `list_tasks`, `stop_task`: commands as an agent needs them on Windows, in front and in the
  background, and as the window will show them.
- **Files.** `crates/core/src/process.rs`, `tasks.rs`, `tools/commands.rs` (`RunCommand`, `TaskOutput`, `SendToTask`, `ListTasks`, `StopTask`);
  `crates/link/src/task.rs`; tests `commands.rs`, `process.rs`; `docs/tools/commands.md`.
- **Given.** "Background tasks" in `PLAN.md`. `Launch` in `process.rs`, which others use and which stays as it is for them. One `Tasks` per
  chat, shared by the five tools; it lives in the runner and knows no window. `Need::Command` and `Need::Input`.
  Measured on this PC with PowerShell 5.1 (there is no `pwsh`) and Git Bash:
  - PowerShell writes in the code page of the console, 437 here, unless the command begins with
    `[Console]::OutputEncoding=[Text.Encoding]::UTF8;`. Then native programs and `cmd` below it are UTF-8 too. Input is read in
    the wrong encoding unless the input encoding is set as well.
  - `-Command` gives readable errors; `-EncodedCommand` gives XML on stderr, even with `-OutputFormat Text`.
  - The exit code of a native program becomes 1 unless `; exit $LASTEXITCODE` follows. `&&` is an error in 5.1.
  - A start takes 0.2 s, Git Bash 0.04 s with UTF-8 and right exit codes. `bash` in the PATH may be only the stub of WSL; the
    real one is found from `git.exe`: `C:\Program Files\Git\bin\bash.exe`.
- **Done when.**
  - `run_command` takes the command, and as options a folder, the shell (PowerShell unless said otherwise; Git Bash if it is
    installed, and the description says which there are), how long to wait, whether to run in the background, and a few words for the
    person. The answer has the output, stdout and stderr as they came, the exit code and the time. A command that ends with an error
    is a failed answer.
  - A command that is not done when the time is over is not ended: it goes on in the background, and the answer says its number and
    how to go on. What a command leaves running when it ends is listed as a background task too.
  - `task_output` gives what is new since this agent last asked, and can wait for more or for the end. `send_to_task` types a text,
    with Enter or without. `stop_task` ends the whole tree. Only tasks of this chat can be named.
  - Stop during a turn ends the command in front with all it started, and leaves background tasks alone. All end with the runner, also
    when it crashes.
  - The model gets the beginning and the end of a long output, no colours and no other terminal codes, and is told what is missing. The
    whole output, up to a limit you choose, is kept for the window outside of memory, readable from any position while it grows.
    The window can follow the list of tasks and one output without slowing the command down, and without missing anything after
    it was away.
  - A program that asks something gets an end instead of hanging where that is possible: no pager, no question of git.
  - Umlauts, `€` and emoji come through in both shells, in both directions.
- **Not here.** A sandbox, a real terminal (ConPTY), a terminal for the person.

### 5. Reading images, PDFs and notebooks

- **Goal.** `read_file` shows a model everything it can make sense of.
- **Files.** `crates/core/src/tools/read_file.rs`; test `read_file.rs`; `docs/tools/reading.md`.
- **Given.** `Answer::images`, `Image`, `path::open`, the crates `image` and `pdf-extract`. What `read_file` does with text stays.
- **Done when.**
  - PNG, JPEG, GIF and WebP come as an image, known by their content and not by their name. One that is larger than models look at (find
    out what Anthropic and OpenAI say) is made smaller, and the text says so with both sizes. A picture that unpacks to an enormous size is
    refused before it fills the memory.
  - A PDF comes as text, page by page, with the pages to choose. One without text says that it is a scan, and a broken, locked or endless
    one is refused with a reason. `pdf-extract` can panic and can take very long: neither may reach the caller.
  - A notebook (`.ipynb`) comes as its cells with their kind, number and output, images in the output included, but not the JSON around
    it. With `offset` or `limit` it is read like any text. Only then does it count as read for `edit_file`.
  - UTF-16 text with a byte order mark is shown, since PowerShell writes it, with the note that the file tools cannot change it.
  - An image or a PDF does not count as read for `edit_file`. All answers keep to the limits of `read_file`.
- **Not here.** Changing any of these, recognising text in images.

### 6. Claude Code: go on, models, sign-in, limits

- **Goal.** Everything a chat needs of Claude Code beyond one turn.
- **Files.** `crates/core/src/agent/claude_code.rs`, new files in `agent/claude_code/`; test `claude_code.rs`; recordings `claude-...`.
- **Given.** `Turn` with `instructions`, `images`, `effort`, `session`; `Step::Session`; `Agent::standing`, `models`, `sign_in`;
  `AgentError::AtLimit`, `SessionLost`. "Facts" in `modules/prove-tools.md`. The installed version is 2.1.312; its own `--help` and the
  documentation at code.claude.com say what there is.
- **Done when.**
  - The instructions reach the model as such, however long (a command line ends at 32,767 characters), and are not part of the
    conversation. Pictures reach the model. Effort and model are passed on.
  - The first turn sends `Step::Session`, and a turn with it goes on in the same conversation: a live test with the scripted model
    shows that the second request holds the first turn. A session that is gone is `SessionLost`, and so is one of another account.
  - A turn that was stopped can be gone on with.
  - `standing` says who is signed in and on which plan, or `SignedOut`, or that the program is missing, without asking a model.
    `sign_in` runs the program's own sign-in and ends when that does; dropping it ends the program.
  - `models` gives the list for this account if the program can tell it, otherwise the names it is documented to take, with their
    efforts. A model name is never needed anywhere else in the code.
  - A used-up plan is `AtLimit`, with the time if the program says it. It cannot be provoked here: take the form from its documentation or
    its own code, and say in the recording's name which version.
  - Still true: only our tools are offered, nothing of the project or the person is read or run by the program itself, no key in
    its environment that we did not set. The `live_claude` tests pass.
- **Not here.** Choosing accounts, saving anything ourselves.

### 7. Codex: go on, models, sign-in, limits

- **Goal.** Everything a chat needs of Codex beyond one turn.
- **Files.** `crates/core/src/agent/codex.rs`, `agent/codex/`; test `codex.rs`; recordings `codex-...`.
- **Given.** As for task 6. The installed version is 0.164.0; its `--help`, its documentation and its source on GitHub say what there
  is. `--ephemeral` is on so far, and `codex exec resume` takes other options than `codex exec`.
- **Done when.**
  - The instructions reach the model as such, not in the conversation. Pictures reach the model. Effort and model are passed on.
  - `Step::Session`, going on, `SessionLost` and going on after a stop as in task 6, with a live test. The sessions are kept in the
    account's own `CODEX_HOME`.
  - `standing`, `sign_in` and `models` as in task 6. The models come from the list the program itself has for the account, which
    `catalogue.rs` already reads, with their efforts and context window.
  - A used-up plan or balance is `AtLimit`, with the time if the program says it, taken from its source.
  - Still true, also when a conversation goes on: only our tools can write or run anything, the settings and files of the person and
    the project have no effect, and Codex does not start with a setting it does not know. The `live_codex` tests pass.
- **Not here.** Choosing accounts, saving anything ourselves.

### 8. DeepSeek and other APIs: go on, models, limits

- **Goal.** Our own loop keeps its conversations and knows its models.
- **Files.** `crates/core/src/agent/chat.rs`, `agent/chat/`; test `chat.rs`; recordings `chat-...`.
- **Given.** `Turn`, `Step::Session`, `Agent::standing`, `models`, `AgentError` as above. `ChatApi::with_sessions(Arc<Store>)` and `chat::TABLES` for its
  own table; the tables of a version not released yet can be changed freely. DeepSeek's rules in `modules/prove-tools.md` and at
  api-docs.deepseek.com.
- **Done when.**
  - The first turn sends `Step::Session`, and a later one goes on with every message, tool call, answer and `reasoning_content` as the
    API wants them, also with a new `ChatApi` on the same database. An unknown session is `SessionLost`.
  - What is saved is always something the API accepts: a turn that was stopped, failed or cut off by a crash leaves no call without an
    answer. It is saved as it goes.
  - The instructions are the first message of every request, as they are in that turn, and are not saved.
  - A model that cannot see is told that there was an image and what kind; whether it can is a setting of the `ChatApi`, off
    for DeepSeek if its documentation says so. One that can gets it in the OpenAI format, from the person and from a tool.
  - `models` asks the API for its list. For DeepSeek's own API it knows the efforts and context windows from its documentation, and
    effort is sent as that wants it. `standing` checks the key without asking a model, and is `KeyRefused` if it is no longer good.
  - No balance, and being asked too often after the repeats, is `AtLimit`, with the time if the server says it.
  - A conversation that no longer fits the model fails with a sentence that says so and what to do.
  - The key is never in an error, a log or the database.
- **Not here.** Shortening a long conversation, prices.

### 9. Saved chats and switching agents

- **Goal.** A chat is saved as it happens, survives every crash, can be watched from any point, and goes on with another agent.
- **Files.** `crates/core/src/conversation.rs`, new files in `conversation/`; `crates/link/src/chat.rs`; tests `conversation.rs` in the core and `chat.rs` in `link`.
- **Given.** `Store` with `write` and `read`, and `conversation::TABLES`. `agent::start`, `Turn`, `Step`, `Ended`, `Helped`, `question::Questions`
  and `Question`, `Request::shown` and `decided`. "Switching agents in a conversation" and "Window and runner" in `PLAN.md`. The chat
  is given its agent, tools and instructions with each message and makes none of them itself.
- **Done when.**
  - Chats are made, listed by project with their title and time, renamed, put away and deleted. A project is a folder of the
    runner, a text.
  - What happens in a chat is a numbered list of entries, in `link/src/chat.rs`: what the person said with pictures, which agent, account, model
    and effort began, each `Step`, what a helper did, each question with its answer, how the turn ended. Pictures are saved once and not as
    text in the entry.
  - The chat runs its turn by itself and holds its receiver: no window is needed, and none can slow it down. Stop ends it.
  - Whoever watches gives the number from which on it wants to know, gets everything after it and then what comes, with nothing
    missing or twice, however slow it is and however many watch. Pieces of a text come at once, but are joined for the
    database, which gets them at least every second.
  - A question that waits is part of the chat: it can be answered by any window that comes later, once. When it is withdrawn, that
    is an entry too.
  - After a crash of the runner everything up to the last second is there, and a turn without an end is ended as `Interrupted`.
  - Each agent's session is remembered per account. An agent that comes back gets only what it missed, as text, a new one all of it: who said
    what, and in a line each which tools were used on what. If that is too long, the oldest is left out and it says so. On
    `SessionLost` the chat begins a new session by itself with all that was said.
  - A message while the chat works is refused as such. A failed turn can be tried again without saying the message twice.
  - Ten chats at once with scripted agents that send thousands of pieces: all of them whole and in order, tested. An entry of a kind
    that this version does not know is left out.
- **Not here.** Settings, accounts, searching chats, titles made by a model.

### 10. Settings, accounts and keys

- **Goal.** What the person has set is saved, their secrets are in Windows Credential Manager, and an account becomes an agent.
- **Files.** `crates/core/src/settings.rs`, `accounts.rs`, `keys.rs`, `keys/windows.rs`; `crates/link/src/settings.rs`; test `settings.rs`.
- **Given.** `Store` and `settings::TABLES`. "Accounts", "Modes and trusted folders", "Your MCP servers" and "Settings" in `PLAN.md`, and the page
  `Settings` in `designs/harness.pen`, which shows every setting there is. `link::server::Server` for a server, with the names of its locked
  values. `ClaudeCode::new(config_dir)`, `Codex::new(codex_home)`, `ChatApi::new(name, base_url, key)` with `with_sessions`.
- **Done when.**
  - General settings, accounts, MCP servers and each project with its trusted folders and what its new chats begin with
    are read and changed one by one. Whoever wants to know of a change is told. A new database has sensible ones.
  - `WindowsKeys` implements `Keys` with `CredWriteW` and its kind, under `simpleharness/<name>`, for this person on this computer. A value longer
    than 2,560 bytes is split, and what is left of an older, longer one is removed. It is a generic credential, and never in an
    error or a log. Its tests use names under `simpleharness-test/` with a random part, and remove them also when they fail.
  - Several accounts for each agent, in an order. One of Claude Code or Codex is either the sign-in that is already on this computer or has a
    folder of its own, which we make. One of an API has a name, an address, whether it sees pictures, and a key. An account gives an
    `Arc<dyn Agent>`.
  - Removing an account, a server or a header removes its secrets too. Removing an account with a folder of its own removes that folder, and
    never the person's own `~/.claude` or `~/.codex`. Replacing a secret leaves no old one.
  - What the window gets says that a key is there and never what it is. A setting that this version does not know stays as it is.
  - If the key store fails in the middle, nothing is half changed: no account without its key, no key without its account.
- **Not here.** Reading a key from the environment or from a file, moving settings to another computer, connecting to servers.

### 11. The person's MCP servers

- **Goal.** The servers a person has set up are connected once, and every agent gets their tools and documents through the same door.
- **Files.** `crates/core/src/mcp/mod.rs`, `servers.rs`, `resources.rs` (`ListMcpResources`, `ReadMcpResource`); `crates/link/src/server.rs`; test `servers.rs`;
  `docs/tools/servers.md`.
- **Given.** "Your MCP servers" in `PLAN.md`. rmcp's client for streamable HTTP and for a program. `Shelf`, `Need::ServerTool`, `Need::ServerResource`,
  `Keys` and the test support's `MemoryKeys`. `SignIn::token` in `mcp/sign_in.rs`, which another task builds and which so far always says that
  a sign-in is needed. `process::find`, and in `process.rs` how a program is started in a job, without a window.
- **Done when.**
  - `Servers` takes the list as it is set, connects what is on, side by side, and follows each change of the list without touching the
    others. It is a `Shelf`: tools come and go with their server, also when the server says its list has changed. Each server has a state for the
    window: off, connecting, ready with its tools, needs a sign-in, failed with why and the end of what the program wrote.
  - A tool is called `<server>__<tool>`, only with letters that all model APIs allow, short enough for them together with `mcp__harness__`, and
    never twice. Its description and arguments are the server's. Beyond a number you choose, tools are `on_demand`.
  - Every call names what the person has to allow. It has the server's time limit, and Stop tells the server. Text and images come back;
    of anything else the model is told what it was. A long answer is cut and says so.
  - Headers, variables and `${NAME}` are filled in when they are needed. A locked value appears in no error, no log and no state,
    also when the server repeats it.
  - A server that dies or cannot be reached never ends a turn: the call fails with a sentence. It is connected again by itself a few
    times with growing pauses, and at once when the person wants it. A program ends with everything it started when it is switched off.
  - The two tools for documents list and read them, for one server or all, page by page. A binary document that is an image comes as one.
  - `401` leads to `SignIn`, and if that wants the person, to that state.
- **Not here.** The sign-in itself, prompts of servers, letting a server ask the model or the person (say no to both in the
  protocol's way).

### 12. Signing in to an MCP server

- **Goal.** A server that wants a sign-in gets one in the person's browser, and stays signed in.
- **Files.** `crates/core/src/mcp/sign_in.rs`, new files in `mcp/sign_in/`; test `sign_in.rs`.
- **Given.** The signatures of `SignIn` in the ground, which another task uses; rmcp's `transport/auth.rs`; `Keys` and `MemoryKeys`; the authorization part of
  the MCP specification, latest version. In tests, the server and its authorization server are small ones on `127.0.0.1`, and the
  test plays the browser.
- **Done when.**
  - `begin` finds the authorization server as the specification says, registers a client where that is possible, or takes the one the person
    registered, gives the address to `show`, waits for the answer on `127.0.0.1` at a free port, and ends with a page that says that the
    window can be closed. PKCE always; `state` and issuer are checked; a wrong or second answer changes nothing.
  - Tokens are in `Keys`, under names that belong to this server and client. `token` renews one before it runs out, once for all that ask
    at the same time, and keeps a new refresh token before it uses it. If it cannot be renewed, `Needed`.
  - It ends when the person says no, when it is dropped, and after a time you choose, and leaves no open port behind.
  - `sign_out` removes every token, and tells the server if it offers that.
  - A token goes only to the server it is for: not to a redirect to another host, and not over plain HTTP except to this computer. None is in
    an error or a log.
- **Not here.** Opening the browser: `show` does that.

### 13. Reading pages and searching the web

- **Goal.** `web_fetch` and `web_search` with a headless Chromium. The user wants no search service and no key.
- **Files.** `crates/core/src/browser.rs` (`Browser`), `tools/web_fetch.rs` (`WebFetch`), `web_search.rs` (`WebSearch`), new files in `browser/` and `tools/web/`; test `web.rs`;
  `docs/tools/web.md`.
- **Given.** `Need::Page`, `Need::Search`, `htmd`. `Launch` in `process.rs` as it is: another task adds to that file but keeps it. "Web" in
  `PLAN.md`. Edge is at `C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe` here; it runs with `--headless=new`, its own
  `--user-data-dir`, and `--remote-debugging-pipe`, so that no other program on the computer can drive it. The DevTools protocol is documented at
  chromedevtools.github.io. A small client of our own is enough: a call with an id, its answer, events. Tried with an empty profile and an
  honest name: Google answers a search, most others refuse. A page of results is saved in
  `C:\Users\lurkm\AppData\Local\Temp\claude\s\919021017059\scratchpad\edge\google.html`; cut it down to a recording and take out
  whatever could say where it was made.
- **Done when.**
  - `Browser` finds an installed Edge or Chrome, starts it when it is first needed, once for the whole runner, without a window, and
    ends it with all its processes and its profile when nothing used it for some minutes, and with the runner. If it dies, the next call starts it
    again. Without a browser the answer says which to install. The `browser` tool of step 4 will build on it.
  - Each call has a context of its own: no cookies, sign-ins or storage from a call before, no downloads, no permissions, no sound, no dialog
    that waits. Several can be open at once, up to a limit.
  - `web_fetch` gives a page as Markdown as it is once its scripts have run and it has become quiet, without scripts, menus and other clutter where that
    can be told. Text, JSON and images come as they are. A long page comes in parts, with how to read on, and reading on does not
    load it again within some minutes.
  - The page may load what it needs from elsewhere, but it cannot reach this computer or the local network unless it comes from there itself, and it
    cannot take the call to another host: a redirect, by the server or by a script, is not followed, and the answer names the address, so that a
    new call asks for it. `http` and `https` only. An address with a name and password in it is refused.
  - Size, time and depth have limits, also against a page that never becomes quiet, one that unpacks to a huge size and one with elements nested
    100,000 deep. Stop ends it. Wrong certificates, unknown hosts and error pages are sentences that help.
  - The text of a page is marked as coming from outside: what it says is no instruction of the person.
  - `web_search` reads the result page of a search engine and gives title, address and summary of each result, with their number and the sites to
    keep to as options. Google unless it is given another one. It does not hang on the names of classes, which change often. "Nothing
    found", "the page looks different than expected" and "the engine refused" are told apart.
  - **The browser says what it is.** No changed user agent, no hidden signs of automation, no solving or getting around a robot check or a refusal, no
    second engine tried behind one's back. When an engine refuses, the answer says so, and that pages with a known address can still be read. A
    question about cookies is answered with no. One search at a time, with a short pause between two.
  - Nothing about the project or the person goes out.
  - Tests with the real browser and pages on `127.0.0.1` are named `live_web_...` and `#[ignore]`; run them. No search engine and no other site is
    asked: that is tried after the merge.
- **Not here.** Clicking, typing and screenshots, a setting for the engine, downloading a browser.

### 14. Questions, plans and finding tools

- **Goal.** `ask_user`, `update_plan`, and `find_tools` for tools that are not told with every request.
- **Files.** `crates/core/src/tools/ask_user.rs` (`AskUser`), `update_plan.rs` (`UpdatePlan`), `find_tools.rs` (`FindTools`); tests `ask_user.rs`, `find_tools.rs`; `docs/tools/questions.md`,
  `docs/tools/finding-tools.md`.
- **Given.** `Questions::choose`, `Choice`, `Picked`. `Tool::on_demand` and `Shelf`. The door passes every call through `find_tools::meant` before it looks for the tool.
  The window shows a plan from the call's arguments.
- **Done when.**
  - `ask_user` asks one to four questions, each with a few answers or none, one or several to choose. The person can always write their own. The
    model reads for each question what was chosen and written. If the person drops it, the answer says so and to go on with the best guess or
    stop. It waits without a limit, and Stop withdraws it.
  - `update_plan` takes the whole list with a state for each step, at most one in progress. The answer is short. Too long, empty or
    contradictory lists are refused with what is wrong.
  - `find_tools` searches the names and descriptions of the tools on demand, by words or by exact name, and answers with description and
    arguments of the best ones. Because the programs of the agents do not know these tools, it also has a second tool,
    `call_tool` (`CallTool`), that takes a name and arguments. `meant` turns such a call into the one that is meant, with the same id: the
    person is asked about, and the log shows, the real tool. `call_tool` cannot call itself or name a tool that does not exist without a
    helpful refusal. If no tool is on demand, neither is offered.
- **Not here.** Which tools are on demand, asking the person to approve a plan.

### 15. Instructions and skills

- **Goal.** Every agent is told the same about where it works and how, and can load the skills the person and the project have.
- **Files.** `crates/core/src/instructions.rs`, `skills.rs`, `tools/skill.rs` (`Skill`); test `instructions.rs`; `docs/tools/skills.md`.
- **Given.** What `PLAN.md` says under "Agents" about the shared instructions. Neither CLI reads files of the project by itself in our setup. The formats of
  `AGENTS.md` (agents.md) and of skills (agentskills.io, Claude Code, Codex) are documented on the web.
- **Done when.**
  - One function makes the instructions from what it is given: folder, trusted folders, system, shells, date, mode, the names of the tools, whether
    this is a helper. They are short, say that only these tools exist whatever the agent's own instructions name, how to work with them
    well, and nothing that depends on which agent reads them. The clock is not in them, so that a model's cache stays useful.
  - The project's `AGENTS.md` follows, from the repository's root down to the project's folder; where there is none, `CLAUDE.md`, with its
    `@file` lines filled in, but only with files inside the workspace. There is a limit, and what was cut is said. A file that is not there,
    not text or a link out of the workspace is no error.
  - Skills are found where Claude Code and Codex keep them, in the project and in the person's own folder; the project's goes first. A name comes once.
    `skill` offers name and description of each, within a limit, and loading one gives its text and its folder, so that the
    files in it can be read. A skill for which the front matter is broken is left out and said to the log.
  - Changes on disk count from the next turn. Reading all this takes no noticeable time in a large project.
  - The person's own folders are given from outside, so that tests use their own.
- **Not here.** Writing or installing skills, memory.

### 16. Delegating to a helper

- **Goal.** `delegate`: one agent gives a task to another and gets its answer.
- **Files.** `crates/core/src/helpers.rs`, `tools/delegate.rs` (`Delegate`); test `delegate.rs`; `docs/tools/helpers.md`.
- **Given.** "Delegation" and "Helpers" in `PLAN.md`. `agent::start`, `Door::for_helper`, `link::turn::Helped`. Which agents there are, and an agent with its
  tools and instructions for a helper, come through a trait that you define and that is filled in after the merge. In tests, scripted
  agents.
- **Done when.**
  - `delegate` takes an agent out of those that are there, a task, and as an option the number of an earlier helper of this chat, which then goes on
    in its own conversation. The answer is what the helper said last, with its number. A helper knows nothing of the chat, and the description
    says so to the model.
  - A helper has its own door at the same desk: same mode, same questions with "for Claude Code" in them, same log. It has not read any
    file yet. It cannot delegate, since it is not offered the tool, and a call to it is refused.
  - One works at a time; a second one waits. What it does is reported as `Helped` while it happens, with its number, and its end always.
  - Stop, or the end of the turn that wanted it, ends it with all it started. A helper that fails, is signed out or at its limit gives a failed
    answer that says what happened and what else could be done.
  - A long answer is cut and says so. A helper that ends without words has done something: the answer says what files it changed.
- **Not here.** Several helpers at once, writing to one that works.

### 17. The connection between window and runner

- **Goal.** Two programs that talk, find each other again, and never keep each other from working. On this PC now, and over `ssh` later with nothing
  but another `Runner`.
- **Files.** `crates/link/src/runner.rs`, `wire.rs`, `local.rs`, new files in `crates/link/src/`; test `runner.rs` in `crates/link/tests/all/`.
- **Given.** "Window and runner" in `PLAN.md`. `Runner`, `Way`, `Talk`, `RunnerError` in the ground; tokio's named pipes; windows-sys. The real messages and the
  runner's program come after the merge: build it for any `Talk`, and test it with a small one. A test program can start itself as a
  second process, as `crates/core/tests/all/process.rs` does.
- **Done when.**
  - For the window: `Link::open(runner)` gives something that asks and gets its reply, many at the same time and in any order, and receives news. When
    the way is lost, everything that waits ends with `Lost`, and it can be opened again. Nothing in it knows what a pipe is.
  - For the runner: a trait for what answers the asks and sends news, and says whether something still works; one function that serves
    whoever connects to the pipe, and one that serves a single window over any `Way`, such as stdin and stdout. Several windows at once.
  - `Way` carries length and JSON. A message up to 64 MB arrives whole; a longer one is refused before it is sent, and one announced as longer
    ends the connection. Bytes cut anywhere, rubbish, an unknown message and a side that dies in the middle end only that connection.
  - A window that does not read is no reason for the runner to wait or to fill its memory: after a limit it is dropped, and can come back.
  - Both say their version first. `Local` starts the runner's program if none runs, in no job that would end it with the window, with no inherited
    handle and no console window, for a data folder that is part of the pipe's name. Two windows that start at once get the same runner. An older
    runner that does nothing is asked to end and replaced; one that works is `OtherVersion`.
  - The pipe is open only to the same person: its rights name them alone, no other computer reaches it, and the window checks that the
    other end belongs to them before it says anything.
  - The runner ends by itself when no window is there and nothing works, after a few seconds, so that a window that crashed finds it.
  - Tests with real processes: a window that is killed in the middle, and the next one gets the news it asks for; a runner that is killed;
    ten asks at once; two starts at once. No program is left over after a test, also when it fails.
- **Not here.** SSH, starting the window again, what the messages are about.

### Second wave

Five tasks, side by side again, each as soon as what it needs is merged and the tests pass, under the rules of "For every task". `[n]` is the
task that left a point.

The ground is on the module's branch:

- `link/src/messages.rs`: `Messages`, with everything a window can ask and a runner can say.
- `work.rs`: `Work`, the `Service` for these messages, and `Means`, in which tests and `prove` put something else in place of what is the person's: keys, own
  folder, agents, browser, search engine.
- `work/room.rs`: `Room`, one chat at work, `Parts`, what all chats have in common, and `Agents`, which makes the agent of an account.

If a signature does not do, the one who fills it in changes it and says so in the report.

### 18. Loose ends

Files: `agent/` with its tests, `settings.rs`, `accounts.rs` and their tests, `tools/approval.rs`, `link/src/approval.rs`,
`tools/commands.rs`, `tools/edit_file.rs`, `tools/text.rs`, `docs/tools.md`, `docs/tools/approval.md`, `PLAN.md`, and a new test file `tests/all/together.rs`. It does not wait
for tasks 11 and 13.

- **Sign-in.** One type and one opener for the browser in `agent/mod.rs`, after task 7 `[7]`: `show` may block, and says at once that no browser
  opens. In Claude Code it then moves out of the `select!` loop of `login()` into `spawn_blocking`, and its error ends the sign-in with a sentence.
  `SettingsStore::agent` takes it, so that the window gets the address `[6]`.
- **Accounts.** An account's `images` reach `ChatApi::with_sight`; for DeepSeek's own two models its documentation decides `[8, 10]`.
- **Approvals.** `Need::Input` gets `close: bool`, set in `commands.rs`: a program that reads to the end acts only when its input is closed, and
  the person sees nothing of that now `[4]`. An approval holds whole files, and a message may have 64 MB: what is too large to be shown is left out
  in `Request::shown`, and `FileChange` says so `[9]`.
- **Texts.** `settings.rs:296` puts two full stops behind a sentence of `SignInError` `[10]`. `edit_file` calls UTF-16 "binary file, or text in another
  encoding", while `read_file` shows it `[5]`. `docs/tools.md`: "Paths" still says that everything outside is refused `[1]`, and `call_tool` is missing `[14]`.
  `PLAN.md`: `simpleharness-pdf.exe` is shipped beside the runner `[5]`.
- **Together**, through the real door: writing, patching, listing, searching and a `workdir` outside the project and in a trusted folder
  `[2, 3, 4]`, where `Start::below` makes a `Place` for each file from the resolved folder; skills and `AGENTS.md` with trusted folders `[15]`; a helper in
  "Workspace read" asks, "for Claude Code" `[16]`; the table in `docs/tools/approval.md`, row by row, in all three modes, except
  for the web and the MCP servers.

### 22. The ends of the web and the MCP servers

Files: `mcp/`, `tools/picture.rs`, `tools/read_file/`, `tools/web_fetch/`, `docs/tools/servers.md`, `docs/tools/web.md`, tests of these. Waits for tasks 11 and 13.

- **Sign-in.** After a 401 that came before its time: `SignIn::refused(&token)`, and try once more `[12]`. After a key was replaced under the same name:
  `Servers::reconnect(name)`, since `set` sees no change `[11]`. The tests of tasks 10 and 11 once more with the real `SignIn`, also with a server that never
  answers when signing out `[10]`. `SignIn::begin` takes a `FnOnce(&Url)`, which cannot say that no browser opened and runs where it must not block: give it
  something like `agent::Browser` `[18]`, and name the change to task 20, whose `work/sign_ins.rs` calls it through `Servers::sign_in`. That one opens only `https://`, while a server on this computer may want a page here over plain HTTP; the window
  decides whether it can show it. An own client has to allow `http://127.0.0.1/callback` with any port: `docs/tools/servers.md` has to say so `[12]`.
- **Pictures.** `tools/picture.rs` in place of `read_file/picture.rs` and `web_fetch/picture.rs` `[5, 13]`. The decoder accepts a cut-off JPEG, so one without
  its end mark is packed anew. Those of a server go through it too: broken and
  enormous ones are passed on now `[11]`.
- `servers_have_tools_that_not_every_api_takes_found_and_not_told` also through the real `call_tool` `[11]`.
- The rows of the web and the MCP servers in the table of `docs/tools/approval.md`, in all three modes, through the real door, in `tests/all/outside.rs`.

### 19. A chat with all its tools

Files: `work/room.rs`, `work/room/`, `tools/find_tools.rs`, `tests/all/room.rs`. `Room` puts everything a chat needs together:

- One `Desk`, one `Tasks` `[4]`, one `Arc<Helpers>` and one log for each chat.
- `Room::set_mode`: saving and telling the `Approval` happen under one lock for each chat, and to their end even if the asker goes. Otherwise two asks at
  the same time can leave an agent in Autopilot while the chat says "Workspace read" `[9]`.
- All tools in one list, with the servers as a shelf and `Finding` over the others `[14]`. `ListMcpResources` and `ReadMcpResource` get the
  `Arc<Servers>` `[11]`, `WebFetch` and `WebSearch` the same `Arc<Browser>`, and the search its `Engine` `[13]`. Without `delegation` in the settings there is no `delegate`.
- `Room::say` and `try_again`: an `Answerer` for each turn, made on a thread that may block: the agent of the account as it is set now, `instructions::write`,
  `Skill::offer(skills::find(project, trusted, own))` with `skills::kept_in(home)` `[15]`.
- `Staff` `[16]`: `agents()` answers at once and gives the names under which the agents call tools; `equip` gives a helper the first account of its
  agent, the same shelves with a `Finding` of its own, and instructions for a helper. `Helpers::new` gets `Chat::helped()` as `news` and
  `Chat::past_helpers()` as `past`. Build it with `Arc::new_cyclic`: `Delegate` holds only a `Weak`. A new method on `Tool` has to be forwarded in
  `helpers/watched.rs`, and a tool that returns `Act::Change` has to say `changes_files()`.
- Folders that were trusted in a chat, `desk.workspace().newly_trusted()`, are kept by the settings `[1]`. Those trusted in the settings count in an open
  chat from its next turn on.
- The step of a call through `call_tool` shows the tool that is meant, `find_tools::meant` `[14]`.

Tests with scripted agents: a chat uses every tool; a task is given to a helper of another agent; a helper goes on after the room was made anew.

### 20. The runner's program

Files: `work.rs`, `work/` without `room`, `bin/runner/`, `tests/all/runner.rs`, `link/src/messages.rs`. `Work` is the `Service` for `Messages`. Until
task 19 is ready, begin with what needs no `Room`.

- A room is made when something is to be done in a chat and stays while something runs in it, also in the background.
- The program gets the data folder as its last argument and keeps to the order at the top of `link/src/local.rs`: it claims the pipe before it opens
  the database, ends with 0 on `PipeError::Taken`, tells the window with `local::refuse` why it cannot start, and drops the service before the pipe `[17]`. At the end it waits for `Browser::close()` `[13]`.
- Each window follows the settings, the servers, the list of chats and the chats it has open. What a window is told of one thing comes from one task, so
  that an old state never comes after a newer one; only news are in order among themselves, a reply is not. `Window::tell` never waits, and a window
  with 128 MB unread is dropped, so a long chat goes out with `Window::tell_at_its_pace`, never awaited before the reply to an ask. An ask that waits only for its window ends on `Window::gone()`, or the runner never ends `[17]`.
- `works()`: an agent or a helper works, something is not saved, or a command runs in any chat.
- The settings reach what they are about: `Servers::set`, trusted folders. A sign-in that is not finished `[10]`: `AddAccount`, `SignIn`, then
  `RemoveAccount`. Deleting a chat stops its commands first and removes its tool log and its rows in `api_session` `[8]`; the sessions that
  Claude Code and Codex keep themselves stay `[9]`.
- A log of the runner itself in the data folder, limited in size, without keys, messages or what tools gave.

Tests with a real program and a scripted model: two windows see the same; a window that goes in the middle finds everything when it comes back; an
approval waits for a window; the runner is killed, and the chat says "interrupted" and goes on; ten chats at the same time; it ends by itself.

### What the proofs share

Built on the branch `proof-ground`, from which tasks 21 and 23 begin before 19, 20 and 22 are through their reviews. `prove` is a window without a picture:
it starts a runner in a data folder of its own and talks to it through `Messages`, never past it. That runner is `prove` itself, called with another argument, with
`Means` of its own: so the program we ship has no way in for tests. Read all of `bin/prove/` first, and try `python scripts/dev.py prove codex --fake`:

- `main.rs` takes the key of DeepSeek out of the environment before anything starts, and ends the runner and removes the folder whatever happened.
  Nothing prints the key, and it goes through the pipe into a store in memory.
- `runner.rs` is the runner and what takes the place of something on the web; `window.rs` the window, `Window::hire` its accounts; `trial.rs` the folders;
  `show.rs` what is printed.
- `verdict.rs` judges any chat: turns that came to their end, files that the changes in the log explain, calls that are in the log, tools that are ours.
  `fake.rs` writes a call for each of the three agents and reads what their models were offered.
- `delegate.rs`, `switch.rs` are empty and `tools.rs` has a small beginning. The tests of each are in `tests/all/prove/`, what they share in `prove.rs`.

What is shared belongs to nobody: mend a fault there, or add what you lack, in as few lines as you can, and name it in your report. The other task does the
same at the same time. With `--fake` everything runs against scripted models with accounts of their own; that is all you may run. The real agents are
tried by whoever runs the module, so think of what a real model does with your message, and say in the report what to look out for. A test that needs the
installed Claude Code, Codex or Edge is called `live_prove_...` and is ignored. A run with `--fake` should take less than a minute.

### 21. The proof: every tool

Files: `bin/prove/tools.rs`, `bin/prove/tools/`, `bin/prove/sample.rs`, `tests/all/prove/tools.rs`.

`prove <claude|codex|deepseek>`: in one chat the agent uses each of the nineteen tools of `verdict::OURS`, a tool of an MCP server under its own name,
`find_tools`, and through `call_tool` a tool that has to be found, which one is that whose arguments not every API takes (`docs/tools/servers.md`).

- **The task** is one message as a person could write it, with a step for each tool, in an order in which one leads to the next, and with the name of the tool. A
  real model has to manage it in about thirty calls, a small one too, and nothing in it may depend on luck. A real project of a few files, not a
  list of exercises: `sample.rs` may become what you need.
- **Each step gives something that only it can know**: a word on a page, in a skill, in a document of the server, printed by a command, sent back by the one in the
  background, the answer of the person, what the helper found out. The words are made anew for each run, and all of them have to stand in one file at the end.
  So a tool that was called and gave nothing useful does not go unseen.
- **The person** allows exactly what the task needs, compared by the whole command, address, server and tool, and denies everything else with a sentence
  that says what is allowed. For a real model works here on somebody's computer. The commands print, read a line and wait, and change nothing.
- **On 127.0.0.1**, inside this program: a page, and an MCP server with a document. The search asks a page here too (`StandIns::engine`), for
  Google mostly refuses a program, which says nothing about the agent. With `--google` a real one asks Google, with words that say
  nothing of the person, and only whether the call worked is judged; if Google wants to know whether a person is
  there, the verdict says so in a sentence of its own. Nothing gets around that question.
- **The helper** is the same agent; its model is the same script, which goes on in the order in which it is asked.
- **The verdict**: every one of these tools worked at least once and was called by the agent itself, the words are in the file, and what `verdict.rs` says of any chat.
  With `--fake` also that the model was offered exactly our tools, the server's one and those two, at the first request already. Which tool is missing, and which
  word, stands in the sentence.

Tests: the verdict with made-up chats and logs, each tool and each word missing once, and the person with commands that are nearly the right one; `live_prove_...`
for each of the three with `--fake`.

### 23. The proof: handing on and switching

Files: `bin/prove/delegate.rs`, `bin/prove/delegate/`, `bin/prove/switch.rs`, `tests/all/prove/delegate.rs`, `tests/all/prove/switch.rs`.

`prove delegate <agent> <helper>`: an agent hands on a part of its work, and the window crashes meanwhile.

- **The window that crashes** is a program of its own, `prove window`, which `delegate::window` is. Over its stdin it gets all it needs: the data folder, the
  stand-ins, the accounts, the project, the message, and the key, which may be in no argument and in no variable. It starts the runner, sets everything up, says the
  message and tells on its stdout what it hears. `prove delegate` itself keeps the scripted models and watches the chat's tool log. As soon as the helper has done
  something and is not done, it ends that window at once, the way a crash would. Now no window is there, and the log has to grow, both by the helper and
  then by the agent. Only then a new `Window` looks at the chat, from the beginning.
- **Nothing missing and nothing twice**: the turn is done; every call in the log is once in the chat, and every call in the chat once in the log, in the order of each
  agent; what the window that crashed had heard is the beginning of what the new one hears; a second look from the beginning gives the same as the first, but
  for pieces of a text that were joined; and with `--fake` no model was asked the same thing twice.
- **The task** is a real one for a small project, where the helper's part is several files long and needs nothing that asks the person, for nobody is there then.
  What the helper found out has to be in what the agent writes afterwards.
- It has to be right in both cases: the new window comes while they still work, and when the runner has ended because all was done. Test both.

`prove switch <first> <second>`: the first is told something that is nowhere in the project, a word made anew for each run, and changes a file. The second goes on in the
same chat with a message that only makes sense to somebody who knows both. Then the first again, which has to know what the second did.
With real models the files they write show it. A scripted one understands nothing, so there the verdict reads what it was asked: the word and the first one's
work in the request of the second, the second one's in the third turn, and no message twice.

Tests: what judges, with made-up chats that lack an entry, have one twice or in another order; `live_prove_...` with `--fake` for delegating and switching between each
two of the three.

### What the window still lacked

Found by holding the drawn screens against `crates/link`. The ground for tasks 24, 25 and 26 is made: the types in `link` (`changes.rs`,
`project.rs`, `Step::Context`, `Limit`, `Standing::version`, `Who::helper`, `Task::call`, `HelperNews::Begun`), the asks and news in `messages.rs`, arms in
`work.rs` that still say "not yet", `work/remembered.rs`, and empty files with their `mod` lines. The types are the contract with step 3. If one of them
does not hold what is needed, change it in as few lines as you can and say so in your report.

`work.rs`, `work/windows.rs`, `work/room/kit.rs` and `tests/all/runner/screen.rs` are changed by more than one of the three at the same time. Touch there only
the lines that are yours, and move nothing. Everything goes on behind a window that may be slow, gone, or one of several.

### 24. The changed files of a chat

Files: `link/src/diff.rs`, `link/src/changes.rs`; `tools/door.rs`, `tools/change.rs`, `server.rs`, `conversation.rs`, `conversation/`; the arm of `Ask::FileChange` in
`work.rs`, `tell_chat` in `work/windows.rs`, `Setup` in `work/room/kit.rs`; tests `changes.rs`, `runner/changes.rs`, `link/tests/all/diff.rs`; `docs/tools/writing.md`.

The window shows with each call which files it has changed and by how many lines, `csv.rs +1 -1`, and beside the chat all files that are no longer as they
were, each of which opens as a comparison with numbered lines.

- **Comparing.** `diff.rs` is one pure function on `imara-diff` (built already): which lines differ, as ranges before and after, and how many were added and removed.
  Between the ranges both are the same. The window draws with it what the runner has counted with it, so the two agree. It looks like what
  `git diff` shows: a change is not cut into bits by a line with only a bracket. Two texts of a megabyte with nothing in common take no more than a second.
- **From the door to the chat.** When a change is on disk and in the log, the door hands who, the id of the call and the files to the chat, through a channel that
  the chat makes, as `Questions` does. It happens on the thread that made the change, so also when nobody waits for the answer any more. The answer of the
  call waits until the chat has written it down: `What::Changed` comes before the result of its call. A chat that is gone or cannot be saved holds nobody up.
- **In the chat** stands the entry, and saved with it in one transaction what each file was before its first change there and is after its last:
  - a file that is as it was goes from the list, and one that was made and deleted again as well;
  - a file that moves keeps what it was, and `from` says where; if there is one in the list at its new place already, it is one deleted and one changed;
  - the same file is the same however its path was written, `who` is the last one, and the first one changed stays first.
- **Not kept** are the texts of files that are likely to hold keys, and those over about 1 MB: `Part::LeftOut`, and no lines in the list. Whether such a file is as
  it was tells its hash. The entry of a single call may still have the numbers.
- **The windows** get `News::Changes` for each open chat, at first how it is, even if that is nothing, and also for a chat in which nothing runs.
  `Ask::FileChange` answers with the same type as an approval. A deleted chat leaves none of it behind.
- **The ids of calls.** `server.rs` takes the number of the request. Claude Code sends the id that its step has in `_meta`, as `claudecode/toolUseId`. With it a
  question, a command, a helper and a change belong to their step. Without one, or with one that is no short text, it stays as it is now.
  A `live_...` test with the scripted model compares it with `Step::ToolCall::id`.
- **Codex** says in none of its fields which call belongs to which of its lines: `itemId` is the id of the model's answer. That is task 27.
- Ten chats change files at the same time. Texts are never compared on the thread that writes the database.

Not here: what commands and servers do to files, taking a change back.

### 25. What an agent knows of itself

Files: `agent/`, `event.rs`; `work/limits.rs`, `Kit::agent` in `work/room/kit.rs`, `Overview` in `work/windows.rs`, `Parts` in `work/room.rs` and where `work.rs` makes them;
tests `claude_code.rs`, `codex/`, `chat.rs`, `runner/limits.rs`.

- **How full its conversation is**, `Step::Context`, as soon as the agent knows a new number:
  - Claude Code from `message.usage` of what its main model says: all three kinds of input and the output, once for each message although several lines belong to
    one. What a model beside it says does not count.
  - Codex from the last `token_count` in its session's file, `info.last_token_usage`, at the end of a turn at the latest. `codex exec --json` itself says it nowhere.
    See whether it can be known earlier without reading the file again and again.
  - Our own loop from the usage of each answer.
  - A text that was said in one piece stays one for everybody who joins pieces: `helpers.rs`, `conversation/`.
- **The version** of the program in `Standing`: `claude --version` says `2.1.312 (Claude Code)`, `codex --version` says `codex-cli 0.164.0`. It is asked beside who is signed in and
  makes nobody wait longer. If a program does not say it, the rest is there all the same.
- **Accounts at their limit**, `News::Limits`, for the list of models and the settings: "back at 16:00".
  - The runner sees how every turn of a chat and of a helper ends, for each gets its agent from `Kit::agent`. `AtLimit` puts the account on the list. It goes from there when
    the time is over, when a turn with it ends well, and with the account. What `Ask::Standing` finds out counts too: DeepSeek says there that its balance is used up.
  - If only one model is used up, `Limit::model` says so and the others stay usable. Codex names it in its sentence, Claude Code in `rateLimitType` beside the time;
    look in the installed program for what there is. A turn with another model then says nothing about this one.
  - Each window hears it after `Ask::Follow`, before the chats, and with each change, also when a time is over and nothing else happens, no more than a minute late, even
    if the computer slept.
  - After a new start of the runner it is all still known, through `remembered.rs`.

Not here: taking another account by itself, which never happens.

### 26. What a window can look at

Files: `work/project.rs`, `work/project/`, the arms of `Ask::Surroundings` and `Ask::File` in `work.rs`; `instructions/project.rs`, `tools/read_file/` if you share something with
them; `link/src/project.rs`, `link/src/tools.rs`; tests `runner/project.rs`.

- **Surroundings.** The branch from `.git/HEAD`, up to the root of the repository, without starting `git`; for a commit that is no branch the first seven characters. In a
  worktree `.git` is a file that names the folder, and what it names is not to be trusted: a path to a network share must not even be looked at. The
  instructions are exactly the files that an agent gets, from the same code, so that the two cannot differ.
- **A file**, to be read by the person. Its path is what a step, a card or a question has, so often what a model wrote. It is found as `read_file` finds it, with the
  trusted folders of the project, and everything that `path.rs` refuses because looking alone does harm stays refused: network shares elsewhere, devices.
  Everything else is the person's own and is shown, also a file with keys.
  - Text up to about 2 MB, and how much is missing after it; also with a byte order mark and as UTF-16, which other programs of Windows write. Pictures as every
    window can show them, and what is too large or neither of both as `Other`.
  - A refusal is for the person: what is the matter, not what a model should do. It is not there, it is a folder, Windows does not let us.
  - It is read where it may block, a file that another program writes at that moment too, and for a window that is gone nobody goes on.
- **The built-in tools**, `link/src/tools.rs`: a constant list of all of them in the order in which the settings show them, and for each up to which mode it asks. The page has
  three groups: "Don't ask", "Ask in Workspace read", "Ask in Workspace read and write". Tests in the core hold it against what a room really offers and what
  the door really asks for an ordinary call inside the project. So a new tool cannot be forgotten.

Not here: writing, opening something in another program.

### 27. The calls of Codex find their step

Files: `agent/codex.rs`, `agent/codex/calls.rs` (new); `conversation/keeper.rs`; `bin/prove/delegate/whole.rs`; tests `codex/calls.rs` (new, `mod` line in `codex.rs`),
`conversation.rs`, `prove/delegate.rs`, the live test of Codex in `changes.rs`; what the comments on `STEP_ID` in `server.rs` and on `Changed::call` in `link/src/chat.rs` say.

A question, a command, a helper and a change say with `ToolCall::id` which call they belong to, and the window shows them with that step. With Codex they have the number of the
request, which no step has. Codex 0.164.0 tells the id of a step to nobody, but it writes the line `item.started` about a call before it makes it, with the tool and the arguments.

- **Between the server and the tools of the turn** stands a `Toolbox` of Codex's own. It gives a call the id of the first line with the same tool and the same arguments that
  no other call has taken. If there is none yet, the call waits for it, but no longer than a moment: then it goes on with the number of the request, as today.
  - The line counts as there once its step has been handed on. So the step stands in the chat before anything that its call brings about.
  - A line whose call is over without ever having come to us, for Codex refused it itself, is not there for a later one any more.
  - No arguments are `null` or missing in the line and `{}` in the call. Calls from a script come at the same time, also twice the same one.
  - A call that waits holds up no other one, and one that is given up while it waits is not run.
- **The end of a helper** stands before the answer of the call that handed on its task. Both reach the keeper on ways of their own, and today it can hear the answer first. It
  must not put the beginning of another helper before the call that wants it.
- **The proof** then no longer has to accept any call of `delegate`: every `Begun::call` names one that is in the chat.
- Tests: an ordinary one for each of these, and `live_...` tests with the scripted model in which a question, a command, a helper and a change name the step that they belong to, for a
  call made directly and for several at once from a script.

Not here: Claude Code, which tells us the id itself.

### 28. What runs later, and what holds keys

Found when somebody read the whole core for its safety. Files: `tools/path.rs`, `tools/approval.rs`, `tools/search.rs`, `tools/list_files.rs` and below it,
`instructions/project.rs`, `work/project.rs` and whoever else opens a `Workspace`; `agent/chat.rs`, `mcp/servers/web.rs`, `mcp/sign_in/provider.rs`; `mcp/servers/tool.rs`;
`link/src/approval.rs` and one new file beside it; `docs/tools/approval.md`, and `finding.md`, `reading.md`, `writing.md` and `servers.md` beside it where they name such things; their tests.

- **What other programs run by themselves asks in "Workspace write" too**, as `.git` does today, and "this tool" does not allow it. Seen: `write_file` made `.claude/settings.json`
  with a hook, nobody was asked, and the next `claude` in that folder ran it. By the real place, whatever the case of the letters, for making, changing, moving and deleting:
  - everything in a folder `.git`, `.config/git`, `.claude`, `.codex`, `.agents`, `.aws`, `.vscode`, `.idea`, `.cursor`, `.husky`, `.githooks`, `.cargo`, `.devcontainer`, `.yarn`
    or `.mvn`, and such a name itself, for `.git` can be a file;
  - the files `.gitconfig`, `.gitmodules`, `.mcp.json`, `.claude.json`, `.devcontainer.json`, `.envrc`, `.npmrc`, `.yarnrc`, `.yarnrc.yml`, `.pnp.cjs`, `.pnp.loader.mjs`,
    `.pnpmfile.cjs`, `bunfig.toml`, `.bunfig.toml`, `.bazelrc`, `.bazelversion`, `.bazeliskrc`, `.pre-commit-config.yaml`, `lefthook.yml` and `.yaml`, both with a dot in front too,
    `gradle-wrapper.properties`, `maven-wrapper.properties`, `.ripgreprc`, `pyrightconfig.json`, what `bash` and `zsh` read when they start (`.bashrc`, `.bash_profile`, `.bash_login`,
    `.bash_aliases`, `.bash_logout`, `.profile`, `.zshrc`, `.zprofile`, `.zshenv`, `.zlogin`, `.zlogout`), and PowerShell's (`...profile.ps1`);
  - a file `HEAD`, for git takes every folder with `HEAD`, `objects` and `refs` for a repository and runs what its `config` names; and everything in a folder that has these three.

  This is the list of Claude Code (code.claude.com/docs/en/permission-modes) and of Codex, and a few more. The person reads in the question why it asks.
- **More files hold keys.** To those of today come the endings `.key`, `.jks`, `.keystore`, `.kdbx`, `.tfvars`, `.tfstate` (`.tfstate.backup` too) and `.env` (`prod.env`), and the
  names `.git-credentials`, `credentials`, `credentials.json`, `.credentials.json`, `auth.json`, `_netrc`, `.pgpass`, `pgpass.conf`, `.htpasswd`, `.dockercfg`, `.vault-token`, `.envrc` and
  `.envrc.local`, `secrets.yaml`, `.yml`, `.json` and `.toml`. An example of one (`.example`, `.sample`, `.template`, also before the ending: `secrets.example.yaml`) is none.
- **The runner's own folder is never a part of a workspace**, not even if the project is around it or the person trusts it: there are the chats, the settings, the logs, and the
  sign-ins of accounts with a folder of their own. Everything in it asks like any other file outside, no folder in it is offered as one to trust, and a search or a listing that begins
  above it leaves it out and says so.
- **A model on this computer is asked without a proxy**, as an MCP server on this computer is already. Seen: with `HTTP_PROXY` set, the key and the chat went to the proxy. One function
  for all three, and for the beginning of a sign-in to such a server too (`mcp/sign_in.rs`): rmcp looks for its provider and registers there with a client of its own, unless it is given one
  (`AuthorizationManager::with_client`).
- **Nothing in a question is hidden.** Seen: a command and a path with U+202E, zero-width characters and the like reach the window as they are, so it may show something else than what
  runs. A function in `link` writes them out (`\u{202E}`): control characters except line breaks and tabs, those that turn the direction, that have no width, that look like a space or
  like nothing. What is asked and offered goes through it before it leaves the runner, so that no window can forget it. The texts of files stay as they are, and their type says
  that whoever shows them has to use it. At `Need::Command` stands that a window which does not show all of it has to say how much more there is. A tool of an MCP server whose
  name has such a character is left out, and the server's page says so, as it does of others.

- **What a tester found in the same files** came with a message while the task was in work: what was allowed for an MCP server counts only for that server as it was set up then; "this
  tool" allows no file that holds keys; more names of such files; `aux.c` and the like are files where Windows takes them for files.

Not here: whether a whole drive or the person's own folder should be a project at all. The window can ask about that.

### 29. What trips a person up

Found when somebody tried the whole core from outside. Files: `agent/chat.rs`, `agent/mod.rs`, `event.rs`; `work.rs` (`Ask::Say`), `work/room.rs` and below it; `tools/ask_user.rs`,
`question.rs` and where the chat takes an answer (`conversation/shared.rs`); `tools/text.rs` (`arguments`), `tools/find_tools.rs`, `skills.rs`, `tools/skill.rs`; `PLAN.md` ("Agents"),
`docs/tools.md`, and `commands.md`, `questions.md`, `servers.md`, `skills.md` in `docs/tools`; their tests. Task 28 changes `fn client` in `agent/chat.rs` at the same time.

- **A picture of the person's goes through what a picture of `read_file` goes through** (`tools/picture.rs`), before it is in the chat. A broken one, one of another kind or one that is
  too large is refused with a sentence that says which of them and why, and then nothing of the message is taken. A large one is turned and made smaller. Seen: a PNG that was none went
  to the API, which refused it; the next message failed too, and so did every `TryAgain`. One of 9000 x 9000 pixels went out as it was.
- **Our own loop ends a turn after 200 requests, not after 50**, and its sentence says what to do: that it was stopped so as not to spend money without an end, and goes on if the
  person writes so. Seen: 60 files to write did not fit into one turn. `PLAN.md` says it where it tells of this loop.
- **An account without money is not one that has to wait.** Today 402 and 429 both read "is at its limit". 402, and a 429 whose error is `insufficient_quota`, get a sentence of
  their own: this account has no money left; add some, or go on with another one. The kind stays `AtLimit` without a time, for the window offers the same. Such a 429 is not repeated either: the person hears of it at once
  and not after 35 seconds of waiting.
- **Every failure is a whole sentence**, that at the end of a turn too, as a `Refusal` is already (`sentence` in `work/room/refusal.rs`).
- **Whoever asks for a skill that was left out hears why.** `skills.md` says that the log tells which one and why, but that log may hold no names. So the refusal for a name that is not
  there says it, for the name of the skill and of its folder: "There is no skill `release`. The one in the folder `release` was left out: it has no `description`." The log says the reason
  where its words are ours, and no more; not again with every turn.
- **A refusal of arguments says which one is wrong**: `offset` with 0 gives "invalid value: integer `0`, expected a nonzero usize" and no name. `serde_path_to_error` knows it, and is a
  dependency already. What a model reads there has to be something it can act on: "`offset` has to be 1 or more".
- **What the person answers fits the question**: labels that were offered, each once, and one alone unless several can be taken; what they write themselves is in `words`. Anything else
  is refused as an answer to the wrong question is, and the question stays.
- **A question can be read**: 2,000 characters at most, a label 200, its description 1,000. A longer one is refused with that number.
- **`find_tools` with nothing but words like "tool"** takes them as they are instead of finding nothing.
- **The pages say what is so**: a call that is stopped before the person has answered is not in the tool log, for it did nothing (`docs/tools.md`); without `workdir` a command runs in
  the project's folder, and a `timeout` over 600,000 counts as that (`commands.md`); a server at an address where nothing answers is tried again (`servers.md`).

Not here: that a window hears of it while our loop waits to repeat a request; that comes with the window.

### 30. After a crash the chat knows every change

Found when somebody killed the runner while an agent wrote files. Files: `tools/change.rs` (`Changes`), `tools/door.rs` (`fn change`), `conversation/changes.rs`, `conversation/keeper.rs`,
`conversation/shared.rs`, `conversation/database.rs`, `conversation.rs` (`Chats::open`); `docs/tools.md` where it tells of changes; tests `changes.rs`. Task 31 adds a column to `chats` in
`database.rs` at the same time, task 28 works in `door.rs` too, and task 29 in `shared.rs`.

Seen: 40 times killed at a random moment, one file per request. In 6 chats the last file was on the disk and in the tool log, but neither among the entries of the chat nor in its list of
changes; with twenty files in one request in 28 of 40. The window does not show it, and nobody finds out. Sometimes a file `.simpleharness-...` of ours was left in the project.

- **First it is written down, then it is done.** Before a call puts anything in place, the chat has a note of it in the database: which call of whom, and for each file what it was and
  what it is to be, with the texts as far as `changes.rs` keeps them, and none of a file that holds keys. The `Changed` of the call takes the note away in the same step in which it is
  saved, and a call that was refused after all takes it away too. If the note cannot be saved, the call is refused and nothing is changed: nobody could find it again.
- **The next runner settles what is left**, before any chat can be opened. It looks at each file on its own, for the crash can have come between two of one call.
  - What was to be there is there: it was done. What was there before still is: it was not, and nothing is said. Neither of the two: somebody has changed it since then, and it counts as
    done, for a change too many can be looked at and a missing one cannot.
  - What was done becomes a `Changed` like any other, behind what the chat has and before the `Interrupted` of its turn or its helper, in the same transaction as those ends, with the list of files and
    their texts. The model that goes on knows of it as far as it does of others.
  - What we had written beside these files for that call is removed: the new text that never got to its place, and the copy of the old one. Never a copy that an earlier call left on
    purpose because it could not undo something; its name was told to the person.
  - A disk that does not answer, or texts that take long to compare, must not hold up the start for more than a few seconds in all. Then it counts as done, without the lines.
- **It costs one more write for each change.** Measure 200 of them one after the other before and after it, and say the numbers in your report.
- Tests: a crash at each of the points (after the note, between two files, after the last one, after the `Changed` is told and not saved), a moved and a deleted file, a file with keys, a helper's
  change, a note that cannot be saved, a deleted chat. And for yourself the script that found it, with your own build: `HARNESS_PROGRAM=<worktree>/target/debug/simpleharness-prove.exe
  python <folder of the scripts>/f2_crash_while_writing.py 40`, also with `40 20`. It has to say 0 for both.

Not here: what a command or the tool of an MCP server changes. And a power cut: SQLite may then lose the last moments, as before.

### 31. What a window has to know

Found when somebody was the window for a day. Files: `link/src/serve.rs`, `link/src/messages.rs`, `link/src/chat.rs`; `conversation/list.rs`, `conversation/database.rs` (`chats`, `start`, `save`,
`as_listed`, `title`), `conversation.rs` (`rename`, `ChatError`); `work.rs` (`Ask::Open` and `Ask::TryAgain`), `work/windows.rs`; `process.rs` or `tools/commands/shell.rs`, and
`docs/tools/commands.md`; their tests. Task 30 works in `database.rs` at the same time, on another table, and task 29 on `Ask::Say` in `work.rs`.

- **Asks begin in the order in which they were asked.** Each is a task of its own today, so `Stop` that is sent right behind `Say` or `TryAgain` can be first and finds nothing to stop (up to
  10 of 300 went on working). Each ask runs up to where it first has to wait before the next one is begun; `Service::answer` says so. And whoever begins something in a chat has his place at the
  door of its room (`Rooms::enter`) before he waits for anything.
- **Few large answers at a time.** 200 asks for a file of 2 MB took 850 MB, for only finished answers count. Of those whose answer can be large (`File`, `FileChange`, `Picture`) a window has no more
  than four in work or waiting to be sent; the others wait for their turn and hold up no other ask. `Output` is none of them: it can wait for a long time.
- **The list says how the last turn of a chat ended**: done, failed, stopped or interrupted, or that there was none yet. The sidebar has a mark for a chat that is finished and one for a chat that is
  not. After a crash it says so at once, also of a chat that nobody has opened. It is saved in the row of the chat, in the same step as the end. Nobody has such a database yet, so nothing old
  has to be read.
- **`Open` is answered with the number of the last entry** that the chat has at that moment, 0 for an empty one. So a window knows when it has all of it, and does not show it piece by piece.
- **A title is one line**: whatever is white space becomes one space, characters without a width or that turn the direction are left out, and it ends after 200 characters. Also one that the person gives.
  `Listed::title` is empty until somebody has said something in words: a chat that begins with only a picture gets its title from the next message.
- **What is said is true**: `TryAgain` in a chat without a message reads "the last message has its answer"; at `Say` stands "answered when the message is saved", and it is also answered when it
  cannot be saved: then it is in the chat all the same, and its turn fails; at `Follow` belongs which news come at the beginning, and that `Chats` is the last of them.
- **A folder with a path of more than about 258 characters**: Windows starts no program in it, and the answer of a command there is "The directory name is invalid". The answer names the real
  reason, and `commands.md` has a sentence on it.
- For yourself the scripts that found it, with your own build: `HARNESS_PROGRAM=<worktree>/target/debug/simpleharness-prove.exe python <folder of the scripts>/f3_memory_of_asks.py`, and
  `f6_stop_beside_say.py`, which has to say 0 three times.

Not here: anything in the window.

### The last ends

The three looks over the finished whole have found these beside the faults that are mended by now. Each is small, and each is met in ordinary work or by whoever wants to do harm. The scripts that showed them are
named; the note of the run says in which folder they are.

### 32. Finding files in real projects

Files: `tools/list_files.rs`, `tools/list_files/`, `tools/search.rs`, `instructions/project.rs`, `work/project.rs`, `docs/tools/finding.md`; tests in `list_files.rs`, `search.rs`, `runner/project.rs`.

- **A folder called `[slug]` is found by its name.** Every project with Next.js or SvelteKit has such ones. With `app/[slug]/page.tsx` on the disk that very pattern answers "No file matches", `app/[slug]/*` gives
  the files of `app/s`, and `app/[...all]/page.tsx` and `app/{a}/*` find nothing (`globs.py`). For the model that means: it is not there. A part of a pattern with `[` or `{` in it also stands for itself,
  letter for letter, in the `pattern` of `list_files` and in the `glob` of `search`, alone and beside `**` and `*`, also behind a `!`. Two such parts in one pattern do not depend on each other. The description
  of the tools and `finding.md` say it in half a sentence.
- **Rules are read up to a size.** A `.gitignore` of 4.9 MB takes 11 s and 2.2 GB, and with too little memory it ends the runner (`huge_ignore.py`, `low_memory.py`). Of each `.gitignore` and each
  `info/exclude` no more counts than a real project ever has, by whole lines. What is behind that does not count, and the note of the answer says so and names the file. Choose the limit by what it costs: at most
  200 MB and half a second in a debug build.
- **One way to a repository's own folder.** `Ignored::exclude` and `branch` in `work/project.rs` each follow a file `.git` for themselves, and whether a folder is the root of a repository is asked in a third place.
  They already differ: with a repository on a share that the person trusts, the window can show the branch while the tools show what `info/exclude` leaves out. One function for it in
  `instructions/project.rs`, used by both, with the same trusted folders.
- **`list_files_stops_on_the_way`** in `walk.rs` counts on how fast other threads stop and very probably failed once. It has to hold on a computer on which every processor is busy: let it wait for
  something that cannot be missed, or show the same in another way.
- **A test for what is right today**: `folders` in `instructions/project.rs` does not look where `.git` leads. A junction to a share as `repo/.git` shows it, in `runner/project.rs`. `support/share.rs` has a stand-in
  for the share; task 34 may add to that file, so leave it as it is.
- A refusal of the window's `Ask::File` that repeats the path does it through `shortened` of `tools/path.rs`, as the one for a path that is too deep does.

Not here: anything in `tools/path.rs`, which task 33 has.

### 33. What asks, and how long a refusal is

Files: `tools/path.rs`, `tools/path/special.rs`, `tools/approval.rs`, `tools/door.rs`, `tools/commands.rs`, `tools/skill.rs`, `tools/find_tools.rs`, `tools/text.rs`, `mcp/servers.rs`, `mcp/resources.rs`, `instructions.rs`,
`docs/tools.md`, `docs/tools/approval.md`; tests in `approval.rs`, `paths.rs`, `door.rs`, `instructions.rs`, and beside the code.

- **The files of one call are looked at together.** A folder in which only a file `HEAD` lies is no repository. One `apply_patch` that adds `config`, `objects/x` and `refs/x` makes it one, and nobody is asked in
  "Workspace write", for each file is compared with what is on the disk and not with the others of the call. The next `git status` there runs what `config` names. What one call brings counts as being there, and then
  every file of it in that folder asks; `HEAD` with `commondir` is a repository for git as well. And written one by one, it is the last file that asks, which is not the dangerous one: as soon as a folder has a
  file `HEAD`, a `config`, `commondir` or something in `hooks`, `objects` or `refs` beside it asks. An ordinary project with a file called `HEAD` or `config` somewhere must not begin to ask for everything.
- **What Explorer obeys asks as well.** Windows looks at the icon that such a file names as soon as somebody opens the folder, also on a stranger's server, which then gets their sign-in: `desktop.ini`,
  `autorun.inf` and what ends with `.url`, `.website`, `.lnk`, `.scf`, `.library-ms`, `.searchconnector-ms`, `.search-ms`, `.theme`. For writing they are `Special::Runs`, like `.npmrc`. Look up whether one is missing.
- **A refusal does not repeat an argument of any length.** `docs/tools.md` promises it, and yet one name of 2 MB as `path`, `workdir`, `skill`, the tool of `call_tool` or the document of `read_mcp_resource` comes back
  whole (`longs.py`), and the conversation carries it from then on. Every path and name that a refusal repeats is `shortened`, in one place if there is one. What a command printed or a server answered is not
  meant. Also a tool that does not exist: its name can be as long. A test goes through all twenty-one tools with one long name for each argument that is a text, and no refusal is longer than 2 KB.
- **The agents are told what asks.** `permission` in `instructions.rs` says that reading and changing files in the workspace runs by itself. That is not so for files that are likely to hold keys, nor in "Workspace write"
  for what other programs run by themselves, such as anything in `.git` or `.vscode`. Half a sentence in both modes.

Not here: other tools' texts, `work/project.rs`.

### 34. An agent that waits, is stopped, or gets half a letter

Files: all of `agent/`, `link/src/turn.rs`, `conversation/history.rs`, `helpers.rs`, `helpers/`, `settings.rs`, `accounts.rs`, where the runner begins (`work.rs`, `work/program.rs`), `bin/prove/`; tests in
`claude_code.rs`, `chat.rs`, `codex.rs`, `codex/`, `settings.rs`, `room.rs`, `support/share.rs`, and beside the code. Wherever `Step` is matched, a new one may be added.

- **Whoever waits says so.** When Anthropic answers with 500, or the network is gone, Claude Code asks again for three minutes, and the chat says nothing (`err500.py`, `retry_line.py`). It writes a line each time:
  `{"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"retry_delay_ms":1026,"error_status":null}`. Our own loop is as quiet for up to 35 s. Codex 0.164.0 may say it in a line of its own as well: look at
  what it writes. A new `Step` in `link/src/turn.rs` says it: which try comes next, of how many if that is known, and when, in milliseconds since 1970. It counts until the next step, and whoever is told what
  happened in a chat, another agent for example, does not hear of it. `prove` shows it as one line.
- **Half an emoji does not end a turn.** A lone `\ud83d` in the JSON of an answer cannot be read by serde, and then a turn fails that went well (`halves.py`): Claude Code's text and its last line are thrown away, a
  chat API "sent something that is not a chat completion", and a call of Claude Code is missing in the chat. Such a half becomes U+FFFD. Two halves in neighbouring pieces of a stream become the emoji again.
  A line that is wrong for another reason stays wrong.
- **Nothing stays in the person's TEMP.** The folder of a turn, `harness-codex-...` and Claude Code's `.tmp...`, stays there for good when the runner is killed (`codex_left.py`), with instructions and pictures in it. It
  belongs below the runner's data folder, and the runner empties that place when it begins and knows that no other runner has this data folder. The model is still told no path with the name of a person: see
  the comment at `Files::pictures`. A test shows that the ordinary settings, not only those of `prove`, give both agents the right data folder.
- **Stopped before the first word.** Then the next turn of Claude Code has the stopped message twice: once in its own conversation, and once in `<chat>` with "Since you were last asked, others have worked in this
  chat" (`twice.py`). Nobody else has. People do that all the time: a word is wrong, Stop, once more. If the agent's own last turn was stopped and nobody has worked since, say just that, and that this was the message
  in case it did not arrive. If you can know that it has arrived, leave it out: Claude Code has written it down before its first line, see the comment at `CLAUDE_CODE_EAGER_FLUSH`; the live test that belongs to it
  stops at different moments. Nothing may ever be lost.
- **One stand-in for a share.** `Lure` in `codex/going_on.rs` is the weaker copy of `support/share.rs`. Codex's live test gets the same five cases as `live_claude_code_does_not_look_where_the_project_leads`.
- Run `live_claude` and `live_codex` before you say that you are done: `python scripts/dev.py test live_claude --ignored`.

Not here: the window. `docs/` stays as it is unless a sentence becomes wrong.

### 35. What nobody sees, and what the browser leaves

Files: `link/src/visible.rs`, `link/src/approval.rs`, `link/src/changes.rs`, `link/src/project.rs`, `conversation/database.rs`, `browser.rs`, `browser/`; tests in `conversation.rs`, `web.rs` and beside the code.

- **One list of the characters that nobody sees.** `is_unseen` in `database.rs` and `hides` in `visible.rs` differ. A chat can be renamed to U+2800 alone and then has no name to be seen. And a title takes a family of
  three apart, joins the two parts of a Persian word and takes the colour of a heart, while an approval shows them as they are. `visible.rs` gets a second function beside `written_out` that leaves out what that
  one writes out, and the title uses it. A test with each of these four.
- **It is said which paths are raw.** The top of `approval.rs` says that whoever shows something need not think of hidden characters, except in the texts of files. That holds for an approval. But the path of `FileChange` from
  `Ask::FileChange`, `Edited::path`, `Edited::from` and `Page::path` are as on the disk, and `Edited::path` has to be, for it is asked for letter by letter. Say so at each of them, and that they go through
  `written_out` before they are shown.
- **The browser leaves nothing in TEMP.** Each time Edge runs and ends, an empty folder `Importer_0_4`, `Importer_0_4 (1)` and so on stays in the person's TEMP (`importer.py`). Start it with TEMP and TMP in its own profile,
  which is removed at the end. Look whether anything else stays. Those that are there already are not ours to remove.
- Tried on 2026-12-23 and fine: pages that are nested up to 60,000 deep. Nothing to do.

Not here: `tools/web_fetch.rs` and `tools/web_search.rs`.

### What trying the last ends showed

The real Claude Code, and three more looks at tasks 32 to 35. After these three nothing new is begun in this module.

### 36. Claude calls our tools by their whole names

Files: `agent/mod.rs`, `agent/claude_code.rs`, a new file in `agent/claude_code/`, `instructions.rs`, `work/room.rs`, `work/room/kit.rs`; tests in `claude_code.rs`, `instructions.rs`, `room.rs`.

- **What happens.** Claude Code puts `mcp__harness__` in front of the names of our tools. Our instructions and the descriptions of the tools say `run_command`, and one sentence says that the whole name counts. Measured on
  2026-12-23 with the real Claude Code 2.1.312: when the first message of a chat was answered without a tool, the first call of the next turn had the short name in 8 of 16 chats. Claude Code answers "No such tool
  available", the model calls again, and the person sees a step that failed.
- **What helps**, tried in the same way: with the whole names in the instructions it was 2 of 16, with the whole names in the descriptions as well 0 of 16.
- **So an agent says how its model calls a tool of ours**: a method of `Agent`, by default the name as it is, for Claude Code with what stands in front. Our part of the instructions uses it for every tool that the
  agent is offered, the advice included. The rules of the project behind it stay letter for letter as the person wrote them, also when they have `search` in backticks. The same goes for skills, which are not ours either.
- **And Claude Code is offered descriptions with the whole names**, those of the arguments as well, by a wrapper around the tools of the turn like the one in `codex/calls.rs`. Only names in backticks of tools that are
  offered. Nothing else about the definitions changes, and the calls go through as they are. The tools of the person's MCP servers bring their own descriptions: those stay as they are.
- `whole_names()` then goes, and what is still true of it stays. Answers of tools go on naming other tools by their short names: by then the model has called one.
- What stands in front is written down in one place.

Not here: Codex and the APIs, which call our tools rightly. What is said of the answers of tools goes for `conversation/history.rs` too.

### 37. What the last round brought with it

Files: `tools/path/special.rs`, `tools/approval.rs`, `docs/tools/approval.md`, `link/src/approval.rs` (only the comment of `Special::Repository`), `conversation/history.rs`, `conversation/keeper.rs`; tests in `approval.rs`, `paths.rs`,
`conversation.rs` and beside the code.

- **A patch takes no more memory than it is long.** `Together::of` keeps the whole path above each folder that is called `objects` or `refs`. One path of 5 KB with 982 folders called `refs` takes 2.5 MB, 800 such files of one
  `apply_patch` take 2.3 GB, and a runner that has less ends, with every other chat, before anybody was asked anything (`harm/together.py`, `harm/low.py`). Keep each path once in capitals and let the map borrow from it, with one
  bit for each of the four parts. What the four mean stays as it is. Look at the time as well: how long do 800 such files take before the question comes, and does Stop end it?
- **What makes a repository whole asks, whatever came first.** A `commondir` that names a folder which is not there yet asks. Afterwards `config`, `objects/x` and `refs/x` of that folder are written one by one without a question,
  and git runs what the `config` names (tried with git 2.56). So the file that makes both `objects` and `refs` be there asks if a `config`, a `config.worktree` or a hook is beside them already. Then in every order at least one
  question comes after the dangerous file is there, and `approval.md` says that in place of its paragraph about the order. A project that has folders called `objects` and `refs` and none of these files must notice nothing.
  The comment of `Special::Repository` does not yet name a folder that only holds the parts of another repository.
- **Stop before the first word, then "Try again".** Since task 34 such a turn counts as arrived. So the agent is told "Your last answer was cut off before it was finished. Go on where you stopped.", although it has said nothing.
  If it has neither said nor done anything in its last turn, it is told just that, and to answer the last message of the user. `History` sees the steps of that turn already, see `own`. A test with a stop and `try_again` for
  each: nothing said, something said, nothing said but others went on with it.

Not here: a limit for the number of files in one patch.

### 38. Half an emoji from a page or a server, and names nobody sees

Files: `mcp/servers/program.rs`, `mcp/servers/message.rs`, `mcp/servers/web.rs`, `browser/devtools.rs`, `helpers.rs`, `work.rs` (only at `Ask::Say`), `link/src/turn.rs` (only the comment of `HelperNews::Begun::name`); tests in `servers.rs`,
`web.rs`, `delegate.rs`, `runner/` and beside the code. `halves.rs` is out of `agent/` already, so that all of these can use it.

- **What a server of the person says.** A server in JavaScript that cuts a text with `slice` writes `"… \ud83d"`. `Pipe::understand` takes that line for a greeting: the call waits for its whole time limit, and then the model
  reads that the server did not answer. On the web `message::mended` hands the text on as it is, and rmcp reads "something that is not MCP" (`tester-whole/call_halves.py servers`). In a description it takes the whole list of
  tools away. Both read through `halves::read`. What comes as plain JSON and not as a stream is read by rmcp itself: see what becomes of it there, and mend it if that needs no copy of rmcp's work. If not, say so.
- **What a page says.** `browser/devtools.rs` reads with plain serde as well, and an answer that cannot be read is dropped while its call waits. Pages that cut a text in this way are common. See whether Edge writes such a
  half as `\ud83d`, and mend it. A live test with such a page in `live_web`, for its text and for its title.
- **A message that nobody can see is none.** One that is only U+200B or only U+2800 is taken, costs a turn, and the chat keeps an empty title. It is refused like an empty one, by `visible::seen`. With a picture it is taken as ever.
- **The name of a helper is made of what is seen**, as the title of a chat is; the head of `visible.rs` says so of every name that nobody gives back. Today `delegate` with the name U+2800 gives a helper without a name to be
  seen, and `a\u{202e}cod.exe` is shown turned round. If nothing is left, it is the beginning of the task, as with an empty name. Both as a test.

Not here: the agents and the chat APIs, which are mended.

### Not tried by anybody yet

- A sign-in that succeeds, a plan that is really used up, a long task with the real DeepSeek.
- Google's results through the tool: it refuses every automated search. Chrome, for there is only Edge here. Edge connects to an address of Microsoft past every proxy, and no switch
  against it was found: what it says there is not known.
- Real symbolic links and a mapped network drive: this account may not make them. The tests that need such a link pass here without having tried anything, in `list_files.rs`, `paths.rs` and `together.rs`, and one in `approval.rs` tries only a half.
- A release build, a very deep path on a network share, a repository that takes its objects from another one (`alternates`).
- A full disk, a power cut, a computer that sleeps in the middle of a turn, a newer runner that takes the place of an older one, a window that hangs while its runner has crashed.

## For step 3

What the window finds out only by surprise otherwise.

**Drawings.** What was missing is in `designs/harness.pen` since 2026-12-23, and `PLAN.md` says under "Window" and "Window and runner" how it works. A whole drive or the person's own folder may be a
project, but the window asks first. For that the runner has to say that a folder is one of these, which it cannot yet.

**What happens in a chat.**

- `Open` is answered with the number of the last entry: show the chat once it has that one, and not piece by piece. `Listed::ended` says how the last turn of each chat ended, also after a crash and before anybody opens it.
- A message with pictures is looked at before it is taken, which can take seconds, and it is refused if one of them cannot be sent. So what the person has written stays where it is until `Say` is answered.
- `Changed` and `Asked` can come before the step of their call, from a helper or from a program that tells us late, and after the end of a turn that was stopped. A helper's change has `who.helper` and the id of
  the helper's own call.
- A turn that was stopped leaves a call without an answer. The last state of a command comes a moment after the end of its turn.
- `Context` can stand between two pieces of a text, and it can fall. One that has not changed is not told again.
- A picture for a model that sees none is taken all the same; the model reads that there was one. `Model` does not say which models those are: `images` of an API says it for the ones that the person added, and of DeepSeek only the core knows that
  `deepseek-v4-pro` sees none.
- Claude Code's text comes in whole blocks; piece by piece needs `--include-partial-messages`.
- stdout and stderr of a command come through one pipe, so nothing can be dimmed. An `update_plan` that was refused is not the plan.
- `Step::Retry` says that the model has not answered and is asked once more: which try comes next, of how many if the agent says so, and when. It counts until the next step. Codex does not say when, so its `at` can be
  this moment.

**The changed files.** `diff::compare` belongs off the thread of the window: in a debug build it can take five seconds for a megabyte. Its ranges count the lines of `split_inclusive('\n')`. `Edited::path`,
letter for letter, is what `Ask::FileChange` wants, and the answer is `None` once the file is as it was. `lines` can be missing, and the first `News::Changes` can be empty.

**Accounts.** One account can be among the limits several times, with a name such as `Opus` for a single model, and without a time. They go when it gets a new key. An API of a maker we do not know has no default
model, so the person has to name one. A key and an address can be tried only when the account is there: the window adds it, asks for its `Standing`, and removes it again if that fails, so that the next try begins
afresh. A key that was refused has a kind of its own, `KeyRefused`; what else the runner says belongs under the address. An address of another site is refused while an account of the API has a key, so the window
takes the keys away first. Before that it looks itself whether the runner takes the address, or they are gone for nothing: `http` or `https`, without a sign-in, a `?` or a `#`. An account without money ends a turn
with `AtLimit` too, without a time; its sentence says what it is.

**Projects.** Nobody is told when a branch or the instructions change: ask when a chat is opened, when a turn ends and when the window comes to the front. `branch: None` also means that it cannot be told. PDFs and
texts in an old code page are `Contents::Other`.

**Tools and servers.** The three groups of the settings are `link::tools::BUILT_IN` by `asks_up_to`. `find_tools` and `call_tool` are there only while there is something to find. A server that is gone
is still called ready for some seconds.

**What a person decides about** comes written out: nothing in it can turn its direction or hide. What is as on the disk goes through `visible::written_out`
before it is shown: the path and the two texts of a `FileChange` from `Ask::FileChange`, `Edited::path`, `Edited::from`, `Page::path`, and the branch and the paths of `Surroundings`. And the other way round: `Ask::File` wants
a path as it is on the disk, so a file with a hidden character in its name is not found by the path out of a question.
`Special` says why a file asks although it is in the project, and belongs beside its path. A question about a command that does not show all of it says how much more there is.

**The rest.** Nearly every refusal has the kind `Other`: its sentence is what the person reads. While more than 10,000 files and pictures of one window wait for their turn, the runner hears nothing more of it, a `Stop` included. Whoever only looks whether the
pipe is there counts as a window, and the runner waits for its greeting.

**Ground.** The crates for pictures (`image png fdeflate miniz_oxide zune-jpeg zune-core image-webp gif weezl`) at `opt-level = 2` in the dev profile: a PNG of 5000 x 4000 took 8.9 s without it.

## Left out

What we know of and have left as it is.

**Asking.**

- `package.json`, the files of workflows and scripts can be written without a question in "Workspace write", also if a command that the person has allowed for good runs them later. It is what an agent works on all day, and
  whoever allows `npm test` for good allows what it says.
- A hard link is the file itself. If `.vscode` or `.git` is a link to a folder with another name, writing there does not ask; `approval.md` says so.
- Two chats that write into the same folder at the same moment can make a repository whole without a question, for each looks before the other has written. Git finds it only by a file `HEAD`, in there or beside a `commondir`,
  and a `HEAD` always asks.
- In a folder that a `commondir` leads to, the files in `remotes`, `branches` and `worktrees` do not ask, although git goes to the addresses and paths in them, and neither does the `info/alternates` of a folder that another
  `alternates` names. What leads git there has asked; but they can also be written after that. `approval.md` says so.
- Letters that look alike, such as a Cyrillic `а`, are not written out. A question shows at most 16 MB of one change.
- An administrator can add MCP servers to every Codex of a computer (`%ProgramData%\OpenAI\Codex\config.toml`), and we do not see them.

**The agents' own programs.**

- Claude Code and Codex start in an empty folder, so that no file of the project can lead them to a stranger's server. So they file our chats under that folder: `claude --resume` and Codex's own list do not show them
  under the project.
- If the runner's data folder lies inside a repository, Claude Code opens the `.git/config` of that one once in each turn.
- A call with half an emoji in it is refused by Codex itself, before it reaches us. Its model reads why, and the chat shows no call.
- Claude Code writes down what it does a tenth of a second late. If Stop, or a crash, comes in just that moment, it does not remember its last call, although that one has begun and the chat shows it. With "Try again" it can
  make it a second time. Codex remembers it. To end Claude Code a little later on Stop would mend it.
- Seen in the code and never met: if a turn fails after a helper has begun and before anything else came of it, the agent is told that it had done nothing, and what the helper did stands below that.

**Changed files.**

- What a command or the tool of an MCP server changes is not among the changes of a chat.
- An agent that deletes a file and writes the same text into `.env`, without moving it, leaves the text of the deleted file in the database.
- If Codex says late which step a change belongs to, by more than 20 ms, the change stands beside its step and not in it.

**Commands and servers.**

- PowerShell throws a table away that it has not printed yet when the command itself ends with `exit`, `throw` or `-ErrorAction Stop`. The agents are told.
- In a folder with brackets in its name, `Set-Content a.txt` and `Add-Content a.txt` of PowerShell 5.1 fail; with `-LiteralPath`, and with `>` and `Out-File`, they work. A folder with two backticks in its name confuses
  the programs that PowerShell starts.
- When the runner ends, it tells the programs of MCP servers to end and does not wait for them; Windows ends them with it.
- A server on this computer whose provider for signing in is a number of the private network, `https://10.0.0.9`, cannot be signed in to: rmcp allows that only with its own client, which would go through the proxy.
- With Codex, a list of the documents of a server that is called `harness` stays hidden, for that is our own name there.
- A program that is an MCP server and does not write UTF-8 is not understood, and a call of it with a letter such as `ü` waits for its time limit. Python is told to write UTF-8; a server that starts another Python program and
  reads what it prints in the code page of the country then gets `Ã¼` for `ü`, unless `PYTHONIOENCODING` is set otherwise for it. What a program that does not write UTF-8 writes about itself has a `�` for
  each of these letters, so a locked value with one in it is not known again there and is shown.
- A server on the web that answers in plain JSON, and not as a stream, loses an answer with half an emoji in it, and with one in a description all of its tools: rmcp reads that by itself. It says so at once.

**The browser.**

- A runner that is killed while a page is open leaves the browser's folder in TEMP, with what it has kept of the pages. It goes when a later runner reads a page, ten minutes after that or later.
- Edge writes over a few values in the registry that the person's own Edge has as well: check values below `Edge\PreferenceMACs\Default`, and when it ran last. No setting of theirs changes, and nothing piles up. While
  it runs, files of their Microsoft account change too; most likely it looks up the profile of that account. No switch against it was found.
- A page is read once the network is quiet and nothing in it has changed for 400 ms. What its script fetches later than that is missing. In some 120 trials it happened once, with the first page of a new program.

**Memory and time.**

- Below a folder more than 1,000 levels deep nothing can be reached. A project that is as deep itself can be opened, and every path in it is refused.
- A `.gitignore` made to be slow, 160 KB of lines like `*?????b*` beside 10,000 files, takes ten seconds of all processors in a debug build. Stop ends it at once.
- A very large picture takes several hundred MB while it is made smaller. With very many large files waiting at once, one call can take 5 seconds.
- `prove` that is killed leaves its runner for up to 15 minutes.

**Limits of the plans.**

- When both the plan and paid usage beyond it are used up, and the paid part comes back first, we name the later of the two times. Claude Code
  names the earlier one. It is rare, and copying that rule would tie us to the inside of its program.
