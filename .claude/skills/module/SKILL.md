---
name: module
description: Build a module of simpleharness - split it into tasks that do not touch each other's files, build and review them at the same time in separate worktrees, merge them together, test the whole and merge it into master. Use it when the user names a module or a step of PLAN.md, asks for several things that can be built in parallel, or wants to continue a file in modules/.
argument-hint: "[module name]"
---

# A module: many tasks at once, one merge

$ARGUMENTS

You run the module and write little code yourself: a workflow lets each task be built and reviewed by others. The state is
in `modules/<name>.md`, so that another session can go on where this one stopped.

```
ground --+-- task 1: implement, review --+
         +-- task 2: implement, review --+-- merge all -- test -- master
         +-- task 3: implement, review --+
```

## 1. Split

Write `modules/<name>.md` as [references/module-file.md](references/module-file.md) shows. What makes a good split:

- **No file belongs to two tasks.** This decides whether the merge is free of conflicts. What two tasks both need goes
  into the ground.
- As many tasks as are independent, each worth an agent's while: something that can be tested on its own. Agents mostly think, so this
  PC carries far more of them than builds, which wait for each other. One task is the `task` skill.
- A task needs only the ground, never another task's result. If it does, join them or make a second module.
- A part of the window is given with its frame in `designs/harness.pen`. No drawing yet: the `design` skill first. It
  can run in another session while this module is being built.

Show the user the table of tasks and start when they agree. A module file they agreed to earlier needs no second yes.

## 2. Ground

In the main checkout, on `master`, with nothing uncommitted: `EnterWorktree` with the name `module-<name>`. All that
follows happens there, and `master` stays free.

Do yourself what the tasks share, and commit it: the types and traits between them, the `mod` lines and empty files, the
new dependencies. It has to pass `python scripts/dev.py check`. If a dependency was added, run
`python scripts/dev.py warm` now, once, so that no task compiles it.

## 3. Build, review, merge and test: the workflow

Commit everything. Then start the workflow `build-module` with the path of the module file, `Workflow({ name: "build-module",
args: "modules/<name>.md" })`; the user's yes to the module covers it. Its script, `.claude/workflows/build-module.js`, holds
the loop:

1. It reads the file, and stops if a task cannot start.
2. Each task gets an implementer in a worktree of its own, and a fresh reviewer as soon as it is built. What that one finds
   goes to another implementer together with the branch, and the fix to another reviewer. Three reviews at most.
3. What is approved is merged into the module's branch, in the order of the table. Then `check` and the tests that cover
   what the merged tasks changed or created, not the whole suite.
4. Once every task is in, a tester tries the "done when", one reviewer reads the whole for what falls between the tasks, and
   one for its safety. What they find is repaired in the same way, three times at most.

It merges in this worktree, so leave it alone meanwhile, and start no second run. You are told when it is done: do not poll.
The user sees every agent in the pane for background tasks, or with `/workflows` in a terminal.

It gives back what is `merged`, which tasks are `open` and why, the `trouble` that is left in the whole, what is `left` that
would be better, what was `decided` where a brief said nothing, what was `notTried`, and all `branches`.

- **An open task is yours to decide.** Change its brief or the ground, commit, and start the workflow again with the same
  path. It takes up only what is not merged, and a branch that is there already is reviewed and not built again. To name
  the tasks or the branches yourself: `args: { file, tasks: [2], branches: { 2: "<branch>" } }`. A `note` in there is
  read by every agent of the run.
- **When the tasks depend on each other in waves**, use `merge: false`: such a run only builds and reviews, and gives back
  what is `approved`. Several of them run side by side, each with tasks of its own. Merge each approved branch at once,
  `git merge --no-ff <branch>`, and run `check` and the targeted tests here in batches; whoever still builds merges the
  module's branch before they report. `tasks` are taken in the order you name them, `atOnce` of them at a time, and with a
  `plan` nobody reads the module file first. The agents of a run take no messages: what they learn later comes from the
  module's branch.
- **If it was stopped in the middle**, go on with `resumeFromRunId` in the same session. In another one start it anew.
- What was decided or left out goes into the module file, if somebody has to know it later.
- Where workflows are turned off, do by hand with the `Agent` tool what the script does. Findings can then go back to the
  same implementer with `SendMessage`, and the fixes to the same reviewer.

## 4. Into master

A part that a person can use by itself, as the handbook of the window, goes there as soon as it is merged and tested here,
by the third and fourth step below. It does not wait for the rest of the module.

1. Mark the module as done in its file, with what was left out, and commit.
2. If `master` moved meanwhile, merge it into the module's branch and test again.
3. `ExitWorktree` with `keep`. In the main checkout, on `master`: if there are uncommitted changes that this merge would
   touch, stop and ask. Otherwise `git merge --no-ff <the module's branch>`.
4. `python scripts/dev.py warm` in the background: the next worktree takes its dependencies from here.
5. Remove the worktrees and branches of the tasks and the module with `git worktree remove` and `git branch -d`, never
   with force. If git refuses, something is not merged: look at it.

Tell the user what the app can do now, what you decided for them, what was left out, and what the next module could be.
Do not push unless they ask.
