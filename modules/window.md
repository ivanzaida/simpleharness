# The window

State: planned
Branch: worktree-module-window

Step 3 of `PLAN.md`: the window, on lurq 0.85. First the ground, which whoever runs the module builds alone. Then four waves of tasks. The tasks of a wave are built side by side, and what they built
is merged before the next wave begins.

| Wave | Tasks | Begins when |
|---|---|---|
| 1 | 1 to 9: what the screens are made of | the ground is committed |
| 2 | 10 to 28: the screens | wave 1 is merged, the user has said yes to the drawings, and `master` with them is merged into this branch |
| 3 | 29 to 31: the whole | wave 2 is merged |
| 4 | 32: a long chat | wave 3 is merged |

Whoever builds or reviews a task reads all down to the table, and then its own section. A task needs the ground and the waves before its own, and nothing of its own wave. Each wave is one run of
`/build-module` with the numbers of its tasks. Between two waves whoever runs the module writes all pictures anew with `python scripts/dev.py picture` and looks at them: in the first wave a menu is
drawn before its buttons have their look. Before wave 2 they also compare the frames that the tasks name with those in the design, and the tasks with what `PLAN.md` says by then.

## Done when

- `python scripts/dev.py run` opens the window with agents that only practise. A person adds a folder as a project, writes a task and sees the agent read, edit and explain. A command asks in a row
  above the message box, runs after "Allow" and shows what it printed.
- In the middle of the chat they choose another agent in the message box. It goes on and knows what was said.
- Everything drawn on the pages `Chat`, `Side Pane` and `Settings` of `designs/harness.pen` can be reached in the window and looks like its frame. The light theme looks like the frame Chat in the
  Light Theme, with the colours of `Foundations`.
- An agent's question, its plan, a helper, a command in the background and a chat in Autopilot work as "Window" in `PLAN.md` says.
- What an agent wants can only be allowed after all of it could be seen, and nothing in it looks different from what it is.
- The runner is ended while an agent works. The window says so, starts it again and marks the turn as interrupted, and "Try again" brings it to its end. Nothing of the chat is missing or there twice.
- The window is closed while an agent works, and asks. After "Close and keep working" the agent goes on, and the window, opened again, shows all that happened meanwhile. After "Stop everything and
  close" nothing runs any more.
- Accounts, another API and MCP servers can be added, changed and removed. A wrong key, address or command is said where it was typed.
- All of it works with the keyboard alone, and in a window of 900 x 600.
- A chat with 5,000 entries opens, scrolls and takes a message without a pause that one can feel.
- The window opens no file but a picture that the person attaches, and starts no program but the runner. No key is in its log, in its pictures or in what it remembers.

## Ground

Built first, by whoever runs the module. All of this is there, is committed and passes `check` and `test` when wave 1 begins. It is the contract between the tasks, so read it before anything else.
"Finished" means that no task has to do anything about it.

**The program**, `crates/app/src/`:

- `lib.rs` and a thin `main.rs`, so that tests can use what is in it, and without a console beside the window. `start.rs`: the runtime, the runner "This PC" with its data in
  `%LOCALAPPDATA%\simpleharness`, the fonts, the theme, the tree and the window, 1536 x 900 and at least 720 x 480, without the title bar of the system. It is shown once what it remembers is there,
  after a second at the latest.
- With `SIMPLEHARNESS_DRIVEN=1`, which only a build with the feature `driven` knows, it does not take the focus and can be driven. It then takes its data folder and its runner from
  `SIMPLEHARNESS_DATA` and `SIMPLEHARNESS_RUNNER`, whoever drives it answers the dialogs for files (`lurq_file_dialogs`), and an address for the browser is written into `shown.txt` in the data folder
  and not opened.
- `theme.rs`: `Foundations` as one lurq theme for dark and one for light. Each variable of the design is a role with the same name. What our look changes in lurq's own components goes into
  `theme/controls.rs`, `theme/menus.rs`, `theme/dialogs.rs` and `theme/text.rs`: one function each, which changes nothing yet.
- `parts/controls.rs`, `parts/rows.rs`, `parts/menu.rs`, `parts/dialog.rs`, `parts/page.rs` and `parts/copy.rs`: a function for each part of the groups `Controls`, `Rows` and `Settings` of
  `Components` that more than one task needs, such as `main(..)`, `icon_button(..)`, `field(..)`, `row(..)`, `menu(..)`, `dialog(..)`, `copy(..)`. They have their final arguments and work, made of
  lurq's controls as they come. Tasks 3, 4 and 6 give them their look and what is still missing.
- `clock.rs`, finished: what time it is, in which zone, and `clock::after(..)`, which waits. Nobody asks for the time or waits in another way, except with a timer of lurq in a component: only so can a
  test set and move it.
- `keys.rs`, finished: `keys::on_page(..)` listens to a key wherever the focus is, such as Ctrl+Enter. It hears nothing while a dialog, the search, a picture or a menu is open over the page, and
  nothing that somebody has taken already. A test presses Ctrl+Enter, Ctrl+N and Esc in each of these while an approval and a pane are open behind it.
- `words.rs`, finished: times ("now", "4m", "2h", "1w", "4mo" and "48 s", "1 min 14 s", "3 min", "back at 16:00", "back tomorrow at 09:00", "back on Monday at 09:00"), counts ("1 file", "14 files",
  "93k"), the symbol and name of an agent, the symbol, name and description of a mode, a long path shortened in its middle, the page that says how an agent is installed.
- `fonts/`: Inter and JetBrains Mono with their licences. lurq's feature `http` stays off, and a test holds that a picture in a reply asks nothing of any server.

**What the window knows**, `known.rs`. Its files in `known/` belong to task 1.

- `Known`, one for the window, provided once: the signals `connection`, `settings`, `servers`, `limits` (`News::Limits`) and `chats`, and `ask(Ask) -> Result<Reply, Refusal>`. What keeps an ask from
  reaching the runner comes back as a refusal too, so there is one way to show either. `is_there()` says whether the runner can be asked. `standing(account)`, `models(account)`: what the runner has
  said of an account, or that it is being asked.
- Finished: `agents()`, every agent with its accounts in their order, as lists show them. DeepSeek is among them without an account as well, and an account that is only being tried is not.
  `limit(account, model)`: whether it is at its limit and until when. `mends(account)`: what helps an account that does not work, "Sign in", "Replace key", "Add key" or "How to install".
  `model_name(account, model)`: how a model is called, also where a turn does not name one. A question that more than one screen has to answer is answered here and nowhere else.
- `sign_in(account)`, `sign_in_to(server)`, `cancel(..)` and the signal `signing_in`: what this window waits for in the browser. "Sign in" of an account or a server that is there calls this at once,
  wherever it is pressed and without a dialog, and nobody asks the runner for it past this. Where it was pressed then stands "Waiting for your browser" with "Cancel", and afterwards what went wrong.
  `try_account(NewAccount) -> Trying`: adds an account to see whether it works. It is kept with `keep()`, and else removed again.
- `Connection`: `Starting`, `There`, `Again` (it takes longer than a second), `Gone { why }`. `try_again()`.
- `OpenChat`, what the window has of one chat. From the runner: `opening` (`Reading`, `There`, `Lost { why }`), `lines`, `asked`, `helpers`, `tasks`, `files`, `context`, `surroundings`. From the
  person: `chosen` (account, model, effort), `draft` (the text and its pictures), `sending` (whether that is on its way to the runner), `folds` (which lines they have opened or folded), `refused` (the
  last `Refusal` of the runner that has no place of its own). A new chat is one without a number, with a project and a mode. `send()` sends the draft. `goes_with()`, finished: what the next message
  goes with. That is what the person has chosen, else what the last turn went with, else what the project begins with, and nothing if there is no account.
- `Remembered`, what is found again after the next start: the place, the window's size and position, whether sidebar and details are open, the pinned panes, when each chat was last looked at, the
  folded projects, the models used last, the account that is only being tried, and texts that were written and not sent.

**A chat as it is shown**, `story.rs`. Its files in `story/` belong to task 2. `Story::take(Next)` takes what the runner tells of a chat, `Story::tasks(&[Task])` its commands, which come by a way of
their own and name their call. `Story::told()` gives the lines, the open questions, the helpers and the context. So far it only makes a line of each message of the person.

- A `Line` has a key that stays and one of these: `You` (text, pictures), `Agent` (who begins here, with which model), `Text` (Markdown), `Step`, `Explored` (several steps that only read), `Plan`,
  `Answers`, `Unanswered` (a model that does not answer) and `End` (how a turn broke off).
- A `Step` has its state (running since, done or failed after, stopped), its words, lines added and removed, a short result such as "3 passed", and what it opens: the output of a task, changes, a
  picture, what was sent and came back, the steps in it, or a pane.

**Where the person is**, `place.rs`, finished:

- `Places`: `go`, `back`, `forward` between `NewChat { project }`, `Chat(ChatId)` and `Settings(Page)`. `forget(..)` takes a place that is gone out of back and forward; if it is the one that is shown,
  the person is where they were before it, else in a new chat. `to_message_box()` puts the focus there. `renaming`: which chat gets another name, and whether in the title bar or in the sidebar.
