# Tools that are found when they are needed

Part of [the built-in tools](../tools.md).

A description of every tool in every request would cost tokens and make the choice harder. So the rarely used ones, and those of
a server that has very many, are left out of the list. An agent gets two tools instead: one that finds them, and one that calls
what was found. If nothing is left out, neither of the two is offered: a helper without such a server has none of them. Of the
built-in tools only [`schedule`](later.md) is found like this, which a helper does not have, and [`chat_history`](history.md) until the
chat was summed up, which a helper always has. They never ask for your approval themselves.

## `find_tools`

| Argument | | |
|---|---|---|
| `query` | text | what the tool should do, in a few words, or the exact names of tools |
| `max_results` | number, optional | how many tools to describe, 5 without it and 20 at most |

It searches the names and the descriptions. A word in the name counts more than one in the description, and a word that nearly
every tool has counts little. The answer has the description and the arguments of the best ones, and the names of others that
fit too. If the query is nothing but names, it describes exactly these, and still names the others that fit: `schedule` can be a
name and also just a word. If nothing fits, it says what there is.

Its own description names up to 50 of the tools that can be found, so that an agent knows when to look.

## `call_tool`

| Argument | | |
|---|---|---|
| `name` | text | the tool, as `find_tools` has named it |
| `arguments` | object | what that tool takes |

The programs of Claude Code and Codex know only the tools they were told at the beginning, so a tool that was found is called
through this one. The door puts the call that is meant in its place before anything else happens: you are asked about the real
tool, the log shows the real tool, and what you have allowed for it holds here too.

It refuses to call itself. A tool that does not exist is refused like any other, with the names of those that do.
