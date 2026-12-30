Give a helper a task. Never start another agent as a command when delegate can do it. Returns its answer and its number.

It works in your folder, with your tools except this one, and asks the user where you would have to. It knows nothing of this conversation. So `task` has to hold everything: the goal, the files and what you know about them, what to leave alone, whether to change files or only to look, and what to answer.

Several calls at once work side by side, six at most. Those that change files at the same time need a `worktree` each. With the number of an earlier helper as `helper` that one goes on: it remembers its own work, but still nothing of yours. What a helper has changed you have to read again before you edit it.

## agent

Who gets the task. Use the listed name or alias.

## account

Use the name listed in this chat. Omit for the first on a new task or keep the previous one.

## effort

An effort id for this model. Omit both to keep the previous choice or the account defaults.

## name

What the user sees the helper as: one to three words for its task, such as `tests` or `review of the parser`. One that goes on keeps its name.

## task

All that the helper has to know, and what it should do and answer.

## helper

The number of an earlier helper of this agent, to go on with it. Leave it out for a new one.

## background

Do not wait for it. You are told when it is done, also after the end of your turn.

## worktree

It works in a copy of its own, on a new branch from your last commit, which the answer names and you merge. What you have not committed is not in it.

## read_only

It can change nothing and run nothing, as for a review.
