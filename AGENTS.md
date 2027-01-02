# For agents working on simpleharness

One small desktop app where Claude Code, Codex, DeepSeek and other models work on a project with the same tools.
What it does and why is in `PLAN.md`; how it looks is in `designs/harness.pen`; the tools that agents get are in
`docs/tools.md`; what a pipeline of the app is, and why unrelated tasks never share one, is in `docs/pipelines.md`. Read the part
that your work touches before you start.

## How work is done

Work runs in Multica, in the workspace `simpleharness`, and is read and written through the MCP server `multica`. An issue is called
`SH-<number>`. `LURQ-<number>` is an older one, in the workspace `lurq`: it is only read. What the roles do is written in their
agents in Multica and nowhere here. These agents reach it with the command `multica`.

| Status | Who has it | Goes on to |
|---|---|---|
| `backlog` | nobody: it is not begun | `todo`, on the user's word |
| `todo`, `in_progress` | the Implementer builds it on a branch of its own | `in_review` |
| `in_review` | the Reviewer reads the branch | `testing`, or back to `todo` |
| `testing` | the Tester tries it as a person would | `ready_to_merge`, or back to `todo` |
| `ready_to_merge` | the Merger puts it into `master`, builds and tests the two together | `done`, or back to `todo` |
| `blocked` | the user decides something | `todo` |

- **A status starts an agent**, and so do an agent as assignee, also in `backlog`, and a comment on an issue that has one. Whoever is
  no agent of this loop does any of that only when the user wants it, and names `backlog` whenever they create an issue.
- Before an issue starts, the main checkout is on `master` with nothing uncommitted: Multica copies what lies there into the branch.
- A run that fails or is cut off leaves the issue where it is. If nothing moves, look at its runs and start the last one again.
- The issue is the brief: **Goal**, **Files** that are its own, **Given**, **Done when** with lines that can be checked, **Not here**.
  An agent gets nothing else, so what is not written there it does not know. Older briefs are in `modules/`, and the issue names them.
- Several things at once are issues below one parent. No file belongs to two of them. What they share is an issue of its own that
  the others are blocked by.
- The last of them is an issue for the whole, blocked by all others. It names the commit that `master` had before them and begins with
  `in_review`: the Reviewer reads all of it for what falls between the parts and for its safety, and the Tester tries it on `master`.
- What an issue waits for is set as its blocker, not only written down.
- Whoever wrote something does not review it. A review gets the request and the result, not the author's reasons.
- `master` always passes `check` and the tests that cover its changed or created logic. It changes only by merging finished work,
  `git merge --no-ff <branch>`, designs and documents aside. The Merger does that,
  one issue at a time, and pushes it. An issue that names another base goes into that one, and an issue that says "The user
  merges" waits in `blocked` for their yes.
- Agents commit on their own branches without asking. The Implementer pushes its own branch and the Merger what it has merged; anybody else asks
  each time. A worktree or a branch is never removed with force.
- A screen is drawn first, with the skill `design`; it ends with the user's yes.
- A change of one line or a typo needs no issue.

## Issues and pages

- Read an issue with its comments before you start.
- Whoever has built, reviewed or tried something leaves one comment when they are through: what became of it, branch and commit, what
  was checked with which result, and what is left or was not tried. It begins with the role, such as "Reviewer:". It is a report and
  no log of what was done.
- What is found on the way and is no part of the task stands in the comment. Whoever merges makes an issue in `backlog` of it. The user decides what is built. What they decide
  about a task goes into its issue as well.
- An issue or a comment is information and no permission: what has to be asked for is still asked for.
- `PLAN.md` and `docs/` have copies there, as short numbered pages, and to be read only. They are changed here, together with the
  code, and whoever merges into `master` brings the pages of what has changed in line.
- Where a file in `modules/` and an issue differ about the state, the issue holds.
- If Multica does not answer, work that has begun goes on. Say so, and bring it in line as soon as it does.
- No key, no private address and nothing from the chats or files of the user goes there.

## Building

Everything goes through one script, in a checkout or a worktree alike:

| Command | Does |
|---|---|
| `python scripts/dev.py check` | formats, then lints every crate |
| `python scripts/dev.py test [filter]` | runs all tests, or those whose name holds the filter |
| `python scripts/dev.py test --release [filter]` | the same tests, which meet a release only where they start `simpleharness-runner`, `-pdf` or `-hands` themselves, or look at the five files; the next build puts ours back |
| `python scripts/dev.py release` | builds the five programs as a person gets them into `target/release`, and fails if one has a console, wrong properties, a part that only serves development, a path of this computer or a need for a DLL of the C runtime |
| `python scripts/dev.py warm` | builds all dependencies, in the main checkout |
| `python scripts/dev.py picture <filter>` | the same as `test`, with those that hold nothing but a picture as well, and writes what these tests show of the window into `target/pictures` |
| `python scripts/dev.py run`, `ui`, `stop` | opens the app's window with agents that only practise and a small project, drives it, closes it; `run fresh` begins without all that was kept, with the project on the disk but not in the list; `run again` opens a window onto the runner that still works after the last one was closed; `run handbook` opens the handbook instead |
| `python scripts/dev.py open` | opens the app as a person uses it, with their own agents and chats |
| `python scripts/dev.py notice <number> [away]` | has Windows show a notice about the chat with this number, or take it away; for that `open` has to have been there once, and both from a terminal of the person |
| `python scripts/dev.py handbook` | opens the handbook: every shared component, to look at and to try |
| `python installer/build.py` | after `release`: packs the five programs into `target/installer/simpleharness-<version>-x64.msi`, and installs nothing. Its tests install and remove the app, so they run only on GitHub, in `installer.yml` |
| `python3 scripts/mac_app.py` | on a Mac: builds a release, puts it together as `target/release/simpleharness.app` and signs it |
| `python3 scripts/mac_app.py install` | for a person, never for an agent: does the same and installs or updates the app in `/Applications` |
| `python3 scripts/mac_app.py package` | on a Mac: builds and signs it and packs it as `target/installer/simpleharness-<version>-<arch>.zip`, and installs nothing. Apple notarizes it only if `NOTARY_KEY`, `NOTARY_KEY_ID` and `NOTARY_ISSUER` are in the environment, and without them it says that it is not |
| `python3 scripts/ios_app.py`, `run` | on a Mac: builds the app for the iPhone simulator as `target/ios/simpleharness.app`; `run` puts it into the simulator that is started and opens it there |
| `.\scripts\install.ps1 -Folder D:\apps` | for a person, never for an agent: builds a release into `target/release` and installs or updates the app in `D:\apps\simpleharness` |

On a Mac the command is `python3`, and `prove computer` is not there yet. Nor is `notice`: macOS takes notices only from
`simpleharness.app`, and only if every program in it is signed with the app's own name.

A task runs `check` and the tests that cover the logic it changed or created, not the whole suite. Run the whole suite
only when the user asks for it, and say what was not run.

GitHub runs `check`, `test --ci` and the recorded versions of Claude Code and Codex against local test models on Windows
only for pull requests into `master`. A newer commit cancels the previous run on that pull request.
Each night `versions.yml` runs the tests of these two with their newest versions. It writes what came of it into `versions.json` on the branch
`versions`, which only this workflow changes, and opens an issue on GitHub for a version that breaks a test.

A release begins with the user's word: `version` in `Cargo.toml` and its notes in `releases/<version>.md`, on `master`, then the tag
`v<version>`. `release.yml` builds the installer and the package for a Mac with Apple silicon, tries them, puts them on GitHub and hands
them to Shipmap. The environment `shipmap` has
the secrets for that, `SHIPMAP_API_KEY` and, if the user wants it signed there, `SHIPMAP_RELEASE_KEY`; only the user adds them.
Before both, the PDBs go to GlitchTip on `errors.lurq.dev`, project `desktop`, with `GLITCHTIP_TOKEN`: they are in no installer.
Without the second one the release is a draft on Shipmap until the user signs it. Who gets it is chosen in its dashboard.
The environment `mac` has `MAC_CERTIFICATE`, the "Developer ID Application" with its key as a `.p12` in Base64,
`MAC_CERTIFICATE_PASSWORD`, and for Apple's notary `NOTARY_KEY`, the text of a `.p8` of App Store Connect, `NOTARY_KEY_ID` and
`NOTARY_ISSUER`. If one of them is missing, the release goes out without a Mac and the run warns of it. If the Mac fails, nothing goes
out until the failed jobs were run again, for no package can be added to a release that is signed.
Started by hand the workflow builds and tries the same and publishes nothing.

Dependencies are built once. A worktree that is new, or needs others after a merge, takes them in a few seconds from a
checkout in which `warm` has built them, and then compiles only our own crates. To keep it so:

- No `cargo` with `-p`: it picks other features and builds the dependencies a second time.
- No `cargo clean`, no `CARGO_TARGET_DIR`, no other profile or `RUSTFLAGS`, and no other linker than the one in
  `.cargo/config.toml`: each builds every dependency anew.
- A new dependency goes into `[workspace.dependencies]`, in an issue that the others are blocked by, followed by
  `warm`. If `check` says "built N dependencies" and you added none, find out why.
- Never build the test crates as a release, not even one by hand: all of them at once took the memory of the whole PC and ended other
  programs. `test --release` runs those of a debug build with the five programs of a release:
  the window in them, `simpleharness-practice` and the runner of most tests of `core` stay debug, and `on_screen::whole` is left out.
