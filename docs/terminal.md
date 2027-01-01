# The terminal

Each chat can have one real terminal, in a tab of the side pane. The person types in it, and agents of the chat can read it and, once
they may, type as well. Of this only what stands under [what is shared](#what-is-shared) as "there" is built by now.

## Who has what

| Part | Where | Does |
|---|---|---|
| The shell in its pseudo console | `crates/core/src/terminal/windows.rs` and `mac.rs` | four functions, and nothing else |
| The screen and the lines above it | `crates/core/src/terminal.rs` | reads the codes with `alacritty_terminal`, keeps 10,000 lines, answers windows and tools |
| What both say to each other | `crates/link/src/terminal.rs`, there | plain data |
| The drawing and the keys | `crates/ui/src/terminal.rs` | takes what `link` has, says what was typed |
| The tab | `crates/app/src/side/terminal.rs` | fills the component |

The screen is kept in the runner and nowhere else. So an agent reads the same as the person sees, a window that comes later sees all of
it, and one on another computer needs no more. Only the two files of the first row know which system it is. A window asks the runner
whether it can have a terminal (`Said::Possible`), for it can itself run on another system.

## The four functions

Somebody who writes `mac.rs` writes these. They know bytes, sizes and programs, and nothing of codes, screens, chats or tasks.

| Function | Takes | Gives |
|---|---|---|
| `start` | the program that is the shell, or none for that of the person; folder, environment, size | the console with what it prints, what is typed into it, and its end with the code; or why not |
| `resize` | the console, a size | nothing, or an error |
| `running` | the console | the programs that the shell itself has started: number, command line, since when |
| `end` | the console | nothing |

**`start`**
- The shell of the person is PowerShell 7 on Windows, or else Windows PowerShell, and on a Mac the one that their own Terminal opens. It
  reads their profile.
- After it the shell runs in exactly this folder, size and environment. Every program that it ever starts belongs to the console from its
  first moment, so that none can get away from `end`.
- If it fails, nothing is left: no process, no console, no open handle. A folder that is gone is an error of its own, and is found before
  anything is started.
- What is printed comes as it is, cut anywhere, also within a letter. All that was printed before the shell has ended comes before its end.
- The runner reads all the time, also while nobody looks and while `end` works. A console that nobody reads can stand still.
- If the runner crashes, the system ends the shell and all that it has started.

**`resize`**
- After it the programs in the console know the new size. The same size again does nothing.
- Once the shell has ended it does nothing and is no error. If it fails, the old size holds and the console works on.

**`running`**
- It changes nothing and can be asked at any time. An empty list means that the shell waits for a command, or works by itself: a loop of
  PowerShell is no program and cannot be seen from outside.
- Programs of the console itself, such as `conhost.exe`, are not in it. Neither is what a program has started in turn.
- Once the shell has ended, the list is empty. What cannot be read of one, such as the command line of a program with more rights, is
  replaced by its name.

**`end`**
- After it there is no process left of the shell and of all that it has started, no console and no handle. It comes back only then.
- It asks no program whether it wants to end. The question to the person was before that.
- A second time, or after the shell has ended by itself, it takes away what is left and is no error. Dropping the console does the same.
- It has a limit of time within which it comes back whatever the programs do, and it holds up no other chat.

To the background and back is none of these. The console with its screen only changes its owner, from the terminal to a task or back, and
the programs in it notice nothing.

## What is shared

- **Asking and telling**, there. `Wish` is what a window asks, `Answer` what comes of it, and `Said` what every window hears by itself.
  They belong into `Ask`, `Reply` and `News` of `messages.rs`, with the chat beside them: that is added with the runner.
- **A screen goes only to who asks for it.** A window sends `Look` with the number of the view that it has. The answer comes once there is
  something newer, and has the rows that differ. So whatever comes between two frames is left out, the last state never is, and a slow
  window makes nobody wait.
- **Lines have numbers**, from the first that was printed. Somebody who has scrolled up asks for a line and not for a distance, so new
  output does not move what they read. In another width all lines are wrapped anew and numbered anew.
- **Cells.** A `Piece` has letters that look alike. Of `Letters::Each` every `char` has one cell. A letter of two cells, or one of several
  `char`, is a `Letters::One` by itself and says how many cells it has: it mostly comes from another font, whose width is not ours, so the
  window gives it the room of its cells.
- **Colours** are numbers or a colour of the program's own. What the first 16 look like is for the theme.
- **Keys** become codes in the window, by the `Modes` of the last view. What is pasted goes as it is, and the runner makes `marked` of it,
  for only there it is sure whether the program asks for the mark at this moment.
- **The number of a terminal** is that of its shell. What is asked for another one than the chat has is answered with `Gone`. So neither a
  key nor the yes to an agent reaches a shell that came later.
- **A task of the person** has `Task::from_terminal`, and `Task::can_go_to_terminal` says whether it can be brought back.

## What the measurements have shown

On 1 January 2027, on Windows 11 with an AMD Radeon in the processor, lurq 0.92.0, 120 by 50 cells. It is what the choices rest on.

- **`alacritty_terminal` 0.26 and not `vt100` 0.18.** With the same recorded output, in a narrower window `vt100` cuts lines off and the
  text is lost, while the other wraps them anew. `vt100` also knows no links, no struck and no hidden letters, and does not answer a
  program that asks the terminal something. Both show `vim`, `less`, Cyrillic, letters of two cells and emoji alike. 10,000 lines of a
  build take 32 MB and 38 MB.
- **Rows of text and not a canvas.** With all 50 rows new in each of 60 frames a second, a frame takes 2.0 ms in a release and 6.6 ms
  without optimization. A canvas takes 5.8 ms and 41 ms with letter by letter, and 12.6 ms and 214 ms with whole runs, so it does not
  hold without optimization.
- Each row is a component with its own signal. A letter of two cells is an element of its own, and that is what costs: 50 rows with 11 of
  them each take 9.9 ms in a release and 60 ms without optimization.

What was learned for the runner:

- After another size Windows prints the whole screen again from its first row. `alacritty_terminal` has wrapped the same lines anew by
  then and may have moved some of them above the screen, so these stand there twice. The undocumented flag 2 of `CreatePseudoConsole`
  changes nothing about it.
- `alacritty_terminal` does not say how many lines have left the screen once its 10,000 are full. With `scroll_display` one line up before
  some output is read, `display_offset` grows by exactly that number.
- It answers what a program asks the terminal as `Event::PtyWrite`, and that has to be typed into the console.
