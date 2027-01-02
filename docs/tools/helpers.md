# Helpers

Part of [the built-in tools](../tools.md).

An agent can hand a piece of its work to another one, for example Claude Code to Codex, or several pieces to several at once. The one
that does it is a helper. It belongs to the chat, has a name and a number there, and you see what it does while it does it.

## `delegate`

| Argument | | |
|---|---|---|
| `agent` | text | who gets the task: one of the agents you have set up |
| `account` | text, optional | the exact name in settings, such as `Work`, for this agent |
| `model` | text, optional | the exact model id of the helper, such as `gpt-6.3-astra` |
| `effort` | text, optional | the effort for that model, such as `high` |
| `name` | text, optional | what you see the helper as: a few words for its task, such as `tests`. Without one it is the beginning of the task. If another helper of the chat has it already, a number is added |
| `task` | text | all that the helper has to know, and what it should do and answer |
| `helper` | number, optional | an earlier helper of this chat that goes on; without it a new one begins |
| `background` | yes or no | the agent does not wait for it |
| `worktree` | yes or no | the helper works in a [worktree](../worktrees.md) of its own |
| `read_only` | yes or no | the helper can change nothing |
| `role` | text, optional | one of [your roles](skills.md#roles) or of the project's. It is there only if there are some |

For a review by GPT-6.3-Astra with high effort the agent calls `delegate` with
`{"agent":"Codex","model":"gpt-6.3-astra","effort":"high","read_only":true,"task":"Review the CSV parser."}`.
It should never start an agent as a command when `delegate` can do the work. That would leave the helper outside the chat's
approvals, log and Stop.

A new helper uses the first account of its agent unless the call names another. Only the call can select an account.
Project files and roles cannot select one. A role's `model` line is still ignored. The same approvals apply to all accounts.
For example, `{"agent":"Claude Code","account":"Work","task":"Review the parser."}` uses the account called Work.
Both tools accept the names they show. A name already used in a chat stays with its original agent or account, even after you reopen the chat.
If a new settings name would take that name, the chat keeps the previous name or gives the newcomer an alias. Removing the original account leaves its name reserved.
An API named by its address has a stable alias beginning with `API`. The same agent and account names work in discovery, replies, background notices and replay. Use them again to continue a helper.
The helper uses the actual model and effort ids even when replies and logs hide addresses in them.
An account that is signed out, whose key is refused, that has no money left or whose program is missing is refused before work starts, and so is one at its limit while the time at which that ends is known and still ahead. The agent hears why and which accounts there are. At a limit it hears when that resets and which other accounts are free for the same order: signed in, with the model and the effort, and at no limit that is known. Connection details stay in the local diagnostic.
The usage figures count as well: a limit that they show used up, with a reset still ahead, is refused like one that a turn has met, and a limit of one model stops only that model. They stop nobody once they are older than five minutes, or than one with an API, nor while the account has extra usage or credits left.
With a limit without a known end the helper is tried, for only that shows whether it is over. If you let a helper go on yourself, no limit keeps it from trying.
A helper that goes on keeps its account, model and effort, even after the chat is reopened. On an account switch it is told its history.
If the new account lacks the previous model, name a model that it has. A different model keeps the old effort if it takes it. Give an effort explicitly to change it. An unknown id or unsupported effort is refused before the helper or its worktree starts.
If Claude Code does not list its models, those from its documentation count, and a helper that goes on keeps the one it had. If another list cannot be read, the model and the effort are taken as they are, and the helper's own turn says if they are wrong.
An API with no model list takes an exact name. Where the model menu lets you type an effort, the helper takes it as typed too.

The description gives a short list for each agent, with account names where there are several. For a longer list or one the account has yet to give, call
`helpers` with `{"models":"Codex"}` or `{"models":"Claude Code","account":"Work"}`. The model id comes first, then its display name if different and the efforts in brackets. The lists omit private addresses from provider metadata. If the API echoes its key in a display name, the list shows just the model id. A key in a model or effort id makes the list unusable.

The agent waits, and the answer is what the helper said last, with its number and any model and effort chosen:

```
Helper 1 (`Codex`, model `gpt-6.3-astra`, effort `high`) is done. To go on with it, call `delegate` with `helper` 1. It says:

The test fails because `parse` drops the last line.
```

If you [steer](commands.md#a-message-that-steers-lets-go) while it waits, its call ends at once: the helper works on in the background, and
the agent is told when it is done, as if it had given the task away with `background`. The step says "goes on in the background".

Of an answer over 32 KB it gets the beginning and the end, and is told how much is missing. You see all of it. If a helper ends
without a word, the answer says which files it changed.

**What a helper knows.** Its task, the project's instructions, and nothing of the chat. One that goes on remembers its own
conversation, also after simpleharness was started again, but it still sees nothing of the chat. With
[`chat_history`](history.md) it can look up its own work, also what it no longer has. If it has no conversation of its own any
more, because it was stopped before it began or goes on with another account, it is told what it had been given and what was said and
done.

**What it may do.** Never more than the agent that asked for it. It has the same tools but for those that are named below, the mode of the chat, what you
have already allowed there, and the same log. Its questions name both: "Codex, for Claude Code". It has to read a file itself
before it can change it. `delegate` asks nothing by itself, because everything the helper does goes through the same check. Making its
worktree asks nothing either: the app does that, and no file of the project changes.

**What it cannot do.** Give work away in turn, show you a plan, plan a message for later, or write to anybody but its agent: it has neither
`delegate` nor [`helpers`](#helpers-1) nor [`present_plan`](questions.md#present_plan) nor [`schedule`](later.md), nor the tools for
[other chats](chats.md), and with its `send_message` it can only [ask its agent](#a-helper-asks-its-agent).

It gives nothing away and says why when

- there is no agent of this name, or its account cannot be used now;
- `task` is empty;
- there is no helper with this number in the chat, it is another agent, or it still works;
- a helper that goes on is to have another role, or a worktree that it does not have, or is to change something although it could only
  read: one that goes on keeps all of this;
- there is no such role, or its file cannot be used;
- the project cannot have a [worktree](../worktrees.md#beginning-in-one), or you want to see [a plan](questions.md#a-plan-that-holds-plan)
  first: making one is more than reading.

If a helper fails, is signed out, is at its limit or no longer has its conversation, the answer says so, which files it had
changed by then, and what else can be done.

### Several at once

- Calls of one step run at the same time, and each has its answer as soon as its helper is done.
- **Six work at once in one chat.** The others wait in the order in which they were given their tasks, and the agent is told so. One that
  waits for your answer keeps its place.
- With `background` the call answers at once with the number of the helper. When that is done, its agent is told as [of a
  task](commands.md#an-agent-is-told-when-a-task-ends): after its step, or by a turn that begins by itself, also with no window open.
  Of ten that are done at about the same time it hears in one turn.
- It is told whatever becomes of the helper: that it is done, has failed, has met a limit and until when, or that you have stopped it.
- Agents change files in a folder one after the other, as two chats in one folder do. So helpers without a worktree are good for work that
  mostly reads, or that lies in different files. A question about a change keeps only the helper that asks from its next one.
- Questions of several stand beside each other, each with who asks, and are answered one by one. What you allow for the rest of the chat
  holds for all of them: if another one has just asked the same, its question goes away and it goes on.
- You can switch the agent of the chat meanwhile. A helper still belongs to the one that gave it the task, and that one is told.

### Writing to a helper

With [`send_message`](chats.md#send_message), `helper` and `message` the agent writes to one of its helpers. That asks you nothing, for a
helper never may do more than its agent, and it does not count as your word.

- A helper that works gets the message before its next step, once. In the chat stands "@winter" and the message, and below it "Not
  read yet" until the helper has it. A press on the name leads into the pane of the helper.
- One that is done begins again with it, in the background, as with `delegate` and `helper`. So does one that was just saying its last words.
- One that you have stopped, or that has failed, before it read the message does not get it later. Below it stands "Stopped before it
  read this", or that it failed first, and the agent is told.

### A helper asks its agent

A helper has a `send_message` of its own, with nothing but `message`. It waits for the answer and is not one of the six that work
meanwhile. You need do nothing: its row says that it waits for its agent, and the question stands in the chat under
the name of the helper, as what one chat writes to another does.

- **If the agent waits for this helper**, its call of `delegate` ends with the question: "Helper 1, `tests`, is not done. It has a
  question, ...". It answers with `send_message`, and that call waits for the helper again, until it is done or asks the next thing.
- **If the agent works on something else**, it gets the question after its step. Then its answer does not wait for the helper.
- **If the agent has ended its turn**, one begins by itself for the question. If that ends without an answer too, or cannot begin, for
  example at a limit or after Stop, the helper is told that nobody can answer. It goes on alone and says at its end what it has
  assumed.
- Whatever ends the helper ends its question. After a restart nobody waits: the helper was cut off, as below.

So an agent and a helper never wait for each other for good. Helpers cannot write to each other.

### In a worktree of its own

It begins at the commit that the folder of the agent is at, also if that is a worktree itself. What is not committed there is not in it.
The branch is called as the helper, but with `hidden` for a secret that you have added by then. If the name of a helper that goes on was
cut, its branch is `helper-3`. The answer names the folder, the branch, the newest commits and what is not committed:

```
Helper 3 (`Codex`) is done. To go on with it, call `delegate` with `helper` 3. Its worktree is
`C:\code\app\.simpleharness\worktrees\winter`, on the branch `winter`, with 2 commits (`0a1b2c3 Skip the second line`, `4d5e6f7 Read
times past midnight`). 1 file in it is not committed: `notes.md`. It says: ...
```

If git needs over a minute for that, or three seconds once you press Stop, the answer names only the folder and the branch.

The agent merges the branch with git, as you would. Nothing of it goes by itself: the worktree stays until you remove it or delete the
chat, and both first say what would be lost. If you go back in the chat to before the helper, its worktree stays with the chat, and none of
its files goes back.

### Only reading

With `read_only` the helper has only the tools that read files, tasks and the web. It has none that changes a file or runs a command, so
nobody asks you about one either. A command that only reads is refused as well, for nobody can tell what a command does.

### Its end

- **Stop ends all helpers of the chat**, whether they work, wait for you or for a place, or are only just getting their worktree, with
  every command that they have started. Nothing begins by itself after that: the agent hears of it with your next message.
- You can also stop one helper alone. If its agent waits for it, that is told that it was you, and asks how to go on. Otherwise it
  is told with the next thing that it hears.
- A helper that its agent waits for also ends if the turn ends in some other way. One in the background goes on.
- What a helper that is done has left running in the background goes on, and when that ends the agent that gave the task is told.
- A helper that did not come to its end can go on later, whoever or whatever ended it. You can let it go on yourself, also with another
  account of the same agent. Then it works in the background.

When simpleharness was closed or has crashed while helpers worked, the agent is told with your next message which ones were cut off, and
what is in their worktrees. For that git has ten seconds, or three once you press Stop.

## `helpers`

| Argument | | |
|---|---|---|
| `stop` | number, optional | the helper to stop |
| `models` | text, optional | instead of listing or stopping helpers, ask the first account of this agent for model ids and efforts |
| `account` | text, optional | with `models`, ask this account by name instead |
| `offset` | number, optional | how many models to skip. When more remain after a page of 32, the answer gives the next offset |

Lists the helpers of the chat with how each of them stands: works, waits for you, waits for a place, is done, was stopped, or has failed and
why. With `stop` it ends one of them with its commands, and says what that one has changed and left. It is there whenever `delegate` is.
