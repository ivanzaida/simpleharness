# simpleharness: plan

Status: plan and design approved on 2026-12-22. Step 1 was built the same day: Claude Code, Codex and DeepSeek, each with a
real account, repaired a file through our tools and could not write any other way. Step 2 was finished on 2026-12-23: all that
works without the window. With real accounts each of the three used all twenty-one tools, handed work to another one while no window
was there, and went on where another had been. Next is step 3, the window.

## Goal

One small desktop app where Claude Code, Codex, DeepSeek and other models work on a project with the same tools.
You pick the agent for each message, and any agent can hand a subtask to another.

## Decisions

| Topic | Choice | Decided by |
|---|---|---|
| Combining agents | Switch between agents, plus a `delegate` tool | you |
| Tools | Only the shared tools; built-ins off | you |
| Which tools | Everything the popular harnesses offer their models | you; the list and its order are proposed |
| DeepSeek and others | Our own small agent loop | you |
| App | Rust, with a lurq UI | you |
| Independence | Its own product: own structure, look and code, nothing copied from Orchester | you |
| Theme | Dark by default; light can follow | you |
| Title bar | Custom, drawn by the app with lurq, not the Windows one | you |
| Look | The Claude Code and Codex desktop apps combined | you |
| Side docks | Projects on the left; on the right a column of cards with the same sections as Claude Code | you |
| Accounts | Several per agent, chosen per message | you |
| Your MCP servers | Connected once in the app, available to every agent | proposed |
| Modes | Workspace read, Workspace write, Autopilot | you; what each one asks is proposed |
| Trusted folders | Each project has a list; agents use them like the project itself | you |
| Settings | One place for general, agents, MCP servers and each project | you |
| Secrets of MCP servers | In Windows Credential Manager, never shown again | proposed |
| Keys of DeepSeek and other APIs | Not in environment variables, where every program gets them | you; Windows Credential Manager instead is proposed |
| Design system | One set of colours, type and sizes, named like lurq's; shared parts used by reference | you |
| Searching the web and reading pages | With a headless Chromium, no search service and no key | you; that it is the installed Edge or Chrome is proposed |
| Storage | One SQLite database for chats and settings, built so that ten chats at once never find it locked | you; one writer thread is proposed |
| A crash of the window | The work goes on: a runner of its own does it, and the window only shows it | you |
| Window and runner | They talk only through messages (IPC), and the runner is abstract, so that one on another computer, over SSH for example, can follow without rewriting the app | you |
| Closing the window on purpose while something runs | It asks: keep working, or stop everything | proposed |
| Way of working | Three loops: design, single change, module; parallel work in separate worktrees | you |

## Architecture

```
window  <-- messages -->  runner  --> Claude Code  (claude -p)       --+
(lurq)    (named pipe)      |     --> Codex        (codex exec)      --+--> shared tools (MCP over local HTTP)
                            |     --> own loop     (DeepSeek, ...)   -----> shared tools (direct call)
                            +-- chats, settings, approvals, tool log
```

The tools live inside the runner, once. The two CLIs reach them through an MCP server on `127.0.0.1` with a random port and
a token per run; our own loop calls the same functions directly. Every tool call therefore passes one approval check
and one log, whichever agent made it.

Three crates:

- `link`: the messages between window and runner, and how they travel.
- `core`: agents, tools, chats, settings. No UI. Its program is the runner, with one beside it that reads PDFs; a small
  headless one tests it.
- `app`: the lurq window. It depends on `link` and not on `core`, so it cannot reach a file, a program or a key by itself.

### Window and runner

The runner, `simpleharness-runner.exe`, does all the work, and the window shows it. They are two programs, so that one can crash
without the other.

- **The window crashes or is closed:** agents, commands and helpers go on. An approval waits in the runner. When the window is
  opened again it connects to the same runner and receives every chat as it is, with nothing missing and nothing twice.
- **The runner crashes:** everything it had started ends with it, so that nothing runs unseen. A chat is saved as it goes. The window
  starts the runner anew, marks the turn as interrupted and offers to go on; Claude Code and Codex then continue their own session.
- **Closing on purpose:** with nothing running, the runner ends too. Otherwise the window asks: keep working, or stop everything.
  With no window and nothing left to do, the runner ends by itself.
- **A PDF is read by a program of its own**, `simpleharness-pdf.exe`. It is shipped beside the runner, which starts it for each PDF:
  one can be made so that its reader crashes or fills the memory, and that must not happen to the runner.
