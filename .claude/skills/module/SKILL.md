---
name: module
description: Build a module of simpleharness - split it into tasks that do not touch each other's files, build and review them at the same time in separate worktrees, merge them together, test the whole and merge it into master. Use it when the user names a module or a step of PLAN.md, asks for several things that can be built in parallel, or wants to continue a file in modules/.
argument-hint: "[module name]"
---

# A module: many tasks at once, one merge

$ARGUMENTS

You run the module and write little code yourself. Each task has an implementer and a reviewer. The state is in
`modules/<name>.md`, so that another session can go on where this one stopped.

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

## 3. Build and review, side by side

- Start all `implementer` agents in one message, each named after its task, with the path of the module file and the
  number of its task. Their worktrees begin at your last commit, so commit the ground before.
- When one is done, start a `reviewer` for its branch at once. Do not wait for the others.
- Send the findings to that implementer with `SendMessage`, and the fixes to the same reviewer. Three rounds at most;
  then decide yourself.
- You are told when an agent finishes. Do not poll, and do not do its work meanwhile. Keep the table in the module file
  up to date.
- A task that turns out to need a change in the ground: make it on the module's branch, commit, and tell the tasks it
  concerns to merge that branch.

## 4. Merge and test together

When every task is approved, in the module's worktree:

1. `git merge --no-ff <branch>` for each task, in the order of the table. Solve a conflict from both briefs. If it
   changes what the code does, have the `reviewer` look at the merge.
2. `python scripts/dev.py check`, then `python scripts/dev.py test`, all of it. This is the first time the tasks meet.
3. Start the `tester` agent with the module's "done when" and its frames.
4. What fails goes to the implementer of that task, who merges the module's branch into its own first. Its fix is
   reviewed, merged and tested again. Never merge into `master` with something failing.

## 5. Into master

1. Mark the module as done in its file, with what was left out, and commit.
2. If `master` moved meanwhile, merge it into the module's branch and test again.
3. `ExitWorktree` with `keep`. In the main checkout, on `master`: if there are uncommitted changes that this merge would
   touch, stop and ask. Otherwise `git merge --no-ff <the module's branch>`.
4. `python scripts/dev.py warm` in the background: the next worktree takes its dependencies from here.
5. Remove the worktrees and branches of the tasks and the module with `git worktree remove` and `git branch -d`, never
   with force. If git refuses, something is not merged: look at it.

Tell the user what the app can do now, what you decided for them, what was left out, and what the next module could be.
Do not push unless they ask.
