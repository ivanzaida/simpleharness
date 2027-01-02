# simpleharness: plan

This working plan records design decisions and proposed features, some of which are still to be built.

Status: plan and design approved on 2026-12-22. Step 1 was built the same day: Claude Code, Codex and DeepSeek, each with a
real account, repaired a file through our tools and could not write any other way. Step 2 was finished on 2026-12-23: all that
works without the window. With real accounts each of the three used all twenty-one tools, handed work to another one while no window
was there, and went on where another had been. The screens that the window still lacked were drawn and approved the same day.
Next is step 3, the window. On 2026-12-24 you agreed to what the first version has: steps 4 and 5 are that.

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
| Logo | An h whose arch holds a dot, the agent that can be swapped. The app icon is light in both themes | you |
| Side docks | Projects on the left; on the right a column of cards with the same sections as Claude Code | you |
| Accounts | Several per agent, chosen per message | you |
| Your MCP servers | Connected once in the app, available to every agent | proposed |
| Modes | Workspace read, Workspace write, Autopilot | you; what each one asks is proposed |
| Trusted folders | Each project has a list; agents use them like the project itself | you |
| Settings | One place for general, agents, MCP servers and each project | you |
| Secrets of MCP servers | In Windows Credential Manager, never shown again | proposed |
| Keys of DeepSeek and other APIs | Typed into the app once, kept in Windows Credential Manager and never shown again; not in environment variables, where every program gets them | you |
| Design system | One set of colours, type and sizes, named like lurq's; shared parts used by reference | you |
| Shared components | Defined in a crate of their own, `ui`, with all that our look changes in lurq's. A demo window, `handbook`, shows every one of them; it and the desktop app link to `ui` | you |
| Text in the app | All that a person reads comes from i18n, a folder of texts for each language. English is the only one for now; the handbook may keep its labels in the code | you |
| Searching the web and reading pages | With a headless Chromium, no search service and no key | you; that it is the installed Edge or Chrome is proposed |
| Computer use | One generic method for every model, not worse than that of Codex, Claude and DeepSeek's harness. No live video, as OpenAI's Skydive has it. A script of the agent works on one app's window. On Windows only | you |
| Storage | One SQLite database for chats and settings, built so that ten chats at once never find it locked | you; one writer thread is proposed |
| A crash of the window | The work goes on: a runner of its own does it, and the window only shows it | you |
| Window and runner | They talk only through messages (IPC), and the runner is abstract, so that one on another computer can follow without rewriting the app | you |
| Other devices | Phones and other computers meet over a relay, a small server of the person's own. Not over SSH, and not only in the same Wi-Fi | you |
| Closing the window on purpose while something runs | It asks: keep working, or stop everything | you |
| A whole drive or your own user folder as a project | It asks first and advises you to take another folder; used anyway, its new chats start with Workspace read | you |
| First version | Free and open source. What still belongs to it are steps 3 to 5, the rest waits | you |
| Its licence | MIT, as lurq has it. The code is public on GitHub since 2026-12-24 | you |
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

Seven crates:

- `link`: the messages between window and runner, and how they travel.
- `core`: agents, tools, chats, settings. No UI. Its program is the runner, with one beside it that reads PDFs; a small
  headless one tests it, and another one has agents that only practise.
- `ui`: every shared component and the look, on lurq. It knows neither a runner nor a screen.
- `handbook`: a window that shows each component in all its states.
- `app`: the window itself. It depends on `link` and `ui` and not on `core`, so it cannot reach a file, a program or a key by itself,
  but for the browser in the side pane and for what it draws over other programs while an agent uses them.
- `devices`: how a computer or a phone meets the others over the relay: the codes, the keys and the connection that is kept.
- `ios`: the app on an iPhone, on `ui` and `devices`, see "On an iPhone". It reaches a runner only over the relay.

### Window and runner

The runner, `simpleharness-runner.exe`, does all the work, and the window shows it. They are two programs, so that one can crash
without the other.

- **The window crashes or is closed:** agents, commands and helpers go on. An approval waits in the runner. When the window is
  opened again it connects to the same runner and receives every chat as it is, with nothing missing and nothing twice.
- **The runner crashes:** everything it had started ends with it, so that nothing runs unseen. A chat is saved as it goes. The window
  starts the runner anew, marks the turn as interrupted and offers "Try again"; Claude Code and Codex then continue their own session.
  If the start takes longer than a second, the window says so above the message box and dims what needs the runner; you can go on
  writing. If the runner cannot be started, the reason stands there with "Try again", and what you wrote stays. When the app opens
  there is no message box yet, so both stand alone in the middle of the window.
- **A panic of either leaves a line in `faults.txt`** in the folder of the data: the time, the program, its version, the system and the
  place in the code. Not what the panic says, for that can quote the person. The window says so where it says that the runner is gone, at each
  start until the person closes it, and then only after a new one.
  Memory that is refused is no panic: Windows ends the program at once. For the window the next start takes that from Windows' own
  record and adds a line with its code. Windows needs some seconds to write that record; after a quicker start it is told of at the
  one after. The runner leaves nothing in that case, for it asks Windows for no record, and on a Mac neither does.
- **A report of a crash** is sent only if the person wants it. Drawn as `Crashed Last Time`, `Crashed What Is Sent` and
  `Settings General Crash Reports`. Each program keeps the first crash of a run in `crash.json` in the folder of the data, and the
  runner looks there whenever a window comes.
  - After a crash a card above the message box asks, in place of the line about `faults.txt`: "Send report" or "Don't send". "What is
    sent" shows all of it: the program with its version and build, the version of Windows, the time, the place in the code, the way
    there as numbers, and a random number, new for each report. Never what the panic says, nor a name of a folder or another program.
    GlitchTip adds the internet address without its end, `91.0.2.0` for `91.0.2.7`, and that cannot be switched off there. The card says so.
  - "Always send" counts together with "Send report", and from then on nobody is asked. General has "Ask each time", which is how it
    begins, "Always" and "Never". Whatever is chosen there while a report is on its way holds. With "Always" a report is
    tried again with the next windows only if the server could not be reached, five times in all. One that may have arrived is not sent
    again by itself, whatever becomes of a later try. "Never" also ends such a try.
  - `crash.json` is only taken for a report if each value in it is one that our programs write. `crash.fate.json` beside it says how often
    the last one did not arrive and whether it is settled, so that it is not sent twice even if its file cannot be removed. The place is
    named only if it is in our own code. For any other, such as one in a dependency, the report has just the way there.
  - It goes to our GlitchTip, `errors.lurq.dev`, and only from a copy that the installer has put there. The version is the one on
    Shipmap. A program has no symbols in it: the PDBs of each release go to GlitchTip before anybody gets it, and turn the numbers
    into places in the code there. The folders of the computer that has built them are taken out of the PDBs first.
  - Where Windows ends the window at once, the report has only the code of that. From a Mac nothing is sent yet.
- **Closing on purpose:** with nothing running, the runner ends too. Otherwise the window lists the chats that wait for you, then
  those in which an agent works, then those with only a command, then those with planned messages, and asks: close and keep working, or
  stop everything and close. The cross leaves the window open. With no window, nothing left to do and no message planned for later, the
  runner ends by itself. After "Stop everything and close" it ends with its last window whatever is planned, and until then nothing
  begins by itself, unless somebody goes on in another window.
- **A PDF is read by a program of its own**, `simpleharness-pdf.exe`. It is shipped beside the runner, which starts it for each PDF:
  one can be made so that its reader crashes or fills the memory, and that must not happen to the runner.
- **One runner** for each person and data folder, however many windows there are. The pipe is open to that person's account only.
- **Other versions:** the two say their version first. An older runner that has nothing to do is replaced when a window connects to
  it. One that still works is left to finish. The window says so meanwhile, looks again every few seconds, and goes on by itself as
  soon as that one is done. Two builds of one version can know different requests: one that a runner doesn't know it refuses, and the
  connection stays.

A runner is abstract for the window: a name and a way to exchange bytes. On this PC that is the pipe. A runner on another computer
would be the same program there, and the relay would carry the same messages. For that to work later:

- The window treats a path as a text from the runner and never opens it. A picture you attach is sent as its bytes.
- A key typed in the window goes to the runner once, and never back.
- What the browser has to show is an address that the runner sends and the window opens.
- What only Windows can do stays in few places of the core: starting programs, replacing files, resolving paths, keeping keys,
  showing notices, waking at a time of day. A runner on Linux needs those written once more, and nothing in the window.

One window shows the runners of all your computers, see "Relay" and "On another computer".

### Storage

One SQLite database, opened only by the runner, holds the chats and the settings: general, accounts, MCP servers and each project
with its trusted folders. SQLite allows one write at a time, so one thread does all writing and the chats hand it their entries.
Reading goes on beside it. Keys and tokens are never in the database, only the name under which Credential Manager has them.

The log of the tool calls stays a text file per chat, which is written before a change is made.

For each turn the database also keeps how every file was before the first change that our tools made to it in that turn, so that
going back can put it back. It keeps nothing of a file that is likely to hold keys or has one of your secrets in it, and nothing over 1 MB. All of a chat together
stays within 64 MB, the oldest go first, and it goes with the chat.

### Shared tools

Some thirty tools cover what the popular harnesses offer their models. `docs/tools.md` lists them with the comparison, and says what
each does, takes and refuses.

- **Steps 1 and 2, the everyday ones:** `read_file`, `write_file`, `edit_file`, `apply_patch`, `list_files`, `search` (ripgrep),
  `run_command`, `task_output`, `send_to_task`, `list_tasks`, `stop_task`, `web_search`, `web_fetch`, `ask_user`, `update_plan`,
  `skill`, `delegate(agent, task)`, `list_mcp_resources`, `read_mcp_resource`, `find_tools`, `call_tool`. Since step 4 there is
  `present_plan` as well, which a helper does not have, and `helpers`, which lists the helpers of a chat and stops one,
  `chat_history`, with which an agent looks up what was said earlier in its chat, and `terminal_output` and `send_to_terminal`, with which it
  reads the terminal that you have open and types into it after asking. An agent makes worktrees beside its chat and deletes
  them with `worktree_add` and `worktree_delete`, which a helper does not have either.
- **Step 4, those that need the window or a service of their own:** `edit_notebook`, `code_info`, `browser`, `computer`, `generate_image`,
  `run_script`, `remember`, `goal`, `schedule`. An agent finds them through `find_tools`
  and calls them through `call_tool`, so that not every request carries thirty descriptions. Only `computer` is offered directly, while it is switched on. A helper does not have `schedule` either.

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
| Plan a message for later | asks | asks | runs |
| Run a command with one of your secrets | asks | asks | asks |
| Tools and documents of your MCP servers | ask | ask | run |
| Any file outside the workspace | asks | asks | runs |

The workspace is the project folder and its trusted folders. You add those in the project's settings, or from an approval:
when an agent wants a file somewhere else, the menu beside Allow offers "Trust this folder". Links and `..` are resolved
before a path is compared, so neither leads out of the workspace unnoticed. The other everyday tools never ask; whatever a
helper does goes through the same check.

A new chat takes the mode set for its project. That is the one from General unless you change it, and General starts
with Autopilot. An existing chat keeps its mode. A whole drive or your user folder still starts in Workspace read.

"Start with" in General sets the account for new chats. A project can follow General or choose for itself. With
"The last one you worked with", a new chat takes the account, model and effort of the last message you sent anywhere
for General, or in that project for a project choice. Planned messages, helpers and agents waking on their own do
not count. Until you send one, or if the account is gone, the first account is used. If the model is gone the account's
usual model is used. A choice you already made under the message box stays.

Agents read the files of a workspace without asking, all but those that are likely to hold keys. If you pick a whole drive or your own
user folder as a project, that is also your other projects, or your documents and what your programs have saved. So the window asks
first and advises you to take the folder of what you work on. Used anyway, the project gets Workspace read for its new chats, and then
every change asks. The window also asks before such a folder becomes a trusted one. The mode of the project stays as it is then, so
this question says instead that in Workspace write agents also change files there without asking. No approval offers to trust such a
folder. Only the runner can tell that a folder is one of these, so the window asks it.

### Background tasks