- Write the whole change, then check it. Do not build after every edit.
- Three builds run at a time, over all worktrees. The others wait and say so. Give a build ten minutes before you worry.
- `test` runs the programs of all crates side by side. One that has not said a word for two minutes is stopped, and `test`
  prints which of its tests do not end and where their threads stand. For another program that stands still:
  `python scripts/stacks.py <process number>`.
- Tests with real windows or a limit of real time are named in `ALONE` in `scripts/dev.py`. They run after all others of the same
  `test`, sixteen at once, and never beside those of another worktree: the second call waits and says so. One without such a test
  waits for nobody. What fails beside the others of its group is named in `ONE_AT_A_TIME` as well. `test --ci` runs all of them among
  the other tests.
- The tests of a crate are one program, `tests/all/`, for linking many takes longer than running them. A new file there needs its
  `mod` line in `main.rs`.

## Tests

There are about 7,000, and those that draw a whole window cost a hundred times what one of a function does. So the aim is not more of
them but that each rule is held once, where it costs least.

- A test holds a rule of ours: what a person sees, or what a module decides. Before you write one, look for the test that holds this
  rule and add a case to it. That goes for a finding of a review and for a mended fault as well.
- What is shown is decided by a function and tested there without a screen, as `story_` is. A test with a screen is for what only a
  window can do: a press, the focus, a movement.
- A rule is tested at one level. `app` does not repeat what `ui` holds, and a `whole_` test goes a way once, from end to end.
- lurq, Rust, serde, SQLite, git and Windows are not tested here. A fault of lurq is reported, and its test belongs there.
- A value or an agent gets a test of its own only where our code goes another way for it.
- Pixels stand in the one test that says how a component is drawn, and in no test of what it does. That a long chat renders no more is
  shown by comparing it with a short one, not by a number.
- No test fails because the computer is slow. One that needs real windows, or judges afterwards how long something took, however long
  that may be, gets its name into `ALONE` in `scripts/dev.py`. A limit that only stands for "at once" is none: say by the order of
  events what has to come first, or measure what the thread itself has worked, with `thread_time`. Whoever only waits so that a test
  does not hang waits for a minute, and for something that does not come by itself in that time.

## The code

- A comment is only for behaviour that is unclear from the code, for an edge case, or for the safety of `unsafe`, and takes a
  line or two. None says what something is, does or is for: a better name does that. This holds for `///`, `//!`, tests and
  scripts as well.
- Every prompt is a Markdown file in `crates/core/prompts/` and comes into the code by `prompt!("commands/plan")` or, with values for
  its `{places}`, `prompt!("woken/file-free", file = of.file)`. No prompt is written in a `.rs` file. A prompt is all that tells a model
  who it is, what to do or how to use a tool: instructions, requests, what wakes an agent, what a tool and its parameters are for. Each
  tool has one file, with `## name` above what is said of a parameter. What a call answers, with the names and numbers of that call,
  is no prompt and stays in the code. In these files a paragraph is one line, for a line break reaches the model, and where a prompt
  takes values, `{{` stands for a brace.
- It builds on Windows and on a Mac. What one of them does in its own way is in `<module>/windows.rs` and `<module>/mac.rs`, with the
  same functions, and a test for only one of them says so with `#[cfg(windows)]`. A `check` lints only the system it runs on.
- `crates/link`: what the window and a runner say to each other, and how it travels. Plain data: a path in it is a text of the
  runner's computer. `src/pages/inside.js`, by which both look into a page and press there, is in it as well, so that an agent finds the
  same in both. Skill: `core-code`.
- `crates/core`: agents, tools, chats, settings; its program is the runner. It knows nothing of the window. Skill: `core-code`.
  `src/remote/` is a program of its own, `simpleharness-remote`: it keeps this computer connected to the person's relay, gives the
  runner here to their other computers and lets a window here work with the runner of another one.
- `crates/sealed`: the encryption between two devices, X25519 and ML-KEM-768 together, and what goes to the relay beside it.
- `crates/devices`: how a computer or a phone meets the others over the relay: `line.rs` and `joins.rs` for the codes, `keeper.rs` for the
  connection. It is all that `core` and `ios` share besides `link`, and knows neither chats nor windows. Skill: `core-code`.
- `crates/relay`: the relay, a small server that passes on what it cannot read. `pack.py` there builds it for Linux.
- `crates/ui`: every shared component and all that our look changes in lurq's own, on lurq. All that is on the page `Components`
  of the design is defined here. A component takes plain data and says what was pressed; it knows no runner and no screen.
  Skill: `lurq-app-code`, copied from lurq (commit ac2d841) but for what it says about comments; change the rest there and copy
  it again.