- **One runner** for each person and data folder, however many windows there are. The pipe is open to that person's account only.
- **Other versions:** the two say their version first. An older runner is replaced as soon as it has nothing to do.

A runner is abstract for the window: a name and a way to exchange bytes. On this PC that is the pipe. A runner on another computer
would be the same program there, started by `ssh`, whose input and output carry the same messages. For that to work later:

- The window treats a path as a text from the runner and never opens it. A picture you attach is sent as its bytes.
- A key typed in the window goes to the runner once, and never back.
- What the browser has to show is an address that the runner sends and the window opens.
- What only Windows can do stays in few places of the core: starting programs, replacing files, resolving paths, keeping keys. A runner
  on Linux needs those written once more, and nothing in the window.

Runners on other computers are not in the first version.

### Storage

One SQLite database, opened only by the runner, holds the chats and the settings: general, accounts, MCP servers and each project
with its trusted folders. SQLite allows one write at a time, so one thread does all writing and the chats hand it their entries.
Reading goes on beside it. Keys and tokens are never in the database, only the name under which Credential Manager has them.

The log of the tool calls stays a text file per chat, which is written before a change is made.

### Shared tools

Some thirty tools cover what the popular harnesses offer their models. `docs/tools.md` lists them with the comparison, and says what
each does, takes and refuses.

- **Steps 1 and 2, the everyday ones:** `read_file`, `write_file`, `edit_file`, `apply_patch`, `list_files`, `search` (ripgrep),
  `run_command`, `task_output`, `send_to_task`, `list_tasks`, `stop_task`, `web_search`, `web_fetch`, `ask_user`, `update_plan`,
  `skill`, `delegate(agent, task)`, `list_mcp_resources`, `read_mcp_resource`, `find_tools`, `call_tool`
- **Step 4, those that need the window or a service of their own:** `edit_notebook`, `code_info`, `browser`, `generate_image`,
  `present_plan`, `worktree`, `run_script`, `remember`, `goal`, `schedule`. An agent finds them through `find_tools`
  and calls them through `call_tool`, so that not every request carries thirty descriptions.

### Modes and trusted folders

The mode belongs to the chat and is applied in our own approval check, so it means the same for every agent. A helper
works in the mode of the chat that started it.

| | Workspace read | Workspace write | Autopilot |
|---|---|---|---|
| Read, list and search files | runs | runs | runs |
| Write and edit files | asks | runs | runs |
| Write what other programs run by themselves, such as anything in `.git` or `.vscode` | asks | asks | runs |
| Run a command, or type into a running one | asks | asks | runs |
| Search the web or read a page | asks | asks | runs |
| Tools and documents of your MCP servers | ask | ask | run |
| Any file outside the workspace | asks | asks | runs |

The workspace is the project folder and its trusted folders. You add those in the project's settings, or from an approval:
when an agent wants a file somewhere else, the menu beside Allow offers "Trust this folder". Links and `..` are resolved
before a path is compared, so neither leads out of the workspace unnoticed. The other everyday tools never ask; whatever a
helper does goes through the same check.

A new chat takes the mode set for its project. That is the one from General unless you change it, and General starts
with Workspace write.

### Background tasks

`run_command` can start a command in the background, such as a server or a file watcher. It returns at once with a task
number; `task_output` reads what the task has printed and `stop_task` ends it. Starting one asks first, like any command. A
command that takes longer than its agent wanted to wait goes on as a background task instead of being ended.
A task belongs to its chat, keeps running between messages, when you switch agents and when the window is gone, and ends when
you stop it or the runner. Work handed to another agent is not listed here but under Helpers.

### Your MCP servers

The runner connects to the servers you add and passes their tools on to every agent through the same tool server, so they
get the same approval check and log. Each server can be switched on or off. The built-in tools are always on.

- On the web (streamable HTTP): an address and any number of headers. A server that needs a sign-in opens it in your
  browser. For one that wants a client you registered yourself, there are fields for client ID, secret and scopes.
- On this computer: a command with its arguments, the folder to start in and environment variables. The server starts
  once and serves every project, so it starts in your user folder unless you name another.
- Both have a time limit per call.
- Each header and variable has a lock. A locked value goes to Windows Credential Manager, not into the database, and
  is never shown again; you can only replace it. `${NAME}` in a value reads an environment variable. Sign-in tokens are
  kept in the same place, split when they are longer than the 2,560 bytes an entry can hold. The runner itself talks to the
  servers, so an agent is never sent any of these values.
