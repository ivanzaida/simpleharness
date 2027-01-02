Reads what a background task has printed since you last read it, and says whether it still runs. Of much output you get the beginning and the end. It answers at once unless you say what to wait for. When a task of yours ends you are told anyway, so wait for that only if you need it within this turn, and never ask again and again. If you do not have what was read before, read `from_start`.

## task

The number of the task.

## from_start

Read all it has printed since it began, also what was read before.

## wait_for

`output` waits until there is something new, or the command has ended. `end` waits until the command has ended. If you were told that it has, and that something is still running, `end` waits for that.

## timeout

How long to wait, in milliseconds. {wait} if left out. The task goes on after it.