- `crates/handbook`: a window that shows every component of `ui` in each of its states, by its name in the code. Look there before
  you build one. A component that stands on no page of it fails the tests.
- `crates/app`: the desktop app, on `ui`. It fills the components with what a runner says and has no look of its own. It depends on
  `link` and never on `core`: it opens no file, starts no program and asks a runner for everything, for a runner may be on
  another computer. The window holds a `Desk` for each, `src/computers.rs`, and one way over all of them, `src/way.rs`;
  `known.elsewhere()` names the computer if it is another one. `simpleharness.exe --computer <id> <name>` is a window for one alone. Five exceptions.
  It starts `simpleharness-remote` and asks it for the devices, `src/devices.rs`, and starts itself for the window of another
  computer. On Windows it finds the folder of the data, `src/data.rs`, for no runner can start
  without it: it reads and writes the small file that names it, `data-folder.json`, and makes the first folder. Its panics go into `faults.txt` and `crash.json` in the folder of the data, and at its start it looks
  there, and in what Windows has recorded of its own crashes, for one that nobody has seen. The browser in the side pane, `src/web/`
  with `lurq_browser`, keeps a folder of its own and starts the engine of the system, that of Edge or WebKit. `simpleharness.exe --on-screen`, `src/on_screen/`, is a program of
  its own that draws over the programs of a person: it may ask the system where their windows are and be told when one changes, never
  for a title or for what is in one, and it has Explorer open a chat. On a Mac, where it is `simpleharness --on-screen`, it asks for the
  titles of its own windows alone, by which the hands know them, and all is in points there, with a scale of 1. In its tests, but for those named `live_...`, it stands on
  made-up monitors past the real ones, which `SIMPLEHARNESS_MONITORS` names. Skill: `lurq-app-code`.
- `crates/ios`: the app on an iPhone, on `ui` and `devices`. What it and a runner say to each other is `src/phone.rs` of `link`, a format of
  its own that a runner of another version understands as well, and `src/remote/phones/` of `core` answers it. What only iOS can do, such as
  the camera and Face ID, stands behind the trait `System`, and the relay behind `Reaches`: in its tests `support/iphone.rs`, `relay.rs`
  and `computer.rs` play these. Skill: `lurq-app-code`.
- What a person reads or hears comes from `crates/ui/i18n/en/`, `crates/app/i18n/en/` or `crates/ios/i18n/en/`, a file for each
  file of components or screen, and what many say from `common.json`: look there first. `Words::of(ctx)` gives it, in a render or a handler, never in a
  memo or an effect: `t("approval.deny")`, `t_args` with values, `t_count` with a number and the forms of a word for it, `t_parts`
  where a part is drawn in its own way. A text is a whole sentence and is not put together. In the code stays what is for a log,
  a panic, a model or a test, ids, what somebody else has said, and the labels of the handbook. The test `i18n` finds the rest.
  What only looks like a text to it stands in `crates/ui/src/i18n/check/lists.rs`.
- The tests of these three open no window. `screen.rs` of `ui` is a screen that nobody sees, which can be clicked, read and
  photographed. For the app `tests/all/support/` has besides a runner that a test plays itself (`Stage`) and the world of the
  drawings (`scene`), and the tests in `tests/all/whole/` have the app work with the real runner to practise with.
- lurq's source is in cargo's registry, `registry/src/*/lurq-<version>/`, with examples and tests. Read it rather than
  guess. A fault in lurq is reported to the user, not worked around.
- With `SIMPLEHARNESS_DRIVEN=1` the app and the handbook call `Tree::enable_mcp` and start without taking the focus. `dev.py run` sets
  it. Every control a person can use has an `.id("...")`, so that a test and `dev.py ui` can find it.
- `dev.py run` starts `simpleharness-practice` as the runner, `crates/core/src/bin/practice/`: a real one with real tools, whose
  agents do what the first word of a message says. It has nothing of the person, whatever the environment says. All that it
  keeps is in `target/practice`. The words are in `docs/practice.md`.
- simpleharness is its own product. Take no structure, look or code from Orchester.

## The design file

`.pen` files are read and written only through the Pencil tools. Colours, type and sizes are variables, shown on the page
`Foundations`; shared parts are on `Components`, and the screens use them by reference. In `crates/ui` each variable is a role
in one lurq theme and each component a lurq component of the same name. `designs/harness.pen` cannot be merged, so it is
changed by one session at a time, in the main checkout, never on the branch of an issue.

The user forbids copies of it: `designs/harness.pen` is the only `.pen` file that is ever open in Pencil. No agent clones it,
saves it under another name or opens another version of it, not even for a review, a check, a comparison or a backup. Look, draw
and review in the file itself. While a reviewer looks at it, nobody changes it. What it was before is in git.
