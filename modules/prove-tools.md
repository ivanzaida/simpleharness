# Prove the tools idea

State: done on 2026-12-22
Branch: worktree-module-prove-tools

Step 1 of `PLAN.md`. No window. Three agents fix the same small file, and every read and edit goes through our tools.

## Done when

- `python scripts/dev.py prove codex` makes a sample project, lets Codex fix it, and prints the events, the tool log and
  a verdict. The same with `claude` and `deepseek`.
- The verdict is "proven" only if the sample's test data comes out right, every change on disk is one the log knows, and
  the agent was offered no tool that writes except ours.
- A CLI that is missing or signed out, and a key that is not set, each say so in one sentence.
- Stopping with Ctrl+C leaves no `claude`, `codex` or `codex-code-mode-host` process of ours behind.
- With `--fake` the same happens against a scripted model on this computer: no account, no cost. `claude` and `codex` are
  then still the real programs. This shows our side works even where nobody is signed in.

## Ground

Built first, by the agent that runs the module. Read it before your task: `crates/core/src/` and `crates/core/tests/support/`.

- `event.rs`: a turn is any number of `Step`s (text, tool call, tool result, usage), then exactly one `End`.
- `agent/mod.rs`: the trait `Agent`. `run(turn, steps)` returns when the turn is over, and **dropping its future stops the
  turn**. `agent::start` runs it on a task and sends the end, also after a panic or a stop; so an agent never sends one.
  `ToolAccess` is where a CLI finds the tool server, `Endpoint` another address for the model.
- `tools/mod.rs`: the trait `Toolbox`, the one door. The server and our own loop know only this. `tools/log.rs`: the
  `Record` that is one line of the log, and `hash`.
- `process.rs`: finds a program and starts it without a window, in a job that ends its whole tree. Complete.
- `secret.rs`: a key or token that does not show itself in `{:?}` and cannot be compared with `==`.
- Without `--model`, `prove` gives none, except with `--fake`, where it makes one up. `ChatApi` without a model takes
  `deepseek-flash` if the address is DeepSeek's, and otherwise fails with a sentence that asks for one.
- Every call goes through `Toolbox::call`, also one whose arguments are not JSON: the loop hands them over as a string, and
  the tools refuse and log it.
- `tests/support/model.rs`: a scripted model for all three APIs. `mcp.rs`: a stand-in for the tool server. Both were
  tried with the real Claude Code and Codex.
- `scripts/dev.py prove`, and new dependencies: `axum`, `futures-util`, `getrandom`, `process-wrap`, `sha2`, `tempfile`,
  `tokio-util`.
- A skeleton of every task's files. The names and signatures that are `pub` there stay as they are, because the other
  tasks build on them; everything else in them is yours to replace.

Fixed for everyone, because tasks 1 and 2 both need it:

| Tool | Arguments |
|---|---|
| `read_file` | `path`, optional `offset` (first line, from 1) and `limit` (number of lines) |
| `edit_file` | `path`, `old_string`, `new_string`, optional `replace_all` |

## Facts

Checked on 2026-12-22 against Codex 0.164.0 and Claude Code 2.1.312 with a scripted model that recorded what they sent.

**Codex**

- `codex exec --json --ephemeral --skip-git-repo-check --ignore-user-config --ignore-rules -s read-only -C <folder> -`,
  prompt on stdin. `--ignore-user-config` still uses the account in `CODEX_HOME`. Without it, the person's own MCP
  servers, plugins and notifications come along.
- The models have `tool_mode: "code_mode_only"`. `tools` in the request is empty; the tools are in an input item of type
  `additional_tools`. The model gets one tool `exec` that runs JavaScript and can call the others inside it. Without
  `code_mode_host` the turn fails.
- **Our tools are offered beside `exec` and inside it**: `tool_mode: "code_mode"` in the list we change anyway. Inside `exec` a
  large answer is cut in the middle at about 40,000 characters, and after 30 s of waiting the model has to ask again and
  again whether the call is done, which an approval would make it do. Beside it neither happens, but these models make only
  one such call per request (`parallel_tool_calls: false`), while a script can read ten files at once.
  One of the listed models has no `tool_mode`: it has no `exec` and gets our tools directly.
- By itself it runs `git` and sends the remote's address, the last commit and whether there are changes. No setting for it, so
  `GIT_DIR` points to a folder that does not exist. That also keeps a filter in the project's `.git/config` from starting a
  program. It reports usage to its maker as well: `analytics.enabled=false`.