- `Side`: whether the details are open, and the panes: `open(Pane)`, `close`, `pin`. One at a time, unless one is pinned; then the next opens below it. `Pane`: `Changes { file }`, `Proposed { question
  }`, `File { path }`, `Helpers { helper }`, `Tasks { task }`. A `Proposed` pane goes with its question, and what was open before comes back. `shown` is the question whose change is on the screen now,
  and whether a line of it is cut: task 21 sets it, task 18 reads it. `room` says what fits beside the chat; task 10 finds it out.
- `Dialogs`: `open(Dialog)` from anywhere, one at a time. `Dialog`: `Folder` and `RemoveProject` (task 11), `Search` and `DeleteChat` (12), `Picture` (13), `RemoveAccount` (24), `AddAccount`, `Key`
  (the first one of an account or of DeepSeek, or another one), `AddApi` and `EditApi` (25), `RemoveServer` (26), `Server` (27), `Closing` (28).

**The places of the parts.** Every component and function that one task builds and another one uses is there, with its props and without content, and is shown where it belongs: among them
`projects::add()` and `projects::trust(project)` (task 11), `closing::ask()` (28), the menu of a chat and the field for its name (12), the list of an account's models (16), the lines of a chat for the
pane of a helper (13). So each task fills its own files, and the window works at any time as far as it is built.

**What the runner says besides**, in `crates/link`: `Ask::Folder(path)` and `Reply::Folder`, whether a folder is `Ordinary`, a `Drive` or `Home`; `ServerStatus::signed_in`; `FailureKind::Picture(n)`,
which picture of a message cannot be sent; `settings::deepseek()`, its name and address, which the core uses as well. The runner still says `Ordinary`, `false` and `Other` (task 8).
`Change::RemoveProject` says of itself that what runs in the chats of the project is stopped. `simpleharness-practice` is a program of the core that does nothing yet (task 9).

**Tests**, `crates/app/tests/all/`:

- `support/stage.rs`: `Stage`, a runner for tests behind the real link. It answers what a test has laid down, notes what it was asked, and tells the window what the test wants. `stage.picks(path)`
  stands in for the system's dialog for files and folders, `stage.shown()` for the browser, `stage.at(..)` sets the clock and its zone, `stage.wait(..)` moves it on, and with it `clock::after` and the
  timers of lurq.
- `support/scene.rs`: the world of the drawings. The projects ferry-times, photo-sorter and notes-site with their chats, the accounts, the servers, the chat "Last CSV row missing" at every stage.
- `support/screen.rs`: `Screen::on(&stage)`, the whole window without a window: `until(..)`, `click("send")`, `write("message", "..")`, `key(..)`, `text("..")`, `renders("..")`,
  `picture("approval-needed")`.
- `python scripts/dev.py picture <filter>` runs the tests whose name holds the filter and lets `picture` write `target/pictures/<name>.png` and `<name>-light.png`, in the size of the frame. In an
  ordinary run `picture` does nothing.
- The frames as they are drawn, for comparison: `E:/projects/simpleharness/target/frames/<name>.png`. They are written anew before each wave.

**The rest.** `python scripts/dev.py open` opens the window as the person uses it, with their own agents and chats. It copies the programs into `target/open` and starts them there, so that a window or
a runner that stays open keeps nobody from building. The app has all of the workspace's crates that it needs in its `Cargo.toml`: futures-util, jiff, pulldown-cmark as lurq has it, serde, serde_json,
url, and for its tests image, tempfile and windows-sys. The crates for pictures are built at `opt-level = 2`. The reader in `.claude/workflows/build-module.js` lists all tasks that are not merged,
also those a run leaves alone, so that a wave is not taken for the whole module.

## For every task

- **Your files** are named in your task, are there already and have their `mod` lines. Change no others; this goes before what your own instructions say about other files. More files go into a folder
  that is named after the one they belong to: `chat/approval/` for `chat/approval.rs`. `Cargo.toml`, `lib.rs`, `theme.rs`, `known.rs`, `story.rs`, `place.rs`, `clock.rs`, `keys.rs`, `words.rs` and
  `tests/all/support/` are the ground. If it lacks something, build all that can be built without it and say in the report what is missing. Stop only if nothing useful is left.
- **The drawing decides how it looks**, `PLAN.md` how it behaves. The design is in the main checkout, `E:/projects/simpleharness/designs/harness.pen`, and is only read: `Get`, `Print`,
  `TakeScreenshot`. Take sizes and distances from it with `Get` and not from a picture by eye. Until `master` with the drawings is merged into this branch, `PLAN.md` and `modules/finish-core.md` are
  newer in the main checkout too and are read there. What neither of them says is done as in the desktop apps of Claude Code and Codex, small and quiet, and named in your report.
- **Colours, type, distances and corners** come from the roles of the theme. Nothing of that is written down twice, and both themes work.
- **The words** are those of the drawing.
- **Every control has an `.id("..")`**: what it does, `send`, `allow`, `deny`; and with what it belongs to if there are several, `chat-12`, `remove-server-github`. A test and a person who cannot see
  find it by that and by its label.
- **The keyboard is enough.** Tab goes through everything in the order one reads it, Enter and Space press, Esc closes the topmost thing, and after that the focus is where it was. One sees where it
  is.
- **A key in lurq reaches the handlers of all elements**, from the root down, wherever the focus is. One that counts on the whole page goes through `keys::on_page(..)`. Any other handler looks at
  `focus_within` first, such as Esc in a card. Whoever acts on a key stops it and prevents what it does by itself.
- **Long and strange content**: a chat's name of 200 letters, a path of 250, a command of 4,000, a project without chats, a hundred of whatever is a list, right-to-left letters.
- **What the runner refuses** is read where the person acted: in the dialog, in the row, else in `chat.refused`. Its sentence is shown as it is. While something is asked for, its button is busy and
  cannot be pressed again.
- **Without a runner** what needs it is dimmed and cannot be pressed.
- **What comes from a disk, a model or a server is in the hands of strangers.** A path, a branch, a command, a name, the address of a link, the text of a file, the code in a reply, what a tool was
  sent and gave back: it goes through `visible::written_out` before it is shown, unless the runner sends it written out. Of a text of several lines each line goes through it by itself, without its
  line end. What a copy button copies is what stands there. Nothing of a stranger is ever opened or loaded by itself. A key that is typed goes into one `Typed` and is gone from the window once it is
  sent.
- **Render only what changed**: the rules of `lurq-app-code`, and its checklist at the end. `Screen::renders` counts, so a test can prove it.
- **Tests** go into the test files named, on the stage and without a window. Their names begin like the file, `approvals_...`, so that `python scripts/dev.py test approvals` runs just them. Each line
  of "Done when" has one, as far as a test can tell.
- **Pictures**: for each of your frames one test calls `picture` with its name. Look at yours and at the drawn one side by side before you are done, dark and light, and say in the report what is still
  different. What another task of your wave builds looks plain or is missing in yours: that is no fault.
- **The computer belongs to a person who works on it.** Do not open the window, do not take the focus, do not touch their chats, sign-ins, keys or files. No agent of theirs is started and nothing is
  sent anywhere.
- A fault in lurq is not worked around: report it with the smallest example that shows it, and do the rest.
- Ask nobody. Decide as a careful person would, and name it in your report.

## Tasks

| # | Wave | Task | Agent | State |
|---|---|---|---|---|
| 1 | 1 | The connection to the runner | connection | planned |
| 2 | 1 | A chat as it is shown | story | planned |
| 3 | 1 | Controls | controls | planned |
| 4 | 1 | Rows, menus and dialogs | menus | planned |
| 5 | 1 | Code, changes and output | code | planned |
| 6 | 1 | Replies, links and copying | replies | planned |
| 7 | 1 | The parts of a chat | parts | planned |
| 8 | 1 | What the runner does not say yet | folders | planned |
| 9 | 1 | Agents to practise with | practice | planned |
| 10 | 2 | The frame of the window | frame | planned |
| 11 | 2 | Projects and their chats | sidebar | planned |
| 12 | 2 | Search, and the menu of a chat | search | planned |
| 13 | 2 | What is said and done | transcript | planned |
| 14 | 2 | Plans, answers, and how a turn ends | ends | planned |
| 15 | 2 | Writing a message | message-box | planned |
| 16 | 2 | Choosing who answers | agent-menu | planned |
| 17 | 2 | Project, mode and servers under the message box | under-box | planned |
| 18 | 2 | Approvals | approvals | planned |
| 19 | 2 | Questions of an agent | questions | planned |
| 20 | 2 | The details beside a chat | details | planned |
| 21 | 2 | Panes, changes and files | panes | planned |
| 22 | 2 | Helpers and background tasks | helpers | planned |
| 23 | 2 | Settings: general and projects | settings | planned |
| 24 | 2 | Settings: agents and their accounts | agents | planned |
| 25 | 2 | Adding accounts and APIs | accounts | planned |
| 26 | 2 | Settings: MCP servers | servers | planned |
| 27 | 2 | Adding and changing a server | server-form | planned |
| 28 | 2 | Without a runner, and closing | closing | planned |
| 29 | 3 | Put together, and tried with a real runner | whole | planned |
| 30 | 3 | The chat as it is drawn | drawn-chat | planned |
| 31 | 3 | Panes and settings as they are drawn | drawn-rest | planned |
| 32 | 4 | Nothing renders for nothing | quick | planned |

