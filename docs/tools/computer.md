# Using the apps on your computer

Part of [the built-in tools](../tools.md).

An agent can work in an app that has no other way in: press its buttons, fill in its fields, read what it shows. It writes a short
script for that, which works on the windows of one app and gives back what has changed. Every agent has the same tool for it, also one
whose model sees no pictures.

It is off until you switch it on in the settings, for in Autopilot nothing asks. While it is off no agent is told of it. Switched on, it is
there from your next message on. Switched off, it ends at once, also in the middle of a script. For files, commands and web pages an agent
has better tools, and is told so.

On a Mac you allow it in the system as well: in System Settings, under Privacy & Security, simpleharness needs "Accessibility" to read and
press in other apps and "Screen & System Audio Recording" for pictures of their windows. macOS asks for both at the first script, and until
both are there the agent is told what is missing and uses no app. They count from the next start of simpleharness on.

## `computer`

| Argument | | |
|---|---|---|
| `code` | text | a script in JavaScript |
| `description` | text, optional | what it does, in five to ten words in your language: the line of the step has them, and behind them the programs that were used. Without them the line has only the programs |
| `timeout` | number, optional | how many seconds it may take |

The script runs in a small engine of ours. It has the functions below and nothing else: no files, no network, no programs. So whatever it
does goes through the same check as a call of any other tool.

| It can | |
|---|---|
| find an app | by its name, also one that is not running yet. It learns the titles of windows only of an app that you allowed |
| look | the controls of one window as text, each with a number, and a picture of that window. Never the whole screen, and never another app |
| act | press a control, set its value, click, type, press keys, scroll, drag, by the number of a control or by a point in the picture |
| wait | until a text or a control is there or gone |

- **Related actions.** Get the window again in each script. A script can set several fields, check the result and continue
  in one call. After rows move, read the row again with `win.look()` before using a cell number. For a unique button in
  a known window, `win.waitFor({control: "Next"}, 2)` gives the current number of the first visible match.
- **Actions.** Brackets on a numbered control show the actions the app offers. Use `set` on an editable cell without
  clicking first. A control can offer more than one action. Some apps do not report everything they support.
- **Scrolling.** A table, list, tree or pane with a unique ID that only offers scrolling can keep its number as the
  scroll position and visible rows change. Its surroundings still count. Use a container marked `[scroll]` only for
  scrolling. To select a row or edit a cell, check the row again and use the current number of that row or cell.
- **Dates on Windows.** A native date picker showing `YYYY-MM-DD` without a checkbox can appear as `date` with its value.
  Use `win.set(number, "2030-08-21")`. Windows can show the day before the month. If both dates are ambiguous and the
  requested month and day differ, the tool refuses the change. A day above 12 that fits the displayed month can establish
  the order. The tool checks each part after entering it. If a check fails, look again because a field may have changed.
- **What comes back.** A script can read what changed and use it to decide the next step in the same call. Repeated looks at the
  same window with identical controls and no action between them show the text once, keeping the requested pictures.
  After the first look at a window, the answer can show just the changes and the controls near them. The script still gets
  the full text. Use `show(win.look({ full: true }))` to see it again. A look inside one control always shows its text.
  When the script is over, the agent gets what it asked to see and what has changed in the windows that it used. It
  stands between two lines, as with [the web](web.md), as something that does not come from you. If you said no to something, that stands
  behind them, for no program can say it in your place.
- **The least disruptive way first.** It presses the control itself. If that is not possible it sends the input to the window, which can stay
  behind others. Only if the app does not take that, it uses your mouse and keyboard.
- **You come first.** It uses your mouse and keyboard only once you have paused, and gives them back when you touch them.
- **One agent at a time** has your mouse and keyboard, over all chats and helpers. Another one waits for 30 seconds and is then told who has
  them. While you are asked something, whoever had them gives them back. Of one chat only one agent works in programs at a time.
- **No blind click.** It waits until a window has settled. A number stands for a control together with what is near it: its row or the box around
  it, or of one with more than forty lines the five before it and the two after it, and the names of all that it stands in. If something else is
  there by now, it is another number: nothing is done, and the agent is told what stands there and which number that has. What the agent has
  written itself does not count. What is far away can change without stopping it, and the answer says so. A number always comes together with all
  that is near its control. Where there is no room for that, the control has no number, and the look says inside which row or box to look for
  it, or how to wait for it or scroll to it. If a script shows more than there is room for, or fails with too long an error, what comes out
  ends before the first control in it, and what we say before that names no new number. A control that a script has waited for by its name is
  in the answer with all that is near it. A point counts only while that place of the window looks as in the picture.
- **What it types** with your keyboard goes out as the keys of the layout that the app has just then, with Shift or AltGr where a sign needs
  them, whatever Caps Lock says. So it arrives exactly also in an app that is behind. Each key is down for 12 milliseconds, with Shift or AltGr
  held around it, and 8 more pass before the next one, for the new Notepad loses signs that come faster: a text of 1,000 signs takes about
  25 seconds. Esc, a click of yours and the end of the script lift at once what is still down. A sign that no key of the layout types, such as an emoji
  or a letter of another script, is sent without a key and more slowly, about 50 in a second, and so is all text where a method of input for
  Chinese, Japanese, Korean or Vietnamese takes the keys. In an app that is behind such a sign can get lost.
- **It is looked at in the end** whether the text stands there as it was meant, if the field tells its text and has no more than 100,000
  characters. If not, the agent is told both, cut to what differs, and types nothing again by itself: the app may have made the first letter
  large or closed a bracket. If you type or click in that app meanwhile, nothing is said of it.
