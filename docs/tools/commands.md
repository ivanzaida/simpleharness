# Commands and background tasks

Part of [the built-in tools](../tools.md).

## `run_command`

| Argument | | |
|---|---|---|
| `command` | text | the command, of one line or many |
| `description` | text, optional | what it does, in five to ten words in your language, for somebody who does not read commands |
| `workdir` | text, optional | the folder to run it in; otherwise the project's folder |
| `shell` | `powershell` or `bash`, optional | Windows PowerShell 5.1 unless it says `bash`, which is Git Bash and offered only if Git is installed |
| `timeout` | number, optional | how long to wait for its end, in milliseconds: 120,000 if left out; more than 600,000 counts as that |
| `run_in_background` | yes or no, optional | do not wait for it at all |
| `secrets` | names, optional | the [secrets](#secrets) that this command needs; offered only if there are any |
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

You read the `description` in place of the command in the line at work, in the line of the step, in the rows of the background tasks
and in every line about such a task.
Without one the command itself stands there. The whole command is one step away, for the words are only what the agent says:

- where the pointer or the focus rests on them, below the name of the agent and its words;
- once the step is opened, first and with a button that copies it, and then what it printed. A command in the background has both in the
  pane, also without words.

A program that a script of yours has started runs without a shell. Its line is there to be read, not to be copied: opened, it has only
what was printed.

An approval has the command first and whole, and the words only where the pointer or the focus rests on it. The log and the search of a
chat keep the command.

- **It is never ended for taking too long.** When the time is over it goes on as a background task, and the answer gives
  its number. What a command leaves running when it ends becomes a background task too.
- **You need not wait for it either.** When you [steer](#a-message-that-steers-lets-go) while an agent waits for a command, the
  command goes on as a background task, untouched, and the agent has your message at once.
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

## Secrets

A secret is a value that a command needs and no agent is to read, such as a token. You add it in the settings of a project, or under
"General" for every project: a name such as `GITHUB_TOKEN`, the value, and a few words on what it is for. Agents are told the names and
the words of those that they can use here, and never a value.

- **Only the command that names it gets it.** `run_command` takes the names in `secrets`, and the runner puts the values into the
  environment of that command and of what it starts: `$env:GITHUB_TOKEN` in PowerShell, `$GITHUB_TOKEN` in Bash. The next command has none
  of it. It is the same in the background, for a helper and in a worktree, where the secrets are those of the project.
- **You are asked, in Autopilot too.** The question names each secret of the command. "Allow" is for this one command. "Allow this secret
  in this chat" is for every command of the chat that names it, and not for another secret; whether the command itself asks is decided
  by the mode as always. It holds until the runner ends, also with a new value, but not for a secret that you remove and add again.
- **One of the project goes before one of the same name for every project.**
- **What is not there is refused.** The agent is told which there are, and that only you can add one.
- **The value is blacked out**: where it turns up you, the agent, the chat, the log and all that is saved have `[hidden]` in its
  place. That is so in what every command of this chat prints from then on, also one that ran before, in a background task and in the
  lines of `wake`, and in what any tool answers to an agent, such as `read_file` for a file into which a command has written it. It is so
  too where an agent or a helper repeats the value in a call, as in a command or its `description`: the call runs as it was given, and the
  chat shows and keeps it with `[hidden]`. What stood in the chat before the value was first used stays there as it is. An agent
  cannot save such a file with the word `[hidden]` in it.
- **What an agent writes itself has none of your secrets in the chat**, neither those of the project nor those for every project, also if no
  command has had them yet: its text, its thoughts, the task of a helper, what a helper says, a question, a plan, a planned message,
  what is written between agents, and the answer of a tool that repeats any of it show and keep `[hidden]`. So does the log of the tools,
  and so do the background tasks: the command and its description. What a command prints has none of them either, for you and for the agent,
  and is not on the disk with one.
  Two options of a question that differ only in a secret get a number behind them. While an agent writes, only the end of its text waits,
  and only if a secret could begin there, until the next letters show that it is none. If the value of a secret cannot be read, the text
  comes all the same without that one being hidden, the log of the app says so, and it is tried again after a second. What stood in the
  chat before you added a secret stays there as it is.
- **What the app tells a model of a chat has none of your secrets in it**, neither those of the project nor those for every project, also
  if no command has had them yet or you have added them only after it was said. That is so for an agent that joins the chat or has lost
  its session, for the [model that judges a goal](later.md), for a task, a message or a question between an agent and its
  [helper](helpers.md) and what the helper says at its end, for a [message, a list or a brief](chats.md) that goes to another chat, for a
  message that was planned and the list of them, and for what a [command of your own](../scripts.md) reads of the chat. If the secrets cannot be read, nothing
  of that is sent, and you or the agent are told why. A [worktree](../worktrees.md) gets its name without them, but one that is made
  already keeps the name of its folder and its branch. **What you write yourself goes as it is** to the agent that you write to, but with
  `[hidden]` to another agent or account with which you try it again. What you write after a [command of your own](../scripts.md) in
  JavaScript stands in the chat with `[hidden]`, and only the command gets it as it is. An agent still knows what it has read or written in its
  own session. That of a model that is reached with a key, such as DeepSeek, is saved by the app: there it finds `[hidden]` in what it wrote
  in an earlier turn.
- **Where it is kept**: in Windows Credential Manager, on a Mac in the Keychain, and nowhere else. It is never shown again and can only be
  replaced. The settings have the name, the words, the project and when it was used last. Removing a project from the list removes its
  secrets.

### What blacking out cannot do

It is no lock. A command that has a secret can do with it what it likes, so allow it only to one that you would give it yourself.

- **Found** is the value as it is, as JSON writes it, or as an address does, whatever these escape, each of its lines with 6 characters
  or more, and the part behind the first space, as in `Bearer …`. It is found also if a program breaks it over two lines, indents these
  in another way, colours a part of it, writes it in UTF-16, escapes a second time what JSON or Python has escaped
  (`\\xc3\\xbc`), or leaves out its end or its middle with `...`, as PowerShell does.
- **Letters beyond ASCII**, such as `ü` or `€`, are found also as the code page of the console or of Windows has them, where a program has
  read UTF-8 in such a code page, as Python escapes them (`\xfc`, `\u20ac`) or prints their bytes (`b'\xc3\xbc'`), and with `?` or
  `\u{FFFD}` for a missing letter, once or for each of its bytes. The rest of the value goes with them. If nothing but `?` or `\u{FFFD}` is
  left of a value, that stays, and shows how long it is.
- **Not found** is what a command makes of it: in capital letters, backwards, as Base64, without the marks on its letters, encrypted, one
  letter at a time, as the bytes of UTF-16 that Python prints (`b'k\x00e\x00y\x00'`), escaped three times or more, with more than
  256 bytes of colours or line breaks between two letters, or only a short piece. Nor can anybody see that a command sends it away or
  tells something about it, such as its length.
- What a command has written into a file stays there. An agent of another chat reads it, or of this one after the runner has begun anew. The
  chat keeps no text of a file with a secret of the project or of every project in it, also if no command has had that one, and shows none
  of it in the changes. So when you go back that file stays as it is.
- No agent makes a file with one of these secrets in its name or moves one there: that is refused. A command can. If an agent then
  changes that file, the chat has its name with `[hidden]`, and a number behind it if there are two such names. When you go back it
  stays as it is. Nothing that is saved says which file it was, so a change after the chat was opened anew is another line with another
  number. After a crash in the middle of such a change a file `.simpleharness-…` can be left beside it.
- A program can leave its environment to one that goes on after it, and every program that you run can look into the environment of another.
- It takes away too much rather than too little: a value that is also an ordinary word is hidden wherever that word stands. A value of fewer
  than 6 characters is therefore refused.
- The beginning of a value at the end of what was printed is held back until more comes, or until the command ends.

A name has only letters, digits and `_`, and no digit first. On Windows capital and small letters are the same. Names that change how
programs start are refused, such as `PATH`, `COMSPEC`, `NODE_OPTIONS`, `LD_PRELOAD`, all of `GIT_CONFIG…` and `PYTHON…`: else such a value
would be a command.

## A message that steers lets go

A message by Ctrl+Enter, or by the arrow "Steer", reaches the agent at once, also while it waits for something that takes long. What it
waits for is not stopped: it goes on in the background, and the agent is told when it ends. Its answer says so: that the thing still
runs, under which number, what it has printed so far, and that the agent was let go because you have written. The message comes right
after it, in the next request to the model.

| The agent waits for | |
|---|---|
| `run_command` | is let go: the command is a background task from then on |
| `task_output` with `wait_for` | is let go: the task runs as before |
| `delegate`, and `send_message` to a helper that it waits for | is let go: the [helper](helpers.md) works on, as one in the background |
| a script of `browser` or `computer` | is not: a script that is cut off leaves a page or a program half done, and nobody could read its end |
| `use_command`, a tool of a server | is not: what they bring has nowhere to go but this answer |
| `web_search`, `web_fetch` | is not, for the same reason: a search can take a minute, and a page half of one |
| everything else | is not: it works on this computer, and is over soon |

- **Several at once:** all of them that can be let go are. If one cannot, the agent has your message when that one is over, and the line below
  the message says for what it waits: "Claude Code reads this when the script in the page is over".
- **What begins while the message still waits** is let go at once. Only a command has half a second first, for most are over by then, and
  once one has used that up the next ones have none.
- **It is not let go** by Enter, which queues, by a planned message, by one from another chat or from a helper, or by what the app has to
  say. Nor while an approval or a question waits for you in the chat: once you have answered, it is.
- **Helpers and scripts** that wait for a command themselves go on waiting: you have written to the agent and not to them. So does the
  check of a goal, and the goal is not checked while such a command runs.
- **Stop** in the same turn ends such a command, with all it started, as it would have if the agent still waited for it. Once that turn is
  over it is like any other in the background, and you stop it in the list of tasks.
- **Codex** takes no message in the middle of its turn. It is ended as soon as it has the answers of its tools, and goes on in the same
  conversation with your message.

## Background tasks

A task belongs to its chat. It goes on when the turn is over, when you press Stop, when another agent takes over and
when the window is closed. It ends by itself, when you or an agent stop it, or with the runner, also when that crashes,
and everything it has started ends with it. Stop during a turn ends the command that the agent is waiting for, or was waiting for in that turn until you steered, with all
it started, and leaves the background alone.

### An agent is told when a task ends

An agent need not wait for a command that takes long. It ends its turn, and when the command has ended it is told and goes on, also
when no window is open. The runner stays until then.

- **Which commands.** Those that were started with `run_in_background` and those that went there because they took long or because you
  have steered. What a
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

It comes back early if you [steer](#a-message-that-steers-lets-go) meanwhile.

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
over. What the user has started in their terminal and sent to the background is there too. An agent can read it with `task_output`, and
neither type into it nor stop it.

### `stop_task`

It takes `task` and ends it with everything it started.