### 1. The connection to the runner

- **Goal.** The window knows what the runner knows, asks it, and gets over it when the runner goes.
- **Files.** `crates/app/src/known/connection.rs`, `known/chats.rs`, `known/accounts.rs`, `known/remembered.rs`; tests `known.rs`.
- **Given.** `known.rs`; `crates/link/src/window.rs`, `runner.rs`, `messages.rs`; "Window and runner" in `PLAN.md`; "What happens in a chat", "Accounts" and "Projects" under "For step 3" in
  `modules/finish-core.md`. `crates/core/src/bin/prove/window.rs` does the same without a picture. The `Story` of the ground is enough to test with.
- **Done when.**
  - It reaches the runner, follows (`Ask::Follow`), and is `There` when it knows the chats. What the runner tells changes its own signal and no other, and nothing is written that is as it was.
  - When the runner goes, the window reaches it again at once, follows again, and opens its chats again behind the last number that each of them has, with a higher `look`. Nothing is missing or there
    twice, also if the runner takes entries back. After a second without a runner it is `Again`. If it cannot be started it is `Gone` with the reason, and `try_again` tries once more. A runner that
    ends three times within ten seconds is `Gone` as well and is not started over and over.
  - What was asked when the runner went ends with a sentence. Nothing waits for ever, and nothing is asked a second time by itself: the message could have arrived.
  - An open chat is `There` once it has the entry that `Opened` names. What still comes from an earlier look is passed over. A chat that cannot be read is `Lost` with the reason.
  - A chat that the person leaves is closed with the runner and keeps what it has. When they come back it is there at once, and only what is new is asked for. Of more than ten the one left longest ago
    is forgotten, except for what was written in it and not sent.
  - What has arrived together is taken together: 5,000 entries write each signal once, and a text that comes in small pieces writes at most sixty times a second.
  - `send()` in a new chat begins one (`Ask::Begin`) with the mode that was chosen, and then says the message. The page becomes that chat, with everything that was chosen in it. If the message is
    refused, the chat that was just made is deleted, and the page is a new chat with its text, pictures and choices as before. If the runner goes before it has answered, the chat stays. Until the
    message is taken the chat is not among `chats`. While the runner prepares its pictures the message can be taken back (`Ask::Stop`), and then counts as refused, without a sentence.
  - A message in an archived chat, and trying again there, bring the chat back first: no agent works where nobody sees it.
  - `standing` and `models` are asked for when somebody first wants to see them, and again when the key, the address or the sign-in of the account has changed and after a turn that broke off because
    of it. Two who want the same ask once.
  - `signing_in` has what this window waits for (`Ask::{SignIn, CancelSignIn, SignInToServer, CancelSignInToServer}`), and nothing of it after a cancel, an end or a lost runner. An account that is
    only tried is in no list. It is removed when it is refused or given up, and with the next start if the window ended meanwhile.
  - `surroundings` (`Ask::Surroundings`) are asked for when a chat is opened, when a turn in it ends, and when the window comes to the front.
  - What is remembered (`Ask::Remember`) is saved at most once a second and before the window closes. It is read before the first page is shown. It stays below 64 KB by leaving out what was used
    longest ago. One that cannot be read counts as none.
  - What the browser has to show is opened if it is `http` or `https`, and nothing else is.
- **Not here.** What the lines of a chat say (task 2), and everything that can be seen.

### 2. A chat as it is shown

- **Goal.** What the runner tells of a chat becomes what a person reads: lines with their words, states and numbers. Nothing is drawn here; it is plain data in and plain data out.
- **Files.** `crates/app/src/story/lines.rs`, `story/steps.rs`, `story/plan.rs`, `story/helpers.rs`, `story/asked.rs`, `story/context.rs`; tests `story.rs`.
- **Given.** `story.rs`; `chat.rs`, `turn.rs`, `question.rs`, `task.rs`, `changes.rs` and `visible.rs` in `crates/link/src/`; "What happens in a chat" under "For step 3" in `modules/finish-core.md`;
  what each tool takes and answers in `docs/tools/`. For the words the frames Agent Working, Tests Passed, Tests Failed, Command Running, Tool Call, Autopilot, Question Answered, Plan Working, Plan
  Done, Model Not Answering, Turn Failed, Turn at the Limit, Turn Interrupted, Pictures in a Chat, File Open, Changes Many Files, Background Tasks Open, Helper Open, Helper Finished.
- **Done when.**
  - Each of the twenty-one tools has its words while it runs, when it is done, when it failed and when it was stopped. What no frame shows follows the same pattern. A tool of a server is shown with
    the server and its own name, and one that nobody knows with its name. A call that has no answer when its turn is over was stopped.
  - Steps that only read and stand next to one another become one line, "Explored 17 files, 3 searches", which counts each file once. A text or another step ends it. One that failed stays in it and is
    counted, and does not turn the line orange. A picture that was read is a step of its own that opens it.
  - An edit has the name of its file and its lines, several files their number and the sum. It has them when the change comes before its step, after the end of a stopped turn, or from a helper.
  - A command stands in one line, with its time and the tests that passed or failed if its output says so in the way of cargo, pytest, Jest, Vitest or `dotnet test`; else with its exit code if that is
    not 0. A command that went on in the background, or was begun there, says so. A task belongs to the last step with its call, for these ids are unique only within a turn.
  - Pieces of a text are joined until something else stands between them that is shown. `Context` is not shown.
  - A helper has a list of its own with its task, its steps and its answer. In the chat there is one line, "Delegated tests to DeepSeek", with its changes and its time.
  - The plan is the last line while its turn goes on, and afterwards stands where it was last changed. One that was refused is not the plan. At which step the agent stopped can be told.
  - Answered questions stand in one line for each call, with what was answered to each. Open questions come in the order they were asked, each with its number, and one that is answered or withdrawn is
    not among them.
  - A turn that broke off has its reason, its account and what mends it. Only the last turn of a chat can be tried again; with the next message or try it cannot any more.
  - `Retry` stands until the next step.
  - The context has for each agent how much it holds, with which account and model, and how much fits if the agent has said so itself.
  - `Back` takes lines away again. The same entries in other pieces, or a second time from the beginning, give the same lines with the same keys.
  - A line that is as it was is the same `Arc` as before. One more entry behind 10,000 does not look at all of them again, and 10,000 at once take less than half a second in a debug build.
- **Not here.** How it looks, the lines of a diff, asking the runner.

### 3. Controls

- **Goal.** lurq's own controls look like the group `Controls` on the page `Components`, so that every other task can take them as they are.
- **Files.** `crates/app/src/theme/controls.rs`, `parts/controls.rs`; tests `controls.rs`.
- **Given.** The group `Controls` of `Components`; `Typography`, `Spacing and Sizes` and `Colours` of `Foundations`; `theme.rs`. In lurq `ui::{Button, Switch, Segmented, Input, PasswordInput,
  Textarea, Field, Tooltip, Spinner, ScrollArea}`, and `ui/recipe.rs` and `ui/theme.rs` for how a theme changes them.
- **Done when.**
  - Button in its three kinds and two sizes, Icon Button, Menu Button in its two sizes, Switch, Segments, Text Input, Rename Input with the refusal below it, Field and a text field that grows from one
    line to a given number: each in every state that is drawn, and pressed and read-only as well.
  - What a control looks like under the pointer, with the focus, while it is busy and when it cannot be used is drawn there too. The tooltip is not: it fits the rest, quiet and small. The scrollbar is
    the one of the frame Scrolled Up.
  - The functions of `parts/controls.rs` keep their arguments. Whoever needs a button writes no style.
  - A busy button keeps its width, says to a screen reader that it is busy, and cannot be pressed.
  - Heights, paddings, sizes of type and corners are those of the drawing, measured there with `Get` and held by tests.
  - One picture with all of them, in the order of the drawing.
- **Not here.** Menus and dialogs (task 4), code (5), the round button that leads to the end of a chat (7).

### 4. Rows, menus and dialogs

- **Goal.** What lists, menus, dialogs and pages of settings are made of.
- **Files.** `crates/app/src/theme/menus.rs`, `theme/dialogs.rs`, `parts/rows.rs`, `parts/menu.rs`, `parts/dialog.rs`, `parts/page.rs`; tests `menus.rs`.
- **Given.** The group `Rows` of `Components`, and of its group `Settings` Page Heading, Section Heading, Setting Row, Dialog Heading, Choice Row and Dialog; the frames Agent Menu, Agent Menu Account,
  Mode Menu, Servers Menu, Project Menu, Agents Account Menu, Add Server More Options, Closing While Working. In lurq `ui::{Menu, MenuItem, MenuKeys, Dialog}`.
