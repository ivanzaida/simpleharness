# Trying the window

## Driving it

- `python scripts/dev.py run` opens it, `python scripts/dev.py ui` lists the tools that drive it. Its agents only practise,
  see below: no account of anybody is used, so everything in it can be tried.
- `ui lurq_read_tree` shows what is there, `ui lurq_find_by_id '{"id":"send"}'` gives a control's `ref`,
  `ui lurq_act '{"ref":"ref_3","action":"invoke"}'` presses it, `ui lurq_interact '{"action":"type","text":"hello"}'`
  types. After an action `ui lurq_wait`, then `ui lurq_screenshot`, which prints the path of a picture: look at it.
- Compare with the frame, read through the Pencil tools and never changed: what is there, order, sizes, spacing,
  colours, wording. Try the window narrow too (`ui lurq_resize`), and long content.
- A dialog for files is not shown but waits for you: `ui lurq_file_dialogs` lists it, and
  `ui lurq_file_dialog_respond '{"request_id":"...","window":"main","operation":"open_folder","action":"select","paths":["C:\\code\\app"]}'`
  answers it, with the first three as the list has them. `"action":"cancel"` without `paths` closes it. To save a file it
  wants `"overwrite":true` or `false` as well.
- An address for the browser is not opened but written into `target/practice/data/shown.txt`, one in each line.
- For a component by itself, `python scripts/dev.py run handbook` opens the handbook instead: every one of them in each of its states, driven and closed in the same way. `dev.py handbook` and `dev.py open` are for a person: they take the focus and cannot be driven.
- Do not press on the empty title bar of either window: Windows then begins to drag it and takes the focus from the person who works on this computer.
- On a Mac a page in the side pane is drawn only while a part of the window can be seen: one that is wholly behind others stays empty there.
- `python scripts/dev.py stop` when you are done, also when something failed.

## The agents that practise

`run` gives the window a real runner with real tools, questions, tasks and chats, in which only the agents are made up. It
opens with the project `target/practice/ferry-times`, a git repository. What you do is kept for the next `run`; `run fresh`
removes all of it first, and begins without a project: that folder is there, untouched, to be added by hand. Look at
`target/practice/data/runner.log` if the runner is at fault.

`run` ends the runner of the last window. To see what has happened after "Close and keep working", open the next one with
`run again`: it takes the runner that is still there, and says so if none is.

For the import of MCP servers put made-up files into `target/practice/data/practice/home`, where the runner looks for those of the other
programs: `.claude.json`, `.codex/config.toml` and `.dsh/profiles/<name>/cordis.yml`. The window comes with the next `run`, but only as
long as it was never shown there; the page MCP servers reads them each time it opens.

The terminal has the shell of the person. With a file `target/practice/data/practice/played-shell` it is one that is only played, from the
next `run` on, as the tests have it: `run hears` starts a program in it that repeats each line until `end`.

The first word of a message says what the agent does, in every chat and with every account:

