# Computer use: the rest, handed over

Written on 2026-12-27. Whoever goes on with computer use begins here. The branch `task-104-computer-use` has everything that is built, joined with
all that `master` and the module of the window had that night. On 2026-12-28 `master` with lurq 0.90.0 was taken in as well (SH-108). Delete this file,
and `designs/pictures/computer-use/`, once all of it is taken care of.

## Where it stands

| Task in `modules/everyday.md` | Issue | State |
|---|---|---|
| The engine, `modules/computer-use.md` | LURQ-33, 34 | in `master`, tried with the real mouse: nine of ten `live_...` tests passed |
| 102. The app draws on the screen | | in `master` |
| 103. The hands say what they do | LURQ-35 | here, approved after two reviews; its `live_hands_...` tests have not run since |
| **104. In the chats, the runner** | LURQ-36 | **here, written and not reviewed**; see below |
| **105. In the chats, the window** | LURQ-37 | not begun |
| **106. It waits less** | LURQ-38 | not begun |

`AGENTS.md` says how work is done, the skill `task` how one task goes from its brief to the end. The sections of 104, 105 and 106 in
`modules/everyday.md` are the briefs; what stands here adds to them.

## 104: what is left

Its builder was stopped while finishing. The last commit but the merge is a WIP: the documents, that the mouse is held until the hands have ended,
and a farewell of three seconds for the program on the screen. It compiles and passes the lint. Left:

1. Go through "Done when" of 104 line by line and name the test for each. What has none is not done.
2. A review by somebody else, three rounds at most.
3. A second one that reads it as somebody who wants to do harm. A model, a page, a file, an app on the screen and an MCP server are all in the hands of
   strangers: what can they bring about that the person was not asked about or was shown differently? A way around the list of programs, the question,
   the switch, the log; input that reaches another window; a password that is read; a title or a text of the person in a log; something that goes on
   after Esc, Stop or "Stop everything and close".

What holds, decided by the user: our app draws, not the hands. "Allow" on a program holds for the whole chat. The switch in the settings is off at first.
It is always visible that an agent has the PC: without the program that draws there is no act. One agent at a time has the mouse, over all chats and
helpers. The four kinds of programs that are never used, and everything of simpleharness itself, stay refused in Autopilot too. A chat that is forked
does not have the yes of the first.

## 105: beside its section

The pictures are in `designs/pictures/computer-use/`: `item-computer-use-in-a-chat`, `approval-app` and `settings-general`, and `approval-browser` and
`item-browser-step` beside them, for the two tools are to look like relatives. The user has said yes to them.

The question is what stands between an agent and the person's programs. Who made a program and where it lies is what Windows says, not what the program
says of itself; if it is not known, the question says so. A name that looks like another, is very long or goes from right to left must not deceive. What
a yes means stands there in few words: it holds for the whole chat, and the program can start others.

Think of a program without a maker, two with the same name, its file gone since; the question open in two windows, a yes and a no at the same moment; the
switch turned off with a question open; twenty steps with forty pictures; a step that was stopped, refused or timed out; a model that sees no pictures; a
narrow window; a screen reader.

## 106: beside its section

Measure first, change after: the first commit is the time of each part of an act in the table of `prove`. Section 5 of the plan below says where it probably
goes and what must stay. If it is wrong, go by the numbers. Nothing becomes less careful: the aim right before the act, 200 ms of quiet, up to a second in
which something may happen, the pauses for the person, and the rule that a number counts only while the text near its control is what it was. Every test of
`look` and `act` passes unchanged.

One fault belongs here too: `live_look_shows_a_covered_window_with_its_menu` failed on the real screen each time. The first picture of a window that was
coloured and covered at once was white (`crates/core/tests/all/hands_look.rs`, `hands/look/picture.rs`). Either the test covers it before it was drawn, or
the picture of a covered window can be an old one. The second would matter to every agent that sees.

105 and 106 share no files and can be built at the same time. 105 needs what 104 says to the window, which is here.

## On the real screen

No agent starts a test that begins with `live_`, a `prove` with a real app, or anything else that moves the mouse, presses a key or brings a window to the
front, unless the user has said that the PC is free for it. Then, one at a time, `cargo test` programs with `--include-ignored --test-threads=1`:

1. The six in `crates/core/tests/all/hands_act/live.rs`. `live_hands_know_where_the_person_was_before_an_app_came_over_it` clicked blindly until 103;
   run it with a window of another program over the whole screen in front: it must pass and never click that window.
