---
name: task
description: Build one change to simpleharness from request to master - an implementer in its own worktree, a separate reviewer, then tests. Use it for a single feature, fix or refactoring that one agent can do. For several pieces that can be built at the same time use the module skill, and for how a screen looks use the design skill.
argument-hint: "[what to build or fix]"
---

# Implement, review, test

$ARGUMENTS

If this is really several pieces that can be built side by side, use the `module` skill. If the window changes and there
is no drawing of it, use the `design` skill first.

Three roles do the work, each an agent of its own with only what you give it: `implementer`, `reviewer` and `tester`, in
`.claude/agents`. In Claude Code you start one with the tool `Agent` and go on with it by `SendMessage`. In simpleharness you
start one with `delegate` and its `role`, and go on with it by `delegate` and its number in `helper`. Whoever leads the
task writes no code of it and reviews none.

1. **Brief.** Write it as [one task of a module](../module/references/module-file.md) is written: goal, files, given,
   done when. For a fault, first find out what causes it, and put that in the brief. Give the issue in Multica that
   belongs to it, see "Tasks" in `AGENTS.md`.
2. **Implement.** Start an implementer with the brief. It works in a worktree of its own, from your current commit, and
   gives back a branch. It sees nothing that is not committed.
3. **Review.** Start a reviewer with the same brief, the branch and the commit it started from. Send its findings to the
   same implementer, and what that has fixed back to the same reviewer. Three rounds at most; then decide yourself what
   is open and say so.
4. **Test.** In the task's worktree run `python scripts/dev.py check`, then `python scripts/dev.py test <filter>` for only
   the tests that cover the logic changed or created. Do not run the whole suite unless the user asks. If the window changed,
   start a tester there with the names of the frames it should look like and the same targeted scope. What fails goes back
   to the implementer, and what it changes goes back to the reviewer.
5. **Merge.** In the main checkout, on `master`, with nothing uncommitted that is not yours to touch:
   `git merge --no-ff <branch>`. If `master` moved meanwhile, merge it into the branch first and test again.
6. **Clean up.** `git worktree remove <path>` and `git branch -d <branch>`, never with force: git refuses when something
   would be lost. If dependencies changed, run `python scripts/dev.py warm` in the background.

Tell the user what now works, what you chose for them and what is not done. Do not push unless they ask.