| Word | What there is to see |
|---|---|
| `read` | lists, searches and reads files, and a picture, which it shows in its reply |
| `edit` | the first time it repairs `src/import/csv.rs` and writes `tests/csv_rows.rs`; after that, and in any other project, it changes `practice.md` |
| `cleanup` | adds `practice-cleanup.txt` with a patch and asks for a command to delete it |
| `commit` | changes `practice.md`, and asks for a command that commits all that is changed with git: in a chat with a worktree it is on the branch of that |
| `project` | changes `practice.md` in the project's own folder; from a worktree it asks for that |
| `command` | asks for a command of one line, which prints for two seconds and passes. Its line in the chat says "Runs the tests for CSV files"; opened, it has the command and what that printed |
| `long` | asks for a command of thirty lines |
| `secret` | asks for a command with the secret `FERRY_API_KEY`, which prints it: you see `[hidden]`. Add that one in the settings first, with any value; without it the agent says that it is not there. In Autopilot it asks too |
| `failing` | asks for a command in which one test fails, with exit code 101 |
| `background` | asks for a command that prints a line each second for five minutes, and goes on when the turn is over |
| `wait` | asks for a command of ten minutes and waits for it. Steer with Ctrl+Enter meanwhile: the step says at once that it goes on in the background, and the agent repeats your message. Enter lets it wait |
| `tests` | asks for tests in the background and ends its turn; about five seconds later they have ended, one of them failed, and the agent goes on by itself |
| `serve` | asks for a server in the background, and goes on by itself when that prints that it listens, three seconds later; a minute later it ends, and the agent is told of that as well |
| `weeks` | asks for one command after the other in the background, a new one whenever the last is over; after 20 of them the chat waits for you. Allow them all, or take Autopilot |
| `terminal` | reads the terminal of the chat and types three commands into it. Open one first, or the agent says that only you can. Each asks, and not in Autopilot. Press "Take over" above it meanwhile, and the next one is refused |
| `outside` | asks for a file outside of the project, whose folder can be trusted |
| `question` | asks one question with three choices, and repeats the answer |
| `questions` | asks three: choices, several choices, and one to be answered in words |
| `plan` | goes through a plan of ten steps in about ten seconds |
| `steps` | takes thirty-one steps in about forty seconds, along a plan of three: files at a quick pace, then thoughts, then three commands that it gives together, which run one after the other. Each asks you, unless you have allowed it for the rest of the chat. Nothing may jump meanwhile: the line that says what it does is the last in the chat all the time, right below the plan, and counts the steps since the last text |
| `propose` | shows a plan and waits for the yes; what should be different is in the next one; then it does the same as `edit` |
| `delegate` | gives a task to DeepSeek, or as DeepSeek to Claude Code; the helper asks for a command |
| `pair` | gives two tasks to the same agent in one step and waits for both; the first is done after a few seconds, the second after ten. Steer with Ctrl+Enter in between: the agent says which one is done and which still works |
| `helpers` | gives three tasks away in the background and ends its turn: `importer` and `routes` each commit in a worktree of their own and ask for that command, `docs` writes for half a minute. The agent hears of each and lists them. The project has to be a git repository with a commit |
| `crowd` | gives ten tasks away in the background: six work, four wait for a place, `question` asks you, `broken` fails, and `limit` is at its limit for five minutes |
| `tell` | gives a task away in the background and writes to that helper while it works: "Not read yet" until its next step, then the message is in its pane |
| `ask` | gives a task to a helper that has a question. The step says "has a question", the agent answers, and the helper goes on |
| `ask-later` | the same in the background: the turn ends, and another one begins by itself for the question. Press Stop while the helper asks, and it is told |
| `doubt` | the word that `ask` gives to its helper: it asks the agent that it works for. In a chat there is nobody to ask |
| `chats` | lists the chats of the project, who works there and what they hold |
| `write` | writes to the other chat in which somebody has worked last. It asks, and more often if that chat may do more. Without another one the agent says so |
| `talk` | writes to that chat, and both answer each other. After ten messages both wait for you. Choose "Allow all between these two chats", or take Autopilot in both |
| `hold` | keeps `src/import/csv.rs` for this chat: it is on the card "Held files" of each chat, where a press can release it, and `edit` in another chat is refused |
| `release` | releases it, and the chat that was refused goes on |
| `suggest` | suggests a new chat on a card. "Start chat" sets it to work with `read` |
| `work-review` | asks the Work account of Claude Code for a read-only review using Sonnet 5.6 with high effort. Open the helper to see the account and model |
| `astra` | with the practice Codex installed as described below, asks it for a read-only review using `gpt-6.3-astra` with `high` effort. Open the helper to see GPT-6.3-Astra |
| `review` | has the project reviewed by a helper with the role `reviewer`, which can only read and says so when it wants to change something |
| `worktree` | makes a worktree on the branch `practice-beside`, writes `practice.md` in it without asking, and wants to delete it: the question names that file. After a no it is still there, and the word is refused until it is deleted. The project has to be a git repository with a commit |
| `worktrees` | makes two worktrees one after the other, on the branches `practice-csv-crate` and `practice-own-reader`: "Made 2 worktrees". Then it deletes the first, which asks nothing, for nothing is lost. The second stays. So the next time the step for that one fails, and then both are deleted: "Deleted 2 worktrees". Put a file into the second before that, and you are asked about it. The project has to be a git repository with a commit |
| `tally` | finds and calls `/tally` as the agent and reports the line count. Open the step to see which files it read |
| `later` | asks whether it may write to itself in two minutes, and then every five minutes, three times; the first one does `read`, the others `command` |
| `lookup` | searches all that was said in the chat for `csv`, best after `read`. It finds the tool for that first, and has it at once after `full`, `fill` or `/compact` |
| `reread` | reads the first three messages of the chat word for word, and repeats them |
| `page` | asks for a page of the web, http://ferries.example/timetable |
| `browser` | asks to open http://ferries.example/tickets, looks at it, books a ticket there and takes two pictures |
| `computer` | asks to use the program Parcel List, looks at it, asks for your mouse and keyboard, and marks a parcel as paid, which takes three seconds. First switch it on under General |
| `programs` | asks for Explorer, which reaches far, then for a printer of labels whose maker is unknown, and is refused the command prompt |
| `link` | opens the same page in the browser, follows its link to http://island.example/map, looks there in a second call, and comes back in a third; asks for each way |
| `search` | asks for a search, and then for a page that it found |
| `server` | asks for two tools of the server GitHub, one with long arguments, and for one of Figma if you have signed in there |
| `broken` | fails after a first step |
| `limit` | fails after a first step, because the account is at its limit for five minutes |
| `silent` | gets no answer after a first step, tries again nine times in two minutes, and fails |
| `think` | thinks aloud for eight seconds, then answers |
| `ponder` | thinks silently for eight seconds, then answers |
| `slow` | answers word by word for about half a minute, with a table, a list and code |
| `next` | answers at once. What is suggested as your next message after it is long |
| `full` | tells of a context that is nearly full, and compacts by itself for four seconds, quicker than the app. So the app has the memory written right after the turn |
| `fill` | looks for what is left to do in the project, and then has 95 % of its context in use: the app has the memory written in the middle of the turn, which goes on and lists the `.md` files |
| `much` | makes a chat of more than three thousand entries in about ten seconds |
| `reach` | for a goal: writes a step into `goal.md` and asks for a command that counts them. It fails until there are three |
| `onward` | the same with a thousand steps, so that the goal is at work until you pause or end it |
| `stuck` | for a goal: changes nothing and asks for the same tests, one of which fails each time |