- Adding a server connects to it at once. If that fails, the dialog stays open and says which value was refused. A server
  that fails later says so in its row, with the end of its output and "Reconnect". Its switch stays, so you can also
  turn it off.

### Agents

Each agent takes a message and returns one common stream of events: text, tool call, tool result, usage, done, error.

- **Claude Code**: `claude -p` with stream-json, `--tools ""`, `--strict-mcp-config --mcp-config`,
  `--setting-sources ""`, `--disable-slash-commands`, allowing only `mcp__harness`. Its own reading of files that a message names,
  of its memory and of `git status` is switched off by variables. It works in an empty folder in the runner's data folder, because
  it counts the files where it works and runs git there, and both follow a project's `.git` to wherever that leads. No setting turns
  that off. It is the same folder for every turn, because its model is told of it; our instructions say which one is the project. It
  reports the size of its model's context, for the Context card. Continues with `--resume`.
- **Codex**: `codex exec --json` with `--strict-config`, `--ignore-user-config` and `--ignore-rules`. Its shell, sub-agents and
  other tools are off by `--disable`, its patch tool by our copy of its model list (`model_catalog_json`). A read-only sandbox
  is the second barrier; Codex would tell its model that nothing can be written, so that note is off too. It works in an empty
  folder of ours, because it follows a file `.git` of the project to wherever that leads. Our server is under
  `mcp_servers.harness` with a `tool_timeout_sec` of one day. Continues with `codex exec resume`.
- **Own loop**: OpenAI-compatible chat completions with streaming. DeepSeek first; OpenRouter, Ollama and similar are
  then a base URL, a model name and a key. A turn ends after 200 requests, so that a model that never comes to an end does not
  spend money all night. It says so, and goes on if you write that it should.

All agents get the same short system instructions and the project's `AGENTS.md`, supplied by us, because the CLIs' own
loading of project files is switched off. They also say that only the shared tools
exist, because the CLIs' own instructions still name tools we have switched off, and give the folder, the system, the shell and
the date, which Codex no longer tells its model.

### Accounts

Each agent can have several accounts, such as personal and work.

