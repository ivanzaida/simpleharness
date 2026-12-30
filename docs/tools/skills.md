# Skills, and what every agent is told

Part of [the built-in tools](../tools.md).

## What every agent is told

With each turn every agent gets the same instructions, whichever one it is. First come ours, in less than a page:

- the workspace, which is the project's folder and the trusted ones; the system, the shells and the date, but not the time;
- that `@` before a path in a message, as in `@src/main.rs`, names a file or a folder. The agent gets the words as you wrote them
  and reads the file itself, with our tools and their rules. Claude Code would put its content into the message by itself, which
  is switched off;
- the names of its tools, and that there are no others. The instructions of Claude Code and Codex still name tools of their own
  that are switched off here. Claude Code gets the names as its model has to call them, `mcp__harness__read_file`;
- how to work well with these tools, as far as it has them;
- what asks you first in the mode of the chat;
- for a helper, that the other agent gets only its last message, and whether it can only read.

Then follows [what your MCP servers say about their tools](servers.md#what-a-server-says-about-them), if they say something, and
then the rules of the project.

### The rules of the project

These are in `AGENTS.md`, in the project's folder and in each folder above it up to the root of its git repository. The agent gets
them from the top down and is told that the later one counts if two contradict each other. A folder without an `AGENTS.md` is asked
for `CLAUDE.md` instead. An `AGENTS.md` further down is not included; the agent is told to read it before it changes something there.

In a `CLAUDE.md`, `@docs/style.md` brings in that file, which then follows the one that names it. This works as in Claude Code: the
path begins at the file that names it, a space in it is written `\ `, a file can bring in others up to four deep, and nothing in
`code` counts. In an `AGENTS.md` it is ordinary text.

All this is read without asking you. So these are passed over, without an error:

- a file outside the workspace that a `CLAUDE.md` names;
- a file or folder that is a link to somewhere outside;
- a file that is likely to hold keys, such as `.env`;
- what is in the folder where simpleharness keeps its own data;
- a file that is not UTF-8 text. What `echo` in PowerShell 5.1 writes is UTF-16.

Together the rules have at most 64 KB. If they are longer, those furthest from the project's folder are cut first, and the agent is
told where and how much.

The files are read at the beginning of each turn, so a change counts from your next message on.

## `use_command`

A message of yours that steers waits until the command is over, and the line below it says so.

| Argument | Type | Meaning |
|---|---|---|
| `name` | text | the command name without the slash |
| `text` | optional text | what follows the name, given as `args.text` and split into `args.words` |

An agent can run a [JavaScript command](../scripts.md#when-an-agent-calls-a-command) that declares `when: { agents: true }`.
For example, call `find_tools` with `{"query":"changelog"}`, then `call_tool` with
`{"name":"use_command","arguments":{"name":"changelog","text":"0.5.0"}}`.

One tool lists the commands in the current folder and your own, with their descriptions and input hints, up to 16 KB.
Of two available commands with the same name, the project's comes first. A worktree has its own list.
Without an available command there is no tool. A helper gets only what its role and read access allow.
The answer holds what the command shows or returns, including pictures. You answer its questions and approve its first run.

## `skill`

| Argument | | |
|---|---|---|
| `skill` | text | the name of the skill |

A skill is a folder with a file `SKILL.md`: instructions for one kind of task, and whatever else they need. The agent sees the name
and the description of each, and loads one when it fits or when you name it. It then gets the text and the folder, so that it can read
the other files there.

Skills are found where Claude Code and Codex keep them:

1. in the project's folder, in `.agents/skills`, `.claude/skills` and `.codex/skills`,
2. in the same places of each folder above it, up to the root of the repository,
3. in the same places of your own folder, `C:\Users\you`.

If two have the same name, the first one counts. They are looked for again at the beginning of each turn.

### `SKILL.md`

```
---
name: release
description: Publishes a new version. Use it when the user asks for a release.
---

1. Run the tests.
2. ...
```

`name` can be left out; then it is the name of the folder. Without a `description`, with a name longer than 64 characters or with
broken lines between the `---`, a skill is left out. An agent that asks for it, by its name or by that of its folder, is told why, so
ask for it if you miss it. The log of the program says why as well, but not which one it is, for it holds no names.

Two more lines have a meaning, as in Claude Code: `when_to_use` is added to the description, and with `disable-model-invocation: true`
the skill is not in the list, so that an agent loads it only if you name it.

`${CLAUDE_SKILL_DIR}` in the text becomes the folder of the skill. If an agent loads it, nothing else in it is replaced: a command in
`` !`...` `` does not run, and `$ARGUMENTS` stays as it is. `allowed-tools` allows nothing; every call goes through the usual check.

### Limits

- The list has room for 4,000 characters, because Claude Code cuts a longer one without a word. If the descriptions do not fit, all
  are cut to the same length. If the names alone do not fit, the list says how many are missing.
- A skill comes whole up to 256 KB. After that it is cut, and the answer says so.

### What asks you

Loading a skill never asks. Reading another file in its folder does if that folder is outside the workspace, as with the skills in your
own folder. "Trust this folder" then allows it. A skill in the project that is a link to somewhere outside is left out, unless that
folder is trusted, and so is one that is called like [a file with keys](approval.md#files-that-are-likely-to-hold-keys).

## Roles

A role says who [a helper](helpers.md) is: instructions that come before its task, and limits. It is a file as Claude Code has it for its
own agents, and the ones that you have for that work here too. An agent that gives a task away sees the name and the description of each,
and takes one with `role`.

Roles are found

1. in the project's folder, in `.claude/agents` and `.agents/agents`, also in folders in there,
2. in the same places of each folder above it, up to the root of the repository,
3. in the same places of your own folder, `C:\Users\you`.

If two have the same name, the first one counts. They are looked for again at the beginning of each turn, and the file is read when the helper
begins. So a changed one counts for the next helper. One that goes on keeps the text and the limits that it began with, also if the file is
gone.

```
---
name: reviewer
description: Reads a change and says what is wrong with it.
tools: Read, Grep, Glob
---

You review what somebody else has built. Change nothing.
```

**A role only takes away.** The file can come from a stranger, together with the project. So a helper never may do more because of it than the
agent that sent it, and whatever it does goes through [the same check](approval.md).

| In the file | Here |
|---|---|
| `name`, `description` | what the agent sees. Without a `name` it is that of the file |
| `tools` | the helper has only these. `Read` is `read_file`, `Glob` `list_files`, `Grep` `search`, `Edit` `edit_file`, `Write` `write_file`, `Bash` `run_command` and what belongs to it, and so on. Our own names count too, `mcp__github` is all that this server has, and `mcp__*` all that any server has. `apply_patch` is there only with both `Edit` and `Write` |
| `disallowedTools` | the helper does not have these |
| `permissionMode: plan` | the helper [only reads](helpers.md#only-reading) |
| `isolation: worktree` | the helper gets [a worktree](helpers.md#in-a-worktree-of-its-own), unless its agent does not want that |
| `color` | nothing |
| anything else, such as `model`, `permissionMode: bypassPermissions`, `hooks` or `skills` | is not followed. The helper has the model that you have set for its account, and the mode of the chat |

What is not followed is said, once to the agent and always beside the helper. So is a tool of which the file allows or forbids only a
part, as in `Bash(git diff:*)`: nobody could keep the helper to that, so it does not have this tool at all.

A tool that nobody has at the moment is said in the same way, but its line counts: a server can connect only after the helper has begun, and then
`disallowedTools: mcp__github__delete_repo` holds as well. Capitals do not matter, for you may call a server otherwise than the one who
wrote the file. A `*` stands for any letters wherever it is, as in `mcp__*__delete_repo`. A name counts as the server gives it, also where
[it gets an ending here](servers.md#how-the-tools-are-called), because two tools would be called the same or it is too long.

A role cannot be used, and the agent is told why, if its file has no front matter between two `---`, a name of more than 64 characters or no
UTF-8, if it is a link out of the project, or if it allows only tools that nobody has here.

## Picked with `/`

You can pick a skill yourself, with `/` and its name at the beginning of a message. The agent then gets the whole of it with your message,
as if it had loaded it: there is no step and no question, and nothing in it runs by being picked. What it asks the agent to do goes through
the usual check.

The list has the skills from the places above, and the files that end with `.md` in `.claude/commands` of the same folders: the project's,
those above it up to the root of the repository, and your own. `deploy/site.md` in there is `/deploy:site`. The list says of each whose it
is, for a project that you have cloned brings its own, and its file can be opened. It is looked for anew each time.

- A skill needs no `description` here: the first line of its text stands there instead. It needs no front matter either.
- One with `user-invocable: false` is not in the list, one with `disable-model-invocation: true` is.
- What cannot be used stands there with the reason: broken front matter, a name of more than 64 characters, no text, no UTF-8, a link that
  leads out of the project, a file that is called like one with keys. Such a file is not read.
- Of several with the same name the first one that can be used counts.
- One that is called like a command of ours, such as `plan`, is in the list behind it and can be picked there. Written by hand the name is
  that of ours. Capitals do not matter then. While ours is not possible, its whole name finds only ours, so that Enter takes no other.
- If you put a new chat into another project, what you had picked stays only if it is there as well. Otherwise its name counts as if you had
  written it by hand. While the list of that project cannot be had, your message is not sent and you are told why; it is asked for again when
  you send it the next time.
- The skills that you used last stand first. A message that begins with `/` and a name that is no skill goes as it stands.
- Names and descriptions are shown on one line, without characters that nobody can see. A description is cut after 1,000 characters.
- At most 1,000 folders and 2,000 files are looked through in each place.

What you write behind the name goes where the text has a place for it:

| In the text | Becomes |
|---|---|
| `$ARGUMENTS` | all of it, as you wrote it |
| `$1` to `$9` | the first to the ninth word. Words in quotation marks are one |
| `$0`, `$1` and so on, if there is a `$0` in the text that is not escaped | counted from `$0`, as Claude Code 2.1.358 does it |
| `$ARGUMENTS[0]` | the first word |
| `$$1`, `\$1` | `$1`, escaped and no place |

A place for a word that you did not write stays as it is, and so does `$10`. If nothing has found a place, your words stand below the text.
A command in `` !`...` ``, or in a block that begins with `` ```! ``, is not run. The agent is told so and can run it itself, which asks you
as always.

The file is read when the message goes. So if it was changed since you picked it, the new text counts. If it is gone or cannot be read, the
message is refused and you still have it; one that has waited stays where it is, with the reason. The chat keeps which skill it was, also
after a restart, in a fork and when you go back. Somebody who comes into the chat later is told its name and its file.