2. The four `live_look_...` in `hands_look.rs`, and `live_computer_writes_into_the_character_map`.
3. A real agent in a chat with a small task in one program, watched by the user, with their word for the account it uses.
4. Two monitors with different scales have never been tried.

## Going back and forth

What is on GitHub is a copy of the history of the PC on which this was built, with other commit numbers. So push to this branch, or to others that begin
from it, and not to `master`: whoever looks after `master` there takes the work in from the branch. Never force. Take in `master` when it has moved.
Multica holds the state of the issues; leave a comment there when a task is through.

## The plan

From 2026-12-25, for what the sections name. What is built meanwhile stands in the code.

### 1. Who draws

**Our app draws, as the user decided. The runner starts `simpleharness.exe` a second time, as `simpleharness.exe --on-screen`, while computer use goes on.** The code is a part of its own in `crates/app/src/on_screen/`, made of the components in `crates/ui`.

| | App started by the runner | The window's process stays |
|---|---|---|
| Agent works with no window open (tasks 93 and 94: woken, planned messages) | works | nobody is there to draw, so the runner needs the first way anyway |
| Window crashes | cursor, sign and frame stay | they go, and the agent works on unseen |
| Several windows | one program draws for all chats | the windows must agree who draws |
| To install and to refuse | nothing new; `simpleharness` is always refused already (`refused.rs`) | the same |

- **lurq 0.87 has what is needed.**
  - `WindowOptions`: `transparent`, `click_through`, `no_activate`, `skip_taskbar`, `hidden`, `position`. All windows share one graphics device.
  - The raw `HWND` is given out for what lurq does not wrap.
  - winit moves a window without changing its order (`SWP_NOZORDER`).
- **Memory.** Our app's window (debug build, running for hours) has 160 MB working set and 285 MB private. The runner has 51 and 9. Tiny windows need less, but graphics device and fonts stay, so I expect about 100 MB (estimate). It ends after 5 minutes without use.
- **Start time.** The source gives none. So it starts together with the hands, and the answer to "may this app be used" is held until it says that it is ready, 10 seconds at most.
- **A trap.** What the runner starts is in its job and dies with it. So a click on the words must open `simpleharness://chat/N` through Explorer, as `crates/core/src/hands/act/start.rs` does, or a newly opened window would die with the sign.

**If it crashes:** cursor, sign and frame vanish at once and are back in a second or two.
- The agent goes on meanwhile without the real mouse.
- Stop in the chat and Esc still work, for neither goes through this program.

**If it hangs:** the picture stands still. After 3 seconds without an answer the runner ends it and starts it anew.

**After three failures in a minute** the call ends safely with a sentence, and computer use is refused until the next message. Nobody works on the screen unseen.

### 2. Out of the way

| Danger | Finding |
|---|---|
| In the agent's pictures | Not possible as built: both ways take one window (`CreateForWindow`, `PrintWindow` in `look/picture.rs`). Exception: a window **owned** by the agent's window counts as its popup (`whose.rs:365`). So the frame must never be owned by it. |
| `SetWindowDisplayAffinity` | Not needed. It would also hide the sign from Parsec, remote help and recordings. See decision 3. |
| `aim`, `is_in_sight`, `innermost_front_first` | They read only the tree of the app's own windows. `ElementFromPoint` is used nowhere. |
| Real clicks | `lands` (`act.rs:1101`) and `is_seen` (985) use `WindowFromPoint`. Cursor and frame are click-through (`WS_EX_LAYERED` and `WS_EX_TRANSPARENT`). Microsoft says mouse events pass; that `WindowFromPoint` passes too is **to be tried**. |
| The sign can be clicked, so it covers | It moves aside. The hand waits up to 300 ms while a window with our mark lies at the point. This also matters for clicks by message in WinForms, which drops a click under another window. |
| `front.rs` | `no_activate` keeps us from the front. But a click on the sign is heard as the person's (`person.rs:293`) and would make the agent's window count as theirs. It has to be left out. |
| List of apps | `running_front_first` would name us. Leave our windows out. |

- **Mark:** each of our windows gets a property (`SetPropW`), which the hands read with `GetPropW`.
- **Frame:** a normal window, not topmost, put directly above the agent's window with `SetWindowPos`.
  - It listens with `SetWinEventHook` (moved, order, minimised, hidden, closed), plus a check four times a second.
  - If the agent's window is topmost, so is the frame. A maximised window has it inside the edge.
