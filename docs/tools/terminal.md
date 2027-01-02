# The terminal of a chat

Part of [the built-in tools](../tools.md).

Each chat can have [one real terminal](../terminal.md), which you open in the side pane. It is yours. The agents of the chat can read
it, and type into it when you allow it. Their own commands run elsewhere, with [`run_command`](commands.md), and never in your terminal.

## What is true for both

- Only you can open a terminal. Without one, both tools say so. So they do on a Mac, where there is none yet.
- They reach the terminal of their own chat and no other one. A helper reaches that of the chat it works for.
- Nothing of the terminal goes to a model by itself: not that one is open, nor what stands in it, nor what you type. An agent gets it only
  by calling one of these tools.
- What stands there can come from anywhere, so it is given like [a page of the web](web.md): between two lines with a random code, and named
  as coming from outside. The codes for colours and the like are not in it.
- Each value that you keep as one of your [secrets](commands.md#secrets) is `[hidden]` in it, also one that no command was given. Another
  password that a program has printed is not known as one and is read like any text. While a value of yours cannot be read, for the store
  of the system is locked, nobody could find it in there: then the agent gets nothing of what stands in the terminal.
- It is cut like the output of a command: both ends stay, and what was left out between them is said.
- The log has what agents have typed and the first 2 KB of what they have read, as for commands. What only you did is not in it.

## `terminal_output`

| Argument | | |
|---|---|---|
| `lines` | number, optional | how many lines to read, counted from the last one. Up to 10,000, for that is what the terminal keeps |

Without `lines` it gives what the screen shows now. It says in which folder the terminal was opened, whether a program runs in it, whether
its shell has ended, whether you have taken it over, and whether more lines are above those that it gives. A line that the terminal has
wrapped comes as one.

It never asks, and there is no waiting for more: an agent reads again when it needs to.

## `send_to_terminal`

| Argument | | |
|---|---|---|
| `text` | text, optional | what to type. Each line end in it is an Enter, and each tab is the key Tab |
| `enter` | yes or no, optional | press Enter after the text, which it does unless told otherwise or `keys` are given |
| `keys` | list, optional | keys to press after that: Enter, Tab, Shift+Tab, Esc, Backspace, Delete, the arrows, Home, End, PageUp, PageDown, or Ctrl with a letter |

It types as if at your keyboard, so also into a program that waits for an answer. Then it waits until nothing has changed on the screen for
half a second, three seconds at most, and gives what stands there. One call types up to 8 KB and 50 keys. A `text` with a control character
that no key types is refused. If a program does not take the keys within three seconds, what is left
of them is dropped. The agent is told whether nothing, a beginning or maybe all of it was typed: the one key that is on its way in that
moment cannot be called back. If it was the last one, the agent hears that it must not type the same again.

- **It asks each time** in "Workspace read" and "Workspace write". There is no offer for the rest of the chat. In Autopilot it runs.
- **The question shows all that would be typed.** Keys that nobody can see stand in it as marks: Enter, Esc, Ctrl+C. Words that
  only say "Enter" look different, and on a phone they stand in quotes. A key in the middle of a secret
  is shown as well. Other characters without a picture are written as their number.
- **What you have allowed is typed exactly so**, and only if the terminal is still the one that the question was about. If you have closed
  it or started it anew meanwhile, nothing is typed and the agent is told.
- **After [`/plan`](questions.md#a-plan-that-holds-plan), and for a helper that can only read**, it is refused.

### Take over

While an agent types, and for five seconds after that, a strip above the terminal says who it is. "Take over" there stops all agents from
typing until you press "Give back". That holds in Autopilot, and for a question that you had said yes to before. What an agent has typed
and no program has taken yet is dropped, but for the one key that is on its way in that moment. Reading goes on.
The agent is told in words that you have taken over, also if its keys were still waiting then, and that it is not to look for another way.

## What you have sent to the background

"Run in background" makes [a background task](../terminal.md#the-background) of what runs in the terminal. Agents find it in
`list_tasks`, which says that it is from your terminal, and read it with `task_output`. `send_to_task` and `stop_task` refuse it and say
why: you have started it, so you end it. What an agent was still typing when you sent it there is dropped, but for the one key on its way.
Your secrets are hidden in the output and in the list as in the terminal, and while one cannot be read, neither is told. To bring it back into the terminal is for you alone, and no tool does it.
