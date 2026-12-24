# Workflows

A workflow lets several agents work on one task, step by step, in the background, while you go on talking in the chat. A script
says which agent does what and in which order.

Workflows are not in the first version. They are only drawn, on the page `Workflows` of `designs/harness.pen`. Nothing is built or
prepared for them until the user asks for it. This page holds for whoever draws them, builds them or starts one.

It is about the workflows of the app. The `/build-module` with which simpleharness itself is built belongs to the skill `module`.
What a module file calls tasks are here the parts of one task, the module.

| Word | Means | Example |
|---|---|---|
| **Script** | the recipe: its steps and the agents for them. It can be saved and used again | `fix-bug` |
| **Run** | the script at work on one task. The window shows each run as a workflow of its own | "Payment bug · fix-bug" |
| **Step** | a part of a run, with one agent or several, sometimes with a command. `phase` in the script | "Review" |

The window shows a run in three places: a line in the chat, a row in the card "Workflows" beside the chat, and an entry with all its
steps in the pane that opens on the right.

## One task, one run

A workflow starts only when the user says that one should do it, or names a script. "Fix the login bug" alone starts none, even if
there is a script `fix-bug`. What follows says how many runs a request makes.

**Every task gets a run of its own, also when several tasks use the same script.** Two bugs fixed with `fix-bug` are two runs, with
two names, two progresses and two results. They are never together in one run: not as two agents, not as two steps, not as two jobs
for one agent.

Agents stand side by side within a run only when they work on the same task: each on a part of it, or several on the same part, so
that the run can compare what they bring.

### How to decide

- **One thing that is unfinished while a part is missing**, such as a module, one review or the translation of the app: one run,
  however many parts it has. Its agents may work side by side.
- **Several things, each finished by itself**: a run for each.

A word that only collects tasks is not one thing: a release, a clean-up, "the open pull requests", "everything in BUGS.md". What it
collects are the tasks. What a review finds is not part of the review either: a fix is a task of its own.

Name the run after what is done when it is finished. "Bug fixes", "Login page" and "Fixes for 1.5" name no such thing, and neither
does a name that needs an "and": several tasks hide behind it.

Several faults are one task only if the user says that they have one cause, or if you have found that cause in the code. A guess is
not enough. If they turn out to have two, the second gets its own run, with its own approval.

If you are not sure, start separate runs. None of these makes several things one task:

- They use the same script, or are the same kind of work.
- They were asked for in the same message, or stand in the same file or list. A module file whose parts do not make one thing is a
  to-do list too. Never write one to get several tasks into one run.
- They are small, are in the same part of the app or touch the same files.
- They can run at the same time. Separate runs do that too.
- One needs the result of the other, or the user wants them on one branch. Then the second run begins when the first is finished.
- The user wants one summary. The agent in the chat writes it when the last run is finished.

### Examples

| The user says | Runs | Why |
|---|---|---|
| "Fix both with fix-bug: the payment fails for saved cards, and people are logged out after an hour." | 2: Payment bug, Login bug | two bugs that have nothing to do with each other |
| "Run fix-bug for everything in BUGS.md, on one branch, and give me one summary." | one for each bug, named after it, one after the other | the list is not the task, each bug is |
| "Use fix-bug: the login page is blank on phones, and its button stays grey in Firefox." | 2: Blank login page, Grey login button | the same page, but two faults |
| "The export is broken as PDF and as CSV, it must be the same cause. Use fix-bug." | 1: Broken export | the user says that it is one fault |
| "Build modules/export.md with build-module." | 1: Timetable export, the title in the file | one module. Its four features stand side by side under "Build" |
| "Build modules/export.md and modules/search.md with build-module." | 2: Timetable export, Search | two modules |
| "Build the export module with build-module, and fix the login bug with fix-bug in the same branch." | 2: Timetable export, Login bug | the branch does not make them one task. The second begins when the first is finished |
| "Use a workflow to review everything since 1.4, one agent for each area." | 1: Review since 1.4 | one review, split into areas |
| "Use release-review for the pull requests 12, 15 and 18." | 3: Pull request 12, 15, 18 | each review is finished by itself |
| "Use a workflow to clean up: dead code, long functions, missing tests." | 3: Dead code, Long functions, Missing tests | "clean up" only collects them |
| "Use a workflow to write the help pages for the five tools." | 1: Help pages | one help, unfinished while a page is missing |
| "Use a workflow to translate the app into German, French and Polish." | 1: App translation | one thing in three parts |
| "Use a workflow: Claude Code and Codex each try to fix the login bug, and we take the better one." | 1: Login bug | two agents on the same task, and a step that compares them |

### How it looks