`run_command` can start a command in the background, such as a server or a file watcher. It returns at once with a task
number; `task_output` reads what the task has printed and `stop_task` ends it. Starting one asks first, like any command. A
command that takes longer than its agent wanted to wait goes on as a background task instead of being ended.
When a task ends, its agent is told and goes on, also when its turn is long over and no window is open: with the exit code, the
time and what was printed. With `wake` it also hears of each line that fits a pattern, such as "Listening on", or of nothing. If it
works just then, it is told after its step, like a message that waits; otherwise a turn begins by itself, with the account and model
that started the task and in the mode that the chat has now. Nobody is woken after Stop until you say something, by a task that was
stopped, or with an account at its limit; the chat then keeps what was not told. After 20 such turns without a word from you it
waits for you. See [commands](docs/tools/commands.md#an-agent-is-told-when-a-task-ends).
A task belongs to its chat, keeps running between messages, when you switch agents and when the window is gone, and ends when
you stop it or the runner. Work handed to another agent is not listed here but under Helpers.

### Messages sent later

A message can go at a time that was chosen, once or again and again: every day, every weekday, or every so many minutes, five at least.
You plan one yourself, or an agent does with `schedule`. `docs/tools/later.md` says all of it.

- At its time it goes as if it were sent then, with the agent, account, model and effort that were chosen with it, in the mode that the
  chat has then. If an agent works, it waits as any other message does.
- The time is that of this computer's clock: 9:00 stays 9:00 in summer time and in another time zone. More than ten minutes late,
  because the computer slept or was off, it is not sent but shown as missed, and one that repeats goes on with its next time.
- It is kept on the disk. As long as something is planned the runner stays when the last window is closed, but it does not keep the
  computer awake, and nothing starts it after the computer was off. After "Stop everything and close" it does not stay: what is planned
  goes only if the app is open again by then, and is missed otherwise.
- What an agent has planned is its work: closing the window asks about it. What only you have planned goes without the window.
- An agent asks before it plans, with all the words, the times and the end, except in Autopilot. What it repeats ends after seven days,
  unless it names another end; what you repeat goes on until you take it out. 20 for a chat at most.
- What an agent has planned is no word from you, and the agent that gets it is told so. In the chat it is a line with the name of the
  agent, and which of how many it is, and not a bubble of yours.
- What an agent has planned with your yes goes at each of its times until its end, however long you say nothing, and does not count
  among the 20 turns without a word from you. In Autopilot, where nothing asks, that holds for what it plans in a turn that a message of
  yours began. What it plans there in a turn that began by itself is not sent any more after 20 such turns.
- While one window changes a planned message, it does not go, and no other window can change it.

### Your MCP servers

The runner connects to the servers you add and passes their tools on to every agent through the same tool server, so they
get the same approval check and log. The built-in tools are always on. A server is switched in two places:

- **In a chat**, in the menu under the message box, for this chat alone, with its helpers. It stays so for the chat, also after a restart,
  and a chat that begins from it takes it along. "74 tools on" counts what is on there.
- **On the page MCP servers**, for all chats: those there are, also where it was switched otherwise before, and those that come.

One that is off there and on in a chat is connected for that chat alone, while the chat is open, at work or waits with a planned
message. An agent that calls a server that is off in its chat is told so.

- On the web (streamable HTTP): an address and any number of headers. A server that needs a sign-in opens it in your
  browser. Its row waits for you there and can be cancelled; once you are signed in, the opened row has "Sign out". For a server
  that wants a client you registered yourself, there are fields for client ID, secret and scopes.
- On this computer: a command with its arguments, the folder to start in and environment variables. The server starts
  once and serves every project, so it starts in your user folder unless you name another.
- Both have a time limit per call.
- Each header and variable has a lock. A locked value goes to Windows Credential Manager, not into the database, and
  is never shown again; you can only replace it. `${NAME}` in a value reads an environment variable. Sign-in tokens are
  kept in the same place, split when they are longer than the 2,560 bytes an entry can hold. The runner itself talks to the
  servers, so an agent is never sent any of these values.
- Adding a server connects to it at once. If that fails, the dialog stays open and says which value was refused. A server
  that fails later says so in its row, with the end of its output and "Reconnect". Its switch stays, so you can also
  turn it off. The app tries such a server again by itself, five times with longer and longer pauses. "Reconnect" tries it once and
  says at once what came of it.
- Removing a server asks first. The question says what is deleted from this computer with it: your sign-in to it, its locked
  values, or both.
- The servers of Claude Code, Codex and dsh can be imported. When the app opens and has never shown this, it looks what they have, and
  if there is a server that simpleharness does not have, a window lists them, ticked. It comes once: that it was shown is kept in the
  database, whatever the answer was. With nothing found it is not shown, and the next start looks again. It waits until no other dialog
  is open and nobody has written for five seconds. Afterwards the last line of the page MCP servers says how many are left there, with
  "Import", which opens the same window. The files are read again when the page opens. One that cannot be read holds nothing up at the
  start, and the page says so.
  - The same server in several programs is one line. One of a single project has the name of its folder behind the program, and works for
    all projects once it is imported. One that is switched off there comes switched off. If its entries differ, one of them is taken
    whole, with its own folder, keys and switch: one that is switched on first, then the one with the most values.
  - What cannot simply be taken says why in orange and is not ticked. A server whose name is taken, here or by another in the list, can
    still be ticked and gets a free name, "Sentry 2". A kind that simpleharness does not know, such as `sse`, an entry that cannot be
    read and one that needs a variable that is not set cannot be ticked. If only such ones are left, no window comes at the start, but the
    line on the page says how many they are, and "Show" opens the window with the reasons.
  - Of an address or a command the window shows no value that looks like a key, but `***`. The page and the question before a server is
    removed do the same. What looks like a key there is locked as it is imported: the address or the argument is saved, sent to the window
    and shown for editing with `(locked:…)` in its place, and only the runner puts the value back, when it connects. A line for a shell,
    such as what follows `cmd /c`, is locked as a whole, for a password can stand anywhere in it, and the list then shows the name of
    the shell. In why a server failed each value that is known to be a key or a password is hidden, also a short one and a plain word.
  - Keys and tokens come along, locked. A sign-in through the browser does not, and is made again. Nothing is read aloud, connected to or
    started before "Import", and nothing is changed in the other programs.

### Agents

Each agent takes a message and returns one common stream of events: text, tool call, tool result, usage, done, error.

- **Claude Code**: `claude -p` with stream-json, `--tools ""`, `--strict-mcp-config --mcp-config`,
  `--setting-sources ""`, `--disable-slash-commands`, allowing only `mcp__harness`. Its own reading of files that a message names,
  of its memory and of `git status` is switched off by variables. It works in an empty folder in the runner's data folder, because
  it counts the files where it works and runs git there, and both follow a project's `.git` to wherever that leads. No setting turns
  that off. It is the same folder for every turn, because its model is told of it; our instructions say which one is the project,
  and that you need not hear of the other. It reports the size of its model's context, for the Context card. Continues with
  `--resume`. Its words come as they are written, by `--include-partial-messages`, and then once more as a whole text, which is
  what counts. When a request breaks off in the middle, it asks its model again and says everything anew. The words from before
  are then taken back by a step of their own, in the window as in the kept chat. A newer one can refuse to go on with a conversation
  that another account has begun in the same folder. Then it begins one of its own and is told of the chat, as when it has lost it.
- **Codex**: `codex exec --json` with `--strict-config`, `--ignore-user-config` and `--ignore-rules`. Its shell, sub-agents and
  other tools are off by `--disable`, its patch tool by our copy of its model list (`model_catalog_json`). A read-only sandbox
  is the second barrier; Codex would tell its model that nothing can be written, so that note is off too. It works in an empty
  folder of ours, because it follows a file `.git` of the project to wherever that leads. Our server is under
  `mcp_servers.harness` with a `tool_timeout_sec` of one day. Continues with `codex exec resume`. Its own question for you is off by a
  setting: it asks with our `ask_user`. It is told that nobody approves anything, which it took for granted before. Since 0.180.0
  OpenAI's servers can change what it does while it runs; that is off too, for we look which of its tools are off before a turn.
- **Own loop**: OpenAI-compatible chat completions with streaming. DeepSeek first; OpenRouter, Ollama and similar are
  then a base URL, a model name and a key. A turn ends after 200 requests, so that a model that never comes to an end does not
  spend money all night. It says so, and goes on if you write that it should.
  Its context is kept free by the memory of the chat. Only if that could not be written, or a request would
  not fit all the same, does the model sum up the older part of its conversation for itself, in a request of its own without tools, and
  goes on with that and with what came last, word for word. It does the same with what it is told of a chat, when it joins or when
  somebody goes back, if its model cannot hold it. The chat keeps everything, and its memory stays as it is.

All agents get the same short system instructions, what your MCP servers say about their tools and the project's `AGENTS.md`,
supplied by us, because the CLIs' own loading of project files is switched off. They also say that only the shared tools
exist, because the CLIs' own instructions still name tools we have switched off, and give the folder, the system, the shell and
the date, which Codex no longer tells its model.

### Accounts

Each agent can have several accounts, such as personal and work.

- **Claude Code and Codex**: each account gets its own settings folder (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`). You sign in
  through the CLI itself in your browser, and the app never sees the password; it waits until you are done or cancel.
  Checked on 2026-12-22: both CLIs treat an empty folder as a separate, signed-out account.
- **DeepSeek and other APIs**: you type the key of an account into the app once. It goes to Windows Credential Manager, like the
  secrets of MCP servers, and is never shown again. In the account's menu you can only replace it, or add one if there is none:
  "Replace key" or "Add key". A new key is tried at once, and the button says "Checking" meanwhile. If it is refused, the dialog
  stays open and says so. Some APIs tell only with the first message that a key is wrong.
- **An API you add yourself**, which is every one but DeepSeek, works like OpenAI's chat completions. It has a name, an address, a key
  if it wants one, the model that its chats start with, and a switch for whether its models can see pictures. It is added once its
  address answers, and is listed as an agent of its own. Its first account is called Main, and with its last account it is gone.
  Another account of it asks for a name, a key if it wants one, and the model, where that of the first account is filled in.
- **"Edit" beside such an API** changes the address and the switch. A key is only sent to the site it was typed in for. So if the new
  address is another site, the dialog says that the keys are removed, and you add them again in the list.
- An agent that isn't installed is listed with "How to install", a signed-out account with "Sign in", one whose key is refused with
  "Replace key", and one that lacks the key it needs with "Add key". Whatever else keeps an account from working, such as an API
  that cannot be reached, stands in its row in the runner's words, cut at the end and whole while the pointer rests on it.
- The menu of an account renames it in its row, puts it first, replaces its key and removes it. Removing asks first and says what
  is deleted from this computer with it: "Its sign-in" or "Its key". Two cases are different:
  - Claude Code and Codex each begin with an account that uses the sign-in you have already, outside the app. That is left alone, so
    the question says instead: "Claude Code itself stays signed in on this computer."
  - With the last account of an API you added the API goes too, so the question adds: "It is the only account of OpenRouter, so
    OpenRouter is removed too."
- The chats that used a removed account stay, and can go on with another one. An agent that works with it just then is not stopped.
  If it cannot go on without the sign-in, its turn ends and says so.
- An account at its limit says when it is back, if the agent reports it. The app never changes account by itself.
- **How much of an account is used** the runner knows as its maker last said it, and tells every window: each limit with its length,
  the share used and when it resets, extra usage, credits, and the money left. Claude Code is asked with its own `/usage`, Codex
  through its app server, DeepSeek and OpenRouter where they tell the balance. No model is started for it and nothing is
  spent; a reset that Codex has on offer is never taken. Any other API is not asked, and the windows are told so.
  - A window asks when it is about to show it: for the account of the open chat, for those of a menu that opens, and for all of them
    on the page "Usage". Those of the agent menu are the accounts of the models used last, then the one whose models it shows. A
    search asks nobody. It asks for nothing while it is not in front.
  - An answer from before will do for five minutes with Claude Code and Codex and for one with an API, unless one of its limits has
    reset since. By itself the runner asks only after a turn, for the account of that turn, while a window is there. No account is
    asked twice within 20 seconds, and at most two programs run for it at a time.
  - What cannot be said gives a sentence. What was known stays with its time, also after a new start. An account that was signed in
    anew or got another key has nothing from before.
- Changing account works like changing agent: the new one receives the messages it missed.
- A helper uses the first account of its agent unless the call names another. The agent giving the task can choose the account, model and effort. A helper that goes on keeps them unless given others. You can choose another account when you let it go on.

Models and effort levels differ per account. Claude Code, Codex and DeepSeek all list them, checked with real accounts on
2026-12-22. An API that lists none, or without effort levels, gets what you type.

- Claude Code lists the newest of each kind as "Opus" and says beside it which one that is. So it is called "Opus 5.6", and the first
  one "Default (Opus 5.6)". If it says that in a way that we cannot read, the name stays as Claude Code writes it. What is sent stays
  `opus`, so a chat goes on with the next version by itself, and an answer from before is then called by the new version too. A limit
  that Claude Code tells of "Opus" counts for all of them.
- A menu that opens asks again for the models that it shows, if it was told them five minutes ago or longer: Claude Code or Codex can
  have been updated. It shows the old ones until the new ones have come, and keeps them if nothing comes. If Claude Code does not say
  its models, those that it is documented to have are shown only where there are none yet.
- While the menu is open no line comes, goes or moves for a newer list. Only names and efforts are renewed. A model that is gone stays
  until the menu is closed, and the model that the agent takes by itself stays the same. New models are behind "Show more", if that
  line is there, and are found with the next letter that one types. They stand in their place when the menu is opened again.
- Together with the models it asks whether the account is still signed in, for Claude Code lists its models either way. If it is not,
  the menu says so. In the settings the row of the account says it, and the menu goes with its button.
- Codex's effort "ultra" is left out, for it works with sub-agents. "Persistent" is offered: Codex then tells the model to use a turn of
  up to 24 hours, to look for what else is useful, and to sleep while it waits for something. The tool that sleeps is off, and in
  `codex exec` a turn is over with its answer, so it only works longer. Beside our tools it has one of its own that tells the time.

### Switching agents in a conversation

We keep our own transcript. When you switch, the new agent receives the messages it missed as text. Each CLI also keeps
its own session, so returning to an agent continues where it was.

After a turn that was stopped or failed, the chat keeps what was written until then. Claude Code's own session has a message only
once that is over. So with your next message it is told the last that it had said and done, and so is a helper that goes on.

### Delegation

`delegate` runs another agent and returns its final answer: as a child of the current turn, or in the background, and then its agent is told
when it is done as it is of a command. Up to six work at once in a chat, each in the folder of the chat or in a worktree of its own, and the
others wait. A delegated agent cannot delegate again. A role from `.claude/agents` gives it instructions and takes tools away, never more.
Of all agents only one at a time changes files or runs a command in a folder, also if they belong to different chats. And no agent changes a
file that somebody has changed since it read it. Stop ends all helpers with their commands. See [helpers](docs/tools/helpers.md).

### Window

Design draft: `designs/harness.pen`. It combines the Claude Code and Codex desktop apps. It has no logo of theirs as its own,
but each agent is shown with the real logo of its maker, in its own colours. Menus grow and fade in when they open and fade out
when they close, and the mark of a segmented control slides to what was chosen.

**Nothing jumps.** What appears, goes, grows, shrinks or takes another place does so in a short, quiet movement, and what needs no
movement stays where it is.

- 100 ms for what goes away, 120 for a line of text that is added, 160 for what opens or folds, 200 for what takes another place or
  for a large part, 240 at the most, and only the way to the end of a chat takes 300. No bounce, no overshoot, nothing
  one after the other. A new target starts from where a thing is now, and no press is lost to a movement. The lengths and curves
  stand in `ui/src/motion.rs` and nowhere else.
- What opens is `motion::unfolds`: it takes its room in whole pixels of the screen, its content fades in once there is some, and what is
  higher than the window has the rest below the edge at once. What gets higher by itself is `motion::grows`, a distance that changes with
  either is `room_above` or `room_beside`, and what is no longer there goes with `folds_away`. Steps, thoughts, plans and the lines about
  what woke an agent open and fold with them, and their arrow turns. A list whose rows come and go is `motion::come_and_go`: a row that
  comes later opens and one that is left out folds, but what comes together with the list is there at once, and so is a row that nobody
  sees. So move the rows in the settings and in their dialogs: servers, accounts, secrets, folders, commands, the fields behind "More
  options", the names and values of a server, and why something was refused. What is typed or pressed meanwhile is not lost, and a view
  that scrolls goes along. The line at work stays where it is while its thoughts open and fold
  above it. What is turned round on its way goes on from how high and how bright it is.
- So do the cards beside a chat and what is behind "Show more", "Show earlier" and "Show less", in the cards, the panes, the dialogs, the
  plan, a long message, what a tool was sent and gave back, and the memory of a chat. The rows that are always there stay, the others
  come below or above them. A list gets that from `rows::folding`, a card with an arrow from its heading, a card that is not always
  there from `details::card_if_any`, together with its distance, and a text that is only cut goes up and down with `motion::reaches`.
  Only a press moves them: a row that comes by itself into an open list, or a new number, is there at once.
- "Show more" and "Show less" of a list stay under the pointer while its rows come or go above them, as far as there is something to
  scroll: `motion::HoldsStill`, which what scrolls provides, scrolls along with them in each frame until somebody scrolls. If more rows
  come than have room in view above the button, it goes down, and what stands above them stays. So it is in a chat too, and with a text that
  was only cut, for what one reads stays where it is. At the end of a chat both stay at the end.
- In a chat the text of an agent uncovers its new lines in 120 ms, and never has more than one line still to uncover, however fast the
  agent writes. A plan opens in 200 ms from nothing (`grows` with `comes`), its content fades in within that. At the end of the turn a
  copy of its frame closes where it stood while the line "Plan 5 of 5 done" opens at its place, both in 200 ms, and the line at work
  fades over what takes its room (`fades_in_place`), in 120, also where that says why the turn broke off. Opened steps fold away in 160 when
  a text comes or the turn ends, and go on folding if it ends meanwhile. The line at work and the message box stand still in all of this.
- Another chat takes the place of the one before in one frame. Until it is read, the lines of the one before stay for up to 150 ms and
  take no press, also if one goes on to a third chat meanwhile. Then the page is empty, and a second after it was opened it says that
  it waits.
- The sidebar slides out to the left, the details and the panes to the right, and they come in from there, all at their full width. The
  chat takes or gives the room in the same time and has its new width from the first frame on, so that its text wraps once. What lies
  over the chat for want of room comes a short way and fades in, and the chat stays. At the start, in another chat, in a window that
  changes and for a pane made large all is there at once.
- Numbers that count have digits of even width, so that no line trembles. The words of the line at work pass over into the next ones,
  whether they are ours or those of the agent.
- Whoever has scrolled up reads on in peace: nothing moves under their eyes. With the animations of Windows off all of it is at once.
- An answer to a question, a plan or an approval counts at once, but its card keeps its place for up to 400 ms after the press, dimmed.
  So the next one comes there and the chat does not go down and up, and the line at work comes back only then. The focus goes on to the
  message box with the press if nothing else is asked, and a card that only stays takes no press.
- What stands above the message box, a card, the messages that wait, the goal, a refusal or the runner that is gone, opens and folds
  together with its distance to what is below. A card that gets longer goes to its new height. What a chat has already as it is opened is
  there at once, and so is all of it for whoever has scrolled up.
- The line "2 files changed" above the message box comes and goes in the same way. Where a pane or the cards beside the chat come or go
  with it, it takes as long as they do, so that both begin and end together.
- A proposed change opens by itself once, in a tab of its own that comes to the front, and stays until the turn is over or you close it. A
  further change only changes what is in it, and between two it shows what became of the last one: "by Codex" once it is applied, "not
  applied" if it was denied or failed. Closed by you, or put behind another tab, it does not come to the front again in this turn, but the
  approval brings it there. Opened by you it also stays after the turn. For a helper that works on after the turn it stays until the
  helper is done. Then the tab goes and the one from before is in front again. A page that an agent opens comes to the front once nobody has
  to decide any more.
- Nothing that opens by itself takes the keyboard. While you write in the terminal or in a page, and where the side pane would lie over the
  chat, it stays behind: a dot stands at its tab, or at the arrows if the tab is among those, orange for a change that waits for you and
  blue for a page. If the side pane is put away, the dot stands at its button in the title bar, orange before blue.
- Chats in the sidebar stand in the order in which you last wrote in them, or began them. A message that waits counts from when you sent
  it, a planned one of yours once it goes. What agents, helpers and other chats write changes no order: it shows in the mark and in the time
  beside the chat, which is still that of the last thing that happened there. So a chat can say "now" below one that says "2h".
- While the pointer is over the list, no chat of any project changes its place, and a chat that has just begun elsewhere comes into the
  list only once the pointer leaves it. Only one that you open yourself, or that goes, moves the rows then.
- A chat that takes another place there glides to it with `motion::takes_a_place`, a new one opens its line and one that is gone folds it.
  A project folds with `motion::unfolds`, and "Show more" and "Show less" go up and down with `motion::reaches`, while the rows that come
  or go fade with `motion::Fades`. What stands below the view moves at once. What opens or folds above it glides, for it moves what is in
  view. A project that opens, or shows more, for a chat that you open from elsewhere does so at once: the list scrolls to it.
- The message box of a new chat is as wide as that of any other, and glides to its place below as the first message goes. The heading
  fades out, and the message and the line at work fade in behind it. Until then only the box itself says that the message goes.
- The message box grows at once while one types. Only when a message was sent and it gets lower by more than a line does that take a moment.
- At once are what one types, another chat or page, tooltips, search, another theme and the size of the window. A dialog is there at
  once and can be used at once. Only the dark behind it fades, over the title bar as well: in 120 ms when it comes, in 100 when it goes,
  and it takes no press on its way. If one dialog comes in the place of another, it stays as dark as it is. What a dialog
  leaves free above and below what scrolls in it comes and goes with what no longer fits, so that no field is pushed at once.

| Page | Holds |
|---|---|
| `Foundations` | colours for both themes with lurq's names for them, type, spacing, corners, sizes, symbols, the logo, one screen in the light theme |
| `Components` | every shared part, once |
| `Chat` | new chat, an agent at work, choosing agent, model and mode, seven kinds of approval, a running command, failed tests, a tool call, Autopilot; messages that wait for the agent; questions of an agent and their answers, its plan, and one that waits for your yes; an agent that thinks, a model that does not answer, a turn that failed, met a limit or was interrupted, a runner that is gone; closing while something works, a whole drive or your user folder as a project; searching, renaming, archiving and deleting chats, the menu of a project and removing it; choosing account and project, a model that is typed, an account that is signed out or at its limit; pictures; the first start, a request for an `AGENTS.md`, a chat scrolled up, code in a reply, what the runner refuses; the window on a Mac, also without the sidebar and in full screen |
| `Side Pane` | the details and their states, the context of each agent; the side pane with its tabs: changes, files, background tasks, helpers, pages of the browser and the terminal, empty, being widened, together with the details and in a narrow window; the rules for both on `Item Sidebar`; the servers menu |
| `Settings` | general, agents, MCP servers, worktrees and a project, each also empty or failed; adding, editing and removing a server, signing in to one; adding an account with a sign-in or with a key, adding and editing another API, the menu of an account, renaming it, replacing its key, removing it |
| `Worktrees and Helpers` | a new chat in a worktree, a chat that works in one, a chat that has made some beside it and deleting that, several helpers side by side, and every case of them; built with the tasks 113 to 115 |
| `iPhone - Components`, `iPhone - Screens` | the app on an iPhone, see "On an iPhone": its shared parts; connecting, the list of chats, a chat, approvals, a question, a plan, a new chat, the menu of a chat with renaming and deleting, its settings, two screens in the light theme; choosing agent, model, effort, mode, project and computer; several questions, an answer of your own, a plan sent back, an approval put away; opened steps, messages that wait, a turn that failed, stopped or met a limit, a computer that is offline, pictures, code in a reply; the search, no chats yet and chats of two computers |
| `Relay` | the relay, see "Relay": on the phone who works on what, a chat to look at, a notice, and what comes later; in the settings the page `Devices`, connecting to a relay and setting one up, adding and removing a device |
| `Another Computer` | working on another computer, see "On another computer": projects of two computers in one list, choosing where a chat works, choosing and cloning a folder there, a chat there and the same one seen at that computer, a computer that is away or has an older version, a relay that doesn't answer, the agents, the usage and the MCP servers of two computers, also with one of them offline |

The screens are built from references to `Components`, and those take every colour, size and distance from the variables
shown on `Foundations`. In the code the variables become one lurq theme, and each component one lurq component of the same
name, both in the crate `ui`. The crate `handbook` shows them in a window of its own, in every state and in both themes.

The app icon is drawn once for each size that Windows shows, on its own pixels, because a large one scaled down gets blurred.
The pictures in `designs/icon` are exported from the frame `Logo` on `Foundations` at a scale of 1, those up to 96 from its dark row.
They are never changed by hand. `mac/1024.png` is the App Icon 256 of that frame at 824 pixels, in the middle of 1024 as Apple has it,
and the other sizes of a Mac are made from it.

What the screens share:

- Title bar: our own, through lurq's window chrome, so dragging, resizing and Windows snap layouts keep working. It holds
  the sidebar button, back and forward, the project and chat name with the menu of the chat, and two buttons: the details, and the
  side pane. Neither closes the other.
  - On a Mac the three lights stand at the left, before the sidebar button, and the bar ends with the button of the side pane. macOS draws them
    itself, also grey in a window behind others, so its menu of tilings and its full screen work. The app only marks three places for
    lurq, with their middles 22, 45 and 68 from the left edge. In full screen the lights are gone, and the bar begins with the sidebar
    button and is as narrow there as on Windows.
- First start: without a project there is one thing to do, "Add project". Below it stands a row for each agent, APIs you added
  among them, with what the page Agents says of its first account: its plan, or that it is signed out, with "Sign in". New chat,
  search and the filter are grey until then, and the arrows as long as there is nothing to go back to.
- Sidebar: new chat, search, then projects with their chats, and Settings at the bottom. At the end of its line a
  chat says how long ago you wrote in it, or in place of that what matters more. While an agent works there, that is the symbol of
  this agent in its colour, in a ring that turns. A blue dot shows a chat that has finished, until you have looked at it. An orange
  one shows a chat that waits for you, until you have answered, and one that broke off, until you have looked at it, also if only its
  helpers were cut off. Nothing stands before the name. Of more than ten chats in a project the older ones are behind "Show
  more". A chat that began with a picture alone is called "New chat" until you say something in it. A small clock stands before that end
  in a chat in which messages are planned, and the tip over it says when the next one goes. A message that was missed gives its chat the orange
  dot until you have looked at it.
  - A click on a project folds its chats away. Then it shows how many there are and one mark: that a chat needs you, else that one
    is working, else that one has finished. Under the pointer it has a button for a new chat and a menu: new chat, project
    settings, remove from the list. While the menu is open, N and S choose the first two.
  - Removing a project asks first. Its folder, files and chats stay, and the chats are back when you add it again; only its trusted
    folders and what its new chats start with are forgotten. The question lists the chats in which something still works, waits or
    runs. That is stopped: "The agent at work is stopped", "The command is stopped", or with several chats "What runs in these chats
    is stopped".
  - The filter beside "Projects" shows the archived chats in place of the others, only with projects that have some. "Back to
    chats" leads back, and has the same one mark as a folded project, for all chats that are out of sight then.
- Search, Ctrl+K: a small box over the window. It begins with the chats you used last and finds others by their name or project,
  archived ones too. It does not look into what was said.
- Menu of a chat: at the arrow beside its name, by a right click on it in the sidebar, or at the dots it has there under the
  pointer. It has Rename, Archive and Delete, which R, A and D choose while it is open. A letter stands at the end of its line, or
  in its place why the line cannot be chosen now. The icons in menus are grey.
  - A name is changed where it stands. Enter or a click elsewhere saves it, Esc does not. If the runner refuses it, the field stays
    open with the reason below it.
  - An archived chat leaves the sidebar and can still be found, opened and read. Its menu has "Bring back", and a message in it
    brings it back too. While something works, waits or runs in a chat it cannot be archived, and the menu says why: "still
    working", "waits for you", "a command runs".
  - Deleting asks first. All that was said is gone for good, and what is planned goes with it; the files stay as they are. If an agent
    works in the chat or waits for you, or only a command still runs, the question says that it is stopped: "The agent in it is
    stopped", "The command in it is stopped".
  - Where a chat or its helpers have worktrees, the question names each with its commits, and every file that is not committed and would
    be lost, three of them and then "Show more". It says that what git ignores there goes too. Commits that are merged nowhere stay on
    their branches. Archiving a chat keeps its worktrees.
    "Its worktree is deleted too", or "Its 3 worktrees are deleted too", stands apart from what was said in the chat, above their
    names: those of helpers that still work, the one it works in, those that its agents have made beside it, and those of its other
    helpers with the name of the helper. Three are named and then "Show more". Before a file stands its branch if there are
    several, and a long branch is cut before the name of the file is.
  - If the open chat was archived or deleted, you are back where you were before it.
- Where the window asks before it deletes, removes or closes something, the white button is one that does no harm, such as "Cancel".
  Removing a project in which nothing runs loses nothing, so there "Remove" is white. A chat in such a question has its state beside
  it: "waits for you", "working" or "1 command". If the runner refuses, the question stays open with the reason in orange. "Stop"
  stops at once, without a question.
- Settings: takes the place of the chat, with its own sidebar: General, Agents, Usage, MCP servers, Worktrees, then one page per project
  with its trusted folders and what its new chats start with.
  - "Usage" has the agents and accounts in the order of the page "Agents": each limit with a bar and when it resets, extra usage,
    credits and the money left. What keeps an account from telling it stands in its place with the button that helps, as on
    "Agents". Numbers from before stay above it. "Add money" opens the page of DeepSeek or OpenRouter in the browser.
  - "Refresh" asks all of them again. Below the list stands when the oldest of its numbers was said, and which APIs say nothing;
    those are not in the list. Without an account the page leads to "Agents".
  - "Worktrees" has those of all projects, for each project six at first and then "Show more". A line has the
    branch, the chat or the helper that it belongs to, and what is in it and nowhere else: "1 commit, 2 files not committed", or "merged",
    or "still working". Its menu has "Open chat", "Open folder", "Copy path" and "Remove worktree", which asks and names the files as
    in the chat, and is grey while somebody works in it. The newest stand first, but those whose folder is gone before them, with
    "Restore" and with "Remove worktree", which then only takes the line away; one that you have removed is not in the list. One that
    was made with git says so, and has only its folder and its path. What the app knows stands there at once, and what git has to say
    comes for each project by itself. Where git says nothing, the reason stands below the project. While one looks at the page, it
    looks again every few seconds.
- Chat: one reading column. Your messages sit in a bubble, replies are plain text under the agent's name, and tool calls
  and delegated work are single quiet lines that open for details.
  - Under each of your messages, and under each reply once it has ended, a quiet row says when that was: "3 minutes ago", and
    after a week the date. The tip over it has the day and the time of day in full. Beside it a button copies the message, or the
    last text of the reply as the agent wrote it. No row is always there: it fades in while the pointer is on its message or reply,
    or on the row itself, or the focus is in the row, and fades out after that. In the empty space beside your message it does not
    show. It stands in the space between the two, so nothing moves.
  - The pencil in the row of a message puts its words and pictures back into the message box, which says so and what goes when it is
    sent: all that came after it stands dimmed until then, and its row stays. The files stay as they are. Sending puts the new
    message in the place of the old one, and whom you have chosen in the box answers it. Esc in the box, its cross and a second
    press on the pencil end it: nothing has changed, and what stood in the box before is there again. It waits when you go to
    another chat, but not for the next start of the window, which knows only what stood in the box before. If another window goes
    back behind the message, its words come before what stood there. A line above the box says how many of the pictures are no
    longer kept.
  - The fork begins a new chat and shows it: under a reply with all up to there and an empty box, under a message with all before it
    and the message in the box, not sent yet. Under your first message that is only the box. The files are the same for both chats.
    The new one says where it "Goes on from", and a click on that name opens the other chat, as long as it is there.
  - The curved arrow under your message goes back to before it. It asks first: the message and all that came after it are gone for
    good, and its words and pictures come into the message box, before what you have written there. What you were editing of one of
    these messages stays in the box as well.
  - Going back can also put the files back as they were before that message, with a switch in the question that is on. The question
    names each file with what happens to it. Only a file that still is, letter for letter, as our tools have left it is put back.
    One that somebody else has changed since stays as it is, and so does one that is too large, may hold keys, is out of reach or
    was not kept; each has its reason beside it. What was new is deleted, what was deleted comes back, and what was moved goes back
    to its place. A folder that our tools have made for a file goes as well, if nothing is left in it. What a command has changed
    stays, for nobody knows what that was. A file that is as it was before the message already leaves the list of changes, also when
    none is put back, and when a message is edited.
  - The files are looked at once more when you press. If one cannot be written, a line above the message box names it. It asks for
    no approval, not in "Workspace read" either, for it is you who pressed the button.
  - While an agent works in the chat or waits for you, its arrows and pencils are dimmed: "Stop the agent first". The pencil of the
    message you are editing already is not, for it ends that. The fork works all the same. A second quick press on any of them means
    nothing more, and neither does a second Enter. The pane of a helper has no such rows.
  - While you are at its end it follows what comes, and 40 pixels stay free above the message box, below the last block or, if there
    is one, below the line at work or the row under a reply. Scrolled up, it stays where you read and goes on behind the message box,
    right up to its edge. Its scroll bar goes down past the box, and the wheel scrolls it over the box as well, unless the text in the
    box can scroll.
  - Scrolled up, a round button above the message box leads back to the end. While an agent works three dots move in it, in the
    colour of that agent as in the chat, and else, and always under the mouse, it has an arrow. While an agent works the arrow has the
    colour of the dots. A blue mark on it says that an answer has come since, until you are at the end.
    The dots hop one after the other, as those in the chat do. They stand still where Windows shows no animations.
    A press on it, or the End key, glides to the end in 0.3 s, from far up beginning one view before it, and goes to where the end is
    by then. The wheel, the bar, a key or a press in the chat ends that where it is. The button fades in and out.
  - An agent can show a picture of the project or a trusted folder in a reply or a proposed plan with
    `![Desert](design/desert.png)`: as large as one of a message, in its place, its name below it. Several stand in a row, each
    at most 214 wide. It is the file as it is when the reply comes into view, and is read anew when you come back to the chat.
    The paths of a helper begin in its own folder. One that cannot be shown says why.
  - One from the web loads by itself in Autopilot or from a site allowed in this chat, and else only with Show. A long address, one
    with a sign-in and one that may hold a key always wait for that and are seen whole before. In what a command has shown, Autopilot
    loads none: each waits for Show with its whole address, but for one from an allowed site. What has loaded is kept with the
    chat, up to 64 MB. Nothing of a chat from before the runner was started asks a site by itself.
  - Your pictures stand above your message. Those that a step brought stand small at the right end of its line, also when steps are put
    together: three at most, then "+2". A click on one opens it over the window. Opened, the step has them large.
  - A click on a picture opens it over the window, never larger than it is. One that is too large for the window is shown whole, and
    after a click on it in its own size, to scroll in. The arrows lead through the others of that message or step. Esc, the cross and
    a click beside it close it.
- Command output and tool calls open inside the chat, under their own line. No step opens by itself: one that failed says so in orange
  and stays folded until you open it. What waits for you is not in the chat yet, and what you deny stays there in grey, "denied".
  - The steps between two texts of an agent are one folded line. While they are the last, they are in the line at work. A single
    step says what it was, two or more what was done, with the lines changed and the time:
    "Edited 2 files, ran 3 commands +41 −8 1 min 12 s". What changed files comes first, then the worktrees that were made or deleted,
    commands, what was read, how often the output of a background task was read, "read output 8 times", and the servers used; where there is
    no room, servers are cut first. When the last step failed, the line says so in orange and stays folded. Opened, it has each step as a
    line of its own, a failed one in orange and folded as well. One tool used several times in a row is one line there, "3 times", and so is
    the output of one background task; of two tasks it is two lines. A worktree is named, "Made worktree csv-crate"; several in a row are
    "Made 2 worktrees" and open into a line for each, and so are those deleted. One where that failed is not counted among them. If nothing
    was done but to read the output of one task, the folded line names it, "Read the output of Starting the app 3 times", and opens straight
    into each reading if nothing came between them. The only step of the line at work, while it runs, is said by that line already: opened,
    it has its command and output right below it, and no line of its own in between.
  - Never put together are a question, a plan, a pipeline, a command in the background and a helper that is not done: each stands
    alone and divides the steps around it. To read the output of that command is a step like any other.
  - Helpers that are done do not fill the chat. From the second on they fold into the grey line of the steps around them, which begins with
    them: "Delegated 12 tasks to Codex, explored 8 files 1 min 4 s", or "Delegated 12 tasks" if they were given to several agents. Its time
    goes from the beginning of the first to the end of the last, for they work at the same time. Opened, it has each of them as a line of
    its own, which leads to its work. A single one keeps its line, also between other steps. One that still works, waits for you, has failed
    or was stopped keeps its own line, is always seen and divides what is done above it from what is done below. Once it is done, it goes in
    as well and both sides become one line, open if one of them was. One in the background keeps "Started" until it is done.
- A background task that has woken its agent has a quiet line where a message would stand: the words of its agent for the command, or
  the command if there are none, "has ended" with the tests, or with the exit code if that was not 0, and the time; or the line that it
  has printed. The command is seen under the pointer as well. A click opens its output. The agent goes on below it under its name.
  - What an agent was not told stands at the end of the chat: "Claude Code hasn't been told", with the reason in orange if it is not
    that you have pressed Stop. "Tell it now" tells it, and so does your next message. As long as its account is at the limit, signed
    out or gone, the button names another one of the same agent that is free.
  - After 20 turns that began by themselves the chat says so and waits. "Go on" lets the agent go on up to 20 more times.
- A message that an agent has planned stands in such a line as well once it goes, with a clock, its words, "planned by Codex, 3 of 6",
  and all of its words below it at a click. Under it one can copy it, go back to before it or begin another chat there, but not edit
  it. What you have planned stands in your bubble.
- In the middle of a turn such a line, that of a background task or a helper, a message of another chat or of a helper, and your own
  message stand as close to the step above them as two steps stand to each other. What another agent is told later keeps the room for
  the time and the buttons of the reply.
- Message box: attach, agent with model and effort, send; Stop while an agent works or waits for your answer, and beside
  Send once you type. Under it, the project, the account, the mode and the tools that are on. The last one opens a small
  menu with the server switches. Autopilot is orange for as long as it is on.
  - Pictures come by the plus, by pasting and by dropping them. They stand above your text, each with a cross; a click opens one.
    After three rows they scroll. What is not PNG, JPEG, GIF or WebP is left out, and a line above the box says so.
    The box takes 20 pictures at most, and 45 MB of them, also while a message is changed in it: what is over is left out, and the line
    says "20 pictures at most".
  - Beside the plus stands "This model can't see pictures" while there are some and the chosen model is known to see none. The
    message can be sent all the same.
  - From the click on the plus, a paste or a drop until each picture is there, was refused or the choice was called off, the box stays
    with its message: Enter, Ctrl+Enter, Up, Down, Esc, the cross and "Don't send" do nothing, not later by themselves either, Send is
    dim, and the box says "Choosing pictures" or "Preparing 2 pictures". You can go on typing and leave the chat; the picture stays
    with the message for which it was chosen.
  - What goes is what stood in the box at Enter. What you type before the runner has taken it stays in the box, with the caret where it
    was, and Ctrl+Z then goes through that alone and does not bring the message back. If the message is refused or taken back, all of it
    is still there.
  - Before a message with pictures is in the chat, the runner looks at them. That can take seconds: "Preparing 2 pictures". Stop
    gives you the message back.
  - What the runner refuses in a chat stands in orange above the box until you close it, and what you wrote stays in the box. A
    refused picture has an orange edge. Here as everywhere the runner says what happened and i18n has the sentence for it, without
    backticks around a path or a name.
  - While an agent works, Enter and the button Send put a message into the queue: rows above the box, and above an approval, a question
    or a plan. Each says when it goes, "when Claude Code is done", and to whom. They go in the order in which you sent them, and 50 can
    wait. Those that stand one after the other for the same agent, account, model and effort go together, in one turn: each stands in the
    chat as a message of its own, and the agent answers below the last. A command goes alone, and so does what was planned for a time.
    Together they are no longer than one message may be and have no more than 20 pictures: what does not fit waits for the next turn. The
    agent is told them apart, and that the later one counts where two contradict each other. The arrow of a row sends that one alone,
    also if it steers and the agent is done before it reads it. While an agent works, those whose arrow you pressed go before all that
    only wait, in the order in which you pressed them, and behind what the agent still gets in its turn. Each has the time at which you
    sent it.
  - Pictures from earlier in the chat go along only as far as the new messages leave room for them, in number and in size. A message
    that waits from an older version with more than 20 stays, says so and lets the others pass. If the runner refuses what you have
    changed in a message that waits, that goes back as it was, and what you wrote is in the box.
  - Ctrl+Enter steers: the message stands in the chat at once, below what the agent does, and says "Claude Code hasn't read this yet".
    The agent gets it at once: if it waits for a command, for a task or for a helper, that goes on in the background, and the step says
    so. Stop in that turn ends such a command. Only a script in a page or on the computer, a command of the project, a tool of a server and
    a search or a page of the web are waited for, as is your answer while something is asked, and the line names it: "Claude Code reads
    this when the script in the page is over". It comes before the queue, or begins the next turn if the agent is done first. Then that
    line goes, and the agent goes on below under its name. The cornered arrow in a row, "Steer", does the same with one from the queue.
    So does Ctrl+Enter while nothing but blanks is in the box: it presses the arrow of the first row that has one, and again for the next.
    Planned messages are passed over, also one that was missed. The tip of the arrow that the key would press names it: "Steer, Ctrl+Enter".
  - Where nothing can be steered, Ctrl+Enter does what Enter does, and a row has no such arrow: for another agent or model, for a
    command, and when no agent works. While an approval, a question or a plan waits, Ctrl+Enter belongs to it, also with words in the
    box. "Ctrl+Enter to steer" stands beside the clock once something is in the box, but in none of these cases, nor without room for it.
  - The pencil puts a message that waits or is not read yet into the box to change it, as the Up key does; what you had typed there
    comes back once it is sent. Meanwhile it is in neither row nor chat, and what waits behind it goes only once it is sent, put back or
    removed; what stands before it goes on. Enter puts it back where it was, and Ctrl+Enter steers it. Its cross and Esc put it back as it
    was, and so does closing the window. The cross in the row or below the message removes it. If the agent was faster, the message stays in
    the chat and your box as it is. As long as nobody can say which of you was, it says "asking if Claude Code has it", which can last until
    the agent is done. If you have written something else by then, or are in another chat, the message stays where it was.
  - The Up key, with the caret in the first line of the box, goes back through one row: what you are writing, then the messages that wait,
    the last one first, then those that you have sent in this chat, the newest first. Down, in the last line, goes forward again, and what
    you were writing is there as it was. One that waits is that message itself, as with the pencil. One that was sent is a copy: "Sent
    before. Enter sends it again as a new message." Its pictures come along, and one that is no longer kept is named by its number. What was
    planned for a time is not in the row, before it goes or after. In a new chat there is nothing to go back to.
  - "Don't send" beside the cross takes a message that waits, or that the agent has not read yet, back for good; to send it with nothing in
    it does the same. The Up key still finds it among those that were sent. If the agent was faster, it says so and the message stays.
  - After Stop, an error or a limit nothing goes by itself: the rows stay and say "not sent", what was not read leaves the chat for a row
    of its own, and a straight arrow sends one. What you put back while the runner is gone stands in its row as well, and the next
    runner gets it.
  - While the pointer is on the rows, one that goes leaves its place empty, so that you never press what has moved there.
  - The clock beside the plus is there once something is in the box. It sends the message in an hour, tomorrow at 9:00, or on a day and
    at a time that you choose from lists, once or again and again: every day, every weekday, every 2 hours, every hour, every 30 or every
    10 minutes. What is over is grey. If the time goes by while you choose, that is said in orange, and nothing is sent.
  - Planned messages stand in rows below those that wait, the next one first: "today at 18:30", "every weekday at 9:00, next tomorrow".
    While no agent works, an arrow sends one now; of a series that is one more. The pencil puts it into the box, and sending it keeps
    its time, unless you choose another one with the clock. If you have written something else before it is there, it stays in its row.
    If you close the window meanwhile, it is planned as it was, and the next window has it in the box as you left it, but for pictures
    that you had added. If it has been sent by the time you send it or open the window again, or is gone with a part of the chat, your
    words stay in the box as a new message. The cross removes it, or stops the series.
  - One that was missed says "was for today at 9:00, not sent" and waits for the arrow in a row of its own, and what repeats goes on in
    its row below. Where there is little room the words are cut, and of what repeats goes first when it is next.
  - `@` lists files and folders of the project and of its trusted folders above the box, the best match first, each with its folder.
    Before a letter is typed it has what was changed in this chat and what lies at the top of the project. Enter, Tab or a click
    takes one, Esc closes the list until the next `@`. What the ignore files of the project leave out is not listed.
  - What was taken stands in blue in the box and in the chat, where a click opens the file; a folder ends with a slash and is no
    link. A path with a space in it stands in quotes. One typed by hand is blue as well, if it has a slash or an ending: `@anna` is
    no path, and a file `LICENSE` is written `@./LICENSE`. The agent gets the path and reads the file itself.
  - The project can be chosen in a new chat only, from your projects or as a new folder. After that it has no arrow.
  - Beside it a new chat chooses where it works: in the project, or in a new worktree, which is a copy with a branch of its own from the
    commit that the project is at. The menu says what is not in it: your uncommitted files, and what git ignores, such as `.env`. A
    project without git has no such choice, one without a commit says that it needs one. What was chosen is chosen for the next new
    chat of the project. After that the branch stands there without an arrow, and in the project's folder nothing.
  - The menu of the account lists those of the chosen agent, each with how much is used or left in grey, "71% used" or "$8.42 left".
    One at its limit says when it is back instead, or only "at its limit" if that is not known, and can still be chosen. If its
    money has run out, it says how much there is. One that cannot work says so in orange, "Signed out", "Key refused", "No key" or
    "Not installed", and leads to its page in the agent menu, where it can be helped.
  - The account under the box says in orange when it gets short: from 90 percent on "Work · 92% used", with little money "Main ·
    $0.42 left", at its limit when it is back. If only the numbers say that the plan is used up, and extra usage or credits are
    left, the work goes on with those, and it says how much there is: "Work · $16.80 left". Once a turn was refused all the same,
    they do not help, and it says when it is back. Only the limits count that hold for the chosen model.
- Agent menu: one narrow list with a search, the models you used last, then the agents. Picking an agent shows its models
  in the same small space, with the account at the top and effort at the bottom. Search covers every model and account.
  - The menu of the account at the top says the same of each account as the one under the message box. No model is chosen there yet,
    so only the limits of the whole account count.
  - One model is ticked, and the effort is that of this model. A click on a model or an effort takes it and closes the menu. Another
    account at the top only shows its models until then. The efforts we know are written Low, Medium, High, Extra high, Max and
    Persistent, all others as they are.
  - An API that lists no models has a field for the name in place of the search. Below it stand what you type, the model its chats
    start with, and those you typed before. What you type has the tick at once, so its effort can be given too before Enter or a
    click takes both. If the models of an API you added name no efforts, you type the effort as well, or leave it.
  - If an account cannot say which models it has, the reason stands in their place with what helps: "Sign in", "Replace key",
    "Add key", "How to install" or "Try again".
  - At a limit the time stands above the models, which are grey then; if only one model is used up, it stands beside that one. You
    can choose them all the same. Here, in the search and under "Try again" it is the same whether a turn has met the limit or only
    the numbers say so.
- A menu has the width it is drawn with. Those that list accounts or projects grow for a long line, to 320 at most. A long name is
  cut, a time never. A menu is as tall as the window has room for; then its lines scroll, while its heading, its search and a last
  line of its own, such as "Add project", "Manage accounts" or "Effort", stay in view.
- Approval: one row above the message box with what is asked, Deny and Allow. Ctrl+Enter allows once, and for a message to
  another chat the message and its answer; Enter always belongs to the message box.
  - You always see all of it before you allow it: the row grows for what is sent to a server's tool, and an edit opens
    in the changes pane, its file marked "not applied yet" until the change is made. A long command stands folded to its
    first two lines and its last line, with a quiet "Show 9 more lines" control between them, so what it does at the end
    is seen without scrolling. The control opens the lines between; the row takes at most half the window, then its text
    scrolls while Deny and Allow stay in view. Only of texts of more than 16 MB together the row says how much is left
    out, and they can be allowed all the same.
  - When a helper asks, the row names it as its list does: "routes · DeepSeek". Questions of several come one at a time, with how many
    wait behind: "2 more wait".
  - The arrow beside Allow names what else you can allow in this chat: exactly this command, this file, this tool, or all
    of a server's tools. For a file outside the workspace it also offers "Trust this folder", for a web page its site, for a
    search all web searches. What is asked for each time anew has no arrow, such as a message that an agent wants to send itself later.
  - Long words of such a message go below the buttons, over the whole width, and how often it goes and when for the last time stands
    under them.
- Question of an agent: a card in the place of an approval, with the answers to choose from and a line for your own words, which
  grows up to six lines. A circle is for one answer, a square for several, and nothing is chosen beforehand.
  - Several questions come one at a time, "2 of 3", and the arrows lead back and forth. Skip leaves one out; the cross closes them
    all, as Esc does in the card. The agent is told either. Ctrl+Enter answers; Enter makes a new line in your own words.
  - The card takes at most half the window. Then the question and its answers scroll together, while "2 of 3" with its arrows, the
    cross, your own words and the buttons stay in view. The chat stays scrolled to its end, so that its last line stands above the
    card.
  - What you answered stays in the chat as a plain card with a thin border: each question small and grey, your answer below it, no line
    "Asked" above and no ground of its own. It does not fold when the turn is over. A question is cut after two lines and opens with a
    press; an answer is never cut. What you left out says "Not answered", and questions that you closed "Closed without an answer".
- Plan that waits for your yes: a card in the place of an approval, with its title, the plan and a line "Or say what should be
  different". In "Workspace read" the button says "Start and allow edits" and sets the chat to "Workspace write"; behind its arrow
  stands "Start and ask before each edit". In the other modes it says "Start", and with words in the line "Send back". Ctrl+Enter
  presses it; Enter makes a new line. The cross, and Esc in the card, close it without an answer, and the agent is told so.
  - If you change the mode while the card is there, the button says what it does then. As with an approval, a press that comes right
    after the card, or right after such a change, does not count.
  - The card takes at most half the window. Then the plan scrolls while its title, the line and the button stay in view.
  - Afterwards the chat has "Planned" with the title and "approved", "sent back" or "closed without an answer", and "stopped" if you
    pressed Stop. The approved plan is open while the turn goes on. Opened, one that was sent back has your words under it.
- Plan of an agent: right above the line at work while it works, open, the step at work brighter than the others and those not begun with
  a dashed circle. Its headline is one sentence of the agent on what it does; without one it says "Plan". Open, it stands in the thin
  frame of the answers that you have given an agent, so that it is not taken for one more step. Between the parts of a reply are 12
  pixels, and 16 above and below this frame. Of more than eight steps you see the
  last one done, the one at work and the next three, between "Show earlier" and "Show more", each with the number hidden there. When the
  turn is over, the plan folds where it was last changed, into a line without a frame: "Plan 5 of 5 done", or "Plan 2 of 4 done" if the
  turn broke off. Opened then, it has its frame again and shows all its steps, and the one at which the agent stopped has a circle with a pause in it.
- A turn that broke off says why at its end, in one orange row with "Try again". Before that button stands what mends the reason:
  "Sign in", "Replace key", "Add key" or "How to install". Only the last turn of a chat has the buttons. What has no room in the row is
  read under the pointer or the focus.
  - "Try again" goes with what the message box shows. If you choose another agent or account there, the button names it: "Try again
    with Codex".
  - At a limit the row says which account it is, which model if only that one is used up, and when it is back, as far as the agent
    tells. The button then offers the next account or agent that is free: "Try again with Work". If there is none, or the limit is
    over, it says "Try again".
  - A turn that you stopped has a grey line with "Try again" instead.
- **Nothing jumps while an agent works.** One line says what it does now, from the message you send to the end of the turn: "Thinking",
  "Running cargo test", "Reading a.rs", "Writing". It is always the last in the chat, below the plan. It never goes or moves, only its
  words change. Three dots in the colour of the agent move before it, and stand still for a person who wants less motion.
  - After its words it says how many steps the agent has made since its last text or your message, from the second on, and how long that
    has taken, after three seconds: "Checking the whole workspace for warnings 15 steps 1 min 39 s". A click shows the steps below it,
    as folded steps are shown, and more come there as they begin. Without steps the time is that of what it says.
  - When a text comes, the steps before it fold into the grey line above that text, and the count begins anew.
  - Whenever steps leave this line for the grey one, they are folded there, also those that you had opened, whatever the reason is:
    a text, an approval, a question, a plan to accept, a summary of the chat or the end of the turn. This goes before "What you have
    opened stays open", which holds for what you open in the grey line itself. The view never follows a step to
    another line: at its end a chat stays at its end, and anywhere else the topmost row in view that is still there stays where it was,
    if need be with room above the first line or below the last until more comes or you scroll.
  - A thought that you have opened in a line of its own opens no other line. When it goes into a folded one, that one stays folded,
    and the thought keeps its own line with its words next to it until you open the other.
  - What always stands alone, such as a helper or a command in the background, has its line above this one. It is not counted, and
    the count goes on over it. Helpers that are done are one line there, and the steps join it once a text follows.
  - While a question or an approval waits and nothing else runs, the steps so far are in the grey line above it, and in
    the line at work again afterwards, open only if you have opened the grey line meanwhile.
  - A command says what it does in the words that its agent has written for it, "Checking the whole workspace for warnings", while it runs
    and in the line of its step afterwards. The command itself is seen once the step is opened, and in its place where the agent has
    written nothing. A line about a background task names it in the same words: "Read the output of Checking the whole workspace",
    "Stopped Checking the whole workspace". In an approval the command comes first, for what an agent says of it is no proof.
  - Several steps at once are this one line as well. It names the one that has run longest. A click shows them all, and what one of them
    prints.
  - What takes less than half a second is not told in it, and only counts in the line of those that are done.
  - An agent's commands and edits run one at a time, so the line tells only of the one whose turn it is, and not of those that wait
    behind it. While it needs your yes it does not run and is not told of either. Its time begins with your yes, or with its turn.
  - A script in the browser leads from this line to its page, and has no time while you have that page. When it asks you to do something
    there, its step stands in its own place with what it asks, and the line comes back when you are done.
  - At the end of the turn what stands under a reply takes its place, as high as it was, and gives the sum of the whole turn: "15 steps
    +41 −8 1 min 39 s". A question, an approval, "No answer yet" and the
    reason why a turn has ended take its place as well. In a narrow window the sum gives way to a long reason, and a turn without a
    step has none.
  - Two seconds after the last of a text it says "Thinking" again, for what an agent calls next can take a minute to write.
  - It stands close below a text, and nothing is kept free there for the steps that follow. In a chat that fills the window their line
    pushes the text up, and this one stays where it is; in a shorter one it goes down by one row.
  - Whatever the reason for the end of a turn is, its row is as high as the line was, and what stands under a reply is beside its buttons.
  - Steps that you have opened while they run stay in this list until the last of them is over, and are opened nowhere else until then.
  - Only what an agent writes, and what needs you, moves the text up. What you have opened stays open.
  - If the agent tells its thoughts, all of them stand above it in grey and grow downwards, without a scroll of their own. A press
    on their words folds them for the rest of the turn, and so does one on this line as long as it has no steps to show.
    In a chat that does not fill the window yet they push this line and the plan down as they grow,
    as text does.
  - Then a line in their place says "Thought" with the time, and they fold into it gently and by themselves, but for one that you opened. A press opens all of it,
    which looks as it did while it came. After Stop it says "stopped" too. Without words nothing stays behind.
  - What Claude Code writes to you between two steps is no thought, though it comes as one: it stands in the chat as text. Claude Code
    marks it with `"thinking_display":"updates"`.
  - Thoughts divide no steps that are put together in one line, and that line does not name them. Opened, it shows them in their place.
- A model that does not answer: a line in place of the step at work, "No answer yet", with when it is asked again and which attempt
  that is, as far as the agent tells. It goes with the next step. Once there are steps since the last text, the line at work says it
  itself, as it does while the agent sums up the older part of the chat: they stay in it, and what you have opened stays open.
- Windows tells you when an agent is done, has a question or a plan, needs your yes or has stopped, unless you have that chat before
  you: which agent, which chat of which project, and the first words. A click opens the chat, and once you see it the notice is gone.
  Under General you can have only those that need you, or none.
  - A notice that needs you stays on the screen until you press it or close it, or until it is over: the question is answered or withdrawn,
    the next turn begins, the chat is deleted or the runner ends. Its button opens the chat, as a press on the notice does, and closing it answers
    nothing. One that an agent is done goes by itself. On a Mac an app cannot ask for a single notice to stay: there all of them do if you
    choose so for simpleharness in the system's settings.
  - A question that came while you had its chat before you brings its notice once you have left the chat for three seconds without an
    answer, and so each time that you look at it and leave again. If you stay in the chat and do not answer for a minute, the notice comes as
    well, once for each question, for you may have left the computer.
  - You have a chat before you while its window shows it and is in front. Nothing comes for a turn that you stopped, for a helper that
    is done, for a command in the background, though for the turn that begins when it ends, and while a message that waits begins the next turn at once. A question of a helper
    to you comes, for the work stands still until you answer it, but not one to its agent. An agent that stopped by itself is one that needs you.
  - If the chat is compacted right after a turn, the notice of that turn comes once this is over. An agent that could not do it after your
    `/compact` is one that needs you. If the app wanted it, the notice stays that of the turn.
  - A chat has one notice at most, and a newer one takes its place, but what is only done does not push away one that still
    needs you. It goes as well when the question is answered in any window, when the next turn begins, when a goal that
    stood still goes on and when the chat is deleted.
    When the runner ends, a notice that something is done stays there, and one that needs you goes, also that an agent has stopped.
    If it crashes, they all stay. The next one takes away those that no longer hold: every question, for its turn was broken off. That an
    agent has stopped still holds, so that notice stays, does not come again, and goes as it would have before.
  - The runner sends them, so they come with the window closed too. A click has Windows start the app with an address,
    `simpleharness://chat/12`, or `simpleharness://chat/12/on/<id>` for a chat of another computer. A window that is open takes it and comes to the front, else the app opens one. Whatever stands in such
    an address, it opens a chat and nothing else. If the chat is no longer there, the window stays as it was.
  - For this the app writes its name, its symbol and the address into the part of the registry that is yours alone, each time that it
    opens from another place. If Windows takes no notice, since you have switched them off there, one line in the log says so.
- Details: cards in the body of the chat, to the right of its text, one for each section. The sections and their plain rows follow Claude
  Code; there are no switches in them. They show once a chat has started, also together with the side pane, and a card appears only when it
  has something to show. Their button in the title bar hides them; a line above the message box then says how many files changed, unless
  the changes are in front in the side pane.
  - They stand beside the text as long as 440 is left for it. When the window or the side pane leaves less, they go away and their button
    turns off, and they come back by themselves when there is room again. Until then the button brings them over the chat for a moment, until
    you choose something in them or press beside them. They end above the message box and scroll.
- Instructions: where a project has no `AGENTS.md`, "Add" in the details puts a request for one into the message box, after what
  you have written there, and not a second time while it still stands there. Nothing is sent until you do it.
- Long cards: Helpers, Background tasks and MCP servers show three entries, then "Show more" with the number hidden, and
  "Show less" once opened. Entries that are running, failed or need you come first. The list on top of a pane shows six.
- Helpers: who waits for you stands first, then who has met a limit, those at work, those that wait for their agent, which keep
  their place among the six, those that wait for a place, and what is over. One that waits for you gives its chat the orange dot. One that has stopped has "Go on" where the others have "Stop".
  "Stop" in the message box ends all of them, also when their agent has ended its turn: the box then says "3 helpers are working".
- Presses in rows that move: "Stop", "Go on", the menu of a branch and what opens a helper take no press in the first half second in
  which their row stands where it does, and none that was begun before. So nobody stops another helper than the one they have read.
- A worktree: its branch stands in Environment with what is on it and nowhere else, and above the task of a helper in its pane. Files that
  are not committed stand beside the commits, "2 commits, 7 files not committed", and where only one of the two has room it is the files. It
  opens a menu with the folder, its path and "Remove worktree", which is grey while somebody works in it. If the folder is gone, the chat
  can still be read, and "Restore" makes it again from its branch. One that you have removed yourself says "removed", and has "Restore" in
  its menu.
  - Below that branch stand the worktrees that agents of the chat have made beside it, "csv-crate · worktree", each with
    the same menu. Three are named, the newest first, but one whose folder is gone before the others, and then "Show more". The first
    branch is always the one that the chat works on. In the card Helpers one in a worktree says so in place of its agent, which its icon
    shows: "winter · worktree", or the branch if that has another name than the helper, "tests · quoted-commas".
- Code wraps instead of scrolling sideways. A diff shows three lines around each change and folds the rest.
- Code has five quiet colours by its language, in replies, files and changes. What a command prints keeps its own.
- Side pane: stands beside the chat and holds what needs room, each thing in a tab. Opening something again leads to its tab. The step that
  opened it is marked in the chat. There is no pin: one tab is in front at a time.
  - The plus opens a terminal, the changes, a page of the browser, the helpers and the background tasks. It leaves out what is empty; the
    terminal and the browser are always there. An empty side pane shows the same list, and only its button in the title bar opens an empty
    one. Closing the last tab closes it.
  - The tab in front is always in view. The others that do not fit stand in a menu at the arrows, with their number.
  - Its edge is dragged. At first it is 400 wide, and a double click on the edge brings that back. It is never narrower than 320 and leaves
    the chat 440. The width is kept for all chats, the tabs for each one.
  - The cross of the pane and its button in the title bar only put it away: a terminal, a page and what runs in them go on.
- Terminal: a real one in the side pane, one for each chat, in the folder of the chat. Opened in a new chat it begins that chat, and what is
  written stays in the message box. It ends with the window and with the runner, and its tab is not there after a restart; if the window closes
  and all goes on, what runs in it becomes a background task. The cross on its tab ends it, and asks
  first if something still runs. Agents of the chat can read it, which stands above it. Before they type they ask each time, but not in Autopilot. While one
  types a line says so, and after "Take over" none does until you give it back.
  - Once something has run for two seconds, "Run in background" above it makes one background task of what runs, and the terminal begins anew in
    the same folder and stays in front; the background tasks get a tab behind it with a blue dot. The question at the cross offers the same with
    "Close and run in background", before "Keep open" and "Close and end it": then the terminal closes, and the new task is in front.
  - The task is named by its command, with "You" in place of an agent, and what was printed before belongs to its output. You can read and stop
    it, but not type into it. Agents can only read it. It wakes nobody when it ends.
  - While it runs, "Open in terminal" above its output brings it back into the terminal, with its screen and the keyboard, and that tab comes to
    the front, opened again if it was closed. If something runs there by then, the two change places; a terminal in which nothing runs is closed
    for it.
- Narrow window: the details go first, then the sidebar closes to its button in the title bar. Where 440 for the chat and 320 for the side
  pane do not fit beside each other, below 784 without the sidebar, the side pane lies over the chat, and a press beside it puts it away. The
  buttons in the title bar bring sidebar and details back for a moment: where one has no place it lies over the page at its side, until you
  have chosen something in it or press beside it.
- Wheel: hold it down and move the pointer away, and what is under it scrolls that way, faster the farther you are, until you let go
  or press Esc. Only dialogs, menus and text fields do not.

| Card | Shows | A click opens |
|---|---|---|
| Environment | folder, trusted folders, git branch, instructions (`AGENTS.md`) | the project's settings, or the file |
| Changes | lines added and removed in this chat | the changes, in the side pane |
| Context | how full the context is of the agent in the message box, orange when it is nearly full | the numbers for each agent, in the card itself |
| Usage | how much is used of the account in the message box, or how much money is left, orange when it gets short | all its limits, extra usage, credits and money, in the card itself; a line there leads to Usage in Settings |
| Helpers | subtasks handed to another agent, with their time | the helpers, in the side pane |
| Background tasks | commands running in the background, with their time | the background tasks, in the side pane |
| MCP servers | the servers that are on, and "Sign in" or "Reconnect" when one needs it | MCP servers in Settings |

Context needs how much an agent's conversation holds, and how much its model takes. All of them tell the first while they work.
Codex and DeepSeek tell the second in their list of models, Claude Code only at the end of its first turn. Until both are known the
card is left out.

Usage shows in its heading the fullest of the limits that hold for the chosen model, and what is left of extra usage or credits, in
orange, once the work goes on with them. If nothing is known of the plan, extra usage stands there in grey. The card is there as long
as something is known of the account, so not for an API that does not say it.

| Tab | Opened from | Shows |
|---|---|---|
| Changes | an edit, the changes card or line, or the plus | the files that still differ, who changed them if known, then the chosen file’s changes |
| File | a file an agent read | the file, read-only |
| Helpers | the helpers card, the plus, or the step that handed work over | the helpers, Stop, then the chosen one's task, steps and answer |
| Background tasks | its card, the plus, the step that started a task, or "Run in background" at the terminal | the commands, Stop, then the chosen one's output |
| Page | an address, the row Browser, the plus, or the step of an agent | the page, below its address and who may work in it |
| Terminal | the plus, or "Open in terminal" at a background task that came from it | the shell in the folder of the chat |

Every tab with more than one thing in it works the same way: pick on top, see it below.

### Web

`web_search` is the search that Claude Code and Codex have themselves, for every agent, with an account that is signed in. Which
one does it can be chosen in the settings. `web_fetch` uses a headless Chromium: the Edge that comes with Windows, or Chrome. It
starts when it is first needed, has a new empty profile without your sign-ins and cookies, and ends when it has had nothing to do
for a while. The `browser` tool uses the same one, and its pages stay open between two calls of a chat.

### Computer use

`computer` lets an agent work in the apps on your computer, on Windows and on a Mac. It is off until you switch it on. What it does and when it asks is in `docs/tools/computer.md`.

- The agent writes a short script that works on one app's window, and gets back what has changed. So one call does many steps. DeepSeek's
  harness has the same built in, Codex works much like it as far as reports of its users show, and OpenAI recommends it for its own API.
- It sees the controls of the window as text and a picture of it. A model without sight works with the text, and an app that tells Windows
  nothing of its controls with the picture.
- The script and all that touches other windows run in a program of its own, `simpleharness-hands.exe`, beside the runner, and on a Mac `simpleharness-hands` in the app. An app that hangs
  then does not hold up the runner, and Stop ends it at once. The runner decides what is allowed.
- What shows you where an agent works is drawn by the app, which the runner starts for that once more, as `simpleharness.exe --on-screen`. So it
  is there without a window too, and while it is not, the hands do nothing.
- Neither `simpleharness-hands.exe` nor what draws on the screen starts before an agent calls the tool for the first time.
- Whether it is good enough is measured, not claimed: about ten real tasks, each with the same model in its maker's app and in ours. It is
  done when no model does worse with us.

## Known limits and risks

1. **What keeps Codex to our tools are settings that OpenAI may change.** Before a turn we check that its own tools are off, and
   Codex refuses to start on a setting it does not know. A test looks at the tools it offers, for each new version. The price:
   an update of Codex can stop it in our app until we have adapted.
2. **Commands are not sandboxed.** `run_command` runs in our runner, outside Codex's sandbox. An approved command can do
   anything your user account can, trusted folders or not. In Autopilot only the use of a secret asks, so a wrong step, or an instruction
   hidden in a file or a web page an agent reads, is carried out. The mode menu and Settings say so.
3. **Agents may do worse** without the built-in tools they are tuned for. Keeping our tools close to those in name and
   shape should help.
4. **DeepSeek's thinking mode with tools** has rules of its own for what is sent back. They are built after its documentation, and
   the real model used every tool in one turn of some thirty calls; a task of hours has not been tried.
5. **`web_search` needs an account of Claude Code or Codex.** Search engines do not want automated browsers: of all that were tried
   on 2026-12-22, none could be relied on, and the `robots.txt` of Google excludes its search pages. We do not get around that.
   So somebody with nothing but a DeepSeek key cannot search, and is told what helps. A search service with a key could stand
   beside it one day.
6. CLI flags change between releases, so each agent gets a test that replays recorded output.
7. **An app can mislead the agent that uses it.** What stands in a window can be written by a stranger, and an app has your sign-ins. The agent
   is told that nothing in there is an instruction, and each app asks first, but in Autopilot none does.
8. **Some apps tell Windows nothing of their controls**, probably our own among them, for no version of lurq that we have looked at does.
   There the agent has only the picture and is slower and less exact.

## How we build it

The rules are in `AGENTS.md`. Issues, and the agents that build, review and try them one after the other, are in Multica, each
issue on a branch of its own. You start an issue and merge it. A screen is drawn first with the skill `design`, reviewed by a
fresh agent until you say yes.

Issues that are built at the same time have no file in common, so they merge without conflicts. What they share, types, empty
files and new dependencies, is built before them. Designing can go on in the main folder meanwhile.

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
3. **Build the window** on lurq 0.90. Done when a full task, including an approval and a switch, works in it. Its screens are drawn.
   What the window has to know of the runner stands in `modules/finish-core.md` under "For step 3". The runner itself gets three
   things more: it says when a folder is a whole drive or your user folder, and whether you are signed in to a server, and it stops
   what runs in the chats of a project that you remove.
4. **Add what everyday use still lacks.** Done when each of these has been used by all three agents in a real task. What one sees of
   them is drawn first.
   - **A message while an agent works.** Enter lets it wait above the message box until the agent is done, Ctrl+Enter puts it into the
     chat, and the agent gets it at once: a command or a helper that it waits for goes on in the background. Until then you can still change it or take it back.
   - **A notice of Windows** when an agent is done, has a question or waits for your yes, and you do not have that chat before you. A
     click on it opens the chat. It comes from the runner, so also when the window is closed.
   - **`@` in the message box** finds a file or folder of the project and of its trusted folders and puts its path into the message.
   - **A long chat goes on.** Before the limit of a model is reached, its agent writes the memory of the chat.
     You still see all of the chat, and a line says where that was. Until then such a turn ends with an error.
   - **A plan first.** With `present_plan` an agent shows what it wants to do and waits for your yes. In "Workspace read" that yes
     also lets it begin to write.
   - **`browser`.** Agents open pages, click, type and take screenshots, with the browser that reads pages for them already. It has
     none of your sign-ins.
   - **`web_search`** through the search that Claude Code and Codex have themselves, with an account that is signed in, for risk 5.
     DeepSeek and the others search with it too.
   - The instructions that an MCP server gives for its tools reach every agent.
   - **Messages sent later.** You choose when a message goes, once or again and again, or an agent plans one with `schedule`.
5. **Release it.** Done when somebody who has never seen it installs it on a PC with nothing on it, and works with it.
   - A release build, an installer that needs no administrator, and updates that the app finds itself and installs when you say so.
     - The installer is one MSI for one person, made with WiX. It goes into `%LOCALAPPDATA%\Programs\simpleharness` or a folder that is named
       the first time, and an update stays there and opens the new version. It ends none of our programs: while one runs it changes
       nothing and says so. Whatever goes wrong, the old version is whole or the new one. Removing it leaves chats, keys and settings.
     - All that the app keeps, its chats, settings, sign-ins and cache, lies in one folder: `data` beside `simpleharness.exe`. Under
       General, "Storage" says where that is and how much it holds, and "Move" takes it to another folder or drive. Whoever has data in
       `%LOCALAPPDATA%\simpleharness` from before goes on with it there until they move it. On a Mac it stays in Application Support.
     - A move waits for agents as an update does. Then the app closes and opens again by itself, and shows how far the move is. Nothing
       is copied before that window has said that it is there, nor while the browser of the app still runs in the old folder. After 15
       seconds what is left of that browser is ended. Where another program has a profile in the folder, that one is left alone. If the
       window does not come or something stays, nothing is moved, and the app says so.
     - All of it is copied and compared, and the app closes and opens on the new folder. Meanwhile nothing is written into a database.
       The old folder is deleted last: once a runner has opened the new database and found it to be the one that was copied. If it is
       missing or another one, on Cancel and whatever else goes wrong before that, the app goes on with the old folder, which is whole.
     - What was half copied is cleared away. But if the app goes back after all was in its place, nothing in the new folder is deleted
       any more, for the database there can be somebody else's. The app says that something was left there, with the path.
     - A folder that has something in it gets one of its own inside, `simpleharness\data`, and the whole path is shown first. One on a
       network drive, in the present folder, with the data of another copy, without room or without the right to write is refused, and
       so is one on a drive that keeps nobody out, such as a stick with exFAT. The folder is open only to the person, Windows and its
       administrators, for sign-ins lie in it. An update and a move exclude each other.
     - The data are never moved into a project of the app or a folder that one trusts, by whatever way the path leads there: agents
       work in it, and what a move leaves there would be open to them. Data that lie in one already stay there and are guarded.
     - Before anything is copied, after the wait, the folder is looked at once more. Only what the move has made itself is ever deleted,
       and only in the same folder on the same disk: a drive letter can go to another one. What is left of a move on a drive that is
       away stays closed to agents until it is deleted. Nobody works in the new folder before it is noted that it counts.
     - One small file in `%LOCALAPPDATA%\simpleharness` says where the folder is, so that a new install finds it. If the folder is not
       there, the app says so and never begins with an empty one instead. A folder without a database of the app is taken for none.
       Neither an update nor a removal of the app touches it.
     - A newer version is said in one quiet place, a line above Settings: "Update to 1.1.0". A press says what is new, with "Later" and
       "Update". Nothing is downloaded before that. If agents work, it names their chats, with "Update when done" and "Stop everything
       and update". The line then says "Downloading", "Updates when all is done" or "1.1.0 wasn't installed". It waits for an agent
       that is being installed as well.
     - After an update the window shows by itself, once, what changed in every version since the one that was there before, the newest
       first. With only one there is no number inside. It can be opened again beside the version under General.
     - Under General stands whether it looks once a day and what is sent, with "Look now". While that is off nothing is sent at all.
     - It is the runner that looks, at Shipmap, and only in a copy that the installer has put there. The address, the application and
       our public key stand in one place in the code, and nothing on the computer can name others. Only a package that is signed with
       this key is started. One that was damaged or withdrawn is not, also if that happens while it waits for the agents.
     - A yes holds for the version whose notes were shown. If a newer one comes out before it is installed, nothing is, and the window
       asks anew. What was planned waits from the last look on, and goes if nothing is installed after all.
     - A small program of its own asks Shipmap, so that switching it off ends at once what is still on its way.
     - It is looked at once more right before it is installed. Then window, runner and their programs end. That small program is a copy
       of the runner outside the folder of the app: once the runner has ended it starts the installer, and if that fails, it opens the
       old version again, which says why. The package of the version before lies in `updates\previous` in the folder of the data, for a
       new version that does not start, and has to be byte for byte the one that was signed. One that is not is thrown away. If there
       is none, the update goes on as any other.
     - On a Mac the package is the app in a ZIP, for the chip that it was built for. Only an app that our developer has signed looks for
       updates, and only where it can be replaced: not a build, and not one that macOS runs from a read-only place because it was never
       moved after its download. That small program unpacks the new app beside the old one, compares the signatures and waits until no
       program of the app runs. Then the two change places in one step, so there is never none or half of one. If the new one does not
       open, they change back, and the old one says why.
     - A look that fails by itself says nothing and is tried again an hour later. Pressed by a person, it says why.
     - With that look comes the list of the versions of Claude Code and Codex that were tried, from the branch `versions` on GitHub, once
       a day. If it does not come, the last one stays. While the look is switched off, GitHub is asked for nothing either.
   - It has been tried on a PC without Claude Code, Codex, Git or anything else of ours, and says clearly what is missing.
     - "How to install" shows the command that its maker gives, to copy, and the agent is found by itself once it is there. One that is
       too old says so, with "How to update".
     - Without Git nothing is said of it but to who wants a worktree. Without Edge and Chrome plain pages are read all the same, and the
       browser says what it needs. Without a network each step says so for itself.
   - Every new version of Claude Code and Codex is tried with our tests as soon as it is out, for each can stop us (risks 1 and 6).
     The app says so when it meets one that it was not tried with.
     Such a version is named in grey beside the agent, for it works; one known to break says in orange what does not work.
   - Stop ends the whole tree of programs, and the end of the runner every background task.
   - What Anthropic and OpenAI ask of a program that starts theirs, looked up on 2026-12-24: theirs is not changed, the person signs
     in with their own page, every way to sign in that Claude Code has stays open, and nothing is charged for it. Neither their names
     nor their logos may be part of our name or logo. Showing their logos beside their agents needs their permission.
   - A readme, the licence, and the licences of all that we build on.

## Added to the first version

Decided on 2026-12-25, but for the messages between agents. All are drawn before they are built.

**Computer use:** an agent works in programs on your screen that you have allowed. It is there on Windows since 2026-12-29, on a Mac since 2026-12-30, and is drawn on the page `Computer Use`.

- It asks before it first uses a program, and your yes holds for the whole chat. A switch in the settings turns all of it on; at first it
  is off, for in Autopilot no program asks.
- You see what it does: a cursor of its own with the agent's symbol, also where it presses a control without the real mouse; a frame
  around each window that it uses, only where that window can be seen; a sign at the bottom left that names the agent and the program,
  with Stop. Nothing of this is in the pictures that the agent takes, and none of it takes the focus or a click from the agent.
- It takes your mouse and keyboard only where nothing else works, and the sign says so. Then, and only then, Esc stops it, and it waits
  while you use the PC, for 30 seconds at most.

**A browser in the side pane**, for you and an agent together, with the crate `lurq_browser` and the engine that the
system has: that of Edge on Windows, WebKit on a Mac. It is drawn on the page `Side Pane`.

- An address beginning with `http://` or `https://` is blue as you write it. In your messages, including those waiting or set for
  later, it works as it does in a reply. A server on this PC opens in the pane. Other pages open in your browser, where you are
  signed in. The small button beside such an address opens it in the pane.
- Pages belong to a chat. Servers on this PC and pages that an agent opens are for you and the agents of that chat, without the
  sign-ins of your own pages. All others that you open are yours alone until you let agents in. Yours stay signed in, apart from your
  Edge and Chrome.
- Each chat has one profile of the browser for its servers on this PC and the pages that its agents open, those of its helpers too:
  whoever has signed in on one of them is signed in on the others and on each that is opened later. No two chats share one, also in the
  same project. It stays when the pages are closed, when the app is started again and when the chat is archived, and is deleted with the
  chat. A site can still end a sign-in itself, or give one only until the browser ends.
- A page has the keyboard only once you have pressed or led it there. What it asks stands in a small box over it, and only the page is
  dimmed; what it opens later by itself, such as a list, it opens only while you are in it. One press anywhere else, and you write there.
  F6 leads from the message box to the page, to its address and back, or to the terminal and back if that is in front, and Ctrl+Enter in the
  pane allows nothing in the chat.
- An address that you type stays in its tab as long as it is the same kind of page. From a server on this PC to the web or back it gets a
  tab of its own beside it. A page of a new chat stays as it is, with its sign-ins, when the chat goes into another
  project and when it gets its first message.
- A page that closes itself waits while you have the keyboard in its address, and stays if you send it elsewhere.
- An agent in a page waits while you click, type or scroll there, and for two seconds after it, and as long as the page asks you
  something or has a menu or a list of yours open. "Take over" puts it out until you give the page back. Meanwhile it neither does nor
  reads anything there.
- No agent takes the keyboard from you. While you have it in a field of a page, at a button that you have come to with Tab, or in the
  address, whatever would lead it away waits until you have left that place, also if you pause: a press, a key, a text, closing the page.
  An agent can still look and scroll. If you come back with F6, you are where you had left the page, wherever an agent has been since.
- While an agent does something in a page, what the page asks is refused and told to it. A list, a file dialog or a window that a page
  opens later, after a press of an agent, is not opened either.
- When an agent waits in a page for something that only you can end, the chat says so after a moment as with any question, with the dot
  and the notice of Windows: a question of the page itself comes into sight, or you still have the keyboard there. It takes that back as
  soon as it is no longer what the agent waits for, such as after "Take over".
- What you type into a field for a password or a code gets to no agent, however readable the page makes it. While something stands in
  such a field, an agent gets no picture of it.
- A page of yours is open to agents only for the site where you have let them in. They cannot take it elsewhere, and once it goes there
  they are out.
- Of pages that only you see an agent is told that there are some in this chat, not which or how many. It can ask for one and says why. The
  question stands above the message box, for the page may be behind another tab, and it comes in every mode, also in Autopilot. With
  several pages you choose one; none is chosen at first, and until then "Allow" is dimmed. "Allow" does the same as "You and agents". The
  agent hears of the page only then, and of the others never, and the card says that it does not know yet which page it is. After "Deny" it
  does not ask again in this turn. If the page is closed or goes to another site before you have answered, the question goes, and the agent
  is told only that the page is no longer open. With several pages that one leaves the list. The chat keeps a grey line: "Asked for your
  page" with the site and "allowed", with "denied", or with "closed or at another site by then".
- Each page has a tab of its own among the others of the side pane, with the sign that says who may be in it.
- A page that an agent opens comes to the front beside the chat. It never takes the focus, stays behind the page, the address or the terminal
  in which you have the keyboard, and does not lay itself over the chat in a narrow window: there the step leads to it.
- Closing the tab of a page with its cross while an agent is using it asks first, in the pane: "Close anyway" or "Keep open". If it is
  closed anyway, the agent is told and goes on without the page. The cross of the pane only puts it away, and so does Esc in a narrow window:
  the pages stay, and an agent works on in them.
- For what is yours to do, such as signing in, it asks you and waits. No script of an agent runs in a page of the pane, for it could read
  a password while you type it.
- An agent has two kinds of page and says which it wants: hidden ones of its own, as before, for its checks, and those in the pane for what
  you should see or do. A page in the pane lives in the window and ends with it. The agent is told and goes on.

**Commands and skills by `/`.** At the beginning of a message it opens a menu, as `@` does for files. It is drawn on the page `Chat`.

- What goes with your message stands first: `/plan`, `/review`, the skills of the project and your own, and the files in
  `.claude/commands`. The agent gets a skill itself. With `/plan` it can only read until you say yes, whatever the mode is.
  See [skills](docs/tools/skills.md#picked-with-) and [plans](docs/tools/questions.md#a-plan-that-holds-plan).
- Such a message always begins a turn of its own. While an agent works it waits until that one is done, and is not given to it in the
  middle: a skill that commits is for when the work is done, and after `/plan` a turn cannot do what it could before.
- `/compact`, with words on what to keep if you like, has the chosen agent write the memory of the chat. It does so
  beside its conversation, which stays as it was, with no tool. Then every agent of the chat begins a new conversation that knows this
  memory and what was said since, and nothing else. You keep the whole chat, and a line says that it works, that it is done, or why it
  failed; after that everything is as before.
- All agents do this in our way. Claude Code has a `/compact` of its own, but only if it is started with all of its commands, and Codex has
  one only in its `app-server`, where it takes no words on what to keep.
- What acts right away: a new chat, compacting, the menus of model, mode and usage, the changes, the browser. Names that people know from
  Claude Code and Codex find the same thing here, `/clear` the new chat.
- What acts takes only itself out of the box. With `/new` the other words, pictures and files go along into the new chat, before what stands
  there already. Not while you change a message, for that one would still be sent as it was. `/init` puts words into the box that you can
  still change, and what is not possible now is grey with the reason.

**Commands of your own in JavaScript**, in `.simpleharness/commands` of a project or of your own folder. They are in the same menu. What
they can do is one API for all scripts of the app, also for pipelines and extensions later: `docs/scripts.md`.

- Each says in a manifest what it reads, changes and runs, and can do nothing else.
- Before the first run you see that in our words and allow it, also in Autopilot. One of a project asks again when its code has changed,
  one of your own when it wants more.
- One that you start stands in the chat as your message, drawn as `Commands You Ran`, though it is no turn and no agent is told of it.
  Below it is one folded line, "Ran /name 14 s", with its steps, and below that line what it shows: texts, pictures of the project, texts
  in Markdown like a reply, and paths as links that open the file. If it fails, its reason stands below the last of these, in its own words.
- While it runs, the empty message box says "/name is running".

**Worktrees, and helpers that work side by side**, so that simpleharness can be built in simpleharness.

- A chat works in the project's folder or in a worktree of its own, with a branch of its own. Then its workspace is the worktree, and
  what it would change in the project's folder asks. What holds for one stands in `docs/worktrees.md`.
- An agent gives work to up to six helpers at once, each in a worktree if it changes files, and is told when one is done. A helper can
  take a role from `.claude/agents`, and one for a review can change nothing.
- Stop ends them all. A worktree with work that is committed or merged nowhere is not removed without a word.
- Agents merge with git, as they do today. Scripts that lead many agents are pipelines and stay in version 2.

**Messages between agents:** the agent of one chat writes to that of another, for example to hand over a file or to ask what the other
one is doing, and an agent and its helpers write to each other while they work. Moved into the first version by the user on
2026-12-27, as one thing: there is one way in which the runner carries a message, whoever it is for, so Claude Code, Codex, DeepSeek
and the others all write to each other. What is between chats is drawn on the page `Messages between Chats`; what is between an agent
and its helpers is on the page `Worktrees and Helpers`.

- Four tools, for the chats of one project: `list_chats` says what each is called, which agent it has, what it does and which files it
  holds; `send_message` writes to one, or to a helper; `start_chat` suggests a new chat with a brief; `hold_file` keeps a file for this chat, with a
  reason, until the chat releases it.
- Between an agent and its helpers: none of it asks you, for a helper never may do more than its agent, and none of it counts as your
  word. Stop ends both. Helpers write only to their agent, not to each other.
  - The agent writes to a helper, "@winter" and its words. The helper gets it after its step, and until then "Not read yet" stands
    below. A helper that is done begins again with it. If it never read it, the line says why: "Stopped before it read this", in grey
    after your Stop and else in orange.
  - A helper asks its agent and waits, in grey "waits for Claude Code", for you need do nothing. The question stands in the chat under
    the name of the helper. If the agent waited for that helper, `delegate` answers it with the question, the step says "has a question", and
    after its answer the agent waits for the helper again. If it works on something else, the question waits in a row above the message
    box, "after this step", without a cross.
  - If the agent ends its turn without an answer, a turn begins by itself with the question. If none can begin, the helper is told so and
    goes on alone.
  - A message looks the same as one between chats. Only in the pane of a helper does what its agent writes look like the task.
- A suggested chat is a card with its name, the brief, and the agent, account and mode of the chat that suggests it. "Start chat"
  sets it to work beside this one, and a line with a link to it takes the place of the card. The brief is its first message. After
  "Not now" a grey line with the name stays.
- An agent at work gets a message before its next step, like one of yours. A chat in which nothing runs starts by itself, with its own
  agent, account and mode. One that waits for your answer goes on waiting, and gets the message after it. The sender does not wait: an
  answer comes back as a message.
- A message from another chat is never your word. It allows nothing, and the agent is told who wrote it.
- A message asks you before it is sent, except in Autopilot. You allow this message and its answer, or all between these two chats, in
  both directions. If the other chat may do more than the one that writes, each message asks, also in Autopilot, but for an answer
  that you have already allowed. Otherwise a chat that may only read could have its changes made by another.
- After ten messages between two chats without a word from you, both stop and ask whether they should go on. "Not now" leaves them
  stopped; a message of yours lets that chat go on too. Stop ends the turn of its chat, and the question in both.
- A chat that cannot start, because its account is at its limit or signed out, does not get the message. The sender is told why, and
  the app does not try again by itself. An archived chat is not on the list.
- You see every message, and the two agents as in a group chat. What the agent of this chat writes to another one stands among its own
  words and begins with "@" and the name of that chat. What comes from there stands under the symbol and the name of its agent with the
  name of its chat, and begins with "@" and the name of this one. A press on either name leads to the other chat. A long message is cut
  after eight lines, with "Show more". Below it stands in small letters what became of it, if that is not simply that it was read:
  "Not read yet", or in orange why it was not delivered. These messages are never folded into the steps around them. Your own stay
  where they are, in their bubble at the right.
- A file that a chat holds cannot be changed by another one: the runner refuses it and says who has it, since when and why. For a tool
  of an MCP server it can do so only where the call names the file, and a command is not looked into. A card "Held files" beside the
  chat shows those of all chats of the project, three and then "Show more", with the folder where two have the same name. First come
  those that this chat was refused, then its own.
- A click on a held file says who has it, since when and why, and lets you release it. The chat that held it is told, and each one
  that was refused the file goes on; the question names them. Archiving or deleting a chat releases all that it holds.

**Secrets for commands**, decided by the user on 2026-12-28. Drawn as `Settings Project Secrets`, `Add Secret` and
`Approval With a Secret`.

- A secret has a name, such as `GITHUB_TOKEN`, a value, a few words on what it is for, and belongs to one project or to every project.
  The value is kept in Windows Credential Manager, or in the Keychain on a Mac, is never shown again and can only be replaced.
- Agents see the names and what they are for, never a value. `run_command` and `start_program` name the secrets that a command needs,
  and the runner puts them into the environment of that command alone, under their names.
- A value that turns up in what comes back is blacked out for the agent, the chat, the log and everything that is saved. That is no
  lock: a command that has a secret could change it or send it away. So the first use of each secret in a chat asks, in Autopilot
  too, and the question names it. "Allow in this chat" holds for this secret, not for others.
- What the app tells a model of a chat has no secret in it, neither one of the project nor one for all, also if it was said before the
  secret was added: when an agent joins or has lost its session, for the judge of a goal, for a helper and back from it, for another
  chat, in the list of planned messages, and for a command of one's own that reads the chat. If the secrets cannot be read, that is not
  sent, and it says why. A helper that waits for its place gets its task without those that were added meanwhile. What the person writes
  goes to the agent that they write to as it is, but not to another one that tries it again, and the chat shows and keeps it as they
  wrote it. What they write after a command of their own in JavaScript goes to the command as it is, and stands in the chat and its title
  with `[hidden]`; if the secrets cannot be read, or the text still has `[hidden]` in it, the command does not begin and says why.
- What an agent or a helper writes itself, its text, its thoughts, a task, a question or a plan, stands in the chat with `[hidden]` for each
  of these secrets, and is saved so. So do the list of background tasks, all that a command prints, for the agent
  and on the disk as well, and what a command in JavaScript shows, asks, keeps or sends. An agent makes no file with one of them in its
  name and moves none there: that is refused before anything is asked. If it changes one that a command has named so, the list of changes shows and keeps that name with `[hidden]`, and going back leaves
  that file as it is and says so. While an agent writes, the end of its text waits only as long as a secret could begin there. If a secret
  cannot be read, the text is shown without hiding that one, and the log says so.
- A secret of the project goes before one of the same name for every project.
- A command of one's own names its secrets in its manifest, `uses: { secrets: { GITHUB_TOKEN: "publishes releases" } }`, and gives them to
  a program with `project.run(program, args, { secrets: ["GITHUB_TOKEN"] })`. It never gets the value itself. The question before its first run
  names them. A command that belongs to no project gets the secret of the project in which it runs, and asks once in each project.
- If a secret is not there, "Add secret" opens with its name in it; the command goes on once it is saved, and ends if one closes that.

**Agents call commands**, moved into the first version by the user on 2026-12-28.

- A command that says so in its manifest, `when: { agents: true }`, can be called by agents as well as with `/name`. They see its name, its
  description and what goes in, and get back what it shows or returns, Markdown as text. One that says nothing of it is for the person alone.
- An agent gets nothing through a command that the person has not allowed it: the command has to be allowed as before, the question
  before its first run says that agents can call it, and what it does follows the mode of the chat.
- In the chat it is a step of the agent, with the steps of the command below it. A command that an agent has called gives no orders to an
  agent: `chat.send`, `chat.fill` and `chats.open` are not there then. Commands do not call each other in a circle.

**A goal**, moved into the first version by the user on 2026-12-28, and drawn as `Goal Typed`, `Goal at Work` and `Goal Item`.

- `/goal All tests pass`, typed in the message box, has an agent work on by itself until that holds. Enter starts it and nothing asks. The
  runner leads the loop, so it is the same for every agent, and goes on with the window closed. A line above the box shows it.
- Whether it holds is told by a command, such as `cargo test`, by its exit code, or judged from what stands in the chat, by the model that
  works in it. Which of the two is chosen in the line, at any time. What was only judged says so.
- It has no limit, and no turns are counted for the person, only the time. It stops when it is reached, when the person pauses or ends it,
  when the agent needs the person, when an account is at its limit, and when it makes no progress any more: three times in a row neither the
  files nor the output of the check have changed. Each says why.
- The person's own messages go first and do not end it. A goal allows nothing: modes, approvals and secrets are as they were. One chat has
  one goal.

**The memory of a chat**, decided by the user on 2026-12-28, for the first version. Drawn as `Autocompacting` and `Chat Memory`.

- The memory belongs to the chat and not to an agent. It says what was until a certain place in the chat, and what came after that place is
  told word for word. Whoever has compacted, every agent of the chat goes on from it: the next time that Codex or DeepSeek is asked, it
  begins a new conversation with this memory and not its own long one. An agent that joins is told the same.
- **When:** as soon as an agent has used 90 % of its context. In the middle of a turn it ends its step, compacts, and goes on by itself. The
  chat has a line "Autocompacting" with its time, and then "Autocompacted", which opens the memory. If Claude Code or Codex was quicker and
  has compacted by itself, for one step can take more than what was left, the memory is made right after the turn.
  - Not while a question, an approval or a plan waits for you, and not again before a tenth of the context is new.
  - Codex compacts by itself at 90 % of its whole window, and counts 95 % of that as usable. Ours comes at 90 % of what is usable, so it
    is first. Claude Code says how large its window is only at the end of a turn, so in the first turn with a model it may be the
    quicker one. No setting moves its own limit past the window, so it may be that as well with a small one.
  - If it fails, the line says why and offers "Try again", and the turn goes on as long as there is room. If you stop it, all is as before.
- **`/compact`** does the same at any time, with words on what to keep if you like. Its line says "Compacting" and "Compacted".
- **What it holds.** The app itself writes down your messages word for word, the plan, the goal, the files that were changed and what works in
  the background; no model writes them anew, so they stay as they were after many times. The agent that is at work writes what was decided
  and why, what did not work, what was found out and is still needed, and where the work stands. If your messages alone are too long, the
  oldest are left to be looked up, and the memory says so. What a skill or another command has told the agent holds until its turn is over,
  so a turn that goes on from the memory is told it again as it was, also if the file of the skill has changed since, and without
  secrets; after that the memory only names the skill. What an agent is told of the chat so that it can write the
  memory has the secrets blacked out as well.
- **Nothing is lost.** The whole chat stays, for you and for the agents: they can search it and read any place in it word for word, with what
  the commands have printed.
- A model whose context is too small for the memory of the chat makes a shorter one for itself alone, and leaves that of the chat as it is.
- Going back to before it undoes it for all agents, and a chat begun from this one takes it along.

**The next message is suggested**, moved into the first version by the user on 2026-12-28, and drawn as `Next Message Suggested` and in
`Settings General`.

- After a reply the empty message box shows in grey what you may want to write next. Tab takes it as your text, and so does
  the right arrow at the end of what is written; nothing is sent by itself. If you write it yourself, what is left of it stays behind
  your text and both add that; it goes as soon as you write something else, and is back once that is deleted. It is the same for
  every agent.
- It is asked for with a request of its own that stands in no chat, to the model of the chat, once you have written nothing for five
  seconds after the reply, and only while you have that chat before you. Whoever comes back to a chat within ten minutes after its reply
  gets it then, after five seconds as well. Later the model would read the whole chat anew, so it gets only the end of it.
- It is kept with the chat, also when the app is closed, until you write or the next turn begins, or you compact the chat. When the app
  compacts by itself after the reply, it is asked for behind that, and gets only the end of the chat.
- There is none while an agent or one of its helpers works, asks or waits for a yes, while a command in JavaScript works, while a goal is
  at work, at a limit, and in a chat that has only begun. A command of the shell that still runs in the background does not matter.
- Where a request with the whole chat turns out not to come from the cache, or three of them in a row do not tell what they used, the
  chat sends only its end from then on.
- An agent sends what it has of the chat as it is. So once a value that has to be hidden was added, replaced or removed since the last
  reply, nothing is asked until the next one: a secret of the project or of all projects, the key of an account, a value of an MCP
  server or the token of a sign-in to one, also when that is only renewed. The same after the runner was started again.
- Where only the end of the chat is sent, the secrets of the project and those for all are blacked out in it, as in the memory. If the
  value of one of them cannot be read, is gone or is damaged, nothing is asked at all.
- "Suggest my next message" under General turns it off, and then nothing is asked.

**A side pane with tabs, and a terminal in it**, decided by the user on 2026-12-31, for the first version. Drawn on the page `Side Pane`,
with its rules on `Item Sidebar`.

- The details stay in the chat while something is open beside it, and the width of the pane is dragged. How both behave is under "Window":
  "Details", "Side pane", "Terminal" and "Narrow window".
- It is built in the issues below `SH-323`, and after those the terminal, `SH-28`.

## Not in the first version

A task list pane (the plan is shown in the chat).

A search in what was said in your chats: it finds them by their name and project only.

Of several computers: cloning from Git there. See "On another computer".

Six tools: `edit_notebook`, `code_info`, `generate_image`, `run_script`, `remember` and `goal`, see
`docs/tools.md`.

Pipelines: several agents work on one task as a script tells them, like the workflows of Claude Code. They are drawn on the page `V2 - Pipelines` of
`designs/harness.pen` and described in `docs/pipelines.md`. Each task is a pipeline of its own with its own progress, also when two
use the same script; agents are grouped only within one task. Their scripts are kept on your PC for every project or in one project.

Skills in the window: a list of those on your PC and in a project, and copying one from one place to the other. It is drawn on the page
`V2 - Pipelines` too. Agents find both kinds already, see `docs/tools/skills.md`.

A folder of our own, `.simpleharness`, for skills and pipelines. Then agents use only what is in there. What a project or your PC has in
`.claude`, `.agents` and `.codex` is imported, and the window asks again when it changes there, see `docs/pipelines.md`. Until then
skills are read from those folders directly.

Denser settings: one line for each account, server, mode and switch, and less space between them. They are drawn on the page
`V2 - Settings v2`, the pages of a project on `V2 - Pipelines`. The first version is built as on the page `Settings`. What no longer
has a line of its own, the version of an agent and the address of an API, stands at the top of the menu of the account, and there you
edit the API. The name of an API or an account that is too long is cut, and shown whole while the pointer rests on it. Where a state
and a model do not both fit, the plan is left out first, then the end of the state is cut, then the model. The time until which an
account is at its limit is never cut.

Usage of every account in a chat, and its tokens. Both are cards beside the chat, drawn on the page `V2 - Usage`.

- Usage has every account that worked in the chat, also for its helpers and pipelines. Folded, it names the one nearest its limit, with
  the sign of its agent. Opened, each account is one line with its fullest limit or what is left of its money. The account in the
  message box shows all its limits, the others at a click. What stops work comes first, then what is nearly used up. After four
  accounts stands "Show more". A chat with one account has the card of the first version.
- Tokens says how many went to this chat, sent and received, with those of helpers and pipelines. Opened, it says who used them: each
  agent of the chat, each helper and each run of a pipeline, the most first. A helper and a pipeline open their pane. What was read
  again from the cache is a part of the sum and has a line of its own, "Of these from the cache". Where an agent does not say what it
  used, there stands "not known", and the sum is "over 610k".
- The settings have a second view beside the limits, "Tokens", of all chats together, drawn as `Tokens Filtered`: what was sent new, what
  came from the cache, what was received, and what it cost where a provider has a price for each token. It is narrowed by period, project,
  provider, model, account, and by agents of chats or helpers, all together, and put in up to three groups, one within the other, such as
  project, then account, then model. Each column sorts.

Hooks: something of yours that runs by itself at a certain moment, such as a formatter after each edit or the tests when an agent is done.
They have all events and kinds of those of Claude Code and are described in `docs/hooks.md`. They run in the runner, so they hold for every
agent and its helpers. They lie in `.simpleharness/hooks.json`, of the project and on your PC, and those of Claude Code can be imported.

- Nothing runs before you have seen and allowed it, also in Autopilot, and it asks again when a hook has changed.
- A hook can refuse a call or have you asked. Only one on your PC can allow something in your place, never one of a project.
- Three events never happen here, `CwdChanged`, `PreSkillShellCommand` and `TeammateIdle`, and the settings say so.

Extensions: additions to the app with a UI of their own, such as your tasks from Notion. They are drawn on the page
`V2 - Extensions`. We call them extensions, never plugins, for the plugins of Claude Code only bundle skills and servers.

- An extension is a folder of code with a manifest, `extension.json`: its name and version, the version of our interface that it is
  made for, what it shows, the sites it reaches, its settings, its secrets, and the actions that agents get, each with its description
  and its input. What you see before you install it is made from the manifest alone, before any code runs, and the code can do nothing
  that is not in there.
- `actions.ts` runs in the runner, on QuickJS itself, for lurq_js needs a window. `window.tsx` runs in the window through lurq_js, and
  exports the page, the card and the pane, so that they share their state. An extension can have only one of the two. Both can import
  other files of the folder. There are no npm packages and no build step: the app compiles the TypeScript when it loads it.
- The folder holds only code. Settings, sign-in and secrets are kept by the app, so an update can replace the whole folder.
- It comes from a git address and is copied to `~/.simpleharness/extensions`, or it is a folder of yours, which is used where it is.
  It is on your PC for every project, never in one project alone: opening a project brings no code into the app. There is no store.
  Before it is installed you see what it wants. An update waits until you press "Update", and asks once more if it wants more than
  before. Removing one deletes its copy, its settings, its sign-in and its secrets, never a folder of yours.
- It can have a line in the sidebar for its page, a card beside a chat, and a pane that the card opens. What stands in them is its own
  matter, also while it loads or has nothing to show. The chat, the approvals, its settings and its sign-in are drawn by the app.
- "Work on it" at a task opens a new chat in the project where you were last, also from the pane beside a running chat, and only
  fills the message box: you can change the project and the text before you send it.
- Its own UI and the agents use the same actions. The extension says which of them agents get, as tools. These are counted in the menu
  of the tools and can be switched off there; its page and card stay, and its settings say that agents don't get them.
- What you click in the extension doesn't ask. A call by an agent asks like a tool of an MCP server, with the sentence that the
  extension wrote and below it what is really sent.
- It reads no files, runs no commands and reaches no site but those it names. The runner keeps its sign-in and never gives it away.
- The manifest names each secret, such as an API key, with a hint where you find it, and says in which header of which site it goes.
  You type it in once, it is kept in Windows Credential Manager and never shown again, and the runner puts it in. With `"read": true`
  at a secret, `actions.ts` gets the value, for services where each request is signed. The window and the agents never get it: where
  it turns up in a result or an error, the runner blacks it out. Code that reads a secret could disguise it, so you are told before
  you install it.
- What the app promises about a secret, where it is sent and whether the extension sees it, is always in the app's own words and apart
  from the hint, which the extension wrote. Neither is ever cut: a long name or site goes on in the next line.
- An extension has only its own secrets, never those of an account, an MCP server or another extension. After "Install" the app asks
  for them at once. "Later" leaves them out, and then its row says "Secrets missing", with "Add secrets". If a site refuses one, it
  says "Secret refused", with "Replace secret". Opened, it has a line for each secret: whether it is saved, missing or refused, where
  it goes, and "Replace" or "Add"; the button in its row is not there then. A secret is removed only together with the extension, and
  the dialog for that says so.
- An update that adds a secret, begins to read one or sends one elsewhere asks first. For another site you type it in again.
- One that fails stops alone, with its page, card and tools. The app says so in its place and in the settings, where the whole error
  stands, and starts it again when you press "Restart".
- Before building: lurq_js needs a newer lurq than ours, and has to keep what an extension draws within its own place, or it could
  draw an approval that is not one. An address that it opens in your browser can carry data too, so decide which it may open.

Parallel comparison, a sandbox for commands.

## Version 2: the Mac

The first version is for Windows only. Since 2026-12-27 our crates build on a Mac as well and pass their tests there, and the app runs
with agents that only practise. Claude Code and Codex have each read a file, changed it and run a command there. lurq 0.90 runs on the latest macOS, web pages with it from macOS
14.4. When something new is tied to Windows, it gets its line here.

**Done:** starting programs, and Stop; commands of the agents; window and runner; paths, and changing files safely; keys of APIs; signing
in to Claude Code; the PATH of your shell for an app that was opened from the Dock; names of files; Cmd in place of Ctrl, also in the words on the screen; the
system's three lights at the left of the title bar; an app of its own, `simpleharness.app`, signed by its developer;
notices, and the address `simpleharness://`.

**Comes along as it is:** all screens, menus, dialogs, themes and texts; chats, settings and the database; what Claude Code, Codex and
the APIs say and are told; modes, approvals, plans, questions, skills and helpers; MCP servers on the web; searching, listing and
comparing files; clipboard, files dragged into the window, input of other scripts.

**Needs a small change:**

| Feature | What changes |
|---|---|
| Finding Claude Code, Codex and MCP servers | an app opened from the Dock does not know the PATH of your shell, so the shell is asked for it. Other variables that you set there are not taken |
| Signing in to Claude Code | a small script of the shell in place of a `.cmd` |
| Shortcuts | Cmd in place of Ctrl, also in the words on the screen |
| Files that run by themselves or hold keys | a list of the Mac's own, such as `LaunchAgents` and `.command` |
| Names of files | capitals and small letters, and two ways to write an umlaut |
| Texts that say "Windows" | words of their own |

**Needs a version of its own:**

| Feature | Why |
|---|---|
| Starting programs, and Stop | Windows ends all that a program has started, also when we crash. The Mac has nothing like it, so a small program watches and ends them |
| Commands of the agents | zsh in place of PowerShell, with a new description for the models |
| Window and runner | how they find each other, talk, and know that it is the same person |
| Paths, and changing files safely | approvals rest on where a path really leads, and Windows' locks on open files are missing |
| Keys of APIs | the Keychain in place of Credential Manager |
| Notices, and the address `simpleharness://` | macOS takes notices only from the signed app, and asks you before the first one whether you want any. It starts no second program for an address or a press on a notice, but tells the window |
| Title bar | the system's three buttons at the left |
| Reading web pages, and the `browser` tool | a Mac has no Chromium of its own, so Chrome or Edge has to be installed |
| The browser in the side pane | `lurq_browser` has WebKit there in place of Edge, which does not tell as much. With 0.90 a page never asks for the place or for notices, nor whether you want to leave it with something written in it, and of an address with a `#` nobody hears why it did not come. The tests `browser::real` run on both and leave out on a Mac what waits for lurq. Agents work in its pages as they do on Windows, with the same care for what you type for nobody else. As WebKit has no DevTools, the app asks the view of the page itself, by scripts in a world of their own that the page does not see. In `simpleharness.app` a page gets no camera and no microphone, for the app does not say to macOS that it wants them |
| Computer use | built: the accessibility of macOS reads and presses, ScreenCaptureKit takes the pictures, and transparent windows of ours lie right above those of an app. It needs two permissions that you give in the system's settings. An app takes no input by messages there, so what cannot be pressed by itself takes the mouse. Not yet tried on many apps |
| Installing and updating | built: the signed app finds, fetches and installs its updates, and a release packs it for Macs with Apple silicon once GitHub has the certificate and the key for Apple's notary. Before the first one the licences of what only a Mac takes have to be listed |

**To be decided then:** whether the app stays when its last window closes; which chips and
versions of macOS. Until then it is built for the chip of the Mac that builds it, and for macOS 14.4 and later. The system remembers
permissions by the app's signature and its name `dev.lurq.simpleharness`, so neither changes.

## On an iPhone

Not in the first version, and drawn on the pages `iPhone - Components` and `iPhone - Screens`. The app is one more window onto the
runner of your computer, built with lurq: agents, files and keys stay on the computer.

The crate `ios` has these screens and works with the runners of your computers. So far it was tried only in the simulator.

The app connects over the relay, see "Relay", which also says how notices come. There is no page in a browser beside it. Missing yet:

- **Notices**, and whatever goes on while the app is closed.
- **VoiceOver** sees nothing: lurq 0.90 tells iOS of no element. The names of the buttons are there for it.
- **A menu in a sheet** hangs too high, by as much as the sheet stands below the top: lurq 0.90.2 places a `Popup` without the way that a
  `Sheet` has moved. Ours are right as soon as lurq is.
- **A real iPhone:** `scripts/ios_app.py` builds for the simulator alone, so nobody has tried the camera, Face ID and the keychain of a real
  one. `crates/ios/src/simulator.rs` goes as soon as wgpu no longer tries indirect commands in the simulator.
- **Chats of the last time:** the app keeps none of them when it ends, so a computer that is offline then has nothing to show.

- **Connecting:** "Add device" on the page `Devices` of a computer shows a QR code, and the phone scans it. "Enter by Hand" takes the line
  that stands there instead, such as `relay.kim.dev/418206`. While the two make their keys the phone says over which relay, and "Cancel"
  ends that. After it the phone sees all computers of that relay, so none is added on the phone.
  - A scanned code that no longer works gets a screen of its own, with "Scan Again". A typed one is refused below its field, which stays
    open with what was typed.
  - If the relay doesn't answer, a typed line is refused in the same way, for its address may be wrong. After a scanned code "Try Again"
    uses the same one again, as long as it works.
  - A QR code that is none of ours changes only the words below the finder. Without access to the camera the phone opens its settings for it,
    or the line is typed.
- **Ending it:** "Remove" on a computer, or "Disconnect This iPhone" in the settings of the phone, which asks first: to come back it needs
  a new code from a computer.
- **What it can do:** see all chats, with those that need you at the top; read one, with its steps and its plan; write and add photos;
  stop an agent; allow or deny a command or a change; answer a question; start a plan or say what should be different; begin
  a chat in a project that is there. Face ID is asked before something is allowed or a plan started, unless you turn that off.
- **Menu of a chat:** the three dots at the top right of a chat open the same one as on the computer: Rename, Archive, Delete. It hangs
  below its button, and a touch beside it closes it. Where a chat cannot be archived, Archive is grey, with the reason
  below it.
  - A name is changed in the bar. The tick, Return or a touch elsewhere saves it, the X does not. If the runner refuses it, the field stays
    open with the reason below it.
  - Deleting asks in a sheet, with the words of the computer and with "Cancel" as the white button. It lists worktrees and files that would
    be lost as there. If they are many, they scroll and the two buttons stay. A long path is cut at its start, so its file can be read,
    and a long name of a branch at its end.
  - After archiving or deleting you are back in the list. An archived chat is found with the search, and its menu has "Bring Back".
- **Choosing agent and model** is a sheet: a search, what was used last, then all agents, and behind each its account, effort and models.
  A touch on a model takes it and closes the sheet; another account only changes what stands there. Another effort counts at once for the
  model that the chat has, and for any other with the touch on it. In a chat the sheet also has its mode; a new chat asks for that itself.
  An agent that lists no models has a field for the name in their place. The search finds the models of all accounts, and its last row
  takes the name as it was typed. An account that is signed out says so and has no models; one at its limit says when it is back, and its
  models are grey. Whatever has only a few choices is a menu at its row: effort, mode, project, computer, edits of a plan, appearance. A
  long one scrolls, and a long name in it is cut at its end.
- **A new chat** asks for the computer only if the project is on more than one. If that one is offline, it says so and offers another; if
  there is no other, it only says so. While you write, the choices fold into one row, in which a long name of the project is cut, and a
  touch on it brings them back. "Start" is dimmed as long as nothing is written. If it fails, the reason stands above it and the text
  stays.
- **Several questions** come one at a time, with "2 of 3" in the title and "Back", "Skip" and "Next". A long one scrolls, and the buttons
  stay. Where several answers fit, each has a box to tick. "In your own words" opens a field; there it goes on with "Done", what is ticked
  stays, and your words stand in its row. With words in the field of a plan, "Start" becomes "Send Back". A field grows to six lines.
- **Put away with the X**, an approval, a question or a plan is not answered: the agent waits, and a card above the message box leads back
  to it. Only "Stop" ends it for good. If it is answered at a computer meanwhile, the sheet closes and the chat shows the answer.
- **Steps** open in the chat as on the computer. A command with its output, or the change of a file, comes in a sheet. A long command is
  cut at its end, its result never.
- **While an agent works** what you send waits above the message box, and more than three of them scroll. The dots of a message have
  "Steer", "Change" and "Don't Send"; "Steer" is missing if it is for another agent. A steered one says in the chat that the agent hasn't
  read it yet, with "Change" and "Don't Send" behind its dots. "Change" takes a message into the box, and the X there leaves it as it was.
  While you write, the box has "Stop" beside "Send".
- **A message held down** has "Copy", and one of yours also "Change". Then the box says that all that came after it is removed once it is
  sent, and what goes is dimmed. While an agent works, "Change" is dimmed with "Stop the agent first", as on the computer.
- **A turn that broke off** says why in one card at its end, with "Try Again" or what mends the reason. At a limit it offers the next
  account that is free: "Use Client" goes on with that one at once. A turn that you stopped has the same card in grey.
- **Pictures** come from the photo library, the camera or a file. In the box each has a cross that takes it away, in the chat they stand
  above the message and open with a touch. If the app may not use the photos, it says so and leads to the settings of the iPhone, as with
  the camera.
- **A computer that is offline:** its chat says since when and shows what it knew then, without a turning mark. "Try Again" doesn't wait
  for the next attempt. What is written stays in the box and can't be sent.
- **The list** fills as each computer answers; before the first one it says that it loads. Without a project it says that one is added at
  a computer.
- **The search** opens with the chats used last and finds chats and projects by their names, archived chats as well.
- **With several computers** each chat names its own. A name or an address without room is cut at its end, never the label before it.
- **What it cannot:** large changes, the browser, computer use, accounts, secrets, new projects.
- **How it looks:** by Apple's Human Interface Guidelines, with our colours. Its text styles at their sizes, growing with the size set
  on the iPhone; touch targets of at least 44 by 44; glass only for bars, the message box and other controls above the content; sheets
  from below for approvals, questions, plans and a new chat; words on buttons with capitals, as Apple writes them. lurq has none of
  Apple's own controls, so glass, sheets and switches are drawn by us.
- **Before building:** a short trial of lurq on a real iPhone, with the keyboard, scrolling a long chat and the glass. It
  needs a Mac and an Apple developer account.

## Relay

Not in the first version, and drawn on the page `Relay`. A relay is a small server of the person's own, over which their devices meet from
everywhere: to see on the phone who works on what while they are away from the PC, and to have the chats of several computers in one list.

- **It only passes on.** Each device connects to it by itself, so no port is opened at home. What the devices say is encrypted from one to
  the other: the relay sees which device is there, when, and how much it says, but no chat, no code and no name of a project.
- **The encryption is post-quantum**, so that what somebody records today can't be read with a quantum computer later. X25519 and ML-KEM-768
  are used together, and both have to be broken. Two devices that can't do both don't connect: there is no way back to X25519 alone. The same
  holds for the TLS around it. The text of a notice is encrypted by us as well.
- **Only our own programs connect.** The phone has an app of its own. The relay gives out no page and refuses a browser, so whoever has taken
  over the server can't give the phone anything that runs there.
- **It keeps no chat.** What was said lies on the computer where the chat works, and is read from there each time: the last entries first,
  older ones as one scrolls up, the output of a command and pictures only when they are opened. After a break only what is new comes. The
  relay keeps the devices, their public keys and where their notices go, and whoever loses that only connects the devices anew.
- **A computer that is off** can't be asked. The phone then shows what it had already loaded, with the time up to which it is true.
- **Setting it up:** one program or container, started on a server with the name under which it is reached. Its log shows the line for the
  first device, and a new one whenever that has expired, as long as no device is in its list. The command `start-over` on the server
  removes all devices, for whoever has lost theirs or finds one among them that keeps the others out.
- **The address** is typed nowhere twice. A line such as `relay.kim.dev/418206` holds the address and a code. It is pasted on the page
  `Devices` of a computer, together with a name for that computer. The app on a phone scans it as a QR code, or it is typed there. The first
  line, that of the log, is only for a computer: a phone is always added by one, and with a code of another kind. The phone
  gets its name on the computer that added it, once it is connected, for iOS tells an app only "iPhone". Its menu on the page `Devices` has
  "Rename".
- **A code** works once and for 10 minutes. That of a computer has a hundred random bits, so nobody has to count wrong ones, and no stranger
  can use it up. For a short one, which a phone types, the device that made it allows only a few tries. The two devices make their keys from
  it in such a way that the relay learns neither the code nor the keys, with a known method for short codes and none of our own.
  That method need not be post-quantum: whoever breaks it later learns a code that is used up, and no chat.
- **The person says where a line is from**, the log of a new relay or another computer. Only the relay knows the first code besides them, so
  a relay that somebody has taken over could answer it as one of their computers, and would be given the runner there.
- **All computers are equal**, and each sees the same list. Any of them adds and removes a device. A removed one is told so, deletes what it
  had of the others, for it may be a lost one, and gets in again only with a new code. "Disconnect" does the same with this computer.
  It deletes only on the word of another device. If the relay alone says that it isn't in the list, it keeps all and says so.
- **What a relay in bad hands can still do:** cut devices off, see who is there and when, and hold back from a computer that another device was
  removed. That device can use this one until it hears of it. With an honest relay a removed device is out at once.
- **A device that was let in could have let in others**, under any name. So the list says when each was added and by which device, and
  shows those that only the relay knows.
- **Nobody uses a computer before it was connected there.** The dialog says that the others can use it from then on, also while no window
  is open. "Let my other devices use it" turns that off, and then this computer only sees the others.
- **No window has to be open.** For a computer that others may use, a small program keeps the connection from the sign-in to Windows on, and
  starts the runner when somebody needs it. Nobody could wake it from outside. Without a relay, or with the switch off, it is not there. After a
  restart somebody has to sign in to Windows there once.
- **What the phone shows:** the chats by what matters, not by computer: those that need you, those at work with what they are doing
  now, those that are done today. Each has its project and its computer. A chat can be opened and read as it goes.
- **It may do all that its screens have**, on each computer that lets the other devices use it: "Let my other devices use it" is the one
  switch for computers and phones alike. Whoever holds the phone has to show their face before something is allowed or a plan started, unless
  they turned that off there. The phone asks for the face, not the runner, which only knows the phone.
- **Notices** on the phone say that an agent needs you or is done. They go over the service of the maker of the phone, encrypted, and the app
  opens them there. Apple takes them only from whoever has the key of the app's maker, which can't be on everybody's relay: who sends
  them is still open.
- **What it says to the phone is a format of its own**, small and able to grow, for a window and a runner have to be of the same version, and a
  phone must not break with every update.
- **When the relay doesn't answer**, each computer works on as before, and only the others are out of sight.
- **Still to come:** the notices on the phone.

## On another computer

Drawn on the page `Another Computer`. Agents work on a computer that stays on, such as a mini PC, and the
window on your PC shows their chats together with those of your PC. Files, accounts, keys, projects and chats stay on the computer
that they belong to. The two meet over the relay.

- **All chats stand in one list**, in the order in which you last wrote in them, whichever computer they are on. The window has a
  connection for every computer at once. Of this PC nothing is said. A project that is only on another computer has the name of that one
  at the end of its line in the sidebar. The title bar, the line under the message box and the search name the computer of a chat.
- **The same project on two computers is one.** Each runner says with a project the address of its Git repository, `origin`, and where in
  the repository the project lies. Different ways to write the same address count as one, and a name or a token in it is
  left out. Whoever shows the projects puts those with the same address together: the relay can't, for it can't read them. They are only
  looked for once a window shows more than one computer.
  - Its chats then have a small screen in the sidebar if they are on another computer, and the tip over it names that one.
  - Folders of different names go under the name of the repository.
  - Two folders of one computer are never put together. Neither are forks, for they have another address.
  - Without Git or without an `origin` they are two projects. Later the person can say that they are one, and take that back. The computers
    keep it, not the relay.
- **A new chat** in such a project has a choice of the computer under the message box, and remembers the last one. The choice shows the branch
  of each and what is not committed. With the computer come its accounts, MCP servers and tools. A chat never moves to another one.
  What is written for it goes along, but not to a computer that hasn't been there since the window was opened: that one can't be chosen.
- **Files are never kept in step** between the two: that is what Git is for.
- **"Add project"** asks from which computer as soon as there are two. One that is offline is dimmed there.
- **Settings:** Agents, Usage and MCP servers have a part for each computer, one below the other. What General says of
  the mode for new chats, the suggested next message, the notices and the theme holds for all of them, as does "Delegation" on the page
  Agents. The rest is that of the PC at which you sit: with which account a chat begins and the web is searched, its programs, secrets and
  commands, its updates and crash reports, and where the app data lies.
  - A change goes to the others as it is made. One that is offline takes over the last one as soon as it is back. Nothing is brought in
    line without a change: each computer keeps what it had before.
  - "Add account" and "Add server" stand beside the name of the computer that gets it. "Refresh" asks all of them, and below each part
    stands how old its numbers are. The built-in tools are the same everywhere and stand once.
  - Of a computer that is offline stays what was known, dimmed, with "Offline since 14:20" beside its name. If it was away since the window
    was opened, a line says that its part shows once it is back.
- **Notices** of all computers come on the PC at which you sit.
- **At the other computer itself** the person installs the app as on any PC. Opened there, its window shows the same chats: what you
  send from your PC appears there at once, and an approval can be given at either. Under the pointer a message that came from
  another PC says from which. One that was written on a phone says so below it at all times. The chats of your PC are seen there as well, as long as it lets the other devices use it.
  - Each PC keeps for itself what belongs to its window: its place and size, the open chat, what is folded, and what is written and not
    sent. Its runner keeps them for its window alone, those about the chats of other computers as well.
  - A notice comes only at the PC that was used last, and at none if somebody looks at the chat in any window. To come at another PC it
    needs the window open there; else it comes at the one where the agent works.
    One that needs you stays there as well, and goes when it is over or when the runner of either PC ends. While the two are not
    connected it stays, for nobody knows better. Each time that they come together they compare, and what is over by then goes. For that
    each notice has a mark of its own, so two computers or two windows never take away each other's. A runner that does not know this yet
    is asked in vain, and there a notice stays until you close it or open its chat.
- **Agents there** can be installed from the page Agents: the command of their maker runs on that computer once you have seen it and say so.
  The runner there knows these few commands itself, so nothing else can be run this way. If one fails, its output is shown.
- **Signing in there** opens the page in the browser of the PC at which you sit, and its answer goes on to the computer that waits for it.
  If that can't be, the app says what to do. A key that is typed here goes there once, encrypted, and never comes back.
- **Choosing a folder** there is a dialog of our own, for the one of Windows sees only this PC: its drives and folders, a path that
  can be typed, a new folder, and later a clone from Git. A click chooses a folder, a double click opens it, and the button names what it
  takes. The same dialog chooses a trusted folder.
  - It begins beside the project that was chosen last on that computer, and says which folders are projects already and which have Git.
  - Only folders are told, never files. Hidden ones are left out, but their path can be typed, and a link is called one.
  - A Mac asks on its own screen before a program looks into the desktop and the like, and nobody may sit there. So nothing in those is
    looked at before the person opens one, and what does not answer within 10 seconds says so.
- **What this PC can't open:** Explorer and an editor don't reach a folder there, so its path is copied instead. A page on `localhost` in
  the side pane is that of the other computer and comes over the relay, as does the answer of a sign-in.
- **When the connection goes**, the agents there go on. The window connects again by itself, first at once and then every minute, and
  what it shows is marked with the time up to which it is true: a command that ran says "as of 14:20" and turns no mark. The chats of that computer are dimmed and their small screen is
  crossed out, and a project that is only there says "offline". That stays so after a new start of the window, which keeps their names.
  Everything else works on. What you wrote stays in the box. A relay that doesn't answer is told apart from a computer that is away.
- **Closing the window** asks nothing for what works on another computer, for it goes on.
- **Another version there** is updated as soon as nothing works there. Until then only its chats can't be opened. An agent
  that waits for an answer would hold that up for ever, so "Stop and update" is there as well.
  - The newer computer only says which version it has. The older one looks for exactly that one where its updates always come from, with
    the same checks, and takes no program from the other. It does so only for a computer that may work with its runner, and
    never for a phone.
  - If that fails, the window says why in the words of that computer. The same version is tried again only when the person presses.
  - Windows of other computers and phones let go of a runner that is about to be updated, and come back by themselves.
  - If this window is the older one, it says so and offers to update this PC.
  - A computer that answers but breaks off the connection three times at once is not called offline. The window says that it may have
    another build, and tries again every minute.
- **Removing one** takes its chats out of the list. simpleharness, projects and chats stay there, and its agents go on.
- **In this order:** one list of chats with the same project as one; choosing a folder. After that has been used for a while: cloning,
  `localhost`, and saying oneself that two projects are one.

## Needed from you

For step 5, and not before:

- **The makers' logos.** Without the permission of Anthropic, OpenAI and DeepSeek the released app shows signs of our own beside the
  agents.
- **Where it is published**, and under whose name.
- **A signature.** Windows warns of a program that nobody has signed. What a certificate costs, and what there is for open source, is
  looked up before you are asked.