- **Done when.**
  - All of these parts are as drawn, Chat Row in its four states, Project Row folded and not, and both under the pointer with their buttons. A name that does not fit ends in "…" and is whole while the
    pointer rests on it.
  - A list that folds: it shows the first so many, then "Show more · 4", and "Show less" once opened.
  - A menu opens at its button and turns to where there is room. It has headings, dividers, symbols, a detail on the right, ticks, switches, a second menu over it, pages that open in the same space
    with a way back, a search that keeps the focus while the arrow keys move through the entries, and it scrolls when it is too long. A choice that cannot be used now says why. A long name is cut, a
    time never. It closes by a choice, by Esc and by a press beside it, and the focus goes back.
  - A dialog has a heading with a cross, content that scrolls while heading and buttons stay, and its buttons. Esc and the cross close it, unless it is told not to. Enter does the main thing, except
    in a field of several lines and where the main thing cannot be undone. The focus stays in it and goes back afterwards.
  - The functions of `parts/` keep their arguments, and while one of these is open the page behind it hears no key: the test of the ground stays as it is.
  - One picture with all of them, in the order of the drawing.
- **Not here.** What stands in a certain menu or dialog. Agent Page Heading, Agent Page Trouble and Typed Effort (task 16), Agent Heading, Account Row and Accounts Card (24), Server Row and Built-in
  Tools (26), Name and Value (27).

### 5. Code, changes and output

- **Goal.** Everything that is read line by line in the type for code.
- **Files.** `crates/app/src/parts/code.rs`, `parts/diff.rs`, `parts/output.rs`; tests `code.rs`.
- **Given.** The group `Code` of `Components`; the frames Changes Open, Changes Many Files, File Open, Command Running, Tests Failed. `link::diff::compare`, `link::visible`, `FileChange` and
  `Printed`; "The changed files" under "For step 3" in `modules/finish-core.md`. In lurq `VirtualizedList`.
- **Done when.**
  - A change of a file shows three lines around each change and folds the rest, "37 unchanged lines", which opens with a press. The numbers of the lines are as drawn. Code wraps. A file that is new,
    deleted or moved, one without a last line end, one with Windows line ends and a part that is left out for its size are each shown for what they are.
  - Both texts are compared as they are, and what is shown is written out line by line. A line that is turned round by U+202E, one with a character without width, and one that only differs in such a
    character show it. A Windows line end alone shows nothing.
  - `compare` runs beside the window's thread. While it does, the old picture stays or nothing is there, and after a moment a quiet sign. A newer change takes the place of an older one that is still
    being compared. Whoever shows a change can tell whether it is there already.
  - A file of 50,000 lines and a line of a megabyte do not stop the window: only what is in view is built, and a line that long is cut and says how much is missing. In a proposed change such a line
    opens whole with a press, and whoever shows the change can tell that there is one.
  - Output has the colours of its program in ours, a progress bar that writes over its line does so, and other codes are left out. It grows at its end and stays there if one was there. Of very much
    the last part is kept, and it says how much was before it. Nothing in it is dimmed, for errors and the rest come in one stream.
  - Text can be selected and copied, over many lines.
  - One picture with all of them.
- **Not here.** The panes that show it (task 21). Colours for the syntax: the drawing has none.

### 6. Replies, links and copying

- **Goal.** What an agent writes, as a person reads it.
- **Files.** `crates/app/src/theme/text.rs`, `parts/reply.rs`, `parts/copy.rs`, `parts/sent.rs`; tests `replies.rs`.
- **Given.** Reply Text of `Components`; `Typography` of `Foundations`; the frames Tests Passed, Tool Call, Plan Done. In lurq `Markdown`, `MarkdownProps`.
- **Done when.**
  - A reply is Markdown: headings, lists, tables, quotes, code in the line and in blocks with a copy button. It grows piece by piece without flicker, also in the middle of a table or a block.
  - A tag outside of code is read as it was written, `Vec<String>`. lurq leaves tags out, so they are escaped before it gets the text; pulldown-cmark tells where they are.
  - Code in a reply is shown and copied written out: a command that looks different from what is pasted would run something else.
  - A link shows its address while the pointer rests on it. `http` and `https` open in the browser, a path of the project in the pane for files, and anything else does nothing. An address that stands
    in the text by itself is a link too.
  - A picture in a reply is shown as its words and is never loaded: its address could carry away what the model has read.
  - What a tool was sent and what came back (`parts/sent.rs`) stand below each other as in Tool Call, JSON in a form one can read. Of a long one the beginning is shown with "Show more", and what the
    runner has cut says so.
  - Text can be selected and copied. The copy button says that it has copied.
  - A reply of 200 KB is there without a pause that one can feel, and a further piece of it does not build all of it again.
  - One picture with all of them.
- **Not here.** Where a reply stands (task 13).

### 7. The parts of a chat

- **Goal.** The parts that the chat, the pane for helpers and the question card have in common.
- **Files.** `crates/app/src/parts/chat.rs`, `parts/step.rs`, `parts/question.rs`, `parts/plan.rs`, `parts/notice.rs`, `parts/picture.rs`; tests `parts.rs`.
- **Given.** The groups `Chat`, `Questions, Plans and Notices` and `Pictures` of `Components`; the types of `story.rs`; `words.rs`.
- **Done when.**
  - Your Message, Byline, Step in its five states, Changes Line, To The End, Question, Question Choice, Answer, Plan Step in its four states, Notice in its four, Attached Picture in its three, Picture
    and Picture Controls are as drawn. They take plain data, and a step takes what stands below it when it is open from whoever shows it.
  - A time that runs counts by itself, once a second, and renders nothing but itself. So does "again in 8 s".
  - The whole line of a step opens it, and with the keyboard too. What it names, such as a file, is a link of its own in it.
  - A picture that cannot be read shows that. One of 8,000 x 6,000 is made smaller beside the window's thread, and a hundred of them do not fill the memory.
  - Long commands end in "…", long paths are shortened in their middle, and both are whole while the pointer rests on them.
  - One picture with all of them, in the order of the drawing.
- **Not here.** Reply Text (task 6), the message box (15), the row of an approval (18), Settings Row (17), Pane Heading (21), Helper Task (22).

### 8. What the runner does not say yet

- **Goal.** What the window needs from the runner and does not get yet.
- **Files.** `crates/core/src/settings.rs`, `settings/edit.rs`, `settings/folder.rs`, `work.rs`, `work/rooms.rs`, `work/room/pictures.rs`, `tools/path.rs`, `mcp/servers.rs`, `mcp/servers/`,
  `mcp/sign_in.rs`, `mcp/sign_in/`; tests of the core `settings.rs`, `servers.rs`, `sign_in.rs`, `room.rs`.
- **Given.** `Ask::Folder`, `ServerStatus::signed_in`, `FailureKind::Picture` and `Change::RemoveProject` in `crates/link/src`; `is_no_more_than_a_folder` in `tools/path.rs`; "Modes and trusted
  folders" in `PLAN.md`. Deleting a chat, in `work.rs`, stops what runs in it.