A goal begins with one of these words behind `/goal`, best with Autopilot, for each turn asks for its command again:

| Goal | What there is to see |
|---|---|
| `/goal reach three steps` | is reached after three turns, first as a model judges. Choose the command that counts the steps in the line above the message box, and that decides |
| `/goal onward to a thousand steps` | goes on without an end. Write something, pause it, end it, close the window or `stop` the runner in between |
| `/goal stuck on a test` | after the fourth check in a row with the same result, "no progress any more" |
| `/goal question first` | "waits for your answer", and stands still after some more checks, for nothing changes |
| `/goal limit of the account` | stops because the account is at its limit for five minutes |
| `/goal tests in the background` | nothing is checked before they are over |

The model that judges here goes by the last command in the chat that has counted steps or run tests, and by nothing else.

There are commands in JavaScript as well, in the menu of `/` from task 110 on. Each asks before it runs for the first time:

| Command | What there is to see |
|---|---|
| `/changelog 0.5.0` | runs git, gives the agent something to do that begins with `read`, and writes `CHANGELOG.md`. Without a version it asks for one |
| `/standup` | has no manifest, so it wants nothing: asks for words and for a choice, and fills the message box |
| `/build` | shows a line, and fails because it wants `npm`, which it has not named |
| `/poster` | shows the picture `harbour.png`, a line with its path that opens it, and a text in Markdown with a table. With the name of a picture that is not there, such as `/poster gone.png`, it fails and says why |
| `/publish` | gives the secret `FERRY_API_KEY` to a program, and shows what that prints. If it is not there, "Add secret" opens |
| `/endless` | shows a line and goes on until Stop |
| `/tally` | one of the person's own: reads the code and says how many lines are new since the last time |