- **Claude Code and Codex**: each account gets its own settings folder (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`). You sign in
  through the CLI itself in your browser, and the app never sees the password; it waits until you are done or cancel.
  Checked on 2026-12-22: both CLIs treat an empty folder as a separate, signed-out account.
- **DeepSeek and other APIs**: you type the key of an account into the app once. It goes to Windows Credential Manager, like the
  secrets of MCP servers, and is never shown again. An API you add yourself has a name and an address and is listed as an agent
  of its own.
- An agent that isn't installed is listed with "How to install", a signed-out account with "Sign in".
- An account at its limit says when it is back, if the agent reports it. The app never changes account by itself.
- Changing account works like changing agent: the new one receives the messages it missed.
- A helper uses the first account of its agent.

Models and effort levels differ per account. Claude Code, Codex and DeepSeek all list them, checked with real accounts on
2026-12-22. An API that lists none, or without effort levels, gets what you type.

### Switching agents in a conversation

We keep our own transcript. When you switch, the new agent receives the messages it missed as text. Each CLI also keeps
its own session, so returning to an agent continues where it was.

### Delegation

`delegate` runs another agent as a child of the current turn and returns its final answer. A delegated agent cannot
delegate again, and only one runs at a time, so two agents never edit at once.

### Window

Design draft: `designs/harness.pen`. It combines the Claude Code and Codex desktop apps, without copying their logos.

| Page | Holds |
|---|---|
| `Foundations` | colours for both themes with lurq's names for them, type, spacing, corners, sizes, symbols, one screen in the light theme |
| `Components` | every shared part, once |
| `Chat` | new chat, an agent at work, choosing agent, model and mode, five kinds of approval, a running command, failed tests, a tool call, Autopilot |
| `Side Pane` | the details column and its states, the panes for changes, files, background tasks and helpers, a pane in a narrow window, the servers menu |
| `Settings` | general, agents, MCP servers and a project, each also empty or failed; adding and editing a server, adding an account |

The screens are built from references to `Components`, and those take every colour, size and distance from the variables
shown on `Foundations`. In the code the variables become one lurq theme, and each component one lurq component of the same
name.

What the screens share:

- Title bar: our own, through lurq's window chrome, so dragging, resizing and Windows snap layouts keep working. It holds
  the sidebar button, back and forward, the project and chat name, and two buttons: changes, and the details column.
- Sidebar: new chat, search, then projects with their chats, and Settings at the bottom. A mark shows which chat is
  working, finished or waiting for you.
- Settings: takes the place of the chat, with its own sidebar: General, Agents, MCP servers, then one page per project
  with its trusted folders and what its new chats start with.
- Chat: one reading column. Your messages sit in a bubble, replies are plain text under the agent's name, and tool calls
  and delegated work are single quiet lines that open for details.
- Command output and tool calls open inside the chat, under their own line. A step that failed says so in orange and is
  open from the start.
- Message box: attach, agent with model and effort, send; Stop while an agent works or waits for your answer. Under it,
  the project, the account, the mode and the tools that are on. The last one opens a small menu with the server switches.
  Autopilot is orange for as long as it is on.
- Agent menu: one narrow list with a search, the models you used last, then the agents. Picking an agent shows its models
  in the same small space, with the account at the top and effort at the bottom. Search covers every model and account.
- Approval: one row above the message box with what is asked, Deny and Allow. Ctrl+Enter allows once; Enter always belongs
  to the message box.
  - You always see all of it before you allow it: the row grows for a long command and for what is sent to a server's
    tool, and an edit opens in the changes pane, its file marked "not applied yet". The row takes at most half the
    window; then its text scrolls, while Deny and Allow stay in view.
  - When a helper asks, the row names it: "DeepSeek, for Claude Code".
  - The arrow beside Allow names what else you can allow in this chat: exactly this command, this file, this tool, or all
    of a server's tools. For a file outside the workspace it also offers "Trust this folder", for a web page "This site".
- Details: a column to the right of the chat with one card per section. The sections and their plain rows follow Claude
  Code; there are no switches in it. It shows once a chat has started and while the window is wide enough, and a card
  appears only when it has something to show. The title bar button hides it; a line above the message box then says how
  many files changed, unless the changes pane is open.
- Long cards: Helpers, Background tasks and MCP servers show three entries, then "Show more" with the number hidden, and
  "Show less" once opened. Entries that are running, failed or need you come first. The list on top of a pane shows six.
- Code wraps instead of scrolling sideways. A diff shows three lines around each change and folds the rest.
- Panes: only things that need the room open as a full pane, and the pane takes the place of the details. One at a time,
  unless you pin one; then the next opens below it. The step that opened a pane is marked in the chat.
- Narrow window: the details column goes first, then the sidebar closes to its button in the title bar, then a pane lies
  over the chat instead of beside it.

| Card | Shows | A click opens |
|---|---|---|
| Environment | folder, trusted folders, git branch, instructions (`AGENTS.md`) | the project's settings, or the file |
| Changes | lines added and removed in this chat | the changes pane |
| Context | how full the current agent's context is | the numbers for each agent |
| Helpers | subtasks handed to another agent, with their time | the helpers pane |
| Background tasks | commands running in the background, with their time | the background tasks pane |
| MCP servers | the servers that are on, and "Sign in" or "Reconnect" when one needs it | MCP servers in Settings |

Context needs how much an agent's conversation holds, and how much its model takes. DeepSeek and Claude Code tell the first with
every answer, Codex at the end of a turn. Codex and DeepSeek tell the second in their list of models, Claude Code only at the end of
its first turn. Until both are known the card is left out.

| Pane | Opened from | Shows |
|---|---|---|
| Changes | an edit, the changes card or line, or the title bar | the changed files and which agent changed each, then the chosen file's changes |
| File | a file an agent read | the file, read-only |
| Helpers | the helpers card, or the step that handed work over | the helpers, Stop, then the chosen one's task, steps and answer |
| Background tasks | its card, or the step that started a task | the commands, Stop, then the chosen one's output |

Every pane with more than one thing in it works the same way: pick on top, see it below.

### Web

`web_search` and `web_fetch` use one headless Chromium: the Edge that comes with Windows, or Chrome. It starts when it is first
needed, has a new empty profile without your sign-ins and cookies, and ends when it has had nothing to do for a while. The `browser`
tool of step 4 will use the same one.

## Known limits and risks

1. **What keeps Codex to our tools are settings that OpenAI may change.** Before a turn we check that its own tools are off, and
   Codex refuses to start on a setting it does not know. A test looks at the tools it offers, for each new version. The price:
   an update of Codex can stop it in our app until we have adapted.
2. **Commands are not sandboxed.** `run_command` runs in our runner, outside Codex's sandbox. An approved command can do
   anything your user account can, trusted folders or not. In Autopilot nothing asks, so a wrong step, or an instruction
   hidden in a file or a web page an agent reads, is carried out. The mode menu and Settings say so.
3. **Agents may do worse** without the built-in tools they are tuned for. Keeping our tools close to those in name and
   shape should help.
4. **DeepSeek's thinking mode with tools** has rules of its own for what is sent back. They are built after its documentation, and
   the real model used every tool in one turn of some thirty calls; a task of hours has not been tried.
5. **Search engines do not want automated browsers, so `web_search` cannot be relied on.** Tried on 2026-12-22: Google answered the first
   ordinary search of the day and refused all five that came through the finished tool, with the page that wants to know whether a
   person is there. Bing answered with results about something else, and DuckDuckGo, Brave, Startpage, Mojeek and Ecosia refused or
   showed a robot check. Google's `robots.txt` excludes its search pages too. We do not disguise the browser and do not get around such
   a check: `web_search` then says so. Reading a page is not affected. What could stand behind `web_search` instead is open: the search
   that Claude Code and Codex have themselves, with the account that is signed in, or a search service with a key. The first was tried
   once with each on 2026-12-22 and gave real results. They stand in the stream of both, so no model has to repeat them.
6. CLI flags change between releases, so each agent gets a test that replays recorded output.

## How we build it

The rules are in `AGENTS.md`, the loops are skills in `.claude/skills`.

| Loop | Goes round | Ends with |
|---|---|---|
| `/design` | draw, review by a fresh agent | your yes |
| `/task` | implement, review, test | a merge into `master` |
| `/module` | as many independent tasks as there are, each implemented and reviewed at the same time in its own worktree; then merged together and tested as a whole | a merge into `master` |

A module starts with what its tasks share: types, empty files and new dependencies. After that no file belongs to two
tasks, so they merge without conflicts. Designing can go on in the main folder meanwhile.

Dependencies are built once. `scripts/dev.py` gives each new worktree the ones already built, so only our own crates
are compiled there. Measured on 2026-12-22, with crates that were still almost empty:

| | Without | With |
|---|---|---|
| First build in a new worktree | 2 min 23 s | about 3 s to lint, 2 s more to test |
| Four new worktrees at once | not measured | 9 s to lint and test all four |
| Disk for each worktree | 1.8 GB or more | next to nothing: the files are shared |

Testing the window uses lurq's own tools: `dev.py run` opens the app without taking the focus, and an agent clicks,
types and takes screenshots to compare with the design.

## Steps

Each step is one module or more.

1. **Prove the tools idea, no UI.** Tool server with `read_file` and `edit_file`; Claude Code, Codex and DeepSeek each
   fix the same small file through it. Done when the log shows all edits came through our tools and Codex could not
   write any other way. If Codex fails this, we revisit the "only shared tools" choice before building more.
2. **Finish the core.** Done on 2026-12-23. The twenty-one everyday tools, background tasks, your MCP servers with their secrets,
   accounts, common events, resume, switching, delegation, modes, trusted folders, saved conversations, and the runner that the
   window will talk to. Done when the headless program, connected to a runner like a window, has it work on a task in which one
   agent delegates to another, is ended in the middle, and finds the finished task when it connects again.
   One module, `modules/finish-core.md`: all of it side by side, then put together. It also says what we know of and left as it is.
3. **Build the window** on lurq 0.85. Done when a full task, including an approval and a switch, works in it. To be drawn before:
   a question from an agent, its plan in the chat, the approval of a web page or a search, and an API account that takes its key
   itself; closing the window while something runs; a runner that was lost; a chat that failed or was interrupted. What the window
   has to know of the runner stands in `modules/finish-core.md` under "For step 3".
4. **Add the other ten tools.** Done when each has been used by all three agents in a real task. With them come the instructions that
   an MCP server gives for its tools: no agent sees those yet.
5. **Harden.** Stop kills the whole process tree, ending the runner ends every background task, clear errors for a missing CLI, login or key, replay tests.

## Not in the first version

A task list pane (the plan is shown in the chat), a terminal you type in, a pane with a browser for you.

Runners on other computers. The window is built for them, see "Window and runner".

Fixed pipelines, parallel comparison, a sandbox for commands.

## Needed from you

**What stands behind `web_search`.** Google does not let a program search (risk 5), so an agent that wants to is told that it cannot,
and only pages whose address it knows are left. There are three ways:

- The search that Claude Code or Codex have themselves, with the account that is signed in. This is what we propose: no key, a little
  of that plan is used, and DeepSeek can search with it too.
- A search service with a key of yours.
- It stays as it is.
