# Questions and plans

Part of [the built-in tools](../tools.md).

Neither of them ever asks for your approval: they touch nothing of yours.

## `ask_user`

| Argument | | |
|---|---|---|
| `questions` | list | one to four questions |

Each question has

| | | |
|---|---|---|
| `question` | text | the whole question |
| `options` | list, optional | two to four answers to choose from, each with a `label` and, if it needs one, a `description` |
| `multi_select` | yes or no, optional | whether you can take more than one |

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
| `plan` | list | all steps in their order, each with a `step`, what is done in it, and a `status`: `pending`, `in_progress` or `completed` |

You see the plan in the chat. Every call gives the whole list and takes the place of the one before, so steps can be added,
changed and left out on the way.

It refuses, and leaves the plan as it was,

- a list without steps, or with more than 50;
- a step that is empty, or longer than 300 characters;
- two steps in progress at the same time;
- the same step twice.

The plan only shows you what the agent is doing. A plan that waits for your yes is `present_plan`, in step 4.