They are in `target/practice/ferry-times/.simpleharness/commands`. Change one, and it asks again.

- What was planned for later goes at once with a clock that is ahead: write the minutes, such as `61`, into
  `target/practice/data/practice/clock`. Do that between `stop` and the next `run`, with some hours, and it was missed. The window itself
  goes on by the real time.
- Anything else is answered with this list. Whatever asks can be denied, and the agent says so.
- What the app tells an agent of its commands, its helpers and other chats, that one repeats first: "The app has told me this". After Stop it is not told until
  you write again.
- What is sent while an agent works, it gets after its next call and repeats it: with `plan` that takes a second, and with `command`
  until its question is answered. After `slow`, which calls nothing, it begins the next turn.
- What waits for the same agent goes to it together: send `slow`, then `read` and `edit`, and it says "I got 2 messages together" and does one
  after the other. Press the pencil of one that waits: those before it go, and those behind it only once it is back or gone.
- To go through your messages, send `slow`, then two more while it works, and press Up in the empty box: the last one that waits comes first,
  then the other, then a copy of `slow`. Down leads back. "Don't send" takes one back that waits, and Up still finds it. Press Ctrl+Enter
  behind `plan` and then the pencil at once: when the agent was faster, a line above the box says so.
- After `broken`, `limit`, `silent` or a stop, "Try again" brings an answer, with the same account or another one.
- A helper does what the first word of its task says. After a stop or a fault it can go on, by itself or with its agent. While an account is at its limit, use a second account or wait for the limit to pass. The project has
  the role `reviewer`, in whose file something is not followed, and one that is broken.
- A skill that is picked with `/` is repeated as the agent is told it. The project has `release`, `harbour-times`, `status`, `deploy:site` and one
  that is broken, and you have `commit`, `greet` and a `plan` of your own. Behind `/plan` a word of this list does what it does otherwise, but only
  reading is allowed; anything else shows a plan. `/compact` takes four seconds, and with `limit`, `broken`, `nothing` or `slow` behind it it
  fails or takes longer. After it any agent of the chat first repeats the memory that it was told.
- From the second reply on, the empty message box suggests the word that stands behind the last one in this list, five seconds after the
  reply. Tab takes it, so Tab and Enter lead through all of them.
- An agent that is chosen in the middle of a chat first repeats what was said before. So does one that has worked on what
  somebody has gone back behind, and the first one in a chat that begins from another.
- The programs of `computer` and `programs` are made up: none of the person's is looked at or touched, and nothing is drawn on the screen. What
  would be stands in `target/practice/data/practice/on-screen.txt`, a line for each order.
- `page`, `browser`, `link`, and the page that `search` reads at the end, need Edge or Chrome on this computer. It is started without a window
  and with a profile of its own, and every address leads to pages of our own.

It begins with these accounts and servers:

- New chats here start in Workspace write so you can try approvals. The regular app defaults to Autopilot.
- Claude Code "Personal" and "Work", which new chats start with; "Northwind client" is signed out. DeepSeek "Main".
  OpenRouter "Main" with more than three hundred models.
- Codex "Work" is not installed. With an empty file `target/practice/data/practice/codex` it is, from the next look at it.
- The servers GitHub, which works, Postgres, which does not start, and Figma, which wants a sign-in.
- **To sign in**, to an account or to Figma, press the button and open the last address of `shown.txt` with
  `curl -sL "<address>"`. With `&refuse` behind the address the sign-in is refused. Without any of it, it waits.
- Every key is good, unless `wrong` is in it. An API whose address has `wrong` in it cannot be reached. An API that you add has
  no list of models.
- Keys, secrets and the sign-in to Figma are only in memory. When the runner was started again you have to sign in there once more, and to
  replace the value of a secret; an account with a key works all the same.
