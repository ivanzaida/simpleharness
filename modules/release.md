# The first release

State: planned, not agreed yet
Branch: one of its own, after `modules/everyday.md` is in `master`

Step 5 of `PLAN.md`: somebody who has never seen the app installs it and works with it. The code is public on GitHub under MIT since 24 December 2026, and releases come from there.

## Done when

- On a Windows 11 that has nothing of ours, one downloads one file, opens it, and has the app without being asked for an administrator. It says what is missing and how to get it, and a chat with
  DeepSeek works with nothing but a key.
- A newer version is found by the app itself, says what is new, and installs when the person says so and no agent works. Chats, keys and settings are as before.
- Taken away again, nothing is left but what the person chose to keep.
- When a new version of Claude Code or Codex comes out, we know the next morning whether the app still works with it, and the app says so when it meets one that it was not tried with.
- GitHub checks and tests every change that is pushed.

## What only the user can decide or do

| What | Proposed |
|---|---|
| The logos of Claude, OpenAI and DeepSeek beside their agents need the permission of their makers | ask them now, for an answer takes weeks; until it is there a release has symbols of our own |
| A signature. Without one Windows warns: "Windows protected your PC" | release the first one without; then apply for the free one of SignPath, which wants a project that is released and known; Certum for 49 EUR if they refuse |
| Trying it on an empty Windows needs the Windows Sandbox, switched on once in the features of Windows, with a restart | switch it on when the installer is there |
| Each push and each release | asked for each time |

## Ground

- What was found out about installers, updates, signatures and notices stands in the note of each run. Nothing of it was tried yet.
- Programs that belong to a release: `simpleharness`, `simpleharness-runner`, `simpleharness-pdf`. `-practice`, `-prove` and `-handbook` do not.
- Whatever ends the runner ends the work of agents. So nothing here ends one without the yes of the person: no setup, no update, no removal.
- A release build uses a profile of its own and builds every dependency a second time, into `target/release`. That is right here and nowhere else.

## Tasks

| # | Wave | Task | Agent | State |
|---|---|---|---|---|
| 91 | 1 | GitHub checks and tests each change | ci | planned |
| 92 | 1 | A release build | release-build | planned |
| 93 | 1 | On a PC with nothing on it | nothing-there | planned |
| 94 | 1 | New versions of Claude Code and Codex | versions | planned |
| 95 | 2 | The installer | installer | planned |
| 96 | 2 | Updates | updates | planned |
| 97 | 2 | The licences, a readme, and how to report a fault | papers | planned |

The lines that one sees of 93, 94 and 96 are drawn first.

### 91. GitHub checks and tests each change

- **Goal.** Every push and every request of somebody else is checked and tested on a Windows of GitHub.
- **Files.** `.github/workflows/`, `scripts/dev.py` where it has to run there.
- **Done when.**
  - `check` and `test` run on `windows-latest`, with the built dependencies kept between two runs, and say what is wrong in the same words as here.
  - Claude Code and Codex are installed there in the versions that the tests name, and run only against the model that the tests play. No key and no account is ever there.
  - A request from outside runs without any secret and may write nothing.
  - What needs a screen, a real browser or much time and cannot run there is named in one place, and says when it was left out.
- **Not here.** Building a release.

### 92. A release build

- **Goal.** `python scripts/dev.py release` builds the three programs as a person gets them.
- **Files.** `Cargo.toml`, `scripts/dev.py`, `crates/app/build.rs`, `crates/core` where a program has no console.
- **Done when.**
  - No window of a console ever shows, also not for a moment when an agent runs a command. Each program has its symbol, its version and its name in the properties of Windows.
  - Measured against the debug build and written down: the time until the window can be used, its memory with a long chat, the time of a frame while one scrolls, the size of the download.
  - What only serves us is not in it: `Tree::enable_mcp`, the practice agents, paths of this computer in the messages of a panic.
  - A panic of the window or of the runner leaves a report in the folder of the app, without words of the person, and the window says so at its next start.
  - The tests of the whole run once against these programs.

### 93. On a PC with nothing on it

- **Goal.** Without Claude Code, Codex, Git, Edge or a network the app begins, and each missing thing is said where it is needed, with what helps.
- **Done when.**
  - The first start leads to an account: a key for DeepSeek or another API works at once; Claude Code and Codex say how they are installed, and are found after that without a restart.
  - "Add account" of Claude Code offers every way to sign in that it has itself, also `--console` and `--sso`.
  - Without Git the window has no colours of git and says nothing. Without Edge `web_fetch` reads what can be read without it, and `browser` says that it needs Edge.
  - `--bare` of Claude Code would make it forget the sign-in of the person, and will be on by default one day: our runs say explicitly that it is off, as soon as Claude Code knows such a word.
  - A test starts the runner with an empty search path and an empty folder of the person, for each of these.

### 94. New versions of Claude Code and Codex

- **Goal.** We know of a new version before the people do who use the app.
- **Done when.**
  - Every night GitHub takes the newest versions of both, runs all tests that start them, and opens an issue that names the version and what broke.
  - The runner has a list of the versions that were tried, and asks GitHub for a newer list once a day, together with the look for updates. With a version that is newer than all in the list the app
    works on, and says in the settings of the agent "Not tried with 2.2.0 yet"; with one that is known to break something it says what.

### 95. The installer

- **Goal.** One file that installs the app for one person, without an administrator, and takes it away again.
- **Files.** A new `installer/`, `scripts/dev.py`, a workflow of GitHub that builds it, so that nobody has to install the tool for it.
- **Given.** Inno Setup, chosen after a comparison with Velopack, MSIX, WiX and others.
- **Done when.**
  - It goes into `%LOCALAPPDATA%\Programs\simpleharness`, with an entry in the Start menu, the name that notices need, and the address `simpleharness://`.
  - It never ends a program of ours by itself. While the window or a runner is open it says so and waits.
  - Taking it away asks whether chats, keys and settings go too, and says where they are. Kept is what happens without an answer.
  - Installed over an older and over the same version, with a runner at work, with a full disk, on a path with umlauts: each ends with the old or the new version whole, never with a mix of both.
- **Not here.** The trial on an empty Windows: it is done by hand, with the user.

### 96. Updates

- **Goal.** The app finds a newer version itself and installs it when the person says so.
- **Done when.**
  - The runner asks GitHub once a day for the newest release, with nothing in the request that says who asks. It can be switched off under "General".
  - The window says in one quiet place that there is a newer one and what is new, and never opens anything by itself. "Update" waits until no agent works, or says which do.
  - The file is loaded into a folder of the app, and is started only if its checksum is the one that the release names, and its signature is ours once we have one.
  - After it the window is open again, with the same chats. If the new version does not start, the old one is still there.
  - A release that was withdrawn is not offered any more.

### 97. The licences, a readme, and how to report a fault

- **Goal.** What belongs beside a program that others use and build.
- **Done when.**
  - One file has the licences of all that is built in, fonts and symbols too. A script makes it from what cargo knows, `check` fails when it is out of date or a licence is new, and the settings show
    it.
  - The readme says what the app is, with one picture, what it needs, how to install it, how to build it, and what it does not do. Text about the makers says "runs Claude Code", never that they have a
    part in it.
  - How to report a fault, and how to report a hole without telling everybody. What a report may hold is said, and that logs have no keys.
  - `modules/`, `designs/` and `PLAN.md` have a sentence at the top that says what they are for somebody from outside.

## Left out

Other systems than Windows 11 on x64. The Microsoft Store. Counting who uses it.
