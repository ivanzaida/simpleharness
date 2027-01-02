Types into the terminal that the user has open beside this chat, as if at their keyboard, and gives what the screen shows a moment later. Use it only where they want something done in their terminal, or to answer a program that runs there. For your own commands use `run_command`. Look with `terminal_output` first: what you type goes to whatever runs there, and behind what the user may have begun to write. The user is asked before each call and sees all of it, so type one thing at a time.

## text

What to type. Each line end in it is an Enter, and each tab is the key Tab.

## enter

Press Enter after the text, which it does if this is left out. Without a text, or with `keys`, it does not unless you say so.

## keys

Keys to press after that, in this order: {names}, or Ctrl with a letter such as `Ctrl+C`, which interrupts what runs.
