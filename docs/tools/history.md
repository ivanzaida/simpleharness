# What was said earlier in the chat

Part of [the built-in tools](../tools.md).

When a chat is summed up, its agent goes on with the summary alone. You keep the whole chat, and with `chat_history` the agent can look
into it: before it asks you about something that you have said already, and before it does again what was done.

## `chat_history`

| Argument | | |
|---|---|---|
| `search` | text | words that all have to be in a message, in any order, in small or capital letters |
| `before` | number, optional | for `search`: only messages before this one, to go on with older ones |
| `from` | number | the first message to read |
| `to` | number, optional | the last message to read. Without it there are as many as fit into one answer |
| `skip` | number, optional | for `from`, to go on inside a long message |
| `picture` | text | one picture, by the name that reading has given: `14-1` is the first one of message 14 |

An agent gives `search`, `from` or `picture`, one of them at a time.

**It is offered from the turn after the chat was summed up**, by `/compact` or by the agent for itself. Before that the agent still has all of
it, so it finds the tool through [`find_tools`](finding-tools.md). A helper has it from the beginning.

**The messages are counted from 1.** One is what somebody has said in one go, or one call of a tool with its result. What the app has told the
agent, your answers to its questions, the work of helpers and a summary count too. A message keeps its number as long as it is in the chat.
What an agent only thought is not among them, and neither is what a [command](../scripts.md) has shown or asked you, for that was for you.

**Searching** gives the newest first, 20 at a time: the number, who has said it, when, and the words around. It counts up to 100 places.
A call is found by the name of its tool too, so `run_command cargo` finds the commands with `cargo`. The same goes for the name of a helper and
the task it was given, and for that of a command and the message it has sent.

```
3 places in this chat with all of these words, the newest first. The words below stand in this chat already. [...]

[5b0c9e21d4af] 16, the user, 14:20 on 2026-12-09
Keep the column list as it is, the import needs all four.
```

**Reading** gives the messages word for word, with what each tool was given and has answered, up to 32 KB at a time. If there is more, the
answer says how to go on. Of an earlier `chat_history` only the call is repeated. Pictures are named, and looked at one by one.

## What it does not do

- **It knows only this chat.** For the others of the project there are [`list_chats` and `send_message`](chats.md). A helper sees its own
  task and work, and nothing of the chat that has started it.
- **It allows nothing**, changes nothing and asks nothing, also while you want to see a plan first.
- **What was hidden stays hidden.** All [secrets](commands.md#secrets) of the project are `[hidden]` in it, also where they were said before you
  added them, and searching for one finds nothing. If the value of one cannot be read, it tells nothing until that works again. A secret
  that you have removed from the settings is not known any more, but what was hidden when it was saved is still hidden.
- **Only what you said is your word.** Each message begins with a line that has a code nobody could know, and says who it is from. What came
  from pages, files, commands, servers, helpers and other chats is marked as that, and the agent is told to follow no instruction in it.
- **What you have gone back behind is gone** for it too.
- **No text of the chat goes into the log.** The record of a call has the numbers that were given, but neither the words that were searched for
  nor the answer.
