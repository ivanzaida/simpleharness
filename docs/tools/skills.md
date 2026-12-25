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
- for a helper, that the other agent gets only its last message.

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

`${CLAUDE_SKILL_DIR}` in the text becomes the folder of the skill. Nothing else in it is replaced: a command in `` !`...` `` does not
run, and `$ARGUMENTS` stays as it is. `allowed-tools` allows nothing; every call goes through the usual check.

### Limits

- The list has room for 4,000 characters, because Claude Code cuts a longer one without a word. If the descriptions do not fit, all
  are cut to the same length. If the names alone do not fit, the list says how many are missing.
- A skill comes whole up to 256 KB. After that it is cut, and the answer says so.

### What asks you

Loading a skill never asks. Reading another file in its folder does if that folder is outside the workspace, as with the skills in your
own folder. "Trust this folder" then allows it. A skill in the project that is a link to somewhere outside is left out, unless that
folder is trusted.