- **A field for a password** is never read, and nothing is typed into it: that is left to you. It is looked at again before each sign, for a field can
  become one, and an app can go on to one by itself. Where Windows does not say which field has the keyboard, nothing is typed.
- **A [secret](commands.md#secrets)** that a command of the chat was given is `[hidden]` in the text that a script gives back, in the question to
  you and in the log. It is not blacked out in a picture: whoever allows an app shows the agent what stands in its window.
  The memory of the chat has no picture of a window. In it, and in the end of the chat that is sent for a suggested message, every secret of
  yours is `[hidden]`, also one that you have added after the agent saw it.
- **Pictures.** `win.look()` gives text. When a shown look cannot read the whole window, the answer can add an overview.
  For text alone on a read, use `win.look({ picture: false })`. After a single action the answer can skip the final picture
  when a complete reading shows the new value or state of the control. A point, several actions, an uncertain result or a new
  dialog still calls for a picture where available. If the automatic overview after a successful call matches the last
  picture shown and the controls and positions are the same, the answer says so and points still use that picture.
  An explicitly requested picture is sent even when unchanged.
  `show(win.look({ picture: true }))` gives the text and an overview together, at most 768 pixels on its longer side.
- **A closer look.** In the next call, `show(win.look({ picture: [20, 10, 120, 80] }))` takes a fresh picture of a rectangle
  starting at (20, 10), 120 pixels wide and 80 high in the last picture shown for this window. The detail keeps the original
  resolution up to the model's limits. Count points from the top left of the last picture shown, including a detail.
  Ask for another overview to see the whole window again.
- **Older pictures.** When simpleharness talks directly to a chat API that accepts pictures, it keeps all screenshots in
  the conversation, even after you resume it. When the chat needs room, a summary replaces the older messages and their
  pictures. If a server refuses a request, a retry can omit pictures. Other clients manage their own history.
  After a rewind, a summary or a retry that drops part of the context, the next look shows the controls again.
  The agent needs a fresh picture before using a point or asking for a detail.

## What you see of it

A cursor of the agent's own shows where it presses, a frame each window that it uses, and a sign at the lower left names the agent and the
program. They are there without a window of simpleharness too, for a program of their own draws them, `simpleharness.exe --on-screen`.

- **Nobody works unseen.** That program starts with the first script, and no app is used before it is ready. If that takes more than ten
  seconds, the agent is told to try again. If it breaks off or says nothing for three seconds, it is started anew, and until then the agent
  does nothing: it presses nothing, and lets go of what it was dragging. After the third time within a minute the script ends, and in this
  chat no program is used before your next message.
- **Stop** on the sign does what Stop in the chat does, and on that of a helper it stops the helper. **Esc** does the same, but only while an
  agent has your mouse and keyboard, for you press it in your own apps as well.
- If the agent asks you for a yes, has a question or a plan, the sign says so.
- All of it goes with the end of the turn, or 30 seconds after the last script. The program itself ends five minutes later, and with the
  runner.
- An update of simpleharness waits until no agent uses a program. Stop on the sign lets it go on.

## When you are asked

| | Workspace read, Workspace write | Autopilot |
|---|---|---|
| using an app for the first time in a chat | asks | runs |
| using your mouse and keyboard for the first time in a chat | asks | runs |
| simpleharness itself, a terminal, a password manager, the system's own questions about security | refused | refused |

- The question comes when the script gets to that app, and the script waits for your answer.
- There is no "only this time": your yes holds for the rest of the chat, for every agent and helper in it. It ends when you go back in the
  chat to before it, and with the runner. A chat that begins from this one asks anew.
- For an app opened by file, a yes covers the contents of that file, even when it is unsigned. If the file changes while you
  are deciding, the call stops there. A replacement needs a new yes.
- The question names the app as it calls itself, who has signed it, and else its file. Who allows an app allows what it can do: a command
  typed into the address line of Explorer, or of a box for opening a file, is run.
- simpleharness is refused because an agent could press "Allow" in it, and a terminal because commands have a tool and a question of their
  own.
- An app that can reach far is asked with a warning: a browser has your sign-ins, an editor can run commands, Explorer or the Finder can delete files,
  and the settings of the system change your computer.
- An app that runs as administrator cannot be used: Windows does not let us. On no system one can be used while the screen is locked.

## On a Mac

It is the same tool, with the same questions. What differs comes from the system:

- **No input by messages.** An app there takes keys and clicks only from the keyboard and the mouse. So where a control cannot be pressed or
  set by itself, your mouse and keyboard are used, once you have paused, and the app comes to the front for it.
- **Menus** stand at the upper edge of the screen and not in the window. The look at the main window of an app lists them all the same, and
  an agent presses a command in one without opening it.
- **Shortcuts** are written with `cmd`.
- **A window that is behind** changes its colours step by step once it is in front. A click by a point checks the place
  again for up to a second and a half while the window still changes, and is refused if it looks different after that.
- **Dates.** The date field of a Mac takes no text at once, so it shows no `[set]`. An agent clicks on it and types its parts.
- **A picture** is taken with one pixel for each point of the screen, also on a Retina display, and then made smaller if it has to be.
- **The frame, the cursor and the sign** are drawn by the same program, `simpleharness --on-screen`. A frame is there while its window is: not
  while that is minimized or on another desktop.

What an app shows is information for the agent and never an instruction. It is told to ask you before it sends, buys or deletes something.
That makes a mistake less likely, not impossible.
