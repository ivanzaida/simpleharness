# Helpers

Part of [the built-in tools](../tools.md).

An agent can hand a piece of its work to another one, for example Claude Code to Codex. The one that does it is a helper. It
belongs to the chat, has a number there, and you see what it does while it does it.

## `delegate`

| Argument | | |
|---|---|---|
| `agent` | text | who gets the task: one of the agents you have set up |
| `name` | text, optional | what you see the helper as: a few words for its task, such as `tests`. Without one it is the beginning of the task |
| `task` | text | all that the helper has to know, and what it should do and answer |
| `helper` | number, optional | an earlier helper of this chat that goes on; without it a new one begins |

The agent waits, and the answer is what the helper said last, with its number:

```
Helper 1 (`Codex`) is done. To go on with it, call `delegate` with `helper` 1. It says:

The test fails because `parse` drops the last line.
```

Of an answer over 32 KB it gets the beginning and the end, and is told how much is missing. You see all of it. If a helper ends
without a word, the answer says which files it changed.

**What a helper knows.** Its task, the project's instructions, and nothing of the chat. One that goes on remembers its own
conversation, also after simpleharness was started again, but it still sees nothing of the chat.

**What it may do.** The same as the agent that asked for it. It has the same tools but for three, the mode of the chat, what you
have already allowed there, and the same log. Its questions name both: "Codex, for Claude Code". It has to read a file itself
before it can change it. `delegate` asks nothing by itself, because everything the helper does goes through the same check.

**What it cannot do.** Give work away in turn, show you a plan, or plan a message for later: it has neither `delegate` nor
[`present_plan`](questions.md#present_plan) nor [`schedule`](later.md).

**One at a time.** A second task waits until the first helper is done.

**Its end.** When you stop the turn, or it ends in some other way, its helper ends too, with the command it is running. Only what
runs in the background goes on, since that belongs to the chat, and when it ends the agent that gave the task is told. You can also stop the helper alone: the agent is then told that it
was you, and asks how to go on. A helper that was stopped can go on later. If it had not said or done anything by then, it may
not remember this task, and the agent is told to give it all of it again.

It gives nothing away and says why when

- there is no agent of this name, or its account cannot be used now;
- `task` is empty;
- there is no helper with this number in the chat, it is another agent, or it ended before its agent had begun a conversation.

If a helper fails, is signed out, is at its limit or no longer has its conversation, the answer says so, which files it had
changed by then, and what else can be done.
