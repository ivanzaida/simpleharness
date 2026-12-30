Runs a command in a shell on the user's {computer}. The answer has the exit code, the time and what was printed, stdout and stderr together; of a long output you get the beginning and the end.
- Each call has a new shell. A folder or variable set in an earlier call is not set any more; use `workdir`.
{about}
- A command that takes longer than `timeout` is not ended. It goes on as a background task, and so does whatever a command leaves running. So does one that you wait for when the user writes to you meanwhile: its answer comes early and says so. Read what they want, and do not start that command again.
- Start servers, watchers and other things that do not end with `run_in_background`. `task_output` reads what they print.
- When a background task ends you are told, with what it has printed, also when your turn is over by then. So if nothing else is left to do, say what you wait for and end your turn: you go on when it has ended. With `wake` you are told of lines that it prints as well, or of nothing.
- Nobody can answer a question of the command, so give it all it needs, such as `git commit -m`. Only a command started with `run_in_background` can be typed into, with `send_to_task`.
- The input of such a background command stays open. One that reads it to its end, like `sort`, or `rg` without a path, waits until `send_to_task` closes it.
- Use file tools to read, search or change files. Rename, move or delete text files with `apply_patch`, never with Remove-Item, del, rm or mv. Builds, git and formatters are fine.

## workdir

The folder to run it in, relative to the workspace or absolute. The workspace if left out.

## shell

{shells}. `{default}` if left out.

## timeout

How long to wait for its end, in milliseconds. {wait} if left out.

## run_in_background

Do not wait for it at all.

## wake

What you are told of it while it runs in the background, besides its end: a regular expression, as `search` takes it, for the lines that you want to hear of as soon as they are printed, such as `Listening on|error`. `{never}`: nothing, not even its end.