- **Done when.**
  - `Ask::Folder` gives the path as the disk spells it and says whether it is a whole drive or share, the person's own folder or one around it, or an ordinary one, in every spelling: letter case,
    `\\?\`, a link that leads there. One that is not there is refused with a sentence.
  - A project that is such a folder begins its new chats with Workspace read, from the change that adds it on. One that was in the list already keeps its mode. Trusting such a folder changes nothing
    but the list. What an approval offers is decided by the same function.
  - `signed_in` is true while the app has a sign-in of the person for this server, also after the runner was started again, and follows signing in, signing out and a sign-in that the server no longer
    takes. The server is not asked for it.
  - Removing a project stops what runs in its chats: agents, helpers and commands. A question that waits there is withdrawn. The chats stay as they are, and are back when the folder is added again.
    Until then `Say` and `TryAgain` are refused in them with a sentence, for nobody would see what the agent does.
  - A message that is refused because of a picture says with its kind which one it is, and its sentence stays as it is.
- **Not here.** The window, and the messages themselves, which are in the ground.

### 9. Agents to practise with

- **Goal.** A runner with which everything in the window can be tried without anybody's account.
- **Files.** `crates/core/src/bin/practice/`; `run` and `stop` in `scripts/dev.py`, and what `AGENTS.md` and `.claude/agents/tester.md` say about them; tests of the core `practice.rs`.
- **Given.** `crates/core/src/bin/prove/` has a runner whose agents are scripted and whose keys are only in memory, and `crates/core/tests/all/support/model.rs` a scripted model. `Agent`, `Agents` and
  `Means` in the core. "With `SIMPLEHARNESS_DRIVEN=1`" in the ground.
- **Done when.**
  - `simpleharness-practice` takes the same arguments as the runner and is one, with the real tools, approvals, tasks, database and link. Its agents are its own: they need no program, no server and no
    account, and there is no way from it to the person's sign-ins, keys, skills or browser.
  - The first word of a message says what the agent does: `read`, `edit`, `command`, `long` (a command of thirty lines), `failing`, `background`, `outside`, `question`, `questions`, `plan`,
    `delegate`, `page`, `search`, `server`, `broken`, `limit`, `silent` (it does not answer), `slow`, `much` (thousands of entries). Anything else is answered with a list of these words. Each runs
    through the real door, so it asks where a real agent would ask.
  - An agent that is chosen in the middle of a chat repeats what was said before, so that one can see that it knows it.
  - It begins with accounts and servers like those of the drawings: two for Claude Code, one of Codex, DeepSeek with a key, an API with three hundred models, one account that is signed out, one agent
    that is not installed, a server that works, one that does not and one that wants a sign-in. A sign-in succeeds when a page of its own on this computer is opened.
  - `python scripts/dev.py run` opens the window with it and with a small project in a git repository, all below `target/practice`. `run fresh` begins with nothing, not even a project. Both, and
    `stop`, end the runner that an earlier window has left there, and no other program.
  - `tester.md` says how a dialog for files is answered, where an address for the browser is found, and what each of the words does.
- **Not here.** The window.

### 10. The frame of the window

- **Goal.** The title bar, what stands where, what fits, and the keys that work everywhere.
- **Files.** `crates/app/src/frame.rs`, `frame/title_bar.rs`, `frame/room.rs`, `frame/shortcuts.rs`, `frame/size.rs`; tests `frame.rs`.
- **Given.** "What the screens share" in `PLAN.md`; the group `Window` of `Components`; the frames Details, New Chat, Archived Chats, Settings General, Changes Open, Changes Open Narrow, Runner
  Starting Again, First Start. In lurq `ui::{WindowChrome, WindowControls}` and `examples/own_title_bar.rs`. `place.rs`.
- **Done when.**
  - The title bar has the button for the sidebar, back and forward, the project and the name of the chat with the arrow to its menu (task 12), and "archived" if it is, the buttons for changes and
    details, and those of the window. A button is marked while what it opens is open. Back and forward are dimmed when they lead nowhere.
  - It can be dragged, a double press makes the window large, its edges resize it, and the maximize button shows the layouts of Windows. The side buttons of a mouse and Alt with the arrow keys go back
    and forward. The cross asks `closing::ask()`.
  - When the window gets narrow the details go first, then the sidebar closes to its button, then a pane lies over the chat. When it gets wide again everything is as the person had it. A pane that
    lies over the chat leaves the message box and what stands above it free. It closes by Esc and by a press on the chat beside it, and not by one on the message box or an approval.
  - Ctrl+N, Ctrl+K and Ctrl+comma open a new chat, the search and the settings, wherever the focus is on the page. While a dialog is open they do nothing, or what was typed there would be lost. No
    other key is taken from a text field.
  - Size, position, a maximized window and an open or closed sidebar come back after the next start, on a screen that is there.
  - The theme changes at once when it is changed in the settings.
  - Without a runner sidebar and details are dimmed and cannot be used, as drawn, and the chat can be read.
  - Where a chat or a new one is opened, the focus is in the message box.
- **Not here.** What stands in the parts. Making sidebar and panes wider by hand: nothing is drawn for it.

### 11. Projects and their chats

- **Goal.** The sidebar: all projects with their chats, what each chat is at, and adding and removing a project.
- **Files.** `crates/app/src/sidebar.rs`, `projects.rs`; tests `sidebar.rs`.
- **Given.** "Sidebar" under "Window", and the text about whole drives under "Modes and trusted folders", in `PLAN.md`. The frames New Chat, Agent Working, Question, Turn Interrupted, Sidebar Filter,
  Archived Chats, Archived Chats None, Project Menu, Remove Project, Remove Project Working, Project Whole User Folder, Project Whole Drive. `Ask::Folder`, `Change::AddProject`; `FileDialog` in lurq.
- **Done when.**
  - New chat and search with their keys, the projects in the order in which they were added, their chats with the newest first, and Settings at the bottom. Of more than ten chats of a project the
    older ones are behind "Show more". A press on a project folds it, and it is still folded after the next start.
  - A ring while an agent works, a blue dot when it has finished and nobody has looked at it, an orange one while it waits for the person or after it broke off, until they have answered or looked at
    it. A folded project shows the most urgent of its chats' marks. The time since something happened moves on by itself.
  - The filter chooses between the chats and the archived ones, which then stand in their place, with their own heading and "Back to chats".
  - A row under the pointer or with the focus has its "…", and a project also a button for a new chat. The menu of a chat and the field for its name are those of task 12.
  - The plus asks for a folder with the dialog of the system, then asks the runner what it is. A whole drive, the person's own folder or one around it brings the question first; "Choose another
    folder" goes back to the dialog. The new project is open with a new chat. A folder that is a project already is just opened. `projects::trust` does the same for a trusted folder, with the words
    that `PLAN.md` gives for that; the settings of a project use it (task 23).
  - Removing a project asks first. The question says how many chats it has, that folder and chats stay, and lists those in which something runs or waits, which is stopped then (task 8). After that its
    chats, its new chat and its page in the settings are forgotten (`Places::forget`), and none of its chats is shown until the folder is added again.
  - With no project the sidebar says so, and only the plus and the settings can be used.
  - One more message in a chat renders its row and no other.
- **Not here.** The search and what the menu of a chat does (task 12), the page of the first start (24).

### 12. Search, and the menu of a chat

- **Goal.** Finding a chat by its name, naming it, putting it away and deleting it.
- **Files.** `crates/app/src/chats/search.rs`, `chats/menu.rs`, `chats/rename.rs`, `chats/delete.rs`; tests `search.rs`.
- **Given.** `Ask::{Rename, PutAway, Delete}`, `Known::chats`. The frames Search Chats Opened, Search Chats, Search Nothing Found, Chat Menu, Chat Renaming, Chat Renaming Refused, Delete Chat, Delete
  Chat Working, Archived Chats.
- **Done when.**
  - The search opens over whatever is there, has the focus, and shows the chats used last. It finds by the words of the title and the project, whole beginnings of words first, and says so when it
    finds nothing. The arrow keys choose, Enter opens. Archived chats are found and marked. With 5,000 chats every letter shows its result at once.
  - The menu is the same at the name in the title bar, behind the "…" of a row and behind a right press on it.
  - A name is changed where it stands: Enter and leaving the field save it, Esc does not. If the runner refuses, the field stays with the sentence below it.
  - An archived chat leaves the sidebar and can be brought back. One in which something runs or waits cannot be archived, for nobody would see it then: "Archive" is dimmed and says why.
  - Deleting asks first, in words that fit what still runs there: nothing, an agent, or only a command. Enter alone does not delete.
  - After the open chat was archived or deleted the person is where they were before it (`Places::forget`).
- **Not here.** Searching what was said in chats: the runner cannot do that.

### 13. What is said and done

- **Goal.** The chat itself: messages, replies and steps, from the first to the one that is being written.
- **Files.** `crates/app/src/chat.rs`, `chat/transcript.rs`, `chat/step.rs`, `chat/picture.rs`; tests `transcript.rs`.
- **Given.** "Chat" and "Command output and tool calls" under "Window" in `PLAN.md`; `lines`, `folds` and `opening` of `OpenChat`; `Ask::{Output, Picture}`; the parts of tasks 5 to 7. The frames Agent
  Working, Tests Passed, Tests Failed, Command Running, Tool Call, Autopilot, Scrolled Up, Pictures in a Chat, Picture Open.
- **Done when.**
  - `chat.rs` puts together the lines, the place for what an agent asks (tasks 18 and 19), the line about the runner (28), the sentence of a refusal and the message box (15). The column has the width
    of the drawing and gets narrower with the window.
  - A chat is shown when it is `There`, and until then nothing, after a moment a quiet sign. One that is `Lost` says why.
  - Every kind of line is shown. Steps open and fold under their line, a failed one is open from the start, and what the person has opened or folded stays so when they come back to the chat. A step
    that opens a pane does so and is marked while that is open.
  - The output of a command is asked for when it is open, and followed until the command is over or it is folded. For what is folded nothing is asked. If the runner no longer has the output, the step
    shows what the call has answered.
  - Whoever is at the end stays there while more comes, and the last line stands above what an agent asks. Whoever has scrolled up stays where they are and gets the round button that leads back. A
    message that is sent leads to the end. A chat that one comes back to is where it was left.
  - Pictures of a message stand above it, those that an agent has read below their step. One opens over the window, with the others of the same message or step beside it, and closes by Esc, the cross
    and a press beside it.
  - Of 5,000 entries only those in view are built. A further piece of a reply renders that reply and nothing else.
  - Text can be selected and copied, over several lines if lurq can do that.
  - The same component shows the steps of a helper in its pane (task 22).
- **Not here.** Plan, answered questions, the end of a turn (task 14).

### 14. Plans, answers, and how a turn ends

- **Goal.** What stands in a chat about a plan, the questions that were answered, a model that keeps silent and a turn that broke off, with what helps then.
- **Files.** `crates/app/src/chat/plan.rs`, `chat/answers.rs`, `chat/unanswered.rs`, `chat/end.rs`; tests `ends.rs`.
- **Given.** "Plan of an agent", "A turn that broke off", "A model that does not answer" and "Answered questions" under "Window", and "Accounts", in `PLAN.md`; "Accounts" under "For step 3" in
  `modules/finish-core.md`; `Ask::TryAgain`, `mends` and `limit`. The frames Plan Working, Plan Done, Question Answered, Model Not Answering, Turn Failed, Turn at the Limit, Turn Interrupted.
- **Done when.**
  - A plan of more than eight steps shows the last one done, the one at work and the next three, between "Show earlier" and "Show more". When the turn is over it folds to "Plan 5 of 5 done", and
    opened it has all its steps, with the dashed circle where the agent stopped.
  - "Asked 3 questions" has each answer, or "Not answered". It is open while the turn goes on and folds when it is over.
  - "No answer yet" has the attempt and when the next one comes, as far as that is known, and does not count below nothing.
  - The end of a turn says why in one orange row, a turn that was stopped in a grey one. Before "Try again" stands what mends the reason: "Sign in" begins at once, "Replace key" and "Add key" open
    their dialog (task 25), "How to install" opens the page. After it is mended "Try again" is enough. A reason without a kind of its own, and a conversation that the agent no longer has, get only
    "Try again". Only the last turn has buttons.
  - "Try again" goes with what the message box shows and names it if that is another agent or account than before. At a limit it names the account, the model if only that is used up, and when it is
    back, and offers the next account of the same agent that is free, then another agent; the message box then shows that one. If none is free, or the limit is over, it says "Try again".
- **Not here.** The card with which a question is answered (task 19).

### 15. Writing a message

- **Goal.** The message box with its pictures, sending and stopping, and the page of a new chat.
- **Files.** `crates/app/src/chat/message_box.rs`, `chat/attached.rs`, `chat/new.rs`, `chat/refused.rs`; tests `message_box.rs`.
- **Given.** "Message box" and the end of "Details" under "Window" in `PLAN.md`; `draft`, `sending`, `refused`, `send()` and `goes_with()`; `Ask::{Say, Stop}`. The frames New Chat, Agent Working,
  Approval Needed, File Open, Runner Starting Again, Pictures Attached, Pictures Being Prepared, Picture Refused, Refused in a Chat. In lurq `Textarea`, `on_paste`, `on_file_drop`, `FileDialog`.
- **Done when.**
  - The field grows with its text and then scrolls. Enter sends and Shift+Enter makes a new line; an Enter that only ends the writing of a Japanese or Chinese word does not send. Ctrl+Enter belongs to
    what an agent asks: here it neither sends nor makes a new line. Nothing is sent that has neither text nor picture.
  - Until the runner has taken the message it stays in the field, dimmed, and cannot be sent twice. While its pictures are prepared the box says so, and the button takes the message back. If it is
    refused, the sentence stands above the box and can be closed, and everything can be changed and sent again. A first message that is refused leaves no empty chat behind.
  - While an agent works or waits for an answer the button stops it, and Enter sends nothing, but one can go on writing. The text that stands in the empty field says what is going on, as drawn.
  - Pictures come by the plus, by pasting and by dropping them, several at once, PNG, JPEG, GIF and WebP. Each has its small form, can be opened, and can be taken away. What is no picture is refused
    at once. One that the window cannot show has the crossed picture in its place, and the one that the runner did not take gets the orange edge.
  - What was written and not sent is there when one comes back to the chat, and its text after the next start of the window as well.
  - The line "2 files changed" is above the box while the details are hidden and the pane for changes is not open, and opens that pane.
  - With no account at all "Add an account" stands in place of the agent and leads to the settings, and nothing can be sent.
  - Typing renders the box and nothing else.
- **Not here.** The menus in the box and under it (tasks 16 and 17).

### 16. Choosing who answers

- **Goal.** Agent, model, effort and account for the next message.
- **Files.** `crates/app/src/chat/agent_menu.rs`, `chat/account_menu.rs`, `parts/models.rs`; tests `agent_menu.rs`.
- **Given.** "Agent menu" under "Window" and the end of "Accounts" in `PLAN.md`; `agents()`, `models(..)`, `limit`, `mends`, `chosen`, `Change::AccountModel`. The frames Agent Menu, Model Search,
  Agent Models, Agent Menu Account, Agent Menu Effort, Agent Menu Typed Model, Agent Menu Signed Out, Agent Menu Key Refused, Agent Menu at the Limit, Agent Menu Model at the Limit, Account Menu;
  Agent Page Heading, Agent Page Trouble and Typed Effort of `Components`.
- **Done when.**
  - The button shows agent, model and effort as they go with the next message. The menu has the models used last, then the agents. An agent shows its models in the same space, its account on top and
    the effort at the bottom.
  - The search covers every model of every account, those that are still being asked for as soon as they are there. With three hundred models every letter shows its result at once.
  - What is chosen counts for the next message, also while an agent works, and is what the next chat with this account begins with. A model without efforts has none to choose, and an effort that the
    new model does not know goes back to its default.
  - An API that lists no models takes what one types, and offers what was typed there before. An account whose models cannot be listed says why in their place, with what helps: "Sign in", "Replace
    key", "Add key", "How to install", else "Try again". So does DeepSeek without an account. An account or a model at its limit says when it is back and can still be chosen.
  - The account menu under the message box has all accounts of this agent. Another account of the same agent keeps the model if it has it.
  - `parts/models.rs` is the list of one account's models with its effort, for the menu here and for the page of the agents (task 24).
- **Not here.** Adding an account; "Manage accounts" leads to the settings.

### 17. Project, mode and servers under the message box

- **Goal.** The row under the message box and three of its menus.
- **Files.** `crates/app/src/chat/under_box.rs`, `chat/project_menu.rs`, `chat/mode_menu.rs`, `chat/servers_menu.rs`; tests `under_box.rs`.
- **Given.** "Message box" under "Window" and "Modes and trusted folders" in `PLAN.md`; Settings Row of `Components`; `Ask::Mode`, `Change::SwitchServer`, `servers`. The frames New Chat, Choosing a
  Project, Mode Menu, Autopilot, Servers Menu.
- **Done when.**
  - The row has the project, the account (menu of task 16), the mode and the number of tools that are on: the built-in ones and those of every server that is on and ready. In a narrow window it gets
    shorter before anything is cut.
  - In a new chat the project can be chosen, or a folder added as one with `projects::add()`. In a chat that has begun it is only shown.
  - The mode changes at once and counts from the next call. In a new chat it counts from the beginning. Autopilot is orange for as long as it is on, and its description says what it means.
  - The servers menu switches servers on and off, and shows for each that is on how many tools it has, that it is being connected, that it failed, or "Sign in" (`sign_in_to(..)`). "Manage servers"
    leads to the settings. A switch that the runner refuses goes back.
- **Not here.** The account menu (task 16).

### 18. Approvals

- **Goal.** A person sees all of what an agent wants, and allows or denies it in one row.
- **Files.** `crates/app/src/chat/asking.rs`, `chat/approval.rs`; tests `approvals.rs`.
- **Given.** "Approval" under "Window" in `PLAN.md`; `docs/tools/approval.md`; `approval.rs` in `crates/link/src`; "What a person decides about" under "For step 3" in `modules/finish-core.md`. The
  frames Approval Needed, Approval Long Command, Approval Other Folder, Approval Server Tool, Approval Edit, Approval Web Page, Approval Web Search.
- **Done when.**
  - `asking.rs` shows the oldest open question of the chat, as an approval or as a card (task 19), and then the next.
  - Every kind of need has its words: a command, also for the background, with its shell and its folder if that is not the project's; typing into one that runs, and whether its input is closed after
    that; reading and changing files; a search; a page; a tool and a document of a server. A call with several needs shows all of them. Why a file asks although it is in the project stands beside its
    path.
  - The row grows up to half the window, then its text scrolls while the buttons stay. As long as a part is out of view, or a line is cut, a line beside the buttons says how much: "84 more lines".
    Many spaces or empty lines in a row are shown as their number, so that nothing can stand behind them unseen. Where the runner itself has left something out, it says how much.
  - An edit opens the pane for changes by itself, "not applied yet" (`Pane::Proposed`, task 21). It can only be allowed once `Side::shown` names it: `compare` can take seconds. The name of the file in
    the row opens the pane again for whoever has closed it. If the change is too large to be shown, the row says so.
  - "Allow" and Ctrl+Enter allow once, "Deny" denies, and the arrow offers what the runner offers, in the words of `PLAN.md`. Ctrl+Enter works wherever the focus is on the page (`keys::on_page`), in a
    pane too, but not while a dialog, the search or a menu is open. Enter stays with the message box, and the focus does not move by itself.
  - What has only just come into view cannot be allowed by a press or a key that was meant for what was there before: for half a second it takes neither, also after a change to another chat.
  - A helper is named: "DeepSeek, for Claude Code". A question that is withdrawn goes away. If the answer does not reach the runner, the row stays and says so.
- **Not here.** What is allowed: the runner decides that. A reason for "Deny": none is drawn.

### 19. Questions of an agent

- **Goal.** The card on which a person answers what an agent wants to know.
- **Files.** `crates/app/src/chat/question.rs`; tests `questions.rs`.
- **Given.** "Question of an agent" under "Window" in `PLAN.md`; `docs/tools/questions.md`; `Choice`, `Picked` and `chat::Reply` in `crates/link/src`. The frames Question, Question Several, Question
  Long.
- **Done when.**
  - One question or several one after another, "2 of 3", with the arrows and Skip. A circle takes one answer, a square several. Nothing is chosen beforehand. The own words can stand in place of an
    answer or beside it.
  - What was chosen and written stays when one goes back and forth, and when one looks at another chat meanwhile.
  - The cross, and Esc in the card, drop all of them. Ctrl+Enter answers (`keys::on_page`); Enter makes a new line in the own words, which grow up to six lines. The arrow keys move between the
    answers, Space chooses.
  - The card takes at most half the window. Then question and answers scroll together, while the count, the cross, the own words and the buttons stay.
  - A question of 2,000 characters with four answers of 1,000 each can be read and answered in a window of 900 x 600.
  - If the answer does not reach the runner, everything stays and the card says so.
- **Not here.** The answered questions in the chat (task 14).

### 20. The details beside a chat

- **Goal.** The column with one card for each thing one wants to know about a chat.
- **Files.** `crates/app/src/side/details.rs`; tests `details.rs`.
- **Given.** "Details", "Long cards" and the table of cards under "Window" in `PLAN.md`; `surroundings`, `files`, `context`, `helpers`, `tasks`, `servers`. The frames Details, Details States, Context
  Numbers, Asking for Instructions.
- **Done when.**
  - Six cards: Environment, Changes, Context, Helpers, Background tasks, MCP servers. Each is there only when it has something to show, and opens what the table says.
  - Helpers, tasks and servers show three entries, those first that run, failed or need the person.
  - Context is how full the conversation of the agent is that the message box shows. How much fits comes from the agent itself, else from the list of the account's models. It is orange when little is
    left, and is left out until both numbers are known. Opened it has the numbers of each agent.
  - Where a project has no instructions, "Add" writes the request for them into the message box, behind what stands there, and sends nothing.
  - A server that wants a sign-in or has failed can be helped from here: "Sign in" (`sign_in_to(..)`), "Reconnect".
  - Something that changes in one card renders that card.
- **Not here.** When the column is shown (task 10).

### 21. Panes, changes and files

- **Goal.** The frame that all panes have, and the panes for changed files and for one file.
- **Files.** `crates/app/src/side/panes.rs`, `side/changes.rs`, `side/file.rs`; tests `panes.rs`.
- **Given.** "Panes" and the table of panes under "Window" in `PLAN.md`; Pane Heading of `Components`; `Side`; `files`; `Ask::{FileChange, File}`; the parts of task 5. The frames Changes Open, Changes
  Many Files, Changes Open Narrow, File Open, Approval Edit.
- **Done when.**
  - A pane has its heading with what is in it, the pin, the button that makes it as large as the window allows and back, and the cross. A second pane opens in place of the first, or below it if that
    is pinned. Pins are there again after the next start.
  - What a pane has several of is a list on top, six and then "Show more". The chosen one is below. The list and what is below scroll on their own.
  - Changes: every file with its folder, who changed it last and its lines, moved and deleted ones as such. The chosen one follows while an agent goes on changing it. One that is as it was again says
    so.
  - What an approval proposes is shown the same way, marked "not applied yet". Its list is not folded, and files with something `Special` stand first. Once the list and the change of the first file
    are on the screen, `Side::shown` says so. It goes when the question is answered.
  - A file is shown with the numbers of its lines and cannot be changed. A picture is shown as one. Of what is neither text nor picture it says what it is and how large, and of a very long file how
    much is missing. One that is gone says so.
- **Not here.** Helpers and background tasks (task 22), which stand in the same frame.

### 22. Helpers and background tasks

- **Goal.** The panes in which one follows a helper and a command that runs on.
- **Files.** `crates/app/src/side/helpers.rs`, `side/tasks.rs`; tests `helpers.rs`.
- **Given.** "Panes" under "Window" and "Background tasks" in `PLAN.md`; Helper Task of `Components`; `helpers`, `tasks`; `Ask::{Output, StopHelper, StopTask}`; the lines of a chat (task 13), which
  are empty until that is merged. The frames Helper Open, Helper Finished, Background Tasks Open.
- **Done when.**
  - Helpers: a list with the name, who works for whom, the time and "Stop" while it works. Below it the task as it was given, the steps and the answer, as in a chat.
  - Background tasks: a list with the command, whose it is, its time or how it ended, and "Stop" while it runs. Below it the output, which is followed while it is open. A command that is over but has
    left programs behind counts as running and says so.
  - Those that run come first. The one that was opened from a step or a card is the chosen one.
  - "Stop" is busy until it is over. What the runner no longer has says so.
- **Not here.** The frame of a pane (task 21).

### 23. Settings: general and projects

- **Goal.** The settings in place of the chat, with their own sidebar, and their two simple pages.
- **Files.** `crates/app/src/settings.rs`, `settings/general.rs`, `settings/project.rs`; tests `general.rs`.
- **Given.** "Settings" under "Window" and "Modes and trusted folders" in `PLAN.md`; Settings Sidebar of `Components`; `Change::{StartWith, Mode, Theme, Trust, Distrust, ProjectStartWith,
  ProjectMode}`. The frames Settings General, Settings Project, Settings Project New.
- **Done when.**
  - The sidebar has the way back to the chats, the three pages and one for each project. Back and forward go through pages of the settings too. Coming from a chat one goes back to it.
  - Every change counts at once, without a button to save. One that is refused goes back and says why.
  - What new chats start with is chosen among all accounts, for all projects or for one, where "Same as General" says what that is now.
  - A trusted folder is added with `projects::trust(..)` (task 11) and can be taken away.
- **Not here.** Agents (tasks 24 and 25) and servers (26 and 27), which are shown in the same frame.

### 24. Settings: agents and their accounts

- **Goal.** All agents with their accounts: whether each works, and what one can do about it. Also on the page of the first start.
- **Files.** `crates/app/src/settings/agents.rs`, `first_start.rs`; tests `agents.rs`.
- **Given.** "Accounts" and "Delegation" in `PLAN.md`; "Accounts" under "For step 3" in `modules/finish-core.md`; Agent Heading, Account Row and Accounts Card of `Components`; `agents()`,
  `standing(..)`, `limit`, `mends`, `signing_in`; `Change::{RenameAccount, AccountModel, MoveAccount, RemoveAccount, Delegation}`. The frames Settings Agents, Settings Agents First Start, Agents
  Account Menu, Agents Account Renaming, Remove Account, First Start. An account that waits for the browser looks like the server in Settings MCP Servers Signing In.
- **Done when.**
  - Every agent with its accounts in their order, each with what the runner says of it: the name it is signed in with, its plan, that it is being asked, its limit and until when, or what is wrong.
    What is wrong and long is cut, and whole while the pointer rests on it.
  - Beside it stands what helps: "How to install", "Sign in", "Replace key" or "Add key", as `PLAN.md` says. An API that works without a key says "No key" and needs nothing. While the browser is
    waited for, the row says so and can cancel it. Afterwards the row is asked again by itself.
  - Where an account works or is only at its limit, the menu on the right has the model and effort that its chats begin with, from the list of task 16.
  - The menu behind "…" renames in the row, puts first, replaces or adds the key, and removes. Removing asks first and says what goes with it. What new chats started with goes to the first account
    then, and the pages say so by themselves.
  - An API that the person added has "Edit". With its last account it is gone from the list.
  - Below the accounts stands the switch that lets agents hand work to each other.
  - The page of the first start is there as long as there is no project. It has the button that adds one and the same agents in short.
  - All accounts are asked at the same time, and a slow one does not keep the others waiting.
- **Not here.** The dialogs (task 25).

### 25. Adding accounts and APIs

- **Goal.** The dialogs with which an account or an API comes into the app, gets another key or another address.
- **Files.** `crates/app/src/settings/accounts.rs`; tests `accounts.rs`.
- **Given.** "Accounts" in `PLAN.md`; "Accounts" under "For step 3" in `modules/finish-core.md`; `NewAccount`, `Typed`, `try_account(..)`, `sign_in(..)`, `Change::{AccountKey, Api}`, `Ask::Standing`.
  The frames Add Account, Add Account Choosing an Agent, Add Account With a Key, Add Account Waiting, Add Account Failed, Add Account Key Refused, Replace Account Key, First Start, Add Another API,
  Add Another API Not Reached, Edit API.
- **Done when.**
  - An account of Claude Code or Codex is added with a sign-in in the browser. The dialog waits, can be cancelled, and says what went wrong. One of an API takes a key, which is tried at once:
    "Checking".
  - What is given up or refused leaves no account behind, also when the dialog is closed in the middle, and the next try begins afresh. What was typed is still there, the key too as long as the dialog
    is open.
  - A key that is refused is said at the field of the key, whatever else at the field of the address. A model has to be named where the runner knows none. Another account of an API begins with the
    model of its first.
  - The first key of DeepSeek makes its first account, called Main.
  - A key takes the place of the old one before it can be tried. If it is refused then, the dialog says that the old one is gone.
  - Another API has a name that no other agent has, its address, a key if it wants one, a model and whether its models can see pictures. It is added once it answers.
  - "Edit" looks first whether the runner would take the address: `http` or `https`, without a sign-in, a `?` or a `#`. For another site it says that the keys will be removed, and removes them only
    then.
  - "Replace key" and "Add key" open the dialog for the key of an account that is there, from the settings, the menus and a chat. "Sign in" of such an account needs none.
  - A key is never shown after it was sent, is in no picture, log or signal that outlives the dialog, and is not offered to the clipboard.