- An unknown `-c` key is ignored without a word, so a renamed `model_catalog_json` would bring the patch tool back:
  `--strict-config` makes it an error. `--disable` takes the names of removed features silently, and the shell hangs on
  `shell_tool` alone.
- In review, about 2,000 calls of every kind were tried against 0.164.0 and none could write or run anything but through our
  tools. With all of its own tools switched back on, `-s read-only` with approval `never` still refused each one on Windows.
- With `HTTP_PROXY` set it sends the calls to our server to the proxy, like Claude Code: `Launch::reach_us_directly`.
- It tells its model which sandbox and which approvals it has, in a message of its own and in the `environment_context`. Both are
  wrong for our tools and off: `include_permissions_instructions=false`, `include_environment_context=false`. The second also
  takes away the project's folder, the date and the shell.
- **`apply_patch` can be removed.** `model_catalog_json="<file>"` replaces the model list. Take the account's own with
  `codex debug models` (0.5 s) and, in every model, set `apply_patch_tool_type` and `multi_agent_version` to null and
  `experimental_supported_tools` to `[]`. The model then has no patch tool and no sub-agents: calling one is a
  `TypeError`. The file is about 650 KB, so it is written to a temporary folder of ours, never into `CODEX_HOME`.
- With the patch tool left in, the read-only sandbox refused the write. It stays on as a second barrier.
- Without `mcp_servers.harness.default_tools_approval_mode="approve"` every call of ours fails: "MCP tool call requires
  approval, but approval policy is never".
- Off by `--disable`: shell_tool unified_exec view_image multi_agent goals apps plugins remote_plugin browser_use
  browser_use_external computer_use image_generation in_app_browser hooks tool_suggest skill_search
  skill_mcp_dependency_install sleep_tool workspace_dependencies memories shell_snapshot. Also `web_search="disabled"`
  and `project_doc_max_bytes=0`.
- What is left beside ours: `exec`, `wait`, `request_user_input`, `list_mcp_resources`, `list_mcp_resource_templates`,
  `read_mcp_resource`. None can write.
- After `turn.completed` it takes another 1.5 s to end.
- Server: `mcp_servers.harness={url=...,bearer_token_env_var="...",tool_timeout_sec=...}`. The token is in the child's
  environment, not on its command line.
- Events: `thread.started`, `turn.started`, `item.started`, `item.completed` with `item.type` `mcp_tool_call`
  (`server`, `tool`, `arguments`, `result.content[]`, `error.message`, `status`), `agent_message` (`text`), `error`;
  `turn.completed` with `usage`; `turn.failed` with `error.message`; a line `error` while it reconnects, which does not
  end the turn. Exit code 1 after a failed turn. Harmless warnings go to stderr.
- MCP: protocol 2025-06-18, then a GET that may be answered with 405, `tools/list`, `tools/call`, DELETE at the end.
- For a scripted model: `model_provider="fake"` and `model_providers.fake={name="fake",base_url="http://127.0.0.1:<port>/v1",
  env_key="FAKE_KEY",wire_api="responses",request_max_retries=0,stream_max_retries=0}`. A code-mode call is an output
  item `{"type":"custom_tool_call","namespace":"functions","name":"exec","call_id":...,"input":"<JavaScript>"}`.
- The command line lists other models than the desktop app does. Never write a model name into the code.

**Claude Code**

- `claude -p --output-format stream-json --verbose --tools "" --strict-mcp-config --mcp-config <file>
  --setting-sources "" --allowedTools mcp__harness`, prompt on stdin, started in the project folder.
- The file: `{"mcpServers":{"harness":{"type":"http","url":...,"headers":{"Authorization":"Bearer ${HARNESS_TOKEN}"}}}}`.
  `${...}` is filled from the child's environment, so the token is not in the file.
- Only our tools are offered. A call to `Write` answers "No such tool available".
- By itself, past our tools and log, it runs a prompt that begins with `/` as a command of its own (`/heapdump` writes a file
  with every key in it to the Desktop), reads a file named `@file`, reads its memory of the project, and runs `git`. Off
  with `--disable-slash-commands` and a line break before the prompt, `CLAUDE_CODE_DISABLE_ATTACHMENTS=1`,
  `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1` and `CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS=1`.
  It still runs `git ls-files` and `git remote` in the project, but the model is told nothing of it.
