# Commands and background tasks

Part of [the built-in tools](../tools.md).

## `run_command`

| Argument | | |
|---|---|---|
| `command` | text | the command, of one line or many |
| `description` | text, optional | what it does, in a few words for you |
| `workdir` | text, optional | the folder to run it in; otherwise the project's folder |
| `shell` | `powershell` or `bash`, optional | Windows PowerShell 5.1 unless it says `bash`, which is Git Bash and offered only if Git is installed |
| `timeout` | number, optional | how long to wait for its end, in milliseconds: 120,000 if left out; more than 600,000 counts as that |
| `run_in_background` | yes or no, optional | do not wait for it at all |
| `wake` | text, optional | what the agent is told of it in the background, besides its end: a pattern for lines, or `never` for nothing, see [being told](#an-agent-is-told-when-a-task-ends) |

Each command has a shell of its own, so a folder or a variable set by one is gone for the next. The answer says how it
ended and what was printed, errors and all, in the order it came:

```
Exit code 1 after 3.2 s.

running 2 tests
...
```

Any exit code but 0 is a failed call. In PowerShell it is that of the last program that ran, or 1 if the last statement
itself failed. What a program writes to its errors does not count as a failure, also where the command redirects it, as
in `cargo build 2>&1`. A program that PowerShell ends because the command wants no more of its output, as in
`git log | Select-Object -First 5`, has succeeded. One that it ends because of an error has failed.

PowerShell holds a table back for a moment, such as that of `pwd` or `Get-Process | select Name, Id`. If the command then
ends with `exit`, `throw` or `-ErrorAction Stop`, PowerShell throws the table away, and all text after it. The agents are
told to leave out the `exit` or to pipe the table into `Out-Host`.

You read the `description` where the pointer or the focus rests on the command: in the chat, in the rows of the background tasks and
in an approval. It stands there with the name of the agent, for it is only what the agent says, and the whole command is below it.

- **It is never ended for taking too long.** When the time is over it goes on as a background task, and the answer gives
  its number. What a command leaves running when it ends becomes a background task too.
- **A long output:** the agent gets the first and the last 16 KB, without colours, and is told how much is missing. Of a
  progress bar it sees only the last state. The runner keeps up to 64 MB of each output; beyond that the middle goes, and
  the first 1 MB and the last 63 MB stay. The window shows you the last 4 MB and says how much came before it, and how much of
  that is no longer kept.
- **Nobody is there to answer.** A command finds nothing to read, so one that asks gets an end instead of waiting:
  `Read-Host` fails, and so does Git when it wants a password. Git also opens no editor and no sign-in window: sign in
  once yourself. A program that opens a window or asks at the console in a way of its own can still wait; it then goes
  to the background when the time is over.
- **Umlauts and emoji** come through in both shells. A program that insists on another encoding than UTF-8 shows a `�`
  for them.
- **Your PowerShell profile is not loaded**, and your rules for scripts stay as they are. Windows allows none unless you
  change that, which stops `npm` in PowerShell. The agents are told to call `npm.cmd` then.

Two commands of one chat, or a command and a change to a file, never run at the same time, except for those in the
background. Another chat does not wait for them.

It refuses an empty command, one of more than 32,000 characters, a folder that does not exist, and `bash` where there is
no Git Bash. In a folder whose path has more than 258 characters Windows starts no program at all. The agent is told so
and can run the command in a folder further up.

## Background tasks

A task belongs to its chat. It goes on when the turn is over, when you press Stop, when another agent takes over and
when the window is closed. It ends by itself, when you or an agent stop it, or with the runner, also when that crashes,
and everything it has started ends with it. Stop during a turn ends the command that the agent is waiting for, with all
it started, and leaves the background alone.

### An agent is told when a task ends

An agent need not wait for a command that takes long. It ends its turn, and when the command has ended it is told and goes on, also
when no window is open. The runner stays until then.

- **Which commands.** Those that were started with `run_in_background` and those that went there because they took long. What a
  command that is over has only left running wakes nobody when it ends, and neither does a task that you or an agent have stopped,
  or that ended with the runner.
- **When.** An agent that works is told after its current step, once a question or an approval that is open has its answer. If
  nothing works, a turn begins by itself, with the agent, the account, the model and the effort that started the command. If another
  agent works, that turn begins after its own. A message of yours that waits goes first, and what the agent has not been told yet
  comes together with it. What ends within a second begins one turn.
- **What it reads.** The number of the task, its command, the exit code, how long it took and what it has printed since the agent
  last read it, with the limits of `run_command`; of several tasks at once no more than 64 KB together. An agent that has read it to
  its end with `task_output` is not told a second time.
- **With `wake`** it is told of lines as well, while the command goes on, and of those that something prints which a command has left
  running: a pattern as [`search`](finding.md) takes it, such as
  `Listening on|^error`. A line counts once it is over, without its colours; of a progress bar only its last state, and of a very long
  line the first 4 KB. Lines that come within a second are told together, then at most every 30 seconds, 20 of them and how many more
  there were. `never` tells nothing, not even the end.
- **It is no order.** The message says that it comes from the app and not from you, and what a program has printed stands between
  two lines with a random code, as a web page does. A turn that begins in this way may do what the mode of the chat allows at that
  moment, and asks for everything else as always.
- **A helper** is told as long as it works, also after the turn of its agent. After that the agent that it works for is told, and which
  helper had started it, whichever agent the chat has by then.

Nobody is told by itself, and the chat keeps it for you to pass on, with a button beside the line of the task:

- after you have pressed Stop or gone back in the chat, and after the runner was started again, until you say something. Your next
  message brings it along, and so does "Try again";
- if the account is at its limit or signed out, or something else keeps the turn from beginning. The reason is kept with it. While it
  is the account that keeps it, it can be told with another account of the same agent;
- after 20 turns in a row that began by themselves, without a message or an answer from you. So an agent that starts one task after
  the other does not use up an account overnight.

It stands in the chat like a message, where the agent got it, as one line with the command and what became of it. A click on that opens
the output of the task. Going back to before it makes it untold again, and a command whose call
you have gone back behind wakes nobody any more. An agent that joins later reads there what has ended, without what it printed.

### What is kept

The last hundred commands of a chat that are over can still be looked at. Those of all chats together take no more than
1 GB of the disk: what was over first goes first. All of it is gone when the runner ends.

### `task_output`

| Argument | | |
|---|---|---|
| `task` | number | the task |
| `from_start` | yes or no, optional | read all it has printed, also what was read before |
| `wait_for` | `output` or `end`, optional | wait until there is something new, or until the command has ended |
| `timeout` | number, optional | how long to wait at most, in milliseconds, as for `run_command` |

It gives what is new since the same agent last read it, and says whether the task still runs. An agent that has not read
it yet gets all of it, with the limits of `run_command`. Each helper counts as an agent of its own. One that had to begin
anew counts as the one that it was, and reads `from_start` to get what that was told.

When the task ends the agent is told anyway, so it waits here only for what it needs within its turn.

Whatever it waits for, it answers when the command ends, even if that leaves something running, and at once if the
command had ended before without the agent being told. Asked to wait for the `end` again, it waits until the rest is over
too.

### `send_to_task`

| Argument | | |
|---|---|---|
| `task` | number | the task |
| `text` | text, optional | what to type |
| `enter` | yes or no, optional | press Enter after the text, which it does unless told otherwise |
| `close_input` | yes or no, optional | close the input after that; nothing more can be typed then |

Only a command that was started with `run_in_background` can be typed into. One that went there because it took long
cannot. Keys such as Ctrl+C cannot be sent.

The input of a command in the background is open, so one that reads it to its end, like `sort` or `rg` without a path,
waits until an agent closes it with `close_input`. This can be done without a text.

### `list_tasks`

It takes nothing and lists the background tasks of this chat with their state: all that run, and the last ten that are
over.

### `stop_task`

It takes `task` and ends it with everything it started.