- **Not here.** The list of accounts (task 24).

### 26. Settings: MCP servers

- **Goal.** All servers with what each is at and what it offers, and the built-in tools.
- **Files.** `crates/app/src/settings/servers.rs`; tests `servers.rs`.
- **Given.** "Your MCP servers" in `PLAN.md`; Server Row and Built-in Tools of `Components`; `ServerStatus`, `link::tools::BUILT_IN`; `Change::{SwitchServer, RemoveServer}`, `Ask::{Reconnect,
  SignOutOfServer}`; `sign_in_to(..)`, `cancel(..)` and `signing_in`. The frames Settings MCP Servers, Settings MCP Servers Failed, Settings MCP Servers Empty, Settings MCP Servers Signing In, Remove
  Server.
- **Done when.**
  - Every server with its address or command, its state and its switch. Opened it has its tools, "Show all 18 tools", "Edit", "Reconnect", "Remove", and "Sign out" where the person is signed in. Tools
    that the runner left out are said with the reason. One that is switched off has no number of tools, for the runner does not know it.
  - A server that failed has why, and the end of its output with a copy button. Whether it is tried again by itself or waits for the person is said.
  - "Sign in" waits for the browser and can be cancelled. Removing asks first and says what goes with it.
  - The built-in tools stand in three groups by when they ask, from `BUILT_IN`.
  - A server that changes renders its own row.