- A tool call ends after 60 s unless the server has a `"timeout"` in the file. An answer over 50,000 characters is replaced by
  the path of a file, unless the tool has `"_meta": {"anthropic/maxResultSizeChars": 500000}`.
- With `HTTP_PROXY` set it sends the calls to our server, token and all, to the proxy: `Launch::reach_us_directly`.
- Variables that begin with `CLAUDE` or `ANTHROPIC` in our own environment change how it runs. Remove them, except
  `CLAUDE_CONFIG_DIR` when an account sets it.
- Lines: `system`/`init` (`tools`, `mcp_servers[].status`), `assistant` (`message.content[]`: `text`, `tool_use`), `user`
  (`tool_result`, `is_error`), `result` (`is_error`, `usage`, `modelUsage.<model>.contextWindow`).
- MCP: first `server/discover` in protocol 2026-07-28, then `initialize` with 2025-11-25.
- For a scripted model: `ANTHROPIC_BASE_URL=http://127.0.0.1:<port>`, `ANTHROPIC_API_KEY=fake`, an empty
  `CLAUDE_CONFIG_DIR` and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`.

**DeepSeek** (from api-docs.deepseek.com on 2026-12-22, not tried yet)

- `POST https://api.deepseek.com/chat/completions`, `stream: true`, `stream_options: {"include_usage": true}`. Models
  `deepseek-flash` and `deepseek-v4-pro`, 1M context. Both think unless told otherwise.
- When a request has `tools`, the `reasoning_content` of **every** earlier assistant message goes back with it, also of
  those without a tool call and of earlier user turns. If it is missing the answer is 400.
- `delta` has `content`, `reasoning_content`, `tool_calls[]` with `index`; only the first piece has `id` and
  `function.name`. Usage rides on the last chunk with a `finish_reason`, then `data: [DONE]`.
- `finish_reason`: `stop`, `length`, `content_filter`, `tool_calls`, `insufficient_system_resource`, `aborted`.
- `tool_choice` `required` or a named function is refused while thinking. 500 and 503 may be tried again after a short
  wait, 429 after a longer one; 400, 401, 402 and 422 not.

## Tasks

| # | Task | Agent | State |
|---|---|---|---|
| 1 | Read and edit files, with one door and a log | tools | merged |
| 2 | The tool server, and the program that proves it | server | merged |
| 3 | Claude Code | claude | merged |
| 4 | Codex | codex | merged |
| 5 | Our own loop, for DeepSeek and similar | loop | merged |

### 1. Read and edit files, with one door and a log

- **Goal.** The tools every agent gets, and the one function that all calls pass.
- **Files.** `src/tools/files.rs`, `read_file.rs`, `edit_file.rs`, `path.rs`, `log.rs`, `tests/tools.rs`.
- **Given.** `Toolbox` from the ground. "Tools have one door" in the `core-code` skill. "Shared tools, first version" and
  "Modes and trusted folders" in `PLAN.md`.
