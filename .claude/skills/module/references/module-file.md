# What a module file looks like

An implementer and a reviewer get this file and the number of their task, and nothing of the conversation. What is not
written here, they do not know.

```markdown
# Shared tools

State: building
Branch: worktree-module-shared-tools

## Done when

What a person can do or see once the module is merged, each line something the tester can try.

- An agent reads and edits a file through our server, and the log shows both calls.
- A path outside the project is refused, in every spelling.

## Ground

- `crates/core/src/tools/mod.rs`: the `Tool` trait, `ToolCall`, `ToolResult`, the list of tools
- New dependencies: none

## Tasks

| # | Task | Agent | State |
|---|---|---|---|
| 1 | Read, list and search files | files | in review, round 2 |
| 2 | Write and edit files | edits | building |

### 1. Read, list and search files

- **Goal.** One or two sentences: what it does and for whom.
- **Files.** `crates/core/src/tools/read.rs`, `list.rs`, `search.rs` and their tests. Nobody else changes these, and
  this task changes no others.
- **Given.** `Tool` and `ToolResult` from the ground. "Shared tools" in `PLAN.md`. For the window, the frame's name.
- **Done when.** Each line can be checked: a file of 5 MB comes back cut, with the size said; a binary file is refused
  with a reason; `..\other\a.txt` is refused.
- **Not here.** What a reader might expect and should not build.

## Left out

What was found and not done, and why.
```
