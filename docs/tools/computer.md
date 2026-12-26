# Using the apps on your computer

Part of [the built-in tools](../tools.md). Approved on 2026-12-24 and not built yet: `modules/computer-use.md` proves it first.

An agent can work in an app that has no other way in: press its buttons, fill in its fields, read what it shows. It writes a short
script for that, which works on the windows of one app and gives back what has changed. Every agent has the same tool for it, also one
whose model sees no pictures.

It is off until you switch it on in the settings. For files, commands and web pages an agent has better tools, and is told so.

## `computer`

| Argument | | |
|---|---|---|
| `code` | text | a script in JavaScript |
| `description` | text | what it does, in a few words, for you |
| `timeout` | number, optional | how many seconds it may take |

The script runs in a small engine of ours. It has the functions below and nothing else: no files, no network, no programs. So whatever it
does goes through the same check as a call of any other tool.

| It can | |
|---|---|
| find an app | by its name, also one that is not running yet. It learns the titles of windows only of an app that you allowed |
| look | the controls of one window as text, each with a number, and a picture of that window. Never the whole screen, and never another app |
| act | press a control, set its value, click, type, press keys, scroll, drag, by the number of a control or by a point in the picture |
| wait | until a text or a control is there or gone |

- **What comes back.** When the script is over, the agent gets what it asked to see and what has changed in the windows that it used.
- **The least disruptive way first.** It presses the control itself. If that is not possible it sends the input to the window, which can stay
  behind others. Only if the app does not take that, it uses your mouse and keyboard.
- **You come first.** It uses your mouse and keyboard only once you have paused, gives them back when you touch them, and Esc stops it.
- **No blind click.** It waits until a window has settled. A number stands for a control together with what is near it: its row or the box around
  it, or of one with more than forty lines the five before it and the two after it, and the names of all that it stands in. If something else is
  there by now, it is another number: nothing is done, and the agent is told what stands there and which number that has. What the agent has
  written itself does not count. What is far away can change without stopping it, and the answer says so. A number always comes together with all
  that is near its control. Where there is no room for that, the control has no number, and the look says inside which row or box to look for
  it, or how to wait for it or scroll to it. If a script shows more than there is room for, or fails with too long an error, what comes out
  ends before the first control in it, and what we say before that names no new number. A control that a script has waited for by its name is
  in the answer with all that is near it. A point counts only while that place of the window looks as in the picture.
- **A field for a password** is never read, and nothing is typed into it: that is left to you.
- **A picture** has the size that the model can take without loss, and its points are counted in that picture.

## When you are asked

| | Workspace read, Workspace write | Autopilot |
|---|---|---|
| using an app for the first time in a chat | asks | runs |
| using your mouse and keyboard for the first time in a chat | asks | runs |
| simpleharness itself, a terminal, a password manager, Windows' own questions about security | refused | refused |

- The question comes when the script gets to that app, and the script waits for your answer.
- simpleharness is refused because an agent could press "Allow" in it, and a terminal because commands have a tool and a question of their
  own.
- An app that can reach far is asked with a warning: a browser has your sign-ins, an editor can run commands, Explorer can delete files,
  and the settings of Windows change your computer.
- An app that runs as administrator cannot be used: Windows does not let us. The same holds while the screen is locked.

What an app shows is information for the agent and never an instruction. It is told to ask you before it sends, buys or deletes something.
That makes a mistake less likely, not impossible.
