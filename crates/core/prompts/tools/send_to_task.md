Types into a background task that was started with `run_in_background`, as if at its keyboard. Read what it answers with `task_output`. For a command that reads its input to the end, `close_input` is that end. Keys such as Ctrl+C cannot be sent; `stop_task` ends a task.

## task

The number of the task.

## text

What to type.

## enter

Press Enter after the text, which it does if this is left out.

## close_input

Close its input after that. Nothing more can be typed then. It can be closed without a text.
