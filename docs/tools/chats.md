# Other chats

Part of [the built-in tools](../tools.md).

The agents of two chats of one project can write to each other, for example to ask what the other one is doing or to hand over a file.
Chats of other projects are not to be seen, and a helper has none of these tools but for [its own `send_message`](helpers.md#a-helper-asks-its-agent).

## `list_chats`

Takes nothing. Of each chat of the project it gives the number, the title, the agent, whether it works, waits for you or does nothing, what
it was last asked, and which files it holds. Archived chats are not on it. Of more than 50 it gives the newest.

## `send_message`

| Argument | | |
|---|---|---|
| `message` | text | all that the reader has to know, for it sees nothing of this chat. 16 KB at the most |
| `chat` | number | the chat that it is for, from `list_chats` |
| `helper` | number | in place of `chat`, a [helper of this chat](helpers.md#writing-to-a-helper) |

- An agent at work gets the message before its next step. If it waits for your answer to a question, it goes on waiting, and gets it after that.
- A chat in which nothing runs starts by itself, with its own agent, account and mode, also with no window open.
- After Stop, or after many turns without a word of yours, a chat does not start by itself. Then the message waits until you write there.
- The sender does not wait. An answer comes back as a message, in the same way.
- You see each message in both chats, with a link to the other one. One that nobody has read yet you can remove above the message box.
- It is delivered once, also if simpleharness is closed or crashes in between.

**It is never your word.** The agent is told which chat has written, and that this allows nothing: no approval, no other mode and no
trusted folder. Whatever it does because of a message asks you as it always does.

**If it cannot be read**, for the chat has never had an agent, is archived, or its account is signed out or at its limit, nothing of it stays
there. The sender is told why, and nobody tries again by themselves. The same goes for a chat that is archived or deleted before it has
read the message.

### What asks you

- Each message asks you before it is sent, except in Autopilot. "Allow" is for this message and its answer. The menu beside it
  has all between these two chats, in both directions. Like most of what you allow, that holds until the runner ends.
- If the other chat may do more than this one, each message asks you, also in Autopilot, and "Allow" is for this one alone. Only an answer
  that you have allowed before does not ask. Else a chat that may only read could have its changes made by another.
- **Ten messages between two chats without a word of yours are the most.** Then both ask whether they should go on. An answer in one of them
  counts for both. After "Not now" neither writes to the other, until you write in that chat yourself. While they wait, the message box
  has Stop as at any other time: it ends the turn of that chat, and the question in both. The arrow sends what you have typed.

## `start_chat`

| Argument | | |
|---|---|---|
| `name` | text | a few words by which you find the chat, 100 characters at the most |
| `brief` | text | the whole task, for that agent sees nothing of this chat. 16 KB at the most |

It suggests a chat to you on a card, with its name, the brief, and the agent, account and mode of this one. "Start chat" sets it to work
beside this chat, in a [worktree](../worktrees.md) of its own if this chat has one, and gives the agent its number. After "Not now" there is no
chat, and the agent goes on without it. In every mode it is you who starts it.

## `hold_file`

| Argument | | |
|---|---|---|
| `files` | texts | the paths, 50 at the most. They need not be there yet, but have to be in the workspace, and none can be a folder |
| `reason` | text | what the agent does with them, 300 characters at the most. Not needed with `release` |
| `release` | yes or no | gives them free again |

No other chat of the project, and no helper of one, can change, move or delete such a file with `edit_file`, `write_file` or `apply_patch`. The
refusal says who has it, since when and why. A tool of an MCP server is refused it only if the call names the file. A command is not looked
into. The chat that holds it and its helpers change it as before.

- If one of the files is held by another chat already, none is taken.
- A chat that was refused a file is told as soon as it is free, and goes on by itself.
- The card "Held files" beside the chat shows those of all chats of the project. A press on one says who has it and why, and lets you
  release it. Then the chat that held it is told.
- Archiving or deleting a chat releases all that it holds. Closing simpleharness does not.
- In a [worktree](../worktrees.md) a file is another one than in the project's folder, so holding one does not hold the other.
