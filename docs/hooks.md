# Hooks

A hook is something of yours that runs by itself at a certain moment: a formatter after each edit, a check before each command, the
tests when an agent says that it is done. They are those of Claude Code, with all of its events and kinds, but they run in the runner.
So one hook holds for Claude Code, Codex, DeepSeek and every other agent alike, and for their helpers.

Hooks are not in the first version. Nothing of this page is built. The user agreed to it on 27 December 2026. What is said here of
Claude Code is from [its reference](https://code.claude.com/docs/en/hooks) of that day. Where this page says nothing, it is as there.

Claude Code is started without its own settings and Codex with its hooks switched off, so nothing runs twice.

## Where they are

| | File | Who has it |
|---|---|---|
| Your PC | `C:\Users\you\.simpleharness\hooks.json` | you, in every project |
| A project | `.simpleharness\hooks.json` in its folder | everyone who has the project |
| A skill, a role | `hooks` in its front matter | whoever loads it, from then on; a role for its helper only |

```json
{
  "hooks": {
    "PostToolUse": [
      { "matcher": "edit_file|write_file|apply_patch",
        "hooks": [{ "type": "command", "command": "node .simpleharness/hooks/format.js" }] }
    ],
    "Stop": [
      { "hooks": [{ "type": "command", "command": "cargo test", "timeout": 600 }] }
    ]
  }
}
```

- **All that match run**, side by side: yours and those of the project. The same one in both files runs once. If they do not agree, the
  strictest counts: `deny` before `ask` before `allow`.
- **As with commands**, only the folder of the project itself is looked in, and one that is a link to somewhere else is not used. A chat in
  a [worktree](worktrees.md) has the file that lies in there.
- **Read at the beginning of each turn.** A turn keeps the hooks that it began with.
- **A file that cannot be read** runs nothing of itself, and the chat and the settings say why. An event or a field that we do not know is
  named there too, and the rest runs.
- `"disableAllHooks": true` in your own file switches off all of them, in that of a project only its own.
- There are no hooks of plugins or of a company, for we have neither.

## Fields

| Field | Means |
|---|---|
| `matcher` | which tool, helper, model and so on, see the events. Letters, digits, `_`, `-`, spaces, `,` and `\|` are names, anything else is a regular expression |
| `if` | one rule about the arguments, such as `run_command(git *)` or `edit_file(*.ts)`. It saves a start and is no wall: where a command cannot be taken apart, the hook runs |
| `timeout` | in seconds. 600 if left out; 30 for `UserPromptSubmit`, `Interrupt`, `PreModelSwitch`, `PostModelSwitch` and the kind `prompt`; 60 for `agent`; 10 for `MessageDisplay`; 1.5 for `SessionEnd` |
| `onFailure` | `continue` or `block`, for a hook that cannot start, breaks or takes too long. Not for `Stop` and `SubagentStop` |
| `statusMessage` | what the chat says while it runs |
| `once` | only in a skill: it goes after its first good run |
| `async`, `asyncRewake` | only `command`: it runs in the background, and the second wakes the agent if it ends with 2 |
| `shell` | `powershell`, or `bash` for Git Bash. `powershell` if left out, as for `run_command`; Claude Code takes Git Bash |
| `args` | with it `command` is a program and gets these as they are, without a shell |

The names of the tools are ours, as in [the tools](tools.md); one of a server is `mcp__<server>__<tool>`.

## Kinds

| `type` | Does | Here |
|---|---|---|
| `command` | runs a program | in the folder of the chat, hidden, with the event as JSON in its input |
| `http` | sends the event to an address | the question before the first run names the address in orange, for what is in the chat goes there |
| `mcp_tool` | calls a tool of one of your servers | the server has to be on in this chat |
| `prompt` | asks a model once | with the account that you choose for it in the settings, for it uses up its limits. Without one it fails |
| `agent` | gives it to a helper | one that [only reads](tools/helpers.md#only-reading), with the same account |

Not each event takes each kind. It is as in Claude Code: `prompt` and `agent` only where something is decided about a tool, a message, a
step of the plan or an end, `SessionStart` only `command` and `mcp_tool`, `Setup` only `command`.

## What it gets and what it says

It gets the JSON of Claude Code, with `session_id`, `cwd`, `permission_mode`, `hook_event_name`, `model` and what belongs to the event.
`permission_mode` is `default` for "Workspace read", `acceptEdits` for "Workspace write", `bypassPermissions` for Autopilot, and `plan`
while a plan waits for its yes. `agent` is an addition of ours: "Claude Code", "Codex" and so on.

| Ends with | Means |
|---|---|
| 0 | good. A JSON object that it has printed counts |
| 2 | stop. What it has printed as an error is the reason |
| anything else | it has failed. The work goes on, unless `onFailure` is `block`, and the chat says so in orange |

`SIMPLEHARNESS_PROJECT_DIR` is the folder of the project, and `CLAUDE_PROJECT_DIR` the same. Keys that the runner has for accounts and
servers are never in the variables of a hook.

## Events

### Of the chat

| Event | When | What it can do |
|---|---|---|
| `SessionStart` | a chat begins (`startup`), is opened again by a new runner (`resume`), was begun from another one (`fork`) or was compacted (`compact`) | tell the agent something, name the chat, name files to watch |
| `SessionEnd` | a chat is archived or deleted, or the runner ends: always `other` | nothing |
| `UserPromptSubmit` | before a message goes to an agent: yours, a planned one, one that joins a running turn, news of a helper or a task | tell the agent something, or hold the message back. Then it stays with you, with the reason |
| `UserPromptExpansion` | before a skill that you have picked with `/` becomes its text | the same |
| `InstructionsLoaded` | an `AGENTS.md` or `CLAUDE.md` is read: always `session_start` or `include` | nothing |
| `MessageDisplay` | some whole lines of an answer are about to be shown | show others in their place. The chat and the agent keep the real ones |
| `Notification` | an agent waits for you or is done | nothing |
| `Setup` | you press "Run setup" in the menu of the project, always `init` | nothing |

### Of the tools

| Event | When | What it can do |
|---|---|---|
| `PreToolUse` | before a call is looked at | refuse it, have you asked, or change its arguments |
| `PermissionRequest` | you are about to be asked | answer in your place, see [below](#what-differs-and-why) |
| `PermissionDenied` | the runner has refused by itself, such as a change by a helper that only reads | nothing: `retry` helps with none of our reasons |
| `PostToolUse` | a call has gone well | tell the agent something, or give another answer in place of the real one |
| `PostToolUseFailure` | a call that had begun has failed | tell the agent something |
| `PostToolBatch` | all calls that ran side by side are over | tell the agent something, or end the turn |

- A command in JavaScript is no agent. Its calls run no hooks, for its manifest says already what it can do.
- `PostToolBatch` is exact where the runner leads the conversation, as for DeepSeek and other APIs. Claude Code and Codex lead their own, and
  the runner sees only single calls. There it is the moment in which no call is open, and one round can then count as two.

### Of a turn, helpers and the plan

| Event | When | What it can do |
|---|---|---|
| `Stop` | an agent has ended its turn well | send it back to work, with the reason |
| `StopFailure` | a turn has failed, also at a limit | nothing |
| `Interrupt` | you have pressed Stop | nothing |
| `SubagentStart`, `SubagentStop` | a helper begins, or has ended well. The matcher is its role, or its agent if it has none | tell it something; send it back to work |
| `TaskCreated`, `TaskCompleted` | a step is new in `update_plan`, or is done now | refuse the call, with the reason for the agent |

### Of the conversation, folders and files

| Event | When | What it can do |
|---|---|---|
| `PreCompact` | before a chat is compacted | hold it up, or say what to keep |
| `PostCompact` | after that | nothing |
| `PreModelSwitch`, `PostModelSwitch` | a message goes with another model or account than the one before | hold it back or have you asked; tell the new one something |
| `DirectoryAdded` | a folder was added to the trusted ones | nothing |
| `WorktreeCreate`, `WorktreeRemove` | a [worktree](worktrees.md) is made or removed | do it in place of git |
| `ConfigChange` | `hooks.json`, a skill or a role has changed | keep the old one |
| `FileChanged` | a file that the matcher or `watchPaths` names has changed, whoever did it | nothing |
| `Elicitation`, `ElicitationResult` | a server asks you something with a form, or you have answered | answer in your place, or change the answer |

- **Compacting** is ours, with `/compact` and by itself when an agent has used 90 % of its context. Claude Code and Codex can be quicker and
  do it by themselves. We hear of that only once it has begun, so `PreCompact` cannot hold it up and `PostCompact` has no summary.
- **A worktree made by a hook** has no branch that we know of. So nothing says what is committed in it, it cannot be restored, and it is
  removed only by a `WorktreeRemove`. Without one it stays on the disk, and the app says where. Its path has to be outside of every link.
- **Forms of servers** are not in the app yet and come with these two events.
- `ConfigChange` never keeps an old `hooks.json` that you have not allowed, and a hook cannot allow a new one.

### Never here

These three can stand in the file. The settings show them in grey and say that they do not happen here.

| Event | Why |
|---|---|
| `CwdChanged` | each command begins in the folder of the chat, and a `cd` ends with it |
| `PreSkillShellCommand` | a command in the text of a skill [is never run](tools/skills.md#picked-with-) by the app |
| `TeammateIdle` | there are no teams of agents. For a helper there is `SubagentStop` |

## What differs, and why

- **A hook allows only what is yours to allow.** `allow` counts only from the file on your PC, for `PreToolUse` and `PermissionRequest`. From
  a project, a skill or a role it is passed over, or a cloned repository could allow itself anything. It never counts for a file that is
  likely to hold keys, nor for [what other programs run by themselves](tools/approval.md#what-other-programs-run-by-themselves): these ask
  as the mode says. A helper that only reads, and a chat that waits for a plan, stay as strict as they are.
- **`ask` asks in every mode**, also in Autopilot, and `deny` always counts.
- **Changed arguments are looked at like any others.** The check sees what the hook has made of the call, and so do you: the question and
  the chat show both.
- **What a hook says is no word of yours.** The agent is told that it comes from a hook, and whose.
- **They never hold up Stop.** It ends the hooks that run, with every program that they have started.

## Trust

- **Asked once before anything runs**, also in Autopilot and also for your own file. The question stands before the first turn and shows
  every hook: its event, its matcher and the whole command, address, tool or prompt. It says that a command can do anything that you can.
- **Asked again after a change** in `hooks.json`, in `.simpleharness/hooks` or in a file of the project that a hook names, such as
  `scripts/check.js`. The question shows what is different. A changed end of line is no change.
- **"Not now"** lets the chat go on without them, and a line in it says so. One with `onFailure` set to `block` does not block then: nobody has
  allowed it to do anything.
- **Kept with the app's own data**, for this folder and its worktrees, as with [commands](scripts.md#trust), and taken back in the settings.
- **A file that a hook names** counts as one that runs by itself: an agent that changes it in "Workspace write" asks. In Autopilot it does
  not, but then the hook itself asks before it runs again.
- **No wall.** `cargo test` runs what the agent has just written, without a question, and so does each hook that builds or tests. The question
  says so for every command.

## In the chat

- A hook that ran and had nothing to say leaves no line. One that has refused, asked, told the agent something, sent it back or failed has
  a quiet one below its step, with its name and the time; its output opens at a click. A failure is orange.
- One that takes longer than a second shows its `statusMessage`, or its command, while it runs.
- The log of the calls says which hook has decided, and neither what it got nor what it printed.

## For whoever builds it

- **The door.** Tool events belong into `Visit::run` in `crates/core/src/tools/door.rs`: the first after `find_tools::meant`, so that a call
  through `call_tool` has its real name, and before anything waits for the folder.
- **A formatter after an edit.** What a `PostToolUse` hook changes in the files of that very call is a part of the change: it goes into the
  list of the chat, into what going back puts back, and into what the agent is known to have read. Else the next edit is refused, and going
  back takes the file for one that somebody else has changed. So the folder stays held until the hook is over. The agent is told that the
  file is different now. What a hook changes elsewhere is like what a command changes.
- **`Stop`.** Going on is a turn of its own, which counts among the 20 without a word of yours, see `crates/core/src/conversation/alone.rs`.
  After 8 in a row in which the agent has called no tool it ends whatever the hook says. `stop_hook_active` is true from the first.
- **`UserPromptSubmit`** also has to see what joins a running turn, which goes through `Letters` in `conversation/keeper.rs` and not through
  `Room::say`.
- **At most** 100 hooks in a file and 10,000 characters of what one tells an agent; more is cut and the agent is told so. 12 of `prompt` and
  `agent` run at a time.
- **An agent that waits.** Claude Code and Codex call our tools over MCP and are told to wait a day for an answer, so a hook of ten minutes
  is no trouble for them. That has to be tried with both all the same.

## Hooks of Claude Code

They are imported like [skills and workflows](workflows.md#importing-from-other-programs), from `.claude/settings.json`,
`.claude/settings.local.json` and `~/.claude/settings.json`: a window lists them, and what is ticked goes into `hooks.json`. Importing allows
nothing; the question before the first run comes all the same.

- Each gets `"for": "claude-code"`, and is then spoken to as there. Matchers, `if` and `tool_name` have its names, `Bash` for `run_command` in
  Git Bash, `PowerShell` for the other one, `Edit`, `Write`, `Read` and so on, as
  [for roles](tools/skills.md#roles). `tool_input` has its fields, such as `file_path` with the whole path.
- `apply_patch` comes to it as one `Edit` or `Write` for each file. If one of them is refused, the whole patch is.
- It gets `"shell": "bash"` where it named none. Without Git Bash the list says so, and it is not ticked.
- Its scripts stay where they are, in `.claude/hooks`.
- Those for an event that never happens here are listed with the reason, and are not ticked.

## Still open

- `transcript_path`: our chats are in a database, and the form of Claude Code's file is not documented. Until that is decided the field is
  missing, and a script that needs it fails.
- Whether `async` hooks show among the background tasks.