- **Not here.** The dialog for a server (task 27).

### 27. Adding and changing a server

- **Goal.** The dialog in which a server is described, on the web or on this computer.
- **Files.** `crates/app/src/settings/server_form.rs`; tests `server_form.rs`.
- **Given.** "Your MCP servers" in `PLAN.md`; Name and Value of `Components`; `Server`, `Field`, `ServerForm`, `Typed`; `Change::{AddServer, ChangeServer, RemoveServer}`. The frames Add Server, Add
  Server Connecting, Add Server Refused, Add Server On This Computer, Add Server More Options, Edit Server.
- **Done when.**
  - On the web: address, headers, client ID, client secret, scopes. On this computer: command, arguments, folder, environment variables. Both: name and the time limit for a call. Going from one to the
    other keeps what was typed.
  - A command that is pasted whole, with its arguments, is taken apart: quotes and paths with spaces stay together.
  - Any number of headers or variables, each with its lock. A locked value that is saved is shown as such, can only be replaced, and is sent by the name it has. For another address or command all
    locked values have to be typed again, and the dialog says so before it is sent.
  - "Add server" adds it and waits until it is connected. If it fails, the dialog stays open and says at which field, as far as that can be known, else with the words of the runner; nothing is left
    behind if it is given up. A server that wants a sign-in is added, and the browser opens (`sign_in_to(..)`).
  - A changed server that does not connect stays changed. The dialog says so, and its row what is wrong.
  - What is missing or cannot be right is said at its field before anything is sent.
  - A locked value is never shown, is in no picture, log or signal that outlives the dialog, and is not offered to the clipboard.
