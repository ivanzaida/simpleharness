# Questions and plans

Part of [the built-in tools](../tools.md).

None of them ever asks for your approval: they touch nothing of yours.

## `ask_user`

| Argument | | |
|---|---|---|
| `questions` | list | one to four questions |

Each question has

| | | |
|---|---|---|
| `question` | text | one short sentence |
| `options` | list, optional | two to four answers to choose from, each with a `label` and, if it needs one, a `description` |
| `multi_select` | yes or no, optional | whether you can take more than one |

The agent is asked to put any context you need in its message before the question or in an option's description.

Your answers stay in the chat under their questions. Press a question or use Enter to read past the first two lines,
then press again to fold it. Answers always show in full. Your choices are separated by commas, with your own words on
the next line. A skipped question says "Not answered". If you close the questions, each says "Closed without an answer".

You can always write an answer of your own, in place of the options or beside them, and leave a question out. The agent reads for
each question what you chose and wrote:

```
1. Which systems?
Chosen: "Windows", "macOS"
Written by the user: Linux later.
2. What is it called?
Not answered. Take your best guess and say what you assumed.
```

It waits for as long as you take. If you close the question, the agent is told so, and to go on with its best guess or to stop.
If you stop the turn, the question goes away.

It refuses, without asking you anything,

- a question or a label that is empty;
- a single option, and two options with the same label;
- what nobody would read on a card: a question of more than 2,000 characters, a label of more than 200, or a description of more
  than 1,000.

What nobody could see in a question, a label or a description is written out as its number, as in
[what an approval shows](approval.md): `\u{200B}` for a character without a width. So you see that two labels are not the same.
What belongs to a script or an emoji stays as it is. The lengths count what you read, and the agent gets its question and the
labels back in that form.

Only what was offered counts as chosen, and only one option where you cannot take more. What you write yourself always comes as
your own words.

## `update_plan`

| Argument | | |
|---|---|---|
| `headline` | optional | what the whole plan does, in one short sentence. Without it the card says "Plan" |
| `plan` | list | all steps in their order, each with a `step`, what is done in it, and a `status`: `pending`, `in_progress` or `completed` |

You see the plan in the chat. Every call gives the whole list and takes the place of the one before, so steps can be added,
changed and left out on the way.

It refuses, and leaves the plan as it was,

- a list without steps, or with more than 50;
- a headline longer than 120 characters, counted as you read it;
- a step that is empty, or longer than 300 characters, counted as you read it;
- two steps in progress at the same time;
- the same step twice.

This plan only shows you what the agent is doing. One that waits for your yes is [`present_plan`](#present_plan).

## `present_plan`

| Argument | | |
|---|---|---|
| `title` | text | what the plan is for, in one line |
| `plan` | text | the whole plan in Markdown, without its title |

In "Workspace read" every agent is told to look first and then to show a plan before it changes anything. In "Workspace write" and
"Autopilot" it shows one if you ask for it. The plan modes of Claude Code and Codex are not used for this.

It waits for as long as you take. What you do is what the agent reads:

| You | The agent reads |
|---|---|
| start and allow edits | You approved it, and it may change files in the workspace without asking. This is there in "Workspace read" and sets the chat to "Workspace write". |
| start and ask before each edit | You approved it, and each change of a file still asks you. |
| start, in "Workspace write" or "Autopilot" | You approved it, and it goes on as this mode allows. |
| write what should be different | You have not approved it, then your words, and that it is to change the plan and show the whole of it again. |
| close it | Nobody has answered, which is no yes. It carries out nothing of it and leaves it to you how to go on. |

The new mode is saved in one go with your answer, and only then does the agent hear of it. If you change the mode yourself while the
plan is there, the buttons follow it, and a yes never takes "Autopilot" away. If you stop the turn, the plan goes away.

A yes is about the plan, not about each call. What asks you in the mode of the chat still does: a command, the web, a file that is
likely to hold keys.

It refuses, without showing you anything,

- a title or a plan that is empty;
- a title of more than 200 characters, and a plan of more than 32 KB;
- a second plan while one waits for you.

A title of several lines becomes one line. What nobody could see is written out as its number, as in a question, and the lengths
count what you read.

A helper does not have this tool. An agent that goes on with the chat later, or another one, knows the plan and what you said to it.

### A plan that holds: `/plan`

If your message begins with `/plan`, the agent can only read until you say yes to a plan, whatever the mode of the chat is, also in
"Autopilot" and also through a helper. Until then these are refused, without a question, and the agent is told why:

- changing a file, running a command, typing into one and ending one;
- the browser, and the tools of your MCP servers, for nobody can tell which of them change something;
- planning a message for later, or taking one back;
- every tool that is added later and is not known to read only.

Files, tasks, the web and the documents of your servers can be read, and what asks you there asks as in the mode of the chat.

Your yes brings that mode back, or "Workspace write" with "Start and allow edits". If you close the plan without a yes, the agent still can
only read for the rest of that turn, and your next message goes as before. The same holds if the turn ends without a plan. If it was
stopped, met a limit or ended with the runner, "Try again" begins one that can only read as well, and so does a turn that begins by itself
because a task has ended, or because a message goes that the agent had planned before.

After your yes, "Try again" goes on with the work, also with another agent: it gets the plan, and is told that you have approved it.