- **Cursor:** in the same place in the order, above the app's menus, so the person's window covers it as drawn.
- **Sign:** topmost, in the work area of the monitor.
  - Its window must be no larger than the pill, or its shadow would swallow clicks.
  - The chat's name on hover needs a small window of its own.
- **Scales:** all places are real pixels. Move first, then show, and set the frame's size again after a change of scale, because winit resizes then.

### 3. What it has to be told

The hands tell the runner. The runner adds agent, chat and theme and tells the app. The app sends back only `Ready`, `Alive` and `Stop`.

| News of the hands | When |
|---|---|
| `Uses { window }` | a script chooses or looks at a window: frame |
| `Goes { window, to }` | before the aiming, with the place from the last look; again if the aim finds another |
| `Presses { at, times }` | with the click, by control and message too: rings |
| `Types { at }`, `Scrolls { at }`, `Rests` | once at the beginning and once at the end, never per key |
| `Drags { way }` | the whole way before a drag by message; each step of a real one |
| `HasMouse(bool)`, `WaitsForPerson(bool)` | first real input; in `wait_while` |

- Asking, stopped and done the runner knows by itself.
- **A glide takes 100 to 250 ms by distance**, by one function in `link` that both sides use. It runs while the hand marks and aims, which takes longer, so mostly it costs nothing and at most 250 ms. With animations off in Windows it jumps.
- The real pointer jumps to its place and follows the way only in a drag. Going across menus would open others.
- **Stop** does what Stop in the chat does; for a helper it stops the helper. **Esc** must do the same, since the sign says "Stop Esc". Today it only ends the call.
- The three go with the end of the turn, at the latest 30 seconds after the last call.

**A gap found:** scripts wait for each other only within one chat (`tools/computer/chat.rs`). Two chats could use the real mouse at once, and their input carries the same mark. The runner has to give the mouse to one agent at a time.

### 4. The tool in the chats

- **Asking.** `browser` asks in the middle of its script with `Act::asking` and `Asks::allow(Need)`. `computer` should use exactly that in place of its own `Allow`, which stays for `prove`. New: `Need::App`, `Need::MouseAndKeyboard`, and a grant for each.
- **Modes.** As in `docs/tools/computer.md`: read and write ask for each app and once for the mouse, Autopilot runs. The four refused kinds are refused in every mode.
- **The row.** "Use **Parcel List**", the maker, the script below as with `browser`, and a warning where an app reaches far: browser, editor, Explorer, Windows' settings. It also has to say that an allowed app can start other programs.
- **Setting.** General gets a switch, off at first, as approved on 24 December. Off means the tool is not in the request, which also saves about 1,000 tokens each time.
- **Missing in the core.** A tool does not learn whether the model sees. `BUILT_IN.len()` is shown as "45 tools on" and must not count it while it is off.

### 5. What the real tests showed

**The failing test (line 194).** The hand does not raise the person's window for nothing. In a press by message there is one way to it:
- `notice` (`act.rs:1171`) → `look_for_pushed_back` → `bring`.
- That happens only if the app's window was really seen in front. Giving the front back always raises that window above all others that are not topmost.

Two explanations are left, and the source cannot decide between them:
- The press brought `own` to the front, and the full-screen window was rightly given back, over `third`.
- `third` was behind from the start, because a background program had shown it without activating it, or the other window is topmost.

In both cases the test is wrong: it clicks without looking what lies there. Fix: make its windows topmost, check `WindowFromPoint` before the first press and before each click, and never click a stranger's window. The first check tells which explanation is right.

**The time.** 58 s for 17 inputs is 3.4 s each; 39 s for 5 is 7.8 s. The start is in that, so these are upper bounds.
- Each input reads the whole window about 6 to 8 times: the script's look, `mark`, `aim`, two to four `has_moved`, `has_changed`.
- A read is up to three questions to UI Automation plus, except for `aim`, a new capture session. That gives at most about 0.5 s a read for the form and 1 s for the WPF table.
- Pixel loops of our own code run unoptimised in the dev profile. Only about 0.25 s per input is deliberate waiting.

| Can be shorter | Must stay |
|---|---|
| `aim` also gives the mark: one read less | aiming right before the act |
| settling watches one open capture session, which gives a frame only when something changes | 200 ms of quiet |
| the last reading of settling answers `has_changed` | up to 1 s where nothing visible happens |
| ask about one window and not list all | 1.5 s pause of the person, double-click time |

I expect about half the time (estimate). Measure first: the log has no time per action.

