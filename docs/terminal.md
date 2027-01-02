# The terminal

Each chat can have one real terminal, in a tab of the side pane. The person types in it, and agents of the chat can read it and, once
they may, type as well: what they get is in [the two tools](tools/terminal.md). All of it is there on Windows, and
[the Mac](#what-is-left-for-the-mac) is still to come.

## Who has what

| Part | Where | Does |
|---|---|---|
| The shell in its pseudo console | `crates/core/src/terminal/windows.rs` and `mac.rs` | the four functions, and nothing else |
| What both systems have alike | `crates/core/src/terminal.rs` | the environment, and which programs count |
| The screen and the lines above it | `crates/core/src/terminal/screen.rs` | reads the codes with `alacritty_terminal`, keeps 10,000 lines, answers windows and tools |
| The output of a task | `crates/core/src/terminal/transcript.rs` | makes one text of what stands on the screen |
| A console with its screen, whoever has it | `crates/core/src/terminal/live.rs` | reads, types, looks what runs, ends |
| The one of each chat | `crates/core/src/work/terminals.rs` | opens, closes, gives to the background and takes back |
| The task of the person | `crates/core/src/tasks/of_terminal.rs` | goes on until nothing runs in it |
| What is typed, until the console has it | `crates/core/src/terminal/keyboard.rs` | keeps the order, drops what an agent typed before "Take over" |
| The keys that an agent can press | `crates/core/src/terminal/keys.rs` | names them, shows them in the question, makes their codes |
| The tools of the agents | `crates/core/src/tools/terminal.rs`, and `work/room/terminal.rs` for the one of the chat | read and type |
| What both say to each other | `crates/link/src/terminal.rs` | plain data |
| The drawing and the keys | `crates/ui/src/terminal.rs` | takes what `link` has, says what was typed |
| The tab | `crates/app/src/side/terminal.rs` and the folder beside it | fills the component, asks before it closes, knows who has the keyboard |

The screen is kept in the runner and nowhere else. So an agent reads the same as the person sees, a window that comes later sees all of
it, and one on another computer needs no more. Only the two files of the first row know which system it is. A window asks the runner
whether it can have a terminal (`Said::Possible`), for it can itself run on another system.

## The four functions

Somebody who writes `mac.rs` writes these. They know bytes, sizes and programs, and nothing of codes, screens, chats or tasks.

| Function | Takes | Gives |
|---|---|---|
| `start` | the program that is the shell, or none for that of the person; folder, environment, size | the console with what it prints, what is typed into it, and its end with the code; or why not |
| `resize` | the console, a size | whether the console prints its whole screen again after that, or an error |
| `running` | the console | every program that lives in it besides the shell: number, number of the one that has started it, command line, since when; or an error |
| `end` | the console | nothing, or an error that names what still lives |

Three small ones belong to them. `is_possible` says whether there is a terminal on this system at all. `code` of a program that `running`
has named says how it has ended, if the system tells anybody but its starter. `end_left` ends one that an earlier runner could not end:
it takes a number and a beginning, and leaves alone whatever has only the same number.

**What belongs to the console** is every program that is attached to it: a command of PowerShell, a server in a window of Node, and all
that these start in the same console. A program with a window of its own does not belong to it, and lives on: what the person opens from
here, such as their editor, is not for us to close. The same holds for a daemon that has let go of the console by itself. `running` does
not name them, `end` does not touch them, and they live on after the tab, the chat and the runner, also if that one crashes.

**`start`**
- The shell of the person is PowerShell 7 on Windows, or else Windows PowerShell, and on a Mac the one that their own Terminal opens. It
  reads their profile.
- After it the shell runs in exactly this folder, size and environment. Every program in its console belongs to it from its first moment.
- Ctrl+C reaches what runs in it, however the runner itself was started.
- If it fails, nothing is left: no process, no console, no open handle. A folder that is gone is an error of its own, and is found before
  anything is started.
- What is printed comes as it is, cut anywhere, also within a letter. All that was printed before the shell has ended comes before its end.
- The runner reads all the time, also while nobody looks and while `end` works. A console that nobody reads can stand still.
- If the runner crashes, the system ends the shell and all that belongs to the console.
- Called a second time it gives a second console of its own, and the first one goes on as before. Neither knows of the other, and the end
  of one ends nothing in the other. That a chat has only one is seen to by whoever calls it.

**`resize`**
- After it the programs in the console know the new size. The same size again does nothing.
- Once the shell has ended it does nothing and is no error. If it fails, the old size holds and the console works on.

**`running`**
- It changes nothing, and can be asked at any time and again and again.
- It names every program that belongs to the console and lives, whoever has started it and whether that one still lives. So it goes by what
  belongs to the console and never only by the children of the shell: a launcher starts a server and ends, and the server is still there.
  Programs of the console itself, such as `conhost.exe`, and the shell are not in it.
- An empty list is a promise that nothing runs. Whenever the system does not say which programs there are, it is an error, and never an
  empty or a shorter list. A program that ends meanwhile is left out and is no error.
- If only something of one program cannot be read, it stays in the list: its name stands for the command line, and it has no starter if that
  is not known. Numbers are given anew by the system, so one that began after the program is not its starter.
- A loop of PowerShell is no program and cannot be seen from outside, and no more can a command of its own, such as `Start-Sleep`. With it
  the list is empty: the terminal says that nothing runs, closes without a question and has nothing for the background. In a task it is seen
  only while it starts programs: see [below](#the-background).
- Once the shell has ended, it names what is left, and after `end` nothing.

**`end`**
- After it there is no process left of the shell and of all that belongs to the console, no console and no handle.
- It asks no program whether it wants to end. The question to the person was before that.
- A second time, or after the shell has ended by itself, it takes away what is left and is no error. Dropping the console does the same.
- It has a limit of time, 5 seconds on Windows, within which it comes back whatever the programs do, and the limit wins. If something
  still lives then, such as a program with more rights than ours, it is an error with what that is, or with nothing if it is not known. It
  holds up no other chat.
- After an error nobody says that it is closed: the person is told what does not end, the terminal stays and can be closed again, and
  a task is not over and tries again each second. Whoever has asked to stop that task or to delete its chat gets the same error, and the
  chat stays. The log has the programs, by name and number and without what was given to them. The runner remembers number and beginning
  of each, and its next start takes away what is still there.

What `running` gives is made into `Runs` in the shared part, alike for every system:
- An error is `Runs::Unknown`, and it is asked again. That counts as if something ran: the cross on the tab asks, `ToBackground` moves it,
  `BringBack` has the two change places, and a task goes on. Nothing is closed and no task is over by it. Only an empty list does that, or
  the word of the person. A task that begins so is named by its shell.
- A program counts if its starter is the shell, is not known or no longer lives. What a counted one has started is a part of it: `cargo run`
  is one program and not three. Once a launcher has ended, the server that it has left counts in its place.
- Of those that count, the one that began first is shown, with its own command line and its own time. The others are only counted.
- Before `Close` ends anything it asks `running` again, for a program can have begun since the window was last told. Unless it is
  sure that nothing runs, it ends the console only with the yes of the person, `even_if_it_runs`, and else answers `StillRuns`.
- If the shell of a terminal ends by itself, for the person has typed `exit`, the runner calls `end`, as the window of any terminal does. In
  a task it waits until `running` gives an empty list.

To the background and back is none of these. The console with its screen only changes its owner, from the terminal to a task or back, and
the programs in it notice nothing.

## The background

- A task of a terminal is over once nothing has run in it for a second, for between the two programs of `a; b` nothing runs for a
  moment. Then its shell ends too. A loop of PowerShell that starts a program less often than that ends with it.
- Its code is that of the program that was shown last. If the system does not say it, it is 0.
- Once it is brought back, its output is closed, and whoever waits for more of it is told that it is over.
- "Take over" belongs to the console: after the way to the background and back still no agent types there.
- Its output begins with all the lines that the terminal still had. Hidden letters, such as a password, are blanks in it. What a
  program has drawn on the second screen, as `vim` does, is not in it. If a line above the cursor is written anew after it was told, it
  comes a second time, as it was in the end.
- If something runs in the terminal when a task comes back, the two change places. Else the terminal ends and the task takes its place.
- From the moment it goes there no key of an agent gets in, not even one that waited already. The one key that is on its way cannot be
  called back. What an agent typed before that stays dropped when the task comes back.
- Agents find it in `list_tasks` and can read it, and neither type into it nor stop it. While a secret of the person cannot be read, its
  output is not told, and the list names neither its command nor its folder. It wakes nobody, holds up no goal, and
  is not named in the memory of a chat that is summed up.
- Stopping everything in a chat ends its tasks and leaves its terminal. If a program in a task does not end, the window that closes is told
  which one and stays. No terminal outlives the window here, though the runner may
  stay for what is planned. So a window that closes asks the runner what runs, `SayWhatRuns`, for what it was told can be old. If nothing
  does, it ends the shells. Otherwise it asks the person: "Stop everything and close" ends all terminals, and "Close and keep working" makes
  a task of what runs in each. The window closes only once the runner has said of every terminal that it has ended or moved. Otherwise it
  stays and says why, after 5 seconds also if no answer comes. A runner that hangs is not to hold it for ever: "Close and keep working"
  once more then closes it without waiting. A window for another computer leaves the terminals there alone. What runs in a terminal counts
  before the runner lets itself be closed, is updated or moves its data, and before a worktree is removed. A shell in which nothing runs is
  ended for these.

## When an agent types

- **Whether it may is looked at where it is typed**, in `work/terminals.rs`, under the same lock that "Take over" needs. So
  a shell that came later gets nothing that was meant for the one before.
- **What is typed waits in `keyboard.rs`**, for a program can be slow to take it. There the keys of an agent go in one by one, each only if
  nobody has taken over since they were typed. The agent is told that they are typed only once the last one is in,
  and after three seconds how far they can have come.
- `Types` says who types: everybody, an agent by its name, or only the person. An agent stands there from its keys on until five seconds after
  the last ones, so that the strip can be read and pressed. The window only draws it.
- The arrows, Home and End have other codes while a program asks for them, as `vim` does. So the runner makes the codes when it types and not
  before the question.

## What is shared

- **Asking and telling.** `Wish` is what a window asks, `Answer` what comes of it, and `Said` what every window hears by itself.
  In `Ask`, `Reply` and `News` of `messages.rs` the chat stands beside them.
- **A screen goes only to who asks for it.** A window sends `Look` with the number of the view that it has. The answer comes once there is
  something newer, and has the rows that differ. So whatever comes between two frames is left out, the last state never is, and a slow
  window makes nobody wait. Of one window only one `Look` at a terminal waits: a newer one has the one before answered at once.
- **No size is larger than a screen.** A window can be one on another computer, and each of the 10,000 lines takes memory for every column.
  So the runner holds what it is asked for to 1,000 columns and 500 rows, `Size::within_a_screen`.
- **Lines have numbers**, from the first that was printed. Somebody who has scrolled up asks for a line and not for a distance, so new
  output does not move what they read. In another width all lines are wrapped anew and numbered anew.
- **Cells.** A `Piece` has letters that look alike. Of `Letters::Each` every `char` has one cell. A letter of two cells, or one of several
  `char`, is a `Letters::One` by itself and says how many cells it has: it mostly comes from another font, whose width is not ours, so the
  window gives it the room of its cells.
- **Colours** are numbers or a colour of the program's own. What the first 16 look like is for the theme.
- **Keys** become codes in the window, by the `Modes` of the last view. What is pasted goes as it is, and the runner makes `marked` of it,
  for only there it is sure whether the program asks for the mark at this moment.
- **The number of a terminal** is that of its shell. What is asked for another one than the chat has is answered with `Gone`. So neither a
  key nor the yes to an agent reaches a shell that came later. What is typed while a new one is asked for waits
  for the answer that names it, and is dropped if none comes.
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
  then and may have moved some of them above the screen, so these would stand there twice. The undocumented flag 2 of
  `CreatePseudoConsole` changes nothing about it. So `screen.rs` holds back what comes after a resize until that whole screen is there, finds
  the place where its rows are the same as ours, moves ours there and takes only the rows that differ. The first line can have lost its
  beginning there and has not here, and a blank can stand where a letter of two cells did not fit. Recordings of a real console hold this,
  with ten widths and with few rows and many in turn.
- What is printed between the new size and that screen is not told by itself: the console moves on by so many lines, `ESC[9;1H` and a `\n` for
  each, and then prints only what stands there in the end. If that is more than a whole screen, the lines between are lost, and nobody can
  know them.
- `NtQueryInformationProcess` with class 49 gives the console of any process. Only if the lowest bit is set is the number that of the console:
  a process in its first moment, and one with a window for good, has the number of its starter there instead, and that can be ourselves.
- A program that is started in a group of its own ignores Ctrl+C, and so does all that it starts. The runner takes that back for itself before
  it starts a shell.
- The console and its programs stay out of the job that ends with the runner, or those with a window would end with it. What ends them in a
  crash is that the pseudo console closes with its last handle. Only as long as the host of the console lives can be asked who is in it,
  so the runner holds on to the host from the first time it is known.
- The first `ESC[2J` of a console leaves an empty line above the screen, and `screen.rs` takes it away.
- `vte` 0.15 loses the letter after one that it gets in two parts, so none is given to it in parts.
- `alacritty_terminal` does not say how many lines have left the screen once its 10,000 are full. With `scroll_display` one line up before
  some output is read, `display_offset` grows by exactly that number.
- It answers what a program asks the terminal as `Event::PtyWrite`, and that has to be typed into the console.

## What is left for the Mac

There `is_possible` says no by now, and the runner tells the window. All of this was written by reading and was tried on no Mac.

| What | Where a part of it is already |
|---|---|
| `start` with `openpty`, `setsid` and `TIOCSCTTY`, and the shell of the person as a login shell | `crates/core/src/process/path_of_shell.rs` finds that shell |
| `TERM=xterm-256color` and a language, for an app that Finder starts has neither | `crates/core/src/tools/commands/shell/mac.rs` sets `LANG` |
| `resize` with `TIOCSWINSZ`. Nothing is printed again by the system, so it says no | |
| `running`: every process whose terminal is this one (`e_tdev` of `proc_pidinfo`), also in a group of its own | `all_below` in `crates/core/src/process/mac.rs` goes through the processes |
| `end`: `SIGKILL` to each of them until none is left, and only then the last handle closes | `Family::end` in the same file |
| The end with a crash of the runner | the watcher in the same file ends groups. Each job of a shell is a group of its own, so it has to go by the terminal |
| `end_left`, with the beginning of a process | |
| `is_possible`, which says yes from then on | |
| `Ending::wait` with `waitpid`, and `Held::code`, which is `None` there: the system tells it only to the starter | |
| The tests with a shell in the runner, which are left out in one place | `crates/core/tests/all/terminal.rs` |
| The same in the whole app | `crates/app/tests/all/whole.rs` |

Both suites type into a shell that is only played, `crates/core/tests/all/support/shell.rs`, with the same words and the same prompt on
every system. In the whole app the runner that practises plays it, once a test has asked for that. What the systems do in their own way is
in `windows.rs` and `mac.rs` of `crates/core/tests/all/terminal/played/`: also the two lines for the one test that starts the real shell of
the person, which on a Mac can be zsh, bash or sh and not fish. The one test with a program that cannot be ended is for Windows alone.

What is opened with `open` belongs to the system from the beginning, has no terminal and lives on by itself. A daemon that has called
`setsid` has none either. A program that has a window and was started by its file stays in the terminal there, unlike on Windows, and ends
with it, as in the Terminal of the Mac.