Wrong, two tasks in one run:

```
Bug fixes · fix-bug
  Fix
    payment · Claude Code
    login · Claude Code
  Review
    payment · Codex
    login · Codex
```

Right, a run for each:

```
Payment bug · fix-bug
  Reproduce · Claude Code
  Fix · Claude Code
  Review · Codex
  Test · Claude Code

Login bug · fix-bug
  Reproduce · Claude Code
  Fix · Claude Code
  Review · Codex
  Test · Claude Code
```

Also right, one task with several parts:

```
Timetable export · build-module
  Build
    PDF table · Claude Code
    calendar feed · DeepSeek
    CSV file · Claude Code
    print view · DeepSeek
  Review
    CSV file · Codex
    print view · Codex
  Merge · Claude Code
  Test · Claude Code
```

## What every run has of its own

- **A name after its task.** In the chat, the pane and the approval the script's name stands behind it in grey.
- **Its approval**, unless the user has set this script to "Always allow". It shows under "For" what the run works on, and the most
  agents that it may use. An approval never covers two runs.
- **Its own progress and time**, in the chat, the card and the pane.
- **"Stop workflow" and "Go on".** Stopping one run, or one that fails, changes nothing in another. Only a run that was to go on with
  the branch or the result of the first waits, and the user is asked whether it begins.
- **Its own branch**, if it writes, unless the user names one. The branch that it started from stays as it is until the user says yes
  to the merge.
- **Its own message when it is finished.** It does not wait for the others.

Besides that, runs share only the limit of agents at once, which counts for all of them together, and the accounts of the agents. An
account at its limit pauses every run that uses it.

## Where scripts are kept

A script is a file, and is kept like a skill: on your PC for every project, or in one project.

| | Folder | Who has it |
|---|---|---|
| Your PC | `C:\Users\you\.agents\workflows` | you, in every project |
| A project | `.agents\workflows` in its folder | everyone who has the project |

- **Found as skills are**, see [where skills are found](tools/skills.md#skill): first in the project, then in the folders above it up
  to the root of the repository, then on your PC. `.claude/workflows` is read in the same places. If two scripts have the same name,
  the first one counts, so a project can have its own version of one of yours.
- **Known to the agent.** It sees the name and the description of each, and uses one that fits instead of writing a new one.
- **Saved by the user**, with "Save workflow" on a finished run: "For this project" or "For all projects". An agent that writes into
  these folders itself asks, as with everything in `.agents`, except in Autopilot.
- **Copied by the user.** "Copy to project" puts one from the PC into the project, where only that copy is changed.
- **Fixed for a run.** A run keeps the script that it began with. Whoever changes the file changes the next run, not one that works
  or is paused.
- A script written for Claude Code can use something that we do not have. It is refused before its first agent starts, with the name
  of what is missing.

### A script for every project

A script on your PC holds nothing that is true for one project only. It says what it needs, and the agent fills that in from the
user's message and the `AGENTS.md` of the project. What it does not find there it asks the user.

```js
export const meta = {
  name: 'fix-bug',
  description: 'Reproduces a bug, fixes it, has it reviewed and tests it',
  input: { bug: 'What goes wrong', test: 'The command that runs the tests' },
  commands: ['{test}'],
}
```

So `test` is `cargo test` in one project and `npm test` in another. The approval shows the command as it will run.

### What "Always allow" covers

- One script in one project, until the script changes. If a cloned project brings a `fix-bug` of its own, that one asks, even where
  yours is always allowed.
- Not a command that the agent has filled in: each new one asks once in each project. Else "Always allow" would hold for whatever
  an agent puts there.
- It is kept with the app's own data and never in the project, so that no project can allow itself anything.

## For whoever draws or builds it

- What starts a workflow starts one run, with one name and one input. The input describes one task, and a file that holds several is
  none. Its description for the model says "One task for each run. Start another run for another task."
- A script such as `fix-bug` takes one bug. A script that goes over a list takes only the parts of one task.
- The runs of one script are not grouped under its name, neither in the pane nor in the card nor in the chat.
- A step with one agent is one row. Only a step with several agents lists them, indented below it.
- When several runs are in the pane, a finished one folds to one line until the user opens it. One that works, has failed, is stopped
  or needs the user stays open until the user folds it.

## Still open

- How a run that the user has folded shows that an agent has failed or waits.
- What a part is called when it is built a second time, because the review sent it back.
- How an agent looks that waits for a free place.
- What the settings say when a project has no saved workflow.
- Where the settings list the scripts on your PC, and where "Copy to project" stands. So far only the workflows of a project are
  drawn, and no skills at all.
- Whether starting a workflow asks in Autopilot.