- **Done when.**
  - `FileTools::new(workspace, log)` is a `Toolbox` with `read_file` and `edit_file`, their arguments as in the table above. A
    path is relative to the workspace or absolute.
  - Reading gives numbered lines; more than 2,000 lines or 256 KB comes back cut, saying how to read the rest. A binary
    file, a folder and a missing file are each refused with what to do instead.
  - An edit whose old text is missing or there more than once changes nothing and says which. Line ends and a byte order
    mark stay as they were. The file is replaced in one move, so that a crash leaves the old or the new one.
  - An edit is refused if the agent has not read the file, or if it has changed since.
  - A path outside the workspace is refused in every spelling: `..`, absolute, another letter case, `\\?\`, a junction, a
    drive-relative `C:a.txt`, an alternate stream `a.txt:b`, a device name such as `NUL`.
  - Two edits of one file at once happen one after the other.
  - Files over 128 MB are refused, by both tools.
  - A file that changes while it is edited is not overwritten: it is looked at again directly before it is replaced.
  - Each call, also a refused one, is one `Record` in the log, its answer cut to 2 KB. A call given up halfway leaves either
    no change and no record, or both.
- **Not here.** Other tools, approvals, modes, trusted folders. Those are step 2.

### 2. The tool server, and the program that proves it

- **Goal.** The CLIs reach a `Toolbox` over MCP, and one command shows whether an agent used only that.
- **Files.** `src/server.rs`, `src/bin/prove/`, `tests/server.rs`, `tests/prove.rs`.
- **Given.** `Toolbox`, `Agent`, `ToolAccess`, `Event`, `Record` and the scripted model from the ground; `prove` includes
  `tests/support/model.rs` by its path. The other tasks' parts only fail in your worktree, so test the verdict with what
  you make up; the whole is tried at the merge. "Architecture" in `PLAN.md`. `rmcp` 3.16 in
  cargo's registry: `transport/streamable_http_server/tower.rs` and its tests.
- **Done when.**
  - `ToolServer::start(toolbox, agent)` listens on `127.0.0.1` with port 0, takes a random token of 32 bytes, and gives a
    `ToolAccess`. Dropping it closes it.
  - A request without the token gets 401 and learns nothing, a foreign `Host` or `Origin` is refused, and the token
    is compared without giving away how much of it was right.
  - A client of protocol 2025-06-18 and one of 2025-11-25 list and call the tools; `server/discover` gets an answer that
    makes Claude Code go on. A refused tool is a result with `isError`, not a protocol error.
  - A call that takes ten minutes is not cut off by us. When the client goes away or cancels, the call's future is
    dropped.
  - `simpleharness-prove <claude|codex|deepseek> [--fake] [--model name]` does what "Done when" at the top says. The sample is
    a small CSV reader with one wrong line; whether it is fixed is decided by comparing the file, without running
    anything. DeepSeek's key comes from `DEEPSEEK_API_KEY`.
  - Every file of the sample is hashed before and after. Each difference has to match the changes in the log, from the first
    `before` to the last `after`, and files that appear or vanish count too.
  - Exit code 0 only if proven. It ends by Ctrl+C through the turn's stop, not by dying.
- **Not here.** Your own MCP servers, more than one conversation at a time.

### 3. Claude Code

- **Goal.** A turn of Claude Code as our events.
- **Files.** `src/agent/claude_code.rs`, `tests/claude_code.rs`, `tests/recordings/claude-*.jsonl`. Recordings come from the
  real program against the scripted model.
- **Given.** `Agent`, `process` and `tests/support` from the ground. "Claude Code" under Facts.
- **Done when.**
  - `ClaudeCode` is an `Agent` and gives text, tool calls, results and usage in order, each once.
  - It fails with its own sentence when the program is missing, the account is signed out, our server did not connect, or the
    process dies in the middle.
  - `init` lists a tool that is not ours: the turn is stopped before the model is asked, and the tool is named.
  - Replays cover: a turn with two tool calls, a refused tool, an unknown event, a line cut in two, a failed turn.
  - `live_...` tests, ignored by default, run the real program against the scripted model and check which tools it offers
    and that `Write` is refused.
- **Not here.** Resuming, partial text, choosing accounts.

### 4. Codex

- **Goal.** A turn of Codex as our events, with no way to write but ours.
- **Files.** `src/agent/codex.rs`, `src/agent/codex/catalogue.rs`, `tests/codex.rs`, `tests/recordings/codex-*.jsonl`.
  Recordings as in task 3.
- **Given.** `Agent`, `process` and `tests/support` from the ground. "Codex" under Facts.
- **Done when.**
  - `Codex` is an `Agent`; steps as in task 3.
  - The catalogue is asked for, changed and written as under Facts, in a temporary folder that is removed after the turn. If
    the catalogue cannot be read, or a model in it has none of the fields we empty, the turn fails: it never runs with
    the patch tool in place.
  - It fails with its own sentence when the program is missing or old, the account is signed out, or `turn.failed` comes.
    "Reconnecting" is not a failure.
  - Replays as in task 3.
  - `live_...` tests, ignored by default, run the real program against the scripted model and check that the tools it
    offers are exactly those listed under Facts, that `apply_patch` and `exec_command` do not exist, and that a
    call of ours arrives.
- **Not here.** Resuming, choosing accounts, sandboxed commands.

### 5. Our own loop, for DeepSeek and similar

- **Goal.** A model behind an OpenAI-compatible API works on the project with the same tools.
- **Files.** `src/agent/chat.rs`, `src/agent/chat/stream.rs`, `tests/chat.rs`, `tests/recordings/chat-*.txt`.
- **Given.** `Agent`, `Toolbox` and `tests/support/model.rs` from the ground; its `Say::Raw` sends any bytes. "DeepSeek" under Facts.
- **Done when.**
  - `ChatApi` is an `Agent`: it asks, runs the tool calls through the `Toolbox` one
    after the other, sends the answers back, and goes on until the model stops calling tools.
  - The next request has every earlier message whole, with `reasoning_content` where there was one. A test reads the
    second and third request and checks it.
  - Arguments that are not JSON become an answer the model can correct. `length`, `content_filter` and the like end the
    turn with a sentence of their own.
  - 429, 500 and 503 are tried again up to three times with growing waits that a stop cuts short; 401 and 402 say what is wrong
    with the key or the balance. The key is in no error, log or event.
  - After 50 requests in one turn it stops and says so.
  - Bytes cut in the middle of a character, lines that begin with `:`, and a stream that ends without `[DONE]` each have a
    test.
  - `live_deepseek` is ignored by default and needs `DEEPSEEK_API_KEY`.
- **Not here.** Showing the model's thinking, prices, listing models.

## At the merge

- Done: a test of `prove deepseek --fake`, which is our own loop with the real file tools from the prompt to the verdict; one of
  broken arguments that reach the real tools; the exact sentence for a missing CLI.
- Done by hand: `prove claude --fake`, `prove codex --fake` and `prove deepseek --fake` end as proven. Ctrl+C during the first
  two (11 runs) ends with code 1 and leaves no process and no folder.
- `prove claude` and `prove codex` with the person's own accounts, and `prove deepseek` once there is a key.

## The runs with real models

On 2026-12-22, with the person's own accounts, one sample each:

| Agent | Model | Result |
|---|---|---|
| Claude Code 2.1.312 | the account's default | proven: three files read, one edit |
| Codex 0.164.0 | the default | **not proven at first**: it read all three files, saw the fault and did not edit |
| Codex 0.164.0, with the fix | the default, twice | proven, both times |
| Codex 0.164.0, with the fix | an older one, told by Codex to use `apply_patch` for edits | proven |
| Our own loop | DeepSeek, its default | proven: three files read, one edit; `live_deepseek` passed as well |

What was wrong is something no scripted model shows: Codex told the real one that its sandbox "only permits reading files". What
an agent is told about its surroundings has to be read once in full for each agent and each new version.

## Left out

- A path is resolved once and then opened by its name. A program that swaps a folder for a junction in that moment gets
  through. Our two tools cannot make a junction; with `run_command`, in step 2, the opened file itself has to be asked where
  it is (`GetFinalPathNameByHandleW`).
- Claude Code still runs `git ls-files` and `git remote` in the project by itself. Nothing of it reaches the model.
- `prove` does not see a stream that is written into a file of the sample (`csv_reader.py:notes`).
- `prove --fake` reads the tools where Codex lists them today. A second list beside it, in a field of another name
  (`fake.rs:81-121`), would go unseen.
- The instructions of eight of Codex's models still name `apply_patch` and `rg`. One of them was run and used our tools all the same.
- Found by the tester, small: a path or tool name of any length is repeated whole in a refusal; a wrong `offset` says "nonzero
  usize"; arguments that are not an object are turned away by the server without a record; Ctrl+C while `dev.py prove` still
  builds shows a Python traceback.
- No agent is told how to work here: there are no shared instructions yet, only the tools' descriptions.
- `$name` of a Codex skill in the prompt makes Codex read that skill's file by itself, past our log. It cannot write that way.
- An `AGENTS.md` or `AGENTS.override.md` that the person keeps in `CODEX_HOME` still reaches the model; there is no setting for it.
- A `.env` in `CODEX_HOME` can set `NO_PROXY` again, and the token for our server then goes to the person's proxy.
- `codex exec` does not find an account that is kept in the Windows keyring. Step 2 gives each account a folder of its own.
- Codex: a call that is still open when the turn fails or is stopped gets no result among the steps. When it ends well it does.
- Codex: a `model_catalog_json` that is still known but no longer has an effect would go unnoticed, and only the read-only
  sandbox would be left. `codex debug models -c model_catalog_json=<our file>` shows whether it still counts.
- A later Codex that removes one of the 12 features we check, even a harmless one, stops every turn until we have looked at it.
- Settings of an administrator for the whole computer (`%ProgramData%\OpenAI\Codex`, the registry) were not tried.
