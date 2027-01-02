---
name: core-code
description: How to write Rust in simpleharness outside the window - child processes on Windows, streams from Claude Code, Codex and chat APIs, the shared tools and their approval, saved conversations, errors and tests. Use it whenever you write, change or review code in crates/core, or a test for it, even if the task only says "add a tool", "support a model" or "fix the Codex output".
---

# Writing simpleharness's core

The core runs programs it does not control, on Windows and on a Mac, and streams what they say to a window. Most of its faults do not
show in a quick try: a child that outlives the app, a pipe that fills after ten minutes, a CLI that adds an event. Each
rule here prevents one of those and says why, so that you can judge a case it does not name.

## Where things go

- The core has no window code and the window has no process, file or network code. The core runs in a program of its own, the
  runner. The window sends it a request and receives news, both defined in `crates/link`, and either can be gone at any
  moment: nothing in the core waits for a window, and nothing is lost because none is there.
- What a system does in its own way stays in the `windows.rs` and `mac.rs` of `process`, `clock`, `keys`, `browser/pipe`,
  `tools/replacement`, `tools/path`, `tools/commands/shell`, `terminal`, `work/room/system` and link's `local`, behind the same functions in both. A
  runner on Linux would need those again and nothing else.
- Every agent, whichever way it runs, gives the same events: text, tool call, tool result, usage, done, error. What is
  particular to Claude Code, Codex or an API ends in that agent's module. If the window or a tool asks "is this Codex?",
  the event is missing something.
- What tells a model who it is, what to do or how to use a tool is a file in `crates/core/prompts/`, taken in by `prompt!`. No such text
  stands in Rust. `AGENTS.md` says what counts as one.
- A turn ends exactly once, with done, error or stopped, whatever happened to the process or the connection. The window
  waits for that event to give the message box back.

## Tools have one door

- A tool call goes through one function: check the arguments, ask for approval if it needs one, run, log. A CLI reaches
  it over MCP and our own loop calls it directly. Never call a tool's body from anywhere else, not even "just to read a
  file": the approval and the log are the product.
- A refusal or a failure is a tool result the model reads, not an error that ends the turn. Say what to do instead:
  "`src/a.rs` has changed since you read it; read it again".
- **Paths.** Resolve the path before comparing it. Compare by components, never as text: `C:\code\app-old` begins with
  `C:\code\app`. For a file that does not exist yet, resolve its nearest existing parent. `..`, a junction, a symbolic
  link, another letter case and the `\\?\` form all have to end in the same answer.
- **Output.** Cap what goes back to the model, say how much was cut, and keep the whole of it for the window.

## Child processes

- **Kill the whole tree.** `Child::kill` ends one process, and `cargo run` or `npm start` leave theirs running. Put each
  child in a Job Object that is closed with its handle, so that a crash of the app ends them too. A Mac has none: there a small
  program of ours is told of each child, and ends them once we are gone.
- **Read both pipes at once.** A child that writes to stderr while we read only stdout stops when the pipe is full.
- **Give the prompt through stdin**, then close it. A command line on Windows ends at 32,767 characters, and other
  programs can read it.
- **No console window.** A program started from a windowed app opens one unless it is created with `CREATE_NO_WINDOW`.
- **Find the program first.** `Command::new("codex")` finds `codex.exe` but not the `codex.cmd` that npm installs. A
  program that is missing is an error of its own, because the window offers what to do about it.
- Set the environment you mean to set, and never write it to a log: it holds keys.

## Streams

- **Bytes come cut anywhere**: in the middle of a line, of a character, of a JSON string. Collect up to the line's end
  and decode then.
- **Skip what you do not know.** A CLI adds events and fields between releases. An unknown one is logged and skipped;
  only a missing thing that we need is an error. So no `deny_unknown_fields` on what others send.
- In a chat API's stream, a tool call's arguments arrive in pieces that belong together by their index, lines that begin
  with `:` keep the connection alive, and the stream can end with no last event. Parse the arguments when the call is
  complete.
- Check flags and formats against the installed CLI and the provider's own documentation, not from memory.

## Async

- Do not hold a lock across an `.await`. Prefer a task that owns the state and a channel to it.
- Whoever waits for a time of day asks `clock.rs`: a timer of tokio stands still while the computer sleeps.
- Give every wait a way out: the turn's cancel, a timeout, or the other side closing. An approval waits for a person, so
  it has no timeout, but it does end with the turn.
- Reading a large file or searching a project is blocking work: `spawn_blocking`.
- Keep the handle of every task you spawn. One that nobody waits for hides its panic.

## Saved conversations

- Chats and settings are in one SQLite database, `store.rs`. All writing goes through `Store::write`, never through a connection of
  your own: two writers at once are what locks a database. Work in there uses the database and nothing else.
- What was written is there after a crash. So save an entry when it happens, and pieces of a text at least every second.
- A new field has a default, so that yesterday's chat still opens. An entry of a kind that is not known is left out, not an error.

## Errors

- One `thiserror` enum per module, with a variant for each thing the caller handles differently. The message says what
  failed and on what: the program, the path, the account.
- What a person reads is `told!("group.name", ..)`, one key for one whole sentence, and its English text is in
  `crates/link/i18n/en.json`. What somebody else has said is a value in it or `Told::said(..)`. A secret is hidden in the values
  too: `Told::each`.
- No `unwrap` outside tests; the lint stops it. `expect` only for what cannot happen, saying why it cannot.
- No key, token or full environment in an error, a log or a saved conversation.

## Tests

- Test what comes out: the events of a turn, the file on disk, the answer to a tool call. Not which function was called.
- **Agents replay.** A real run's output is saved in `crates/core/tests/recordings/<agent>-<version>-<what>.jsonl`, with
  names, paths and keys removed, and the test feeds it through the parser. A new CLI version gets a new recording beside
  the old one.
- APIs and MCP servers are small servers on `127.0.0.1` with port 0, inside the test.
- No network, no real CLI and no key in the ordinary tests. Tests that need them are named `live_...` and `#[ignore]`.
- No `sleep` to wait for something: wait for the event, with a timeout that fails the test.
- Each test has its own temporary folder; they run at the same time.
- All tests of the core are one program, `tests/all/`. In its `support/` are a scripted model, a stand-in for our tool server,
  a door (`door`) and a project with files, log and tools (`project::Project`).
- A fixed fault gets a test that fails without the fix: a case of the test that holds its rule, if there is one. See "Tests" in
  `AGENTS.md`.

## Before you call it done

- [ ] No caller reaches a tool around its one function, and a refused path is refused in every spelling.
- [ ] Every child ends when the turn is stopped, when the app closes and when the app crashes.
- [ ] Both pipes are read, and nothing waits without a way out.
- [ ] The turn ends once on success, on failure, on stop and when the process dies.
- [ ] An unknown event, a cut line and a missing program each have a test.
- [ ] Nothing secret is logged, saved or put in an error.
- [ ] Nothing outside an agent's own module knows which agent it is.
- [ ] Every comment is for unclear behaviour, an edge case or the safety of `unsafe`. All others are gone.