- **Not here.** The list of servers (task 26).

### 28. Without a runner, and closing

- **Goal.** What a person sees when the runner is gone, and what happens when they close the window.
- **Files.** `crates/app/src/runner_gone.rs`, `closing.rs`; tests `closing.rs`.
- **Given.** "Window and runner" in `PLAN.md`; `Connection`, `chats`; `Ask::StopAll`. The frames Runner Starting Again, Runner Not Started, Runner Not Started in a Chat, Closing While Working. In lurq
  `WindowHandle::on_close_requested`.
- **Done when.**
  - If starting the runner takes longer than a second, one line above the message box says so, and it goes when the runner is there. If it cannot be started, the reason stands there with "Try again".
    What was written stays.
  - When the window opens and finds no runner that it can start, the reason stands alone in the middle, with "Try again". A runner of another version says what that means.
  - With nothing running the window closes at once. Otherwise it lists the chats that wait for the person, then those in which an agent works, then those with only a command, in the words of the
    drawing, more than three of them behind "Show more".
  - "Close and keep working" closes. "Stop everything and close" is busy until all has stopped, and then closes; if something cannot be stopped it says so. The cross and Esc leave the window open. The
    list changes while the dialog is open, and if nothing runs any more the window closes at the next press.
  - With no runner the window closes at once.
  - The cross in the title bar, Alt+F4 and "Close window" in the taskbar do the same.
- **Not here.** Reaching the runner again (task 1), dimming what needs it (10).

### 29. Put together, and tried with a real runner

- **Goal.** The window works from the first start to the last press with the runner to practise with, in tests that run every time.
- **Files.** `crates/app/tests/all/whole.rs`; in `crates/app/src` `start.rs`, `known/` and `story/`. Two tasks that do not fit together are the exception: that is mended wherever it is, in as few
  lines as it takes and with a test that fails without them. Whatever else is wrong in a file of tasks 30 and 31, which work at the same time, goes into the report with the steps that show it.
- **Given.** "Done when" of this file; `simpleharness-practice` (task 9), which the tests start as a program with a data folder of their own.
- **Done when.**
  - On an empty data folder: the first start, a project, a message, reading and editing, an approval that is denied, one that is allowed, a command with its output, a switch to another agent which
    goes on and knows what was said, a question, a plan, a helper, a command in the background that is stopped.
  - The runner is killed in the middle of a turn, and once more while it is started again. A window that is dropped in the middle of a turn, and a new one that finds everything.
  - Accounts and servers: one of each is added with a mistake first, then rightly, used, and removed.
  - Every `Ask` and every kind of news is used by something in the window; what is not is written down.
  - Everything above also works with the keyboard alone.
- **Not here.** What only looks wrong (tasks 30 and 31), what renders too often (32).

### 30. The chat as it is drawn

- **Goal.** Each frame of the page `Chat` beside ours, now that all parts are there.
- **Files.** `crates/app/tests/all/drawn_chat.rs`; in `crates/app/src` `theme/`, `parts/`, `frame.rs`, `frame/`, `sidebar.rs`, `projects.rs`, `chats/`, `chat.rs`, `chat/`, `first_start.rs`,
  `runner_gone.rs` and `closing.rs`. What is wrong in a file of tasks 29 and 31, which work at the same time, goes into the report with its measure, and whoever runs the module mends it before wave 4.
- **Given.** All frames of the page `Chat`, and Chat in the Light Theme on `Foundations`; the pictures of `python scripts/dev.py picture`; the drawn ones in `target/frames`.
- **Done when.**
  - A test holds that each frame of the page has a picture of ours with its name, and none is missing.
  - Each was laid beside its frame, dark, and light with the colours of `Foundations`: what is there, its order, places, sizes, distances, colours and words. Where a distance is wrong it is measured
    with `Get` and mended where it comes from, not in one place.
  - What is still different is written down for each frame, with the reason.
  - The same pages in 900 x 600 and in 2560 x 1440: nothing is cut or lies over something else.
- **Not here.** `Side Pane` and `Settings` (task 31).

### 31. Panes and settings as they are drawn

- **Goal.** The same for the pages `Side Pane` and `Settings`.
- **Files.** `crates/app/tests/all/drawn_rest.rs`; in `crates/app/src` `side/`, `settings.rs` and `settings/`. What is wrong in a file of tasks 29 and 30, which work at the same time, goes into the
  report with its measure, and whoever runs the module mends it before wave 4.
- **Given.** All frames of the pages `Side Pane` and `Settings`; the rest as in task 30.
- **Done when.** The same four lines as in task 30, for these two pages.
- **Not here.** The page `Chat`, and `theme/` and `parts/`, which belong to task 30.

### 32. Nothing renders for nothing

- **Goal.** The window stays quick with a long chat, many projects and an agent that writes.
- **Files.** Any component in `crates/app/src` that renders for nothing; tests `quick.rs`.
- **Given.** `Screen::renders`; the skill `lurq-app-code` with `references/runtime.md`.
- **Done when.**
  - It is known, from counting and not from reading, what renders when one types a letter, a piece of a reply comes, a command prints, a step is opened, another chat is opened, the pointer moves over
    the sidebar, a second passes while an agent works, and a menu with three hundred models is searched. Each of these has a test that holds the number.
  - With 5,000 entries, 200 chats and three helpers each of them is as cheap as with ten entries.
  - A chat with 5,000 entries is shown within a second after the runner has sent it, in a debug build, and scrolling through it never takes longer than a frame at 30 a second.
  - All pictures are the same as before.
- **Not here.** Changing what the window does or how it looks.

## Left out

Known before the building begins. None of it is drawn or planned for this step.

- A program to install, a release build, updates, and a symbol of our own for the taskbar. `dev.py open` starts it from the project.
- A message of Windows when a chat needs the person and another window is in front.
- Messages that wait in a row while an agent works, and changing one that was sent.
- A reason for the agent when something is denied. The runner would take one.
- Searching what was said in chats. The runner finds chats by their list alone.
- Colours for the syntax of code. Making the sidebar or a pane wider by hand.
- Several windows at once: they work, for the runner allows it, but nothing is done for them.
