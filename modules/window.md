# The window

Work no longer goes on by this file: see "How work is done" in `AGENTS.md`. The skills, the script `build-module` and `tester.md` that it
names are gone; the words of the agents that practise are in `docs/practice.md`.

State: building
Branch: worktree-module-window

Step 3 of `PLAN.md`: the window, on lurq 0.89. First the ground, which whoever runs the module builds alone. Then the tasks, in waves. The tasks of a wave are built side by side, and what they built
is merged before the next wave begins; only waves 2 and 3 are one run.

| Wave | Tasks | Begins when |
|---|---|---|
| 1 | 1 to 9, 33 to 51 and 53 to 55: what the screens are made of | the ground is committed; 33 to 35 need only tasks 3 and 7, 36 to 50 and 53 all of 1 to 7, 51 also 38 to 50, and 54 and 55 also 50 |
| 2 | 10 to 19 and 21: the chat with its sidebar, and the pane for changes | wave 1 is merged; the user said yes to the drawings on 2026-12-23, and they are in this branch |
| 3 | 20, 22 to 28 and 52: details, the other panes, settings, closing, the words of the app | there is room beside wave 2, for it needs nothing of that but empty places that are there; 52 needs 13, 14, 17 to 19 and 50, and the first commit of 51 |
| 4 | 29 to 31: the whole | wave 3 is merged |
| 5 | 32: a long chat | wave 4 is merged |

Whoever builds or reviews a task reads all down to the table, and then its own section. A task needs the ground and wave 1, from wave 4 on all that is before it, and nothing that is built at the same
time. Each wave is one run of `/build-module` with the numbers of its tasks. Waves 2 and 3 are two runs. The first is the conversation, 13, 18, 19, 14 and 17, and began before the rest of wave 1 was
done. The second takes the others, in three parts: 21, 10, 11, 20, 12 and 28 begin once 40, 41, 43 to 45 and 49 are merged, 26, 23, 22, 27, 25 and 24 as soon as 18, 28, 39 and 46 are as well, and 15
and 16 once 42 is. At most ten agents work at once, and what is approved is merged at once, so that a task that begins later begins with it. The handbook and `ui` are a feature of their own for the
user and are in `master` since 2026-12-23; after each wave all that is merged and tested here goes there as well. Between two waves whoever runs the module writes all pictures anew with `python
scripts/dev.py picture` and looks at them: in the first wave a menu is drawn before its buttons have their look. Before wave 2 they also compare the frames that the tasks name with those in the
design, and the tasks with what `PLAN.md` says by then. Tasks 36 to 40 mend what the reviews of the first tasks and a comparison with the design have found. Tasks 41 to 47 build ahead what the screens
need: the components that were still empty, what two screens share, the large view of a picture, and the colours of code. Tasks 49 to 52 take every text that a person reads out of the code: the person
has asked for that on 2026-12-24.

## Done when

- `python scripts/dev.py run` opens the window with agents that only practise. A person adds a folder as a project, writes a task and sees the agent read, edit and explain. A command asks in a row
  above the message box, runs after "Allow" and shows what it printed.
- `python scripts/dev.py handbook` opens a window with every shared component in each of its states, dark and light, to look at and to try.
- In the middle of the chat they choose another agent in the message box. It goes on and knows what was said.
- Everything drawn on the pages `Chat`, `Side Pane` and `Settings` of `designs/harness.pen` can be reached in the window and looks like its frame. The light theme looks like the frame Chat in the
  Light Theme, with the colours of `Foundations`.
- An agent's question, its plan, a helper, a command in the background and a chat in Autopilot work as "Window" in `PLAN.md` says.
- What an agent wants can only be allowed after all of it could be seen, and nothing in it looks different from what it is.
- The runner is ended while an agent works. The window says so, starts it again and marks the turn as interrupted, and "Try again" brings it to its end. Nothing of the chat is missing or there twice.
- The window is closed while an agent works, and asks. After "Close and keep working" the agent goes on, and the window, opened again, shows all that happened meanwhile. After "Stop everything and
  close" nothing runs any more.
- Accounts, another API and MCP servers can be added, changed and removed. A wrong key, address or command is said where it was typed.
- One sees how much of each account is used and how much money is left: beside a chat, under the message box when it gets short, in the menus of accounts and on a page of the settings.
- A message that was sent can be changed and sent anew, the chat taken back to before it together with the files, and a new chat begun from any point of it.
- All of it works with the keyboard alone, and in a window of 900 x 600.
- A chat with 5,000 entries opens, scrolls and takes a message without a pause that one can feel.
- The window opens no file but a picture that the person attaches, and starts no program but the runner. No key is in its log, in its pictures or in what it remembers.

## Ground

Built first, by whoever runs the module. All of this is there, is committed and passes `check` and `test` when wave 1 begins. It is the contract between the tasks. Here stands what there is and what
holds for it; the exact arguments and the rest stand in the code, so read the files that your task uses. "Finished" means that no task has to do anything about it.

**The components**, `crates/ui`. In these briefs `ui::menu::Handle` stands for `simpleharness_ui::menu::Handle`; what is lurq's own is called so. Every component on the page `Components` of the design
is defined here, with all that our look changes in lurq's. The crate depends on lurq and on the plain data of `link`, and knows no runner, no `Desk` and no screen of the app. What a component needs of
the window around it, it takes from the context in `create`: `Clock::of(ctx)`, `Keys::of(ctx)`, `Dialogs::of(ctx)`. The app and the handbook provide it once.

- `theme.rs`: `Foundations` as one lurq theme for dark and one for light. `Shade`, `Type`, `Space` and `Radius` have a member for each variable of the design, with the same name, and go where lurq
  takes a colour, a style of text, a distance or a corner; `height` has the heights, `symbols()` every symbol there is, `icon(name)` one of them (`controls::symbol(name)` the same in the size and
  colour that a control has; `Icon::new` does not pass `check`), `NOT_NOW` how much of a control is left that cannot be used. What our look changes in lurq's own components goes into
  `theme/controls.rs`, `theme/menus.rs`, `theme/dialogs.rs` and `theme/text.rs`: one function `look` each.
- `controls.rs`, `rows.rs`, `menu.rs`, `dialog.rs`, `page.rs` and `copy.rs`: a function or a small component for each part of the groups `Controls`, `Rows` and `Settings` of `Components` that more
  than one task needs. Finished.
- `code`, `diff`, `output`, `reply`, `sent`, `chat`, `step`, `question`, `plan`, `notice` and `picture`, finished: the parts of a chat. The handbook shows each in all its states.
- `message_box`, `under_box` and `approval` (tasks 33 and 34), `title_bar`, `sidebar`, `settings_sidebar` and `search` (41), `agent_menu` (42), `details`, `pane` and `helper_task` (43), `accounts`,
  `servers` and `name_value` (44) are built before the screens that use them. The task of a screen fills them with what the runner says and changes them only if something is missing.
- **What puts its texts through `visible::written_out` itself**: `code`, `diff`, `output`, `reply`, `sent`, `plan`, `question`, `message_box`, `under_box`, `approval`, the labels of pictures and
  `notice::{failed, working, refused}`. `rows`, `menu`, `dialog`, `controls`, `chat::your_message`, the agent in `chat::byline` and `notice::stopped` do not. Twice does no harm. The title of a chat
  and the words of a `Step` come written out; `Says::You` and `Says::Task` do not.
- In a line of a menu `.named(..)` is for what a person has named, and is cut. `.detail(..)`, `.trouble(..)` and the reason of `.unavailable(..)` are never cut, so only short words of ours go there. A
  menu that opens closes every other one that it does not stand in.
- The ring for what is being asked is `controls::spinner()`. A button whose words say what goes on, "Connecting", is `controls::working(button)`: with `.loading(true)` alone the ring covers the words.
- `dialog::question(..)` gives the focus to the last of its `dialog::buttons(..)`. That is the white one and does no harm, "Cancel" or "Keep". So Enter alone deletes nothing, and `opened.on_enter(..)`
  is left out there.
- `clock.rs`, finished: `desk.clock` says what time it is and in which zone, `by_the_minute()` for something that says how long ago it was, and `after(..)` waits. Nobody asks for the time or waits in
  another way, except with a timer of lurq in a component: only so can a test set and move it.
- `keys.rs`, finished: `keys::on_page(ctx, "Ctrl+Enter", ..)` in `create` listens to a key wherever the focus is, for as long as what it gives back is kept. It hears nothing while a dialog, the
  search, a picture or a menu is open over the page, and nothing that somebody has taken already. Who came last is asked first and says whether the key was for them. The tests press Ctrl+Enter, Ctrl+N
  and Esc in each of these while an approval and a pane are open behind it, and again once it is closed, when they must act. **A key that is held acts once**, for what comes up meanwhile has not been
  read: `on_page` hears it once, and lurq's buttons, menus, dialogs and fields of one line do nothing with the rest. Only a handler of one's own is told of each repeat, and asks `keys.is_held()`. Of a
  key that was down before the window came to the front lurq tells nobody. `keys.listen(..)` is the same as `on_page` without a component, for tests.
- `signals.rs`, finished: `set` writes a signal only if that changes it, `until` waits for a value. News of the runner come on another thread than what the person does. What both change is a `Truth`:
  it is changed under a lock, and the signals that show it are written afterwards and end with what was changed last, also after a reader has panicked. An effect of lurq runs on the thread that has
  written the signal. One in `Around::provide` changes the look that way, on whichever thread writes the theme.
- `window.rs` and `dialogs.rs`, finished: what the app and the handbook have in common. `Around` provides the clock, the keys and the dialogs and puts the page, the open dialogs and the title bar
  together; `Dialogs` is the stack of what is open, whatever an app calls its dialogs.
- `words.rs`, finished: times ("now", "4m", "2h", "1w", "4mo" and "48 s", "1 min 14 s", "3 min", "back at 16:00", "back tomorrow at 09:00", "back on Monday at 09:00"), counts ("1 file", "14 files",
  "93k"), the symbol and name of an agent, the symbol, name and description of a mode, the symbol of a file, a long path shortened in its middle, the page that says how an agent is installed, and
  `sentence`: what the runner says, without the backticks around a path or a name.
- `screen.rs`: `Screen`, a screen that nobody sees. It shows a component in a given size, can be clicked, written in, read and photographed, and counts what renders. It is there only with the feature
  `driven`.
- `fonts/`: Inter, JetBrains Mono and Lucide with their licences. lurq's feature `http` stays off, and a test holds that a picture in a reply asks nothing of any server.

**The handbook**, `crates/handbook`: a window with a list of its pages on the left and the chosen page on the right, dark or light, made of `ui` alone. A page is a file in `src/pages/` and belongs to
the task that builds what it shows. There is one way to show a component, by its name in the code and with a word for each state: `show::component("controls::main").state("Busy",
main("Connecting").loading(true))`, or `.within(width, ..)` and `.wide(..)` for what takes the width it is given. `.on(Shade::Frame)` before them puts what follows on the ground of the sidebar,
`Shade::Raised` on that of a card or a menu: what the pointer changes is seen only on the right one. `show::keeps(value, |ctx, signal| ..)` is for what changes while one tries it. A page that is
`Page::empty(..)` is not in the list; whoever fills it makes it `Page::of(..)`. Every `pub fn` in a file of components and every public type that becomes an element counts as a component, and the
tests fail if one stands on no page, so what others need not see is `pub(crate)`. They draw every page in both themes, large and small, and nothing may stick out of it. The window can be as small as
that of the app. `python scripts/dev.py handbook` opens it, `python scripts/dev.py run handbook` opens it for a tester, and `python scripts/dev.py picture handbook` photographs all pages.

**The desktop app**, `crates/app/src/`:

- `lib.rs` and a thin `main.rs`, so that tests can use what is in it, and without a console beside the window. `start.rs`: the runtime, the runner "This PC" with its data in
  `%LOCALAPPDATA%\simpleharness`, the fonts, the theme, the tree and the window, 1536 x 900 and at least 720 x 480, without the title bar of the system. It is shown once what it remembers is there,
  after a second at the latest.
- With `SIMPLEHARNESS_DRIVEN=1`, which only a build with the feature `driven` knows, it does not take the focus, counts as being in front and can be driven. It then takes its data folder and its
  runner from `SIMPLEHARNESS_DATA` and `SIMPLEHARNESS_RUNNER`, whoever drives it answers the dialogs for files (`lurq_file_dialogs`), and an address for the browser is written into `shown.txt` in the
  data folder and not opened. `python scripts/dev.py run` uses a data folder below `target/practice` and a runner whose agents only practise (task 9). What the window says with `tracing` is kept
  nowhere so far; the runner has its `runner.log` in the data folder.
- `desk.rs`, finished: `Desk::of(ctx)` in `create` gives a component all that the window has: `known`, `places`, `side`, `dialogs`, `clock`, `keys`, `outside`, `window`. `desk.spawn(..)` does
  something that takes a while; a window that is closed meanwhile waits for it, for half a second at most. `desk.help(account, mend)` does what helps an account: signs in, opens the dialog for its
  key, or shows how its agent is installed. `desk.show(&url)` shows a page in the browser, if it is `http` or `https`. Nothing is provided besides the desk.
- `errand.rs`, finished: `Errand`, made in `create`, is a press that asks the runner. `is_busy()` for the button, `refused()` for the sentence beside it. The button is free again once everything is
  done with the answer. That is also done if the dialog that asked was closed long ago. Several questions one after the other are one `run`.
- `printed.rs`, finished: `Following::begin(&desk, chat, task)` asks for what a command prints, from its beginning to its end, until it is dropped, and has it in one signal.
- `outside.rs`, finished: what the window asks of the system, the browser, the dialogs for folders and pictures, and whether a window could be taken hold of at a place (`is_on_a_screen`). A test
  answers in its place.

**What the window knows**, `known.rs` and `known/`, finished.

- `desk.known`, one for the window: the signals `connection()`, `settings()`, `servers()`, `limits()` and `chats()`, and `ask(Ask).await -> Result<Reply, Refusal>`. What keeps an ask from reaching the
  runner comes back as a refusal too, so there is one way to show either. The sentence of a refusal is ready to be shown. **An answer and the news of the same thing come in any order**: when `ask` is
  done, `chats()`, `servers()` and `settings()` can still have what was there before, so nobody decides anything by them at that moment. `is_there()` says whether the runner can be asked.
  `standing(account)` and `models(account)`: what the runner has said of an account, or that it is being asked, `Said::{Asking, Is, Refused}`. `ask_again(account)` after something was mended outside.
- Finished: `agents()`, every agent with its accounts in their order, as lists show them. DeepSeek is among them without an account as well, and an account that is only being tried is not.
  `limit(account, model)`: whether it is at its limit and until when. `mends(account)`: what helps an account that does not work, `Mend::label()` says it: "Sign in", "Replace key", "Add key" or "How
  to install". `mend(account, failure)` is the same after something has failed. `model_name(account, model)`: how a model is called, also where a turn does not name one. A question that more than one
  screen has to answer is answered here and nowhere else.
- `sign_in(SignInTo::{Account(id), Server(name)})`, `cancel(&to)`, `sign_in_of(&to)` and the signal `signing_in()`: what this window waits for in the browser. "Sign in" of an account or a server that
  is there calls this at once, wherever it is pressed and without a dialog, and nobody asks the runner for it past this. Where it was pressed then stands "Waiting for your browser" with "Cancel", and
  afterwards what went wrong. `try_account(NewAccount).await -> Result<Trying, Refusal>`: adds an account to see whether it works. It is kept with `keep()`, and else removed again when the `Trying` is
  dropped.
- `Connection`: `Starting`, `There`, `Again` (it takes longer than a second), `Gone { why }`. `try_again()`. `has_begun()`: whether the runner has ever been there since the window was opened.
- `shown()` is the chat on the page, an `OpenChat`: what the window has of one chat, each part a signal of its own. From the runner: `listed` (its name, its mode and what goes on in it), `opening`
  (`Reading`, `There`, `Lost { why }`), `lines`, `asked`, `helpers`, `tasks`, `files`, `context`, `answers` (who works on the last turn), `surroundings`. From the person: `chosen` (account, model,
  effort), `chosen_mode`, `draft` (the text and its pictures), `sending` (whether that is on its way to the runner), `refused` (the last `Refusal` of the runner that has no place of its own). A new
  chat is one without a `number`, with a project; `identity` is the window's own number for it and stays when it begins.
- `chat.send()` sends the draft, `chat.stop()` stops the agent or takes the message back, `chat.try_again()` lets the last message be answered once more. Finished: `goes_with()`, what the next message
  goes with: what the person has chosen, else what the last turn went with, else what the project begins with, and nothing if there is no account. `mode()`. `fold(key)`: whether the person has opened
  or folded a line. `own::<T>(key)`: a signal of any type that a component keeps with the chat, such as where it was scrolled to or an answer that is half written. It is found by its type and the key:
  give it a type of your own and never a `bool`, or another part that keeps one for the same line shares it. What belongs to no line takes any key, such as `Key::Entry(0)`. Besides the chat that is
  shown the window keeps ten. Of one that was left before those only the draft is kept, so what `own(..)` and `fold(..)` hold begins anew: nothing may break by that.
- What several screens ask of a chat in the list, finished: `known.mark(&shown)`, its mark, which has neither the ring nor the dot for waiting while the runner is gone (a row asks for it in a memo, or
  every row is rendered whenever one chat is looked at); `Busy::of(&shown)`, whether it waits, works or has commands running, the most urgent first, and `words()` for it, "waits for you", "working",
  "1 command"; `words::chat_name(&listed)`, its title, or "New chat" for one that began with a picture alone and has none. `known.is_away()`: whether the connection is `Again` or `Gone`.
- `remembered()`: what is found again after the next start, a signal each: the window's place and size (`window`), what the person last saw of each chat (`seen`), the folded projects (`folded`), what
  messages went with (`used`), the models that were typed (`typed`). The page, the sidebar, the details and the pinned panes are in `places` and `side`.

**A chat as it is shown**, `story.rs` and `story/`, finished. What a component of `ui` shows of it, such as the `State` of a step, is defined with that component, and `story.rs` takes it from there.
`Story::take(Next)` takes what the runner tells of a chat, `Story::tasks(&[Task])` its commands, which come by a way of their own and name their call. `Story::told()` gives the lines, the open
questions, the helpers and the context.

- A `Line` has a `Key` that stays and one of these, `Says`: `You` (text, pictures), `Agent` (who begins here, with which model), `Text` (Markdown), `Step`, `Plan`, `Answers`, `Unanswered` (a model
  that does not answer), `End` (how a turn broke off), and among the lines of a helper `Task` (what it was told).
- A `Step` has its state (running since, done or failed after, stopped), what it did and its words, some of them links, lines added and removed, a short result such as "3 passed", and what it opens,
  `Opens`: the output of a task, pictures, the text of a file that is being written, what was sent and came back, the steps in it, or a pane. Several steps that only read are one step whose
  `Opens::Steps` has them in it.

**Where the person is**, `place.rs`, finished:

- `desk.places`: `go`, `back`, `forward` between `NewChat { project }`, `Chat(ChatId)` and `Settings(Page)`; `now()` is where they are, `leads()` whether there is something to go back or forward to.
  `forget(..)` takes a place that is gone out of back and forward; if it is the one that is shown, the person is where they were before it, else in a new chat. `becomes(..)` puts one place where
  another one was. `to_message_box()` asks for the focus there, `message_box()` tells the box. `renaming()`: which chat gets another name, and whether in the title bar or in the sidebar. `in_front()`:
  whether the window is in front of the others.
- `desk.side`: whether the person wants the sidebar and the details, and the panes: `open(Pane)`, `close`, `pin`. `is_open(..)` is for the button of a pane, whatever is chosen in it, and `shows(..)`
  for the step that opens this very one. One at a time, unless one is pinned; then the next opens below it. `Pane`: `Changes { file }`, `Proposed { question }`, `File { path }`, `Helpers { helper }`,
  `Tasks { task }`. A `Proposed` pane goes with its question, and what was open before comes back. `large()` says whether the panes are as large as the window allows, and `enlarge(..)` sets it.
  `lines()` is the element with the lines of the chat: a pane that lies over the chat covers it and nothing else. `shown()` is the question whose change is on the screen now, how many lines it adds
  and removes, and whether a line of it is cut: task 21 sets it, task 18 reads it. `room()` says what fits beside the chat; task 10 finds it out.
- `desk.dialogs`: `open(Dialog)` from anywhere, one at a time, and `open_over(Dialog)` for the question before the window is closed. `Dialog`: `Folder` and `RemoveProject` (task 11), `Search` and
  `DeleteChat` (12), `Picture` (13), `RemoveAccount` (24), `AddAccount`, `Key` (of an account that is there), `DeepSeekKey` (the first one, which makes the first account), `AddApi` and `EditApi` (25),
  `RemoveServer` (26), `Server` (27), `Closing` (28).

**The places of the parts.** Every component and function that one task builds and another one uses is there, with its props and without content, and is shown where it belongs. So each task fills its
own files, and the window works at any time as far as it is built. Who puts something of another task on the screen mounts it and does nothing else for it.

- `frame.rs` puts the window together inside lurq's `WindowChrome`: with it the title bar can be dragged, a double press makes the window large, a right press opens the menu of the system, the edges
  resize it, and dialogs stay below the title bar. They stand in the content beside the page, so that `keys` hears a key after them. While one is open the title bar is dimmed with the page: what it
  holds takes no press and no focus, and only the buttons of the window and dragging still work. The search does not dim (`Dialog::dims`); a press in the title bar closes it and then does what it was
  for. A press on the empty bar takes the focus from a field that stands in the bar, so that a name being changed there is saved, and from nothing else: whoever drags the window while writing a
  message writes on. It decides what is in the middle: the settings, the page of the first start, or the chat with its details or panes. `page` is the id of the panel in it.
- `dialogs.rs` shows the component of each `Dialog`. Each gets `opened` and hands it to `ui::dialog::dialog(ctx, &opened, title)`, or to `ui::dialog::question(..)` if it has no field and only asks.
  The search (`ui::search`) and an opened picture (`ui::picture::over`) are neither. What is not built yet is an empty column with an id, such as `delete-chat`; what you put in its place keeps this
  id, and nothing in it has the same one, for a test of the ground finds every dialog by it. Esc, the cross and `desk.dialogs.close(&opened)` close it. What Enter does in it, each `render` says anew
  with `opened.on_enter(..)`; a closed dialog lets go of that, and with it of what was typed. lurq's own `on_confirm` is not used: it takes the key from a menu in the dialog, and hears it in a dialog
  below another as well.
- `chat.rs` has the lines, which stand in `side.lines()`, `Asking`, `RunnerLine`, `Refused`, `MessageBox` and `UnderBox` below each other, and for a chat that has not begun `NewChat`, which mounts
  what it needs of these itself.
- Functions: `projects::add(&desk, &errand)` and `projects::trust(&desk, project, &errand)` (task 11), where the errand is that of whoever has the button and shows that it is busy or refused,
  `closing::ask(&desk)` and `closing::watch(&desk)` (28), `size::restore(&desk)` and `shortcuts::listen(ctx)` (10).
- Components that others mount: `ChatMenu { chat, handle, at }` and `NameField { chat, at }` (12), `Transcript { chat, helper }`, with a helper for its pane (13), the lines `PlanLine`, `AnswersLine`,
  `UnansweredLine` and `EndLine` (14), `AgentMenu`, `AccountMenu { chat, handle }` and `ModelMenu { handle, chosen, on_choose }` (16), `ApprovalRow` (18), `QuestionCard` (19), `Changes { chat, file,
  proposed }` and `File` (21), `Helpers`, `Tasks` and `HelperTask { from, text }` (22).
- `command_line.rs`, finished: `written(command, arguments)` makes the one line that a person sees and changes, and `taken_apart(line)` gives the same command and arguments again (tasks 26 and 27).
- A menu belongs to a `ui::menu::Handle`, made in `create` by whoever has its button: `handle.on(button)` opens it, `ui::menu::menu(&handle)` is the menu. Then the page behind it hears no key.

**What the runner says besides**, in `crates/link`: `Ask::Folder(path)` and `Reply::Folder`, whether a folder is `Ordinary`, a `Drive` or `Home`; `ServerStatus::signed_in`; `FailureKind::Picture(n)`,
which picture of a message cannot be sent; `settings::deepseek()`, its name and address, which the core uses as well. The runner says all of this since task 8. `Change::RemoveProject` says of itself
that what runs in the chats of the project is stopped. `simpleharness-practice` is a runner whose agents do what the first word of a message says (task 9); the words are in `.claude/agents/tester.md`.

**Tests** are one program for each crate, `tests/all/`, where each task has files of its own. Those that no task of yours names stay green: in `ui` those of the ground and of wave 1, in the app
`stage`, `keys`, `presses`, `look`, `place`, `who`, `outside`, `busy`, `command_line`, `known`, `story` and `icon`, and those of the handbook.

- `screen.rs` of `ui`: `Screen::of((width, height), |ctx| ..)`, which nobody sees, shows a component on a panel. In the app `support/screen.rs` puts the stage behind it: `Screen::on(&stage)` is the
  whole window, `Screen::of(&stage, (width, height), |ctx| ..)` one part. `until(..)`, `awaits("text")`, `settle()`, `wait(..)`; `shows("text")`, `text(id)`, `value(id)`, `label(id)`, `said(id,
  "a11y_..")`, `bounds(id)`, `focus()`, `ids("chat-")`, `outline()`; `click(id)`, which goes to what is on top there, `hover`, `right_click`, `scroll`, `write("..")`, `key("Ctrl+Enter")`,
  `hold("Enter", 5)`, `copied()`, `paste(..)`, `drop_files(..)`, `resize(..)`; `renders(|screen| ..)`, which counts what renders until nothing goes on any more, news too; `picture("..")`.
- A screen begins in the light theme with one word: `Screen::in_theme(Theme::Light, ..)` in the tests of `ui`, `Screen::on(light(&stage))` in those of the app. After `hold_still()` it moves only when
  a test says so: `after(time)` moves what is animated, `drawn()` gives what is painted then, `lasts(MotionDuration::Fast)` says how long a movement takes, `rest()` lets all of them end and
  `reduce_motion()` takes them away. `wait(..)` moves the timers as well, for a tip for example. `picture` is refused on a still screen, because taking one lets time pass. `hold_down(id)` presses and
  holds.
- Nothing is waited for by the clock. `settle()` waits until all that was asked is answered or held, all news are there and what the window gathers is shown, however busy the computer is, and
  `until(..)` until what came with it is drawn as well. `in_view(id)` says whether one sees something without scrolling, while `shows` and `text` also find what is scrolled away. `sticks_out_of(id)`
  names what stands out of its place.
- `support/stage.rs`: `Stage`, a runner for tests behind the real link, with a world in memory that it keeps as the real one would: a message begins a turn, an answer goes on with it, a change of the
  settings is told, and what the runner refuses is refused with its sentence. `Stage::drawn()` has the world of the drawings, `Stage::new()` nobody has used yet. `stage.asked(..)` says what the window
  has asked, `answers` and `refuses` lay down what it gets. `holds(..)` does nothing of an ask until it is let go, `holds_replies(..)` does it and keeps the answer back, `holds_news()` keeps all news
  back. If a chat is stopped while a message to it is held, the message is refused if it has pictures; any other goes into the chat and is stopped there, and so is a held `TryAgain`. If its project is
  removed meanwhile, both are refused. `stage.change(|world| ..)` and `stage.chat(CSV, |chat| ..)` let something happen, and `chat.text(..)`, `chat.calls(..)`, `chat.asks(..)`, `chat.ends(..)` play
  the agent. What is told of a chat's row comes after the answer, and twice when a turn begins or ends: at once, and with a newer time and perhaps another title once it is saved. For a question or a
  command it comes once, for a question with the old time.
- `crash()` and `reach(..)` take the runner away: turns, helpers and questions end as interrupted, commands are gone, and what was asked before is never answered. `crash_losing(chat, after)` also
  loses the end of a chat, so that the window hears `Back`. `cut()` cuts only the line while the runner works on, and `line()` is a second window.
- A server stays `Connecting` until a test says `world.connects(name)` or `world.server(name, state)`, and `world.tools` has what it gets; after `signs_in` it connects by itself. A new account with
  its own folder is signed out until `signs_in`. `world.folders` lays down what a folder is.
- `picks(path)` stands in for the system's dialog for folders, `picks_pictures(..)` for the one for pictures, `shown()` for the browser, `at(..)` sets the clock and `wait(..)` moves it on, and with it
  `clock.after` and the timers of lurq. `stage.desk()` is a window without a screen, for what is only known.
- `support/scene.rs`: the world of the drawings. The projects ferry-times, photo-sorter and notes-site with their chats, the accounts, the servers, the chat "Last CSV row missing" at every stage
  (`csv(Far::Asked)`), pictures.
- `python scripts/dev.py picture <filter>` runs the tests whose name holds the filter and lets `picture` write `target/pictures/<name>.png` in the theme that is set and `<name>-light.png` in the other
  one, in the size of the screen. In an ordinary run `picture` does nothing. A picture is named like its frame: `picture("approval-needed")`.
- The frames as they are drawn, for comparison: `E:/projects/simpleharness/target/frames/<name>.png`, those of `Components` as `components-<group>.png`. They are written anew before each wave.

**The rest.** `python scripts/dev.py open` opens the window as the person uses it, with their own agents and chats. It copies the programs into `target/open` and starts them there, so that a window or
a runner that stays open keeps nobody from building. Both crates have all of the workspace's crates that they need in their `Cargo.toml`: `ui` jiff, pulldown-cmark as lurq has it, serde_json, tokio
and url; the app futures-util, serde, serde_json, tokio, tokio-util, tracing, url, windows-sys, and for its tests tempfile. They draw and write pictures with lurq alone; the crate `image` is only in
the core. The window has 8 MB of stack, and so has a test under `dev.py test`. The reader in `.claude/workflows/build-module.js` lists all tasks that are not merged, also those a run leaves alone, so
that a wave is not taken for the whole module.

## For every task

- **Your files** are named in your task, are there already and have their `mod` lines. Change no others; this goes before what your own instructions say about other files. More files go into a folder
  that is named after the one they belong to: `chat/approval/` for `chat/approval.rs`. A name without its crate belongs to the crate named before it. What your task does not name is not yours: the
  ground, and also what an earlier wave has built, such as `rows.rs`, `menu.rs`, `dialog.rs` and `step.rs` of `ui` with their pages, `known/` and `story/`; everywhere `Cargo.toml` and `lib.rs`. If it
  lacks something, build all that can be built without it and say in the report what is missing. Stop only if nothing useful is left.
- **A component is defined in `ui`**, each one that is on the page `Components` of the design, also if only your screen uses it. It takes plain data, shows it and says what was pressed. The app asks
  the runner, fills the components with what it says and has no look of its own: no colour, no size and no distance is chosen there but the places of the components.
- **Its page in the handbook is yours too.** Every component stands there by its name in the code, in each state that is drawn, with what the drawings have in it. What only the pointer or the keyboard
  brings about is not imitated, for the handbook is live; a test puts the pointer there. Lay the picture of the page beside `components-<group>.png`, dark and light.
- **The drawing decides how it looks**, `PLAN.md` how it behaves. The design is in the main checkout, `E:/projects/simpleharness/designs/harness.pen`, and is only read: `Get`, `Print`,
  `TakeScreenshot`. Take sizes and distances from it with `Get` and not from a picture by eye. What neither of them says is done as in the desktop apps of Claude Code and Codex, small and quiet, and
  named in your report.
- **Colours, type, distances and corners** come from the roles of the theme. Nothing of that is written down twice, and both themes work.
- **The symbol of an agent** is what `words::agent_symbol` names, everywhere. It is the logo of its maker in its own colours.
- **What a person reads comes from i18n** and never stands in the code (task 49): it is a text in `i18n/en/<file>.json` of the crate, a file that is there already, and is asked for with
  `Words::of(ctx)`. A sentence is one text with places for what changes in it and is never put together from pieces, for another language has another order. What has a number goes through `t_count`.
  Names, labels for those who cannot see, hints and what stands in an empty field are texts as well. What a model, a log or a test reads stays in the code, and so do the labels of the handbook. Tasks
  that began before 49 was merged, 13, 14, 17, 18, 19 and 38 to 48, may still have their texts in the code: that is no fault of theirs, for 51 and 52 take them out.
- **The words** are those of the drawing, also where the runner has a sentence of its own for the same. A chat is called what `words::chat_name` says, everywhere.
- **Every control has an `.id("..")`**: what it does, `send`, `allow`, `deny`; and with what it belongs to if there are several, `chat-12`, `remove-server-github`. A test and a person who cannot see
  find it by that and by its label.
- **The keyboard is enough.** Tab goes through everything in the order one reads it, Enter and Space press, Esc closes the topmost thing, and after that the focus is where it was. One sees where it
  is.
- **A key in lurq reaches the handlers of all elements**, from the root down, wherever the focus is. One that counts on the whole page goes through `keys::on_page(..)`. Any other handler looks at
  `focus_within` first, such as Esc in a card. Whoever acts on a key stops it and prevents what it does by itself, and does nothing with one that is held (`desk.keys.is_held()`), except where it moves
  or writes.
- **Long and strange content**: a chat's name of 200 letters, a path of 250, a command of 4,000, a project without chats, a hundred of whatever is a list, right-to-left letters.
- **What the runner refuses** is read where the person acted: in the dialog, in the row, else in `chat.refused`. What the runner tells is a `Told` (task 50), of which `told.sentence` is shown until
  task 52 says it in the language of the window. That of a `Refusal` is shown as it is, every other, such as why a turn broke off or a server failed, goes through `words::sentence` first. While
  something is asked for, its button is busy and cannot be pressed again. `Errand` does both.
- **Without a runner** what needs it is dimmed and cannot be pressed. That is while `known.is_away()` holds: in the first second (`Starting`) nothing changes on the screen, so `is_there()` does not
  decide it. The sidebar and the details are dimmed as a whole by `frame.rs` (task 10), the settings by `settings.rs` (23). Nothing in them is dimmed for this reason once more, or it would be nearly
  gone.
- **What comes from a disk, a model or a server is in the hands of strangers.** A path, a branch, a command, a name, the address of a link, the text of a file, the code in a reply, what a tool was
  sent and gave back: it goes through `visible::written_out` before it is shown, unless the runner sends it written out. Of a text of several lines each line goes through it by itself, without its
  line end. What a copy button copies is what stands there. Nothing of a stranger is ever opened or loaded by itself. A key that is typed goes into one `Typed` and is gone from the window once it is
  sent.
- **Render only what changed**: the rules of `lurq-app-code`, and its checklist at the end. `Screen::renders` counts, so a test can prove it.
- **Tests** go into the test files named, without a window: those of `ui` on its `Screen`, those of the app on the stage. Their names begin like the file, `approvals_...`, so that `python
  scripts/dev.py test approvals` runs just them. Each line of "Done when" has one, as far as a test can tell.
- **Pictures**: for each of your frames one test calls `picture` with its name, and before that waits until everything is there that it is to show. Look at yours and at the drawn one side by side
  before you are done, dark and light, and say in the report what is still different. What another task of your wave or a later one builds looks plain or is missing in yours: that is no fault.
- **The computer belongs to a person who works on it.** Do not open the window, do not take the focus, do not touch their chats, sign-ins, keys or files. No agent of theirs is started and nothing is
  sent anywhere.
- A fault in lurq is not worked around: report it with the smallest example that shows it, and do the rest.
- Ask nobody. Decide as a careful person would, and name it in your report.

What is good to know of lurq 0.89, whose source is in `E:/Tools/rust/cargo/registry/src/index.crates.io-1949cf8c6b5b557f/lurq-0.89.0/`: the controls in `src/ui/`, the elements in `src/components/`,
how they are used in `examples/` and `tests/`.

- Handlers of keys and presses are set on a `Row`, a `Column` or a `Button`, before it becomes an `Element`; an `Element` takes `.id`, `.key` and `.class` only. An icon button gets its tooltip by
  `.mount(ctx)`.
- An `Element` is not `Sync`. A closure that has to be, such as the one that draws an entry of a `VirtualizedList`, declares a component: `Element::component::<C>(props)`.
- A `Text` ignores its padding: it needs a `Row` or a `Column` around it. That is a fault of lurq.
- What scrolls needs a height, `controls::scroll(..).height(Dimension::Pct(100.0))`: without one it is as high as what is in it, and nothing scrolls. If nothing in it is a stop of Tab, it needs
  `.label(..)` too, or no key ever scrolls it.
- A text is cut with `TextOverflow::{Elipsis, ElipsisStart, ElipsisMiddle}`, spelled so. `ui::rows::cut` does it, with the whole text while the pointer rests on it.
- A signal tells its readers of every write, also of one that changes nothing. News of the runner come from another thread, so a picture can be drawn between two writes: what must never be seen apart
  is one signal.
- A field that a task empties or fills is locked meanwhile, so that nobody can write in it: what they wrote would go with what was there.
- `Desk::of(ctx)` belongs into `create`. So does everything that `ctx` makes: a `Handle`, an `Errand`, an effect, a timer.
- `expect` is allowed where something cannot be otherwise and says why; `unwrap`, `todo!` and `dbg!` do not pass `check`, except `unwrap` in tests.

## Tasks

| # | Wave | Task | Agent | State |
|---|---|---|---|---|
| 1 | 1 | The connection to the runner | connection | merged |
| 2 | 1 | A chat as it is shown | story | merged |
| 3 | 1 | Controls | controls | merged |
| 4 | 1 | Rows, menus and dialogs | menus | merged |
| 5 | 1 | Code, changes and output | code | merged |
| 6 | 1 | Replies, links and copying | replies | merged |
| 7 | 1 | The parts of a chat | parts | merged |
| 8 | 1 | What the runner does not say yet | folders | merged |
| 9 | 1 | Agents to practise with | practice | merged |
| 10 | 2 | The frame of the window | frame | merged |
| 11 | 2 | Projects and their chats | sidebar | merged |
| 12 | 2 | Search, and the menu of a chat | search | merged |
| 13 | 2 | What is said and done | transcript | merged |
| 14 | 2 | Plans, answers, and how a turn ends | ends | merged |
| 15 | 2 | Writing a message | message-box | merged |
| 16 | 2 | Choosing who answers | agent-menu | merged |
| 17 | 2 | Project, mode and servers under the message box | under-box | merged |
| 18 | 2 | Approvals | approvals | merged |
| 19 | 2 | Questions of an agent | questions | merged |
| 20 | 3 | The details beside a chat | details | merged |
| 21 | 2 | Panes, changes and files | panes | merged |
| 22 | 3 | Helpers and background tasks | helpers | merged |
| 23 | 3 | Settings: general and projects | settings | merged |
| 24 | 3 | Settings: agents and their accounts | agents | merged |
| 25 | 3 | Adding accounts and APIs | accounts | merged |
| 26 | 3 | Settings: MCP servers | servers | merged |
| 27 | 3 | Adding and changing a server | server-form | merged |
| 28 | 3 | Without a runner, and closing | closing | merged |
| 29 | 4 | Put together, and tried with a real runner | whole | merged |
| 30 | 4 | The chat as it is drawn | drawn-chat | merged |
| 31 | 4 | Panes and settings as they are drawn | drawn-rest | merged |
| 32 | 5 | Nothing renders for nothing | quick | merged |
| 33 | 1 | The message box and the row under it | box | merged |
| 34 | 1 | The row of an approval | approval-row | merged |
| 35 | 1 | Several questions on one card | question-round | merged |
| 36 | 1 | Symbols from one place | symbols | merged |
| 37 | 1 | One screen for what moves | test-screens | merged |
| 38 | 1 | Order, selection and large numbers | small-faults | merged |
| 39 | 1 | Quicker checks and tests | quick-tests | merged |
| 40 | 1 | As it is drawn | as-drawn | merged |
| 41 | 1 | Title bar, sidebars and search | bars | merged |
| 42 | 1 | The last parts of a chat | last-parts | merged |
| 43 | 1 | Details and panes | details-parts | merged |
| 44 | 1 | Accounts, servers, names and values | settings-parts | merged |
| 45 | 1 | What two screens share | shared | merged |
| 46 | 1 | A picture over the window | picture-over | merged |
| 47 | 1 | Code in the colours of its language | code-colours | merged |
| 48 | 1 | What a link says under the pointer | link-hint | merged |
| 49 | 1 | Words from i18n | i18n | merged |
| 50 | 1 | What the runner tells, as data | told | merged |
| 51 | 1 | The words of the components | words-ui | merged |
| 52 | 3 | The words of the app | words-app | merged |
| 53 | 1 | Small faults, once more | left-faults | merged |
| 54 | 1 | Saved before the runner goes | saved-end | merged |
| 55 | 1 | Tests that do not mind a busy computer | steady-tests | merged |
| 56 | 4 | What the reviews have left | last-faults | merged |
| 57 | 4 | What the first try has found: new chats, sidebar, sentences | tried-chats | merged |
| 58 | 4 | What the first try has found: the settings | tried-settings | merged |
| 59 | 4 | What the first try has found: the chat | tried-talk | merged |
| 60 | 5 | What is left of the small points | small-points | merged |
| 61 | 5 | The words of a reply as they are written | words-as-written | merged |
| 62 | 5 | What the plan promises | promises | merged |
| 63 | 5 | Scrolling with the wheel held down | wheel-held | merged |
| 64 | 5 | What the second try has found: the settings | tried-settings | merged |
| 65 | 5 | What the second try has found: the sidebar, the menus and the message box | tried-rest | merged |
| 66 | 6 | Time and copy under messages | under-messages | merged |
| 67 | 6 | The runner goes back in a chat, and begins one from another | goes-back | merged |
| 68 | 7 | Edit a message, and a new chat from here | edit-and-fork | merged |
| 69 | 7 | Going back to before a message, with the files | back-with-files | merged |
| 70 | 6 | What the second try has found: writing, choosing and answering | tried-writing | merged |
| 71 | 6 | What the second try has found: steps, panes and times | tried-steps | merged |
| 72 | 6 | Replies as the models write them | as-models-write | merged |
| 73 | 6 | The line around the window goes round its corners | round-corners | merged |
| 74 | 6 | The row under a message shows only under the pointer, and fades | row-on-hover | merged |
| 75 | 6 | Every control shows the hand, and the message box the text cursor only where one writes | right-cursor | merged |
| 76 | 9 | The last small things | last-things | merged |
| 77 | 7 | The runner knows how much of an account is used | usage-asked | merged |
| 78 | 7 | The card, the rows and the menu lines of usage | usage-parts | merged |
| 79 | 8 | Usage in the window | usage-shown | merged |
| 80 | 7 | More room between a message and its row | row-gap | merged |

### 1. The connection to the runner

- **Goal.** The window knows what the runner knows, asks it, and gets over it when the runner goes.
- **Files.** `crates/app/src/known/connection.rs`, `known/chats.rs`, `known/accounts.rs`, `known/remembered.rs`; tests `known.rs`.
- **Given.** `known.rs`; `crates/link/src/window.rs`, `runner.rs`, `messages.rs`; "Window and runner" in `PLAN.md`; "What happens in a chat", "Accounts" and "Projects" under "For step 3" in
  `modules/finish-core.md`. `crates/core/src/bin/prove/window.rs` does the same without a picture. The `Story` of the ground is enough to test with. The four files do the simple case already; what is
  below goes beyond it.
- **Done when.**
  - It reaches the runner, follows (`Ask::Follow`), and is `There` when it knows the chats. What the runner tells, such as `News::Limits`, changes its own signal and no other, and nothing is written
    that is as it was.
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
    message is taken the chat is not among `chats`. While the runner prepares its pictures the message can be taken back (`Ask::Stop`), and then counts as refused, without a sentence. One without
    pictures is in the chat by then: its turn ends as stopped, and nothing comes back into the message box.
  - A message in an archived chat, and trying again there, bring the chat back first: no agent works where nobody sees it.
  - `standing` and `models` are asked for when somebody first wants to see them, and again when the key, the address or the sign-in of the account has changed and after a turn that broke off because
    of it. Two who want the same ask once.
  - `signing_in` has what this window waits for (`Ask::{SignIn, CancelSignIn, SignInToServer, CancelSignInToServer}`), and nothing of it after a cancel, an end or a lost runner. An account that is
    only tried is in no list. It is removed when it is refused or given up, and with the next start if the window ended meanwhile.
  - `surroundings` (`Ask::Surroundings`) are asked for when a chat is opened, when a turn in it ends, and when the window comes to the front (`places.in_front()`).
  - `remembered().seen` has what the person saw of a chat last: it goes on with every newer `changed` while the chat is shown and the window is in front, and stays where it was while it is not. The
    end of a turn is told twice, at once and again with a newer `changed` once it is saved, and gives the chat on the screen no blue dot. `used` has what a message went with once it was taken.
  - What is remembered is saved (`Ask::Remember`) at most once a second, and what is left when the window closes by `remembered::save`, for which it waits half a second. It is read (`Ask::Remembered`)
    before the first page is shown. It stays below 64 KB: the longest of the unsent texts are left out first, then what was used longest ago. One that cannot be read counts as none. The page is among
    it; if its chat or its project is gone meanwhile, the window begins with a new chat. So are the sidebar, the details and the pinned panes, which are in `side`.
  - The text that was written and not sent, in each chat and in a new one, is in the `draft` again after the next start. Its pictures are not.
  - Nothing that a window has begun goes on once the window is gone, also while its runner is `Gone`. What is asked goes through `known.spawn`, so that the last of it still arrives.
  - Whatever two threads change is a `Truth`, and a test does both at once, a thousand times, and nothing is lost. In the ground these are not yet, and in each of them the older one can be the last to
    write:
    - What a chat shows, which is `lines`, `asked`, `helpers`, `context`, `answers` and `opening` together with its story. `come` in `known/chats.rs` runs when `Ask::Open` is answered and when
      news of the chat arrive, and writes these signals after it has let go of the lock. A question that has just come is then not shown, and an agent that waits says nothing more that would correct
      it. The test has the answer to `Open` against `News::Next`.
    - `listed` and `project` of an open chat, together with `chats`. `find_or_make` can put an older one over what `told` has just written.
    - The settings with the accounts that are only tried. `publish` in `known/accounts.rs` is called by the news, by `try_account` and by `keep`. An account that was just kept is then missing from
      every list. The test has `keep` against `News::Settings`.
    - `signing_in`, in `change_signing_in`.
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
  - Steps that only read and stand next to one another become one step, "Explored 17 files, 3 searches", which counts each file once and has them in it (`Opens::Steps`, `Key::Several`). A text or
    another step ends it. One that failed stays in it and is counted, and does not turn the line orange. A picture that was read is a step of its own that opens it.
  - An edit has the name of its file and its lines, several files their number and the sum. It has them when the change comes before its step, after the end of a stopped turn, or from a helper.
  - A command stands in one line, with its time and the tests that passed or failed if its output says so in the way of cargo, pytest, Jest, Vitest or `dotnet test`; else with its exit code if that is
    not 0. A command that went on in the background, or was begun there, says so. A task belongs to the last step with its call, for these ids are unique only within a turn.
  - Pieces of a text are joined until something else stands between them that is shown. `Context` is not shown.
  - A helper has a list of its own with its task (`Says::Task`), its steps and its answer. In the chat there is one line, "Delegated tests to DeepSeek", with its changes and its time.
  - The plan is the last line while its turn goes on, and afterwards stands where it was last changed. One that was refused is not the plan. At which step the agent stopped can be told.
  - Answered questions stand in one line for each call, with what was answered to each. Open questions come in the order they were asked, each with its number, and one that is answered or withdrawn is
    not among them.
  - A turn that broke off has its reason, its account and what mends it. Only the last turn of a chat can be tried again; with the next message or try it cannot any more.
  - `Retry` stands until the next step.
  - The context has for each agent how much it holds, with which account and model, and how much fits if the agent has said so itself.
  - `Back` takes lines away again. The same entries in other pieces, or a second time from the beginning, give the same lines with the same keys.
  - A line that is as it was is the same `Arc` as before. One more entry behind 10,000 does not look at all of them again, and 10,000 at once take less than half a second in a debug build.
  - A call that waits for the person has no line yet, neither in the chat nor in a helper: what it wants stands above the message box. Its line comes with the answer, and its time counts from then on,
    for a command from `Task::begun`. One that was denied has not failed: its line says what was wanted, "Run cargo test --test csv_rows", with the result "denied", is grey like one that is done, and
    opens nothing.
  - A `write_file` that runs opens the text that it writes (`Opens::Written`), out of its call, as in Helper Open. Once it is done it opens the pane for changes.
- **Not here.** How it looks, the lines of a diff, asking the runner.

### 3. Controls

- **Goal.** lurq's own controls look like the group `Controls` on the page `Components`, so that every other task can take them as they are.
- **Files.** `crates/ui/src/controls.rs`, `theme/controls.rs`; `crates/handbook/src/pages/controls.rs`; tests `crates/ui/tests/all/controls.rs`.
- **Given.** The group `Controls` of `Components`; `Typography`, `Spacing and Sizes` and `Colours` of `Foundations`; `theme.rs`. In lurq `ui::{Button, Switch, SegmentedControl, Input, PasswordInput,
  Textarea, Field, Tooltip, Spinner, ScrollArea}`, and `ui/recipe.rs` and `ui/theme.rs` for how a theme changes them.
- **Done when.**
  - Button in its three kinds and two sizes, Icon Button, Menu Button in its two sizes, Switch, Segments, Text Input, Rename Input with the refusal below it, Field and a text field that grows from one
    line to a given number: each in every state that is drawn, and pressed and read-only as well.
  - `Rename` gets `beside: bool`: then only its edge is orange, and whoever has the field shows the sentence beside it, as in the last Account Row of `Components`. The field for a secret has the lock
    of Add Account With a Key at its end, and no button that shows what was typed.
  - What a control looks like under the pointer, with the focus, while it is busy and when it cannot be used is drawn there too. The tooltip is not: it fits the rest, quiet and small. The scrollbar is
    the one of the frame Scrolled Up.
  - The user asked for it on seeing the handbook: when another segment is chosen, the mark slides to it. lurq does that by itself, in the fast time of its theme, once the control is mounted
    (`SegmentedControlPart::Thumb`). So `segments` takes `ctx` first and gives the mounted element, and its callers in the handbook, `frame.rs` as well, are changed with it. A test sees the mark
    halfway between the two and then at the new one. With the reduced motion of Windows it is there at once.
  - The other functions of `controls.rs` keep their arguments. Whoever needs a button writes no style.
  - A busy button keeps its width, says to a screen reader that it is busy, and cannot be pressed.
  - Heights, paddings, sizes of type and corners are those of the drawing, measured there with `Get` and held by tests.
  - Seen in the handbook as it is now: an Icon Button whose pane is on the screen (`ON`) looks like any other.
  - The handbook shows all of them, in the order of the drawing.
- **Not here.** Menus and dialogs (task 4), code (5), the round button that leads to the end of a chat (7).

### 4. Rows, menus and dialogs

- **Goal.** What lists, menus, dialogs and pages of settings are made of.
- **Files.** `crates/ui/src/rows.rs`, `menu.rs`, `dialog.rs`, `page.rs`, `theme/menus.rs`, `theme/dialogs.rs`; `crates/handbook/src/pages/rows.rs`, `pages/menus.rs`, `pages/dialogs.rs`,
  `pages/settings.rs`; tests `crates/ui/tests/all/menus.rs`.
- **Given.** The group `Rows` of `Components`, and of its group `Settings` Page Heading, Section Heading, Setting Row, Dialog Heading, Choice Row and Dialog; the frames Agent Menu, Agent Menu Account,
  Mode Menu, Servers Menu, Project Menu, Agents Account Menu, Add Server More Options, Closing While Working. In lurq `ui::{Menu, MenuItem, MenuKeys, Dialog}`.
- **Done when.**
  - All of these parts are as drawn, Chat Row in its four states, Project Row folded and not, and both under the pointer with their buttons. A name that does not fit ends in "…" and is whole while the
    pointer rests on it.
  - A list that folds: it shows the first so many, then "Show more · 4", and "Show less" once opened.
  - A menu opens at its button and turns to where there is room. It has headings, dividers, symbols, a detail on the right, ticks, switches, a second menu over it, pages that open in the same space
    with a way back, and a search that keeps the focus while the arrow keys move through the entries. It is as tall as the window has room for; then only its lines scroll, while its heading, its
    search and a last line of its own, such as "Effort" or "Add project", stay in view. It has the width it is drawn with, and one with accounts or projects grows for a long name to 320 at most. A
    choice that cannot be used now says why. A long name is cut, a time never. It closes by a choice, by Esc and by a press beside it, and the focus goes back.
  - The user asked for it on seeing the handbook: a menu opens and closes with a short movement, also a second menu over it and one at the pointer. It fades in and grows a little, from about 97 %, in
    the base time of lurq's theme, whichever side it opens to, and fades out in the fast one (`PartStyle::enter` and `exit` in the recipe of `Menu`; keyframes of ours go through `Theme::set_keyframes`
    in `theme.rs`, which may be changed for that). Nothing waits for it: what fades out takes no press and no key any more, the focus is back and the page hears keys at once, and the button can open
    it again meanwhile. Pictures and tests see the menu as it is at the end, one test sees it on the way. With the reduced motion of Windows it is there and gone at once.
  - A dialog has a heading with a cross, content that scrolls while heading and buttons stay, and its buttons. Esc and the cross close it, unless it is told not to. It opens with the focus in its
    first field, and without one on its white button, which in Delete This Chat is Cancel. Enter does the main thing, except in a field of several lines and where the main thing cannot be undone. The
    focus stays in it and goes back afterwards.
  - Seen in the handbook as it is now: `menu::choice` shows neither its symbol nor its tick, for `MenuItem::content` takes the place of both in lurq, and its second line is cut off; `menu::note` and
    `menu::trouble` touch the edge, for a `Text` ignores its padding; a row of the sidebar is `Raised2` under the pointer, where the drawing has `Panel`; a dialog has no cross; Delete This Chat opens
    with the focus on Delete; a press on the dimmed page takes the focus out of a dialog. In the menu with a search (`model-menu`) the focus stays on the button, so that nothing is typed and the arrow
    keys do nothing until one tabs into the field; after a choice with Enter and after a press beside the menu the focus is nowhere; and what was searched for is still there at the next opening. A
    path that ends in "…" on the page Settings is not whole under the pointer.
  - The functions in these files keep their arguments, and while a menu or a dialog is open the page behind it hears no key: the test of the ground stays as it is.
  - The handbook shows all of them, in the order of the drawing. Its menus and dialogs open and can be used there. An agent in them has the symbol that `words::agent_symbol` names: `asterisk`,
    `hexagon` and `waves` are gone from the theme since the logos are in, and lurq draws an unknown name as an empty place without a word.
- **Not here.** What stands in a certain menu or dialog. Agent Page Heading, Agent Page Trouble and Typed Effort (task 16), Agent Heading, Account Row and Accounts Card (24), Server Row, Server
  Details and Built-in Tools (26), Name and Value (27).

### 5. Code, changes and output

- **Goal.** Everything that is read line by line in the type for code.
- **Files.** `crates/ui/src/code.rs`, `diff.rs`, `output.rs`; `crates/handbook/src/pages/code.rs`; tests `crates/ui/tests/all/code.rs`.
- **Given.** The group `Code` of `Components`; the frames Changes Open, Changes Many Files, File Open, Command Running, Tests Failed. `link::diff::compare`, `link::visible` and `FileChange` of `link`;
  for the output `output::Printed`, as `Following` of the app has it in its signal, and not the single piece of the same name in `link`; "The changed files" under "For step 3" in
  `modules/finish-core.md`. In lurq `VirtualizedList`.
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
  - The handbook shows all of them: a change with folded lines, a new, a deleted and a moved file, a file, and an output with colours that grows while one looks.
- **Not here.** The panes that show it (task 21). Colours for the syntax (task 47).

### 6. Replies, links and copying

- **Goal.** What an agent writes, as a person reads it.
- **Files.** `crates/ui/src/reply.rs`, `copy.rs`, `sent.rs`, `theme/text.rs`; `crates/handbook/src/pages/replies.rs`; tests `crates/ui/tests/all/replies.rs`.
- **Given.** Reply Text of `Components`; `Typography` of `Foundations`; the frames Tests Passed, Tool Call, Plan Done. In lurq `Markdown`, `MarkdownProps`.
- **Done when.**
  - A reply is Markdown: headings, lists, tables, quotes, code in the line and in blocks with a copy button. It grows piece by piece without flicker, also in the middle of a table or a block.
  - A tag outside of code is read as it was written, `Vec<String>`. lurq leaves tags out, so they are escaped before it gets the text; pulldown-cmark tells where they are.
  - Code in a reply is shown and copied written out: a command that looks different from what is pasted would run something else.
  - A link shows its address while the pointer rests on it. `http` and `https` open in the browser, a path of the project in the pane for files, and anything else does nothing: the reply says which of
    the two was pressed, and whoever shows it opens it. An address that stands in the text by itself is a link too.
  - A picture in a reply is shown as its words and is never loaded: its address could carry away what the model has read.
  - What a tool was sent and what came back (`sent.rs`) stand below each other as in Tool Call, JSON in a form one can read. Of a long one the beginning is shown with "Show more", and what the
    runner has cut says so.
  - Text can be selected and copied. The copy button says that it has copied.
  - A reply of 200 KB is there without a pause that one can feel, and a further piece of it does not build all of it again.
  - The handbook shows all of them, and a reply that grows while one looks.
- **Not here.** Where a reply stands (task 13).

### 7. The parts of a chat

- **Goal.** The parts that the chat, the pane for helpers and the question card have in common.
- **Files.** `crates/ui/src/chat.rs`, `step.rs`, `question.rs`, `plan.rs`, `notice.rs`, `picture.rs`; `crates/handbook/src/pages/chat.rs`, `pages/questions.rs`, `pages/pictures.rs`; tests
  `crates/ui/tests/all/parts.rs`.
- **Given.** The groups `Chat`, `Questions, Plans and Notices` and `Pictures` of `Components`; the types that are in these files already, which `story.rs` of the app fills; `words.rs` and `clock.rs`
  of `ui`.
- **Done when.**
  - Your Message, Byline, Step in its five states, Changes Line, To The End, Question, Question Choice, Answer, Plan Step in its four states, Notice in its four, Attached Picture in its three, Picture
    and Picture Controls are as drawn. They take plain data, and a step takes what stands below it when it is open from whoever shows it.
  - A time that runs counts by itself, once a second, and renders nothing but itself. So does "again in 8 s".
  - The whole line of a step opens it, and with the keyboard too. What it names, such as a file, is a link of its own in it.
  - A picture that cannot be read shows that. One of 8,000 x 6,000 is made smaller beside the window's thread, and a hundred of them do not fill the memory.
  - Long commands end in "…", long paths are shortened in their middle, and both are whole while the pointer rests on them.
  - The handbook shows all of them, in the order of the drawing.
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
    `stop`, end the runner that an earlier window has left there, and no other program. Whoever builds this does not run `run` itself, for it opens the window: the tests start `simpleharness-practice`
    on a data folder of their own, and the rest is tried without the window. After the merge a tester tries all three.
  - `tester.md` says how a dialog for files is answered, where an address for the browser is found, and what each of the words does.
- **Not here.** The window.

### 10. The frame of the window

- **Goal.** The title bar, what stands where, what fits, and the keys that work everywhere.
- **Files.** `crates/ui/src/title_bar.rs` with Title Bar and `crates/handbook/src/pages/title_bar.rs`, which task 41 has built, if the window needs more of them; `crates/app/src/frame.rs`,
  `frame/title_bar.rs`, `frame/room.rs`, `frame/shortcuts.rs`, `frame/size.rs`; tests `crates/ui/tests/all/title_bar.rs`, `crates/app/tests/all/frame.rs`.
- **Given.** "What the screens share" in `PLAN.md`; the group `Window` of `Components`; the frames Details, New Chat, Archived Chats, Settings General, Changes Open, Changes Open Narrow, Approval
  Edit, Chat Menu, Chat Renaming, Runner Starting Again, Runner Not Started, First Start. In lurq `ui::WindowControls` and `examples/own_title_bar.rs`. `place.rs`. `frame.rs` has the parts in their
  places already, inside lurq's `WindowChrome`, and with it the dragging, the double press, the menu of the system and the edges. `ui::window::title_bar::<Dialog>(..)` gets what `TitleBar` holds; the
  buttons of the window go beside that, with `.trailing(..)` in `frame.rs`, for in `TitleBar` they would not work behind a dialog. Each thing in `TitleBar` that can be pressed or written in is wrapped
  in `ui::window::pressable::<Dialog>(..)`: without it lurq's bar takes the press as well and begins to drag the window, and a mouse clicks nothing there. A `click` in a test does not notice that,
  `screen.click_drags(..)` does; at a dimmed control it panics, for such a press goes to nobody. What is wrapped gets narrower if it has a text and there is no room, and keeps its size if it is only a
  symbol. `start.rs` calls `size::restore(&desk)` once the window is made, and that line is yours if it needs more than the desk: `desk.window.info()` still says what held before that, a scale of 1
  among it, while `ctx.window()` and the `window.handle()` of `start.rs` say what holds now.
- **Done when.**
  - The title bar has the button for the sidebar, back and forward, the project and the name of the chat, and "archived" if it is, the buttons for changes and details, and those of the window. Folder,
    project, name and arrow are one button that opens `ChatMenu` (task 12). While `places.renaming()` names this chat in the title bar, `NameField` stands in place of the name and the arrow.
  - The buttons for changes and details are marked while what they open is on the screen, that for changes also for a proposed change (`Pane::Proposed`), which a press then closes. The one for the
    sidebar never is. The button for changes is dimmed as long as the chat has changed no file and the pane is not open, and back and forward are when they lead nowhere.
  - It can be dragged wherever no button is and never where one is (`click_drags`), a double press makes the window large, its edges resize it, and the maximize button shows the layouts of Windows.
    The side buttons of a mouse and Alt with the arrow keys go back and forward: they are one event of lurq, `on_history_back` and `on_history_forward` on the outermost column, and with an `on_page`
    for the keys besides one press would go back twice. That event is told while a dialog is open as well, so ask first. The cross asks `closing::ask(&desk)`. The buttons of the window and dragging
    work while a dialog is open as well.
  - When the window gets narrow the details go first, then the sidebar closes to its button, then a pane lies over the chat. The panel of the chat keeps 560: as soon as it would get less, what is
    beside it goes in this order, and it gets narrower only when nothing is left to go. A pane is 520 wide, and 480 once the sidebar had to go or it lies over the chat, at the right edge. When the
    window gets wide again everything is as the person had it. A pane that lies over the chat covers `side.lines()` and nothing else: what an agent asks and the message box stay free. It closes by Esc
    and by a press on the lines beside it. In a chat that has not begun there are no lines, and a pane without room beside it is not shown.
  - While `side.large()` holds, sidebar and details are put away, and the panes lie over the lines in the same way, as wide as the window. An approval is not hidden then either. In a chat that has not
    begun they get the room beside the message box that this frees. What stands in the sidebar, the details and the panes fills the room it gets from here.
  - Ctrl+N, Ctrl+K and Ctrl+comma open a new chat, the search and the settings, wherever the focus is on the page. While a dialog is open they do nothing, or what was typed there would be lost. No
    other key is taken from a text field. Nor does a key do anything where its row cannot be pressed: Ctrl+N and Ctrl+K without a project, and all three, Alt with the arrow keys and the side buttons
    of the mouse without a runner.
  - Size, position, a maximized window and an open or closed sidebar come back after the next start, on a screen that is there (`outside.is_on_a_screen`).
  - The theme changes at once when it is changed in the settings.
  - Without a runner sidebar and details are dimmed and cannot be used, as drawn, and the chat can be read. The settings and the page of the first start have no message box, so there `RunnerLine`
    (task 28) stands at the bottom of the panel: one reads there too that the runner is gone, and can press "Try again".
  - Where a chat or a new one is opened, the focus is in the message box.
  - A press on the button for the sidebar or for the details always changes what one sees. Where what it opens has no place just now, for want of room, because a pane has it or because one is large,
    the press lays it over the page at its side, until something in it is chosen, the button is pressed again, or Esc or a press beside it closes it. The details then cover `side.lines()` or a pane,
    and never what an agent asks or the message box. What `side` has of the person's wish stays as it was.
  - A new chat, by Ctrl+N and by the row in the sidebar (task 11), is `desk.new_chat()`: it begins in the project of the chat that was shown last, and only without one in the first project.
  - As long as the runner has never been there (`has_begun()` is false) the window is the one of Runner Not Started: the sidebar, dimmed, the panel with `RunnerPage` (28) in its middle, and a title
    bar without a name and without the buttons for changes and details. So far `frame.rs` shows `RunnerPage` alone.
- **Not here.** What stands in the parts. Making sidebar and panes wider by hand: nothing is drawn for it.

### 11. Projects and their chats

- **Goal.** The sidebar: all projects with their chats, what each chat is at, and adding and removing a project.
- **Files.** `crates/ui/src/sidebar.rs` with Sidebar and `crates/handbook/src/pages/sidebar.rs`, which task 41 has built, if the app needs more of them; the rows are those of task 4;
  `crates/app/src/sidebar.rs`, `projects.rs`; tests `crates/ui/tests/all/sidebar.rs`, `crates/app/tests/all/sidebar.rs`.
- **Given.** "Sidebar" and "First start" under "Window", and the text about whole drives under "Modes and trusted folders", in `PLAN.md`. The frames New Chat, Agent Working, Question, Turn
  Interrupted, Sidebar Filter, Archived Chats, Archived Chats None, Project Menu, Remove Project, Remove Project Working, Closing While Working, Project Whole User Folder, Project Whole Drive, First
  Start, Runner Not Started, Runner Starting Again. `Ask::Folder`, `Change::AddProject`; `ui::rows`; `remembered()`.
- **Done when.**
  - New chat and search with their keys, the projects in the order in which they were added, their chats with the newest first, and Settings at the bottom. Of more than ten chats of a project the
    older ones are behind "Show more". A press on a project folds it, and it is still folded after the next start.
  - Each chat has the mark that `known.mark(..)` gives: a ring while an agent works, a blue dot when it has finished and nobody has looked at it, an orange one while it waits for the person or after
    it broke off, until they have answered or looked at it. A folded project shows the most urgent of its chats' marks. The time since something happened moves on by itself.
  - The filter chooses between the chats and the archived ones, which then stand in their place, with their own heading and "Back to chats".
  - A row under the pointer or with the focus has its "…", and a project also a button for a new chat. The menu of a chat and the field for its name are those of task 12. The right press gives its
    place to `handle.open_at(point)`, which needs a button that is `.on(..)` the same handle, the "…" of the row, or nothing is shown. `with_open_menu(handle.is_open())` keeps the row marked and its
    buttons in view meanwhile.
  - The plus (`projects::add`) asks for a folder with the dialog of the system (`desk.outside`), then asks the runner what it is. A whole drive, the person's own folder or one around it brings the
    question first; "Choose another folder" goes back to the dialog. What is not drawn: a share is "the whole share" with its path, a folder around the person's own is "a folder with your whole user
    folder in it", and for trusting the headings are "Trust your whole user folder?" and "Trust the whole drive E:?". The new project is open with a new chat. A folder that is a project already is
    just opened. A folder that the runner refuses is said where the button is (`Errand`). `projects::trust` does the same for a trusted folder, with the words that `PLAN.md` gives for that; the
    settings of a project use it (task 23).
  - Removing a project asks first. The question says how many chats it has, that folder and chats stay, that its trusted folders and what its new chats start with are forgotten, and lists those in
    which something runs or waits, which is stopped then (task 8), each with `Busy::words()` beside it, the one that waits in orange as in Closing While Working. After that its chats, its new chat and
    its page in the settings are forgotten (`places.forget`), and none of its chats is shown until the folder is added again.
  - With no project the sidebar is that of First Start: "No projects yet", and only the plus and the settings can be used. As long as the runner has never been there nobody knows which projects there
    are: then it has New chat, Search and Settings and nothing between them, as in Runner Not Started.
  - One more message in a chat renders its row and no other.
- **Not here.** The search and what the menu of a chat does (task 12), the page of the first start (24).

### 12. Search, and the menu of a chat

- **Goal.** Finding a chat by its name, naming it, putting it away and deleting it.
- **Files.** `crates/ui/src/search.rs` and `crates/handbook/src/pages/search.rs`, which task 41 has built, if the app needs more of them; `crates/app/src/chats/search.rs`, `chats/menu.rs`,
  `chats/rename.rs`, `chats/delete.rs`; tests `crates/ui/tests/all/search.rs`, `crates/app/tests/all/search.rs`.
- **Given.** "Search", "Menu of a chat" and "Where the window asks" under "Window" in `PLAN.md`; `Ask::{Rename, PutAway, Delete}`, `chats()`, `places.renaming()`, `known.mark(..)`, `Busy`. The frames
  Search Chats Opened, Search Chats, Search Nothing Found, Chat Menu, Chat Renaming, Chat Renaming Refused, Delete Chat, Delete Chat Working, Archived Chats.
- **Done when.**
  - The search opens over whatever is there and has the focus. It is no dialog like the others: no heading, no cross, the page behind it is not dimmed, and Esc or a press beside it closes it
    (`ui::search`; it is closed through `desk.dialogs.close(&opened)`). Before anything is typed it shows the chats used last that are not archived, without the one that is open, so that Enter leads
    to the one before it. A long list scrolls below the field, and each chat has its mark. It finds by the words of the title and the project, whole beginnings of words first, and says so when it
    finds nothing. The arrow keys choose, Enter opens. Archived chats are found and marked, and those of a project that was removed are not found. With 5,000 chats every letter shows its result at
    once.
  - The menu is the same at the name in the title bar, behind the "…" of a row and behind a right press on it.
  - A name is changed where it stands, in `Rename` of `ui::controls`: Enter and leaving the field save it, Esc does not, and closes no pane that is open as well. If the runner refuses, the field stays
    with the sentence below it. `Rename` takes the focus and selects the name as it appears; an empty or unchanged name counts as Esc. It wants its width in pixels, 320 in the title bar, and in a row
    it gets no wider than the row; with `beside: false` the sentence stands below.
  - An archived chat leaves the sidebar and can be brought back. One in which something runs or waits cannot be archived, for nobody would see it then: "Archive" is dimmed, and beside it stands "still
    working", "waits for you" or "a command runs", in the words of this menu and not in those of `Busy::words()`. "Archive" and "Bring back" keep the menu open until the runner has answered
    (`MenuItem::keeps_open`). If it refuses, the sentence stands in the menu (`ui::menu::trouble`).
  - Deleting asks first, in words that fit what still runs there: nothing, an agent, or only a command. Enter alone does not delete.
  - After the open chat was archived or deleted the person is where they were before it (`places.forget`).
- **Not here.** Searching what was said in chats: the runner cannot do that.

### 13. What is said and done

- **Goal.** The chat itself: messages, replies and steps, from the first to the one that is being written.
- **Files.** `crates/app/src/chat.rs`, `chat/transcript.rs`, `chat/step.rs`, `chat/picture.rs`; tests `transcript.rs`.
- **Given.** "Chat" and "Command output and tool calls" under "Window" in `PLAN.md`; `lines`, `fold(..)`, `own(..)` and `opening` of `OpenChat`; `printed.rs`, `Ask::Picture`; the parts of tasks 5 to
  7. The frames Agent Working, Tests Passed, Tests Failed, Command Running, Tool Call, Autopilot, Plan Working, Scrolled Up, Pictures in a Chat, Picture Open; File Open, Helper Open, Helper Finished,
  Background Tasks Open and Changes Many Files for steps that are open or have opened a pane.
- **Done when.**
  - `chat.rs` puts together the lines, the place for what an agent asks (tasks 18 and 19), the line about the runner (28), the sentence of a refusal and the message box (15). The lines, and nothing
    else, stay in the element `side.lines()`. The column has the width of the drawing and gets narrower with the window: 720 for the lines, 760 for what stands below them, and 680 on the page of a new
    chat, which `chat/new.rs` of task 15 gives. Take them once more with `Get`. What stands in it fills it, and no other task chooses a width.
  - A chat is shown when it is `There`, and until then nothing, after a moment a quiet sign. One that is `Lost` says why.
  - Every kind of line is shown. Steps open and fold under their line, and what the person has opened or folded stays so when they come back to the chat. Open from the start are only a step that
    failed, one that brought a picture and one that is writing a file; in Command Running and Autopilot the person has opened the command. A step that opens a pane does so and is marked while that
    very pane is open (`side.shows(..)`).
  - The output of a command is asked for when it is open, and followed until the command is over or it is folded. For what is folded nothing is asked. If the runner no longer has the output, the step
    shows what the call has answered, and with `Opens::Output { task: 0, .. }` there is no command to ask for: its `answer` is shown at once. It is ten lines high at most, as in Tests Failed; a longer
    one scrolls in its box and begins at its end.
  - A file that is being written shows its text below the line, in the box for code with the numbers of its lines, of a long one the beginning, as in Helper Open.
  - Below a step that hands work over and still runs stands in one quiet line what the helper is at, "DeepSeek is writing csv_rows.rs" (Agent Working): the last running step of that helper in
    `chat.helpers`. It is `step(id, State::Done { after: None }, "").about(..)`, given to the step with `.below(..)`: with empty words the verb is left out. While the pane for helpers is open it is
    not there (Helper Open). A running step always shows its time, also where a frame has it without.
  - Whoever is at the end stays there while more comes, and the last line stands above what an agent asks. Whoever has scrolled up stays where they are and gets the round button that leads back. A
    message that is sent leads to the end. A chat that one comes back to is where it was left.
  - Pictures of a message stand above it, those that an agent has read below their step. One opens over the window (`ui::picture::over`, task 46), with the others of the same message or step beside
    it, and closes by Esc, the cross and a press beside it. A message that has only pictures gets no `chat::your_message`, or an empty bubble stands below them. In the drawing Picture Controls reach
    into the height of the title bar, where lurq lets no dialog go: they stand right below it instead.
  - Of 5,000 entries only those in view are built. A further piece of a reply renders that reply and nothing else. `Reply::grows` is true only for the last text of a turn that goes on, behind which
    only the plan can stand. When the turn ends or another line comes it has to become false, or the end of the text stays held back. `Pressed::Page(url)` goes to `desk.show(&url)`,
    `Pressed::File(path)` to `side.open(Pane::File { path })`: the path is as the agent wrote it, it can begin at the project and need not exist, and the pane says so.
  - Text can be selected and copied, over several lines if lurq can do that.
  - The same component shows the lines of a helper in its pane (`helper`), beginning with what it was told, which `HelperTask` of task 22 draws; its `from` is `works_for` of the helper. The lines say
    themselves who it is, for a `Says::Agent` stands behind `Says::Task`, so `Helper::by` is not drawn once more.
- **Not here.** Plan, answered questions, the end of a turn (task 14).

### 14. Plans, answers, and how a turn ends

- **Goal.** What stands in a chat about a plan, the questions that were answered, a model that keeps silent and a turn that broke off, with what helps then.
- **Files.** `crates/app/src/chat/plan.rs`, `chat/answers.rs`, `chat/unanswered.rs`, `chat/end.rs`; tests `ends.rs`.
- **Given.** "Plan of an agent", "A turn that broke off", "A model that does not answer" and "Answered questions" under "Window", and "Accounts", in `PLAN.md`; "Accounts" under "For step 3" in
  `modules/finish-core.md`; `chat.try_again()`, `mend(..)`, `limit(..)` and `desk.help(..)`. The frames Plan Working, Plan Done, Question Answered, Model Not Answering, Turn Failed, Turn at the Limit,
  Turn Interrupted; the group `Questions, Plans and Notices` of `Components`, which has words that no frame of the chat has.
- **Done when.**
  - A plan of more than eight steps shows the last one done, the one at work and the next three, between "Show earlier" and "Show more". When the turn is over it folds to "Plan 5 of 5 done", and
    opened it has all its steps, with the dashed circle where the agent stopped.
  - "Asked 3 questions" has each answer, or "Not answered". If the person has closed them all (`dropped`) it is "Asked 3 questions closed without an answer". It is open while the turn goes on and
    folds when it is over.
  - "No answer yet" has the attempt and when the next one comes, and does not count below nothing. When that time is over it is "No answer yet Trying again", with the attempt.
    `step::unanswered(Some(at), Some((attempt, of)))` does both.
  - The end of a turn says why in one orange row; a turn that was stopped has a grey one, "You stopped Codex here." A signed-out account has only "Codex is signed out.", for the runner's sentence also
    names a command for a terminal. A limit without a time has the runner's sentence, for an account without money ends so as well. `notice::failed(why, helps)` takes any buttons and gives them their
    look. Before "Try again" stands what mends the reason: "Sign in" begins at once, and while `sign_in_of(..)` waits, `controls::working(..)` with "Waiting for your browser" and "Cancel" stand in its
    place; "Replace key" and "Add key" open their dialog (task 25), "How to install" opens the page. After it is mended "Try again" is enough. A reason without a kind of its own, and a conversation
    that the agent no longer has, get only "Try again". Only the last turn has buttons.
  - "Try again" goes with what the message box shows and names it if that is another agent or account than before. At a limit it names the account, the model if only that is used up, and when it is
    back, and offers the next account of the same agent that is free (`known.with_account(..)`), then another agent; the message box then shows that one. Free is one that is at no limit (`limit(..)`)
    and works (`standing(..)` is `Is`): one that is signed out, not installed or still being asked is not offered. If none is free, or the limit is over, it says "Try again".
  - `chat.try_again()` does not say when it is answered: the button is busy from the press until this end is no longer that of the last turn or `chat.refused` is written. `Ask::TryAgain` is not asked
    past it, for it also brings an archived chat back.
- **Not here.** The card with which a question is answered (task 19).

### 15. Writing a message

- **Goal.** The message box with its pictures, sending and stopping, and the page of a new chat.
- **Files.** `crates/ui/src/message_box.rs` with Message Box and `crates/handbook/src/pages/message_box.rs`, which task 33 has built, and `crates/ui/src/chat.rs` with its page, if the chat needs more
  of them; `crates/app/src/chat/message_box.rs`, `chat/attached.rs`, `chat/new.rs`, `chat/refused.rs`; tests `crates/ui/tests/all/message_box.rs`, `crates/app/tests/all/message_box.rs`.
- **Given.** "Message box" and the end of "Details" under "Window" in `PLAN.md`; `draft`, `sending`, `refused`, `send()`, `stop()` and `goes_with()`; `places.message_box()`. The frames New Chat, Agent
  Working, Approval Needed, Question, File Open, Runner Starting Again, Pictures Attached, Pictures Being Prepared, Picture Refused, Refused in a Chat; the groups `Pictures` and `Questions, Plans and
  Notices` of `Components`. `desk.outside.pictures(..)`; in lurq `ClipboardImage::to_png`. `ui::message_box` with `MessageBox`, `State` and `Press` has the field that grows, all that Enter does,
  "Preparing 2 pictures" and "This model can't see pictures", with their tests. What was pasted comes as `Press::Pasted`, what was dropped as `Press::Files`, folders and files that are no pictures
  among it. `places.message_box()` itself is `MessageBox::focus`, and `Press::Stop` and `Press::TakeBack` are both `chat.stop()`. `text` is one signal for each draft; `agent` and `on_press` are made
  once, in `create`. `State::NotNow` is for no account and no runner: one can write and not send. `MessageBox::agent` mounts `AgentMenu` (task 16), and without an account the button "Add an account";
  leave `agent_picker` in that file as it is. The heading of a new chat is `chat::begins(project)` (task 42).
- **Done when.**
  - The field grows with its text and then scrolls. Enter sends and Shift+Enter makes a new line; an Enter that only ends the writing of a Japanese or Chinese word does not send, nor does one that is
    still held from choosing this chat somewhere else. Ctrl+Enter belongs to what an agent asks: here it neither sends nor makes a new line. Nothing is sent that has neither text nor picture.
  - Until the runner has taken the message it stays in the field, dimmed, and cannot be sent twice. What is typed meanwhile stays when it goes. While its pictures are prepared the box says so, and the button takes the message back.
    If it is refused, the sentence stands above the box and can be closed, and everything can be changed and sent again. A first message that is refused leaves no empty chat behind.
  - While an agent works or waits for an answer the button stops it, and Enter sends nothing, but one can go on writing. In the empty field stands "Describe a task" in a new chat, "Ask for a
    follow-up" when nothing runs, "Claude Code is working" while an agent works, "Codex waits for your answer" while an approval is open and "Answer the question above" while a question is. The name
    is that of the agent at work, and not of the one that was chosen for the next message.
  - Pictures come by the plus, by pasting and by dropping them, several at once, PNG, JPEG, GIF and WebP. Each has its small form, can be opened, and can be taken away. While the pointer rests on one
    it says which one it is and its name, "2 of 2 · timetable.jpg". The pictures of a draft have their names with them, and a pasted one has none (`Attached`, task 45). What is no picture is left out
    and the others are taken; above the box stands "timetable.pdf was left out. Only pictures can be sent: PNG, JPEG, GIF and WebP." until it is closed. "This model can't see pictures" stands there
    for an API that the person added without pictures (`images`) and for `deepseek-v4-pro`; of all others the window does not know it and says nothing. `settings::deepseek()` has `images: false` for
    all its models and does not mean it. One that the window cannot show has the crossed picture in its place, and the one that the runner did not take gets the orange edge.
  - What was written and not sent is there when one comes back to the chat, and its text after the next start of the window as well.
  - The line "2 files changed" is above the box while the details are not on the screen and the pane for changes is not open, and opens that pane. They are not on the screen either when a pane has
    their place or `side.room()` has none for them.
  - The page of a new chat puts `RunnerLine` and `Refused` above its message box and `UnderBox` below it.
  - With no account at all "Add an account" stands in place of the agent and leads to the settings, and nothing can be sent.
  - Typing renders the box and nothing else.
- **Not here.** The menus in the box and under it (tasks 16 and 17).

### 16. Choosing who answers

- **Goal.** Agent, model, effort and account for the next message.
- **Files.** `crates/ui/src/agent_menu.rs` with Agent Page Trouble and Typed Effort and `crates/handbook/src/pages/agent_menu.rs`, which task 42 has built, if the menu needs more of them; Agent Page
  Heading is `Menu::back` (task 40); `crates/app/src/chat/agent_menu.rs`, `chat/account_menu.rs`, `chat/models.rs`; tests `crates/ui/tests/all/agent_menu.rs`, `crates/app/tests/all/agent_menu.rs`.
- **Given.** "Agent menu", the menu of the account under "Message box", and how wide and tall a menu is, all under "Window", and the end of "Accounts", in `PLAN.md`; `agents()`, `models(..)`, `limit`,
  `mends`, `chosen`, `Change::AccountModel`. The frames Agent Menu, Model Search, Agent Models, Agent Menu Account, Agent Menu Effort, Agent Menu Typed Model, Agent Menu Signed Out, Agent Menu Key
  Refused, Agent Menu at the Limit, Agent Menu Model at the Limit, Account Menu; Agent Page Heading, Agent Page Trouble and Typed Effort of `Components`.
- **Done when.**
  - The button shows agent, model and effort as they go with the next message. It is `ui::message_box::agent_picker(agent, "Opus 5.6 High")`, put on your `Handle`; its file belongs to task 15. The
    menu has the three models used last (`remembered().used`, without those whose account is gone), then the agents. An agent shows its models in the same space, its account on top and the effort at
    the bottom.
  - The search covers every model of every account, those that are still being asked for as soon as they are there. With three hundred models every letter shows its result at once, and nothing found
    is "No model found".
  - What is chosen counts for the next message, also while an agent works, and is what the next chat with this account begins with. A model without efforts has none to choose, except with an API that
    the person added: there the effort is typed or left at its default (Typed Effort), whether the API lists its models or not. An effort that the new model does not know goes back to its default.
    "default" stands beside the model that chats with this account begin with (`Account::model`, else the first of the list), and on the page of an account that is not the chosen one the tick is there
    too.
  - An API that lists no models takes what one types, and offers what was typed there before. An account that does not work says why in place of its models, with what helps: "Sign in", "Replace key",
    "Add key", "How to install", else "Try again". The page asks `mends(account)` for that as well as `models(account)`, for a signed-out Claude Code and OpenRouter with a wrong key give a list all
    the same. For what one of these buttons mends the words are those of the drawing, for everything else the runner's sentence. Claude Code or Codex without any account has "Add account"
    (`Dialog::AddAccount` for this agent), DeepSeek "Add key" (`Dialog::DeepSeekKey`). While the models are asked for a quiet ring stands in their place, and the account on top can be changed. An
    account or a model at its limit says when it is back and can still be chosen.
  - The account menu under the message box has all accounts of this agent. It hangs from the handle that it is given, for the row has the button (task 17), and asks for the models of its accounts as
    it opens. Another account of the same agent keeps the model if it has it (`known.with_account(..)`). One that cannot work says "Signed out", "Key refused" or "No key" in orange, and a press on it
    does not choose it but opens the agent menu at its page, where what helps stands: which page is meant goes through `own(..)` of the chat, and `Handle::open()` opens the menu at its button. One at
    its limit says when it is back, or only "at its limit". Without any account it shows nothing, for "Add an account" stands in the message box.
  - `chat/models.rs` has the list of one account's models with its effort: a menu of its own for the page of the agents (`ModelMenu`, task 24), and the pieces of which the menu here is made.
- **Not here.** Adding an account; "Manage accounts" leads to the settings.

### 17. Project, mode and servers under the message box

- **Goal.** The row under the message box and three of its menus.
- **Files.** `crates/ui/src/under_box.rs` with Settings Row and `crates/handbook/src/pages/under_box.rs`, which task 33 has built, if the chat needs more of them; `crates/app/src/chat/under_box.rs`,
  `chat/project_menu.rs`, `chat/mode_menu.rs`, `chat/servers_menu.rs`; tests `crates/ui/tests/all/under_box.rs`, `crates/app/tests/all/under_box.rs`.
- **Given.** "Message box" under "Window" and "Modes and trusted folders" in `PLAN.md`; Settings Row of `Components`; `Ask::Mode`, `Change::SwitchServer`, `servers`. The frames New Chat, Choosing a
  Project, Mode Menu, Autopilot, Servers Menu.
- **Done when.**
  - The row has the project, the account (menu of task 16), the mode and the number of tools that are on: the built-in ones and those of every server that is on and ready. What gives way in a narrow
    window `under_box::SettingsRow` decides; you give it whole names, and the name of the account that `goes_with()` has. It draws the buttons and takes a `Handle` for each menu, made in
    `chat/under_box.rs`; the menus, that of the account among them, are mounted beside it.
  - In a new chat the project can be chosen, which only changes where it is: `places.becomes(from, ..)` changes only the place that is exactly `from`, so give it `places.now()` as it is, for at the
    first start that is `NewChat { project: None }` though the chat has the first project already; or a folder added as one (`projects::add`). In a chat that has begun it is only shown.
  - The mode changes at once and counts from the next call. In a new chat it counts from the beginning. Autopilot is orange for as long as it is on, and its description says what it means.
  - The servers menu switches servers on and off, and shows for each that is on how many tools it has, the ring while it is being connected, "Can't connect" in orange if it failed (Settings MCP
    Servers Failed), or "Sign in" (`sign_in(..)`, `Line::helps` of task 45): then a press on the line signs in and one on the switch turns it. While the browser is waited for "Cancel" stands there,
    and the tooltip says "Waiting for your browser", for which the menu has no room. The letter of a server is `rows::badge(name)`, given with `.leading(..)`; the ring stands in its place. "Manage
    servers" leads to the settings. A switch that the runner refuses goes back.
- **Not here.** The account menu (task 16).

### 18. Approvals

- **Goal.** A person sees all of what an agent wants, and allows or denies it in one row.
- **Files.** `crates/ui/src/approval.rs` with Approval and `crates/handbook/src/pages/approval.rs`, which task 34 has built, if the chat needs more of them; `crates/app/src/chat/asking.rs`,
  `chat/approval.rs`; tests `crates/ui/tests/all/approval.rs`, `crates/app/tests/all/approvals.rs`.
- **Given.** "Approval" under "Window" in `PLAN.md`; `docs/tools/approval.md`; `approval.rs` in `crates/link/src`; "What a person decides about" under "For step 3" in `modules/finish-core.md`. The
  frames Approval Needed, Approval Long Command, Approval Other Folder, Approval Server Tool, Approval Edit, Approval Web Page, Approval Web Search.
- **Done when.**
  - `asking.rs` shows the oldest open question of the chat, as an approval or as a card (task 19), and then the next.
  - Every kind of need has its words: a command, also for the background, with its shell and its folder if that is not the project's; typing into one that runs, and whether its input is closed after
    that; reading and changing files; a search; a page; a tool and a document of a server. A call with several needs shows all of them. Why a file asks although it is in the project stands beside its
    path.
  - The row grows up to half the window, then its text scrolls while the buttons stay. As long as a part is out of view a line beside the buttons says how much: "84 more lines". Many spaces or empty
    lines in a row are shown as their number, so that nothing can stand behind them unseen. `ui::approval` does all of this. Where the runner itself has left something out you give it the bytes
    (`Want::left_out_bytes`), and what is typed into a command as `About::Typed`, or its last Enter is not seen.
  - An edit opens the pane for changes by itself, "not applied yet" (`Pane::Proposed`, task 21). It can only be allowed once `side.shown()` names it, for `compare` can take seconds, and while its
    `cut` is false: as long as a line of it is cut and nobody has opened it, "a line is cut" stands beside the file (`Want::beside`). Task 21 writes `side.shown()` and is built at the same time: your
    tests write it themselves. A proposed pane closes when another chat is shown and does not come back by itself: open it again when its question is shown again. The name of the file in the row opens
    the pane again for whoever has closed it. If the change is too large to be shown, the row says so. How many lines it adds and removes comes from the pane as well (`Proposal::lines`), for the row
    compares nothing itself, and until then the name stands without numbers. Of several files the row has their number and the sum, "Edit 14 files +412 -96".
  - "Allow" and Ctrl+Enter allow once, "Deny" denies, and the arrow offers what the runner offers, in the words of the drawing: "Allow once", "Allow this command in this chat" with "Commands aren't
    sandboxed." below it, "Allow this file in this chat", "Trust this folder" with its name, "Allow create_issue in this chat", "Allow all of GitHub in this chat", "Allow this site in this chat",
    "Allow web searches in this chat", and for another tool of ours in the same way "Allow edit_file in this chat". If the runner offers nothing, only "Allow once" is there. Ctrl+Enter works wherever
    the focus is on the page (`keys::on_page`), in a pane too, but not while a dialog, the search or a menu is open. Enter stays with the message box, and the focus does not move by itself.
  - What has only just come into view cannot be allowed by a press or a key that was meant for what was there before: for half a second it takes neither, also after a change to another chat. The row
    does this and listens to Ctrl+Enter itself: give the next question the same `id` and its own `number`, and have no `on_page` of yours, or one press answers twice.
  - A helper is named: "DeepSeek, for Claude Code" (`words::asked_by`), drawn in the group `Chat` of `Components`. A question that is withdrawn goes away. If the answer does not reach the runner, the
    row stays and says so.
- **Not here.** What is allowed: the runner decides that. A reason for "Deny": none is drawn.

### 19. Questions of an agent

- **Goal.** The card on which a person answers what an agent wants to know.
- **Files.** `crates/app/src/chat/question.rs`; tests `questions.rs`.
- **Given.** "Question of an agent" under "Window" in `PLAN.md`; `docs/tools/questions.md`; `Choice`, `Picked` and `chat::Reply` in `crates/link/src`; `question.rs` of `ui` with the `Round` of task
  35: it takes the questions of the runner, `round.press(press)` ends with `End::Answered(Vec<Picked>)`, ready for the runner, or with `End::Closed`, and `round.question(..)` gives the card. Nothing
  is lost at the end, so what was refused can be sent again. The chat keeps it as `own::<Option<Round>>(Key::Entry(asked.number))`, for a `Round` is made of at least one question and has no default.
  `round.question(..)` leaves `asked_by` (`words::asked_by`), `is_busy`, `refused` and `begins` empty: fill them each time. Ctrl+Enter is heard by whoever holds the card, and not by the card. What has
  the focus loses it when the card gets busy, for lurq takes it from what is disabled: give it to the card, as `questions/to_try.rs` of the handbook does. The frames Question, Question Several,
  Question Long; the cards in the group `Questions, Plans and Notices` of `Components`.
- **Done when.**
  - One question or several one after another, "2 of 3", with the arrows and Skip. A circle takes one answer, a square several. Nothing is chosen beforehand. The own words can stand in place of an
    answer or beside it. A question without answers to choose from has only the field, with "Your answer" in it. When a helper asks, "DeepSeek, for Claude Code" stands before the question.
  - The white button is "Next", and at the last question "Answer", which sends all of them. It can be pressed once something is chosen or written here, and "Skip" only while nothing is. "Skip" at the
    last question sends the others. One that was passed over with the arrows counts as left out.
  - What was chosen and written stays when one goes back and forth, and when one looks at another chat meanwhile (`own(..)` of the chat).
  - The cross, and Esc in the card, drop all of them. Ctrl+Enter does what the white button does, and nothing while that is dimmed (`keys::on_page`); Enter makes a new line in the own words, which
    grow up to six lines. The arrow keys move between the answers, Space chooses.
  - The card takes at most half the window. Then question and answers scroll together, while the count, the cross, the own words and the buttons stay.
  - A question of 2,000 characters with four answers of 1,000 each can be read and answered in a window of 900 x 600.
  - If the answer does not reach the runner, everything stays and the card says so.
  - The card does not take the focus when it comes: whoever writes in the message box goes on there.
- **Not here.** The answered questions in the chat (task 14).

### 20. The details beside a chat

- **Goal.** The column with one card for each thing one wants to know about a chat.
- **Files.** `crates/ui/src/details.rs` with the cards of Details and `crates/handbook/src/pages/details.rs`, which task 43 has built, if the app needs more of them; `crates/app/src/side/details.rs`;
  tests `crates/ui/tests/all/details.rs`, `crates/app/tests/all/details.rs`.
- **Given.** "Details", "Instructions", "Long cards" and the table of cards under "Window" in `PLAN.md`; `surroundings`, `files`, `context`, `helpers`, `tasks`, `servers`. The frames Details, Details
  States, Context Numbers, Asking for Instructions.
- **Done when.**
  - Six cards: Environment, Changes, Context, Helpers, Background tasks, MCP servers. Each is there only when it has something to show, and opens what the table says; the branch opens nothing.
    Background tasks has only those of `tasks` with `background`, for the others stand in the chat.
  - Helpers, tasks and servers show three entries, those first that run, failed or need the person.
  - Context is how full the conversation of the agent is that the message box shows. How much fits comes from the agent itself, else from the list of the account's models. It is orange from 90 percent
    on, and is left out until both numbers are known. Opened it has the numbers of each agent, and for one whose size is not known only what it holds, "93k".
  - Instructions names the first file of `instructions`, which can be a `CLAUDE.md`, and opens it; if there are more it says how many, and the tooltip names them. Once the runner has said that there
    are none, "Add" stands there: it writes the request of Asking for Instructions into the message box, behind what stands there and not a second time while it still does, puts the focus there and
    sends nothing.
  - A server that wants a sign-in or has failed can be helped from here: "Sign in" (`sign_in(..)`), "Reconnect".
  - Something that changes in one card renders that card.
- **Not here.** When the column is shown (task 10).

### 21. Panes, changes and files

- **Goal.** The frame that all panes have, and the panes for changed files and for one file.
- **Files.** `crates/ui/src/pane.rs` with Pane Heading and `crates/handbook/src/pages/pane.rs`, which task 43 has built, if the app needs more of them; `crates/app/src/side/panes.rs`,
  `side/changes.rs`, `side/file.rs`; tests `crates/ui/tests/all/pane.rs`, `crates/app/tests/all/panes.rs`.
- **Given.** "Panes" and the table of panes under "Window" in `PLAN.md`; Pane Heading of `Components`; `desk.side`; `files`; `Ask::{FileChange, File}`; the parts of task 5. The frames Changes Open,
  Changes Many Files, Changes Open Narrow, File Open, Approval Edit.
- **Done when.**
  - A pane has its heading with what is in it, the pin, the button that makes it as large as the window allows and back (`side.enlarge(..)`, the rest is done by `frame.rs`), and the cross. A second
    pane opens in place of the first, or below it if that is pinned. Pins are there again after the next start. A proposed change goes with its question, so its pin is dimmed.
  - The heading of the panes of task 22 is drawn here too: "Helpers" and "Background tasks", each with "1 running", or "1 finished" if none runs, as in Helper Open, Helper Finished and Background
    Tasks Open. It counts `helpers`, and those of `tasks` with `background`.
  - What a pane has several of is a list on top, six and then "Show more". If the chosen one is among those hidden there, the list is open from the start and scrolled to it. The chosen one is below.
    The list and what is below scroll on their own.
  - Changes: every file with its folder, who changed it last and its lines, moved and deleted ones as such. The chosen one follows while an agent goes on changing it: it is asked for anew whenever a
    step of the chat or of a helper is over, for `files` tells nothing if a file is changed again and its counts stay the same. One that is as it was again says so. Where nothing was changed yet, as
    with a pinned pane in a new chat, it says "No changes yet".
  - What an approval proposes is shown the same way (`Changes` with `proposed`), marked "not applied yet". Its list is not folded, and files with something `Special` or with a line that is cut stand
    first: the approval waits until each cut line has been opened by a press, which `Diff` lets one do in a proposed change. Once the list and the change of the first file are on the screen,
    `side.shown()` says so, with how many lines all of it adds and removes (`Proposal::lines`), which the runner does not tell and the pane counts while it compares, and whether a line in any of them
    is cut that nobody has opened (`has_cut()` of `diff::Shown`, one for each file, made in `create`). It goes when the question is answered.
  - A file is shown with the numbers of its lines and cannot be changed. A picture is shown as one. Of what is neither text nor picture it says what it is and how large, and of a very long file how
    much is missing. One that is gone says so. It is asked for anew when a step of the chat or of a helper is over and when the window comes to the front, and stays scrolled where it was.
- **Not here.** Helpers and background tasks (task 22), which stand in the same frame.

### 22. Helpers and background tasks

- **Goal.** The panes in which one follows a helper and a command that runs on.
- **Files.** `crates/ui/src/helper_task.rs` with Helper Task and `crates/handbook/src/pages/helper_task.rs`, which task 43 has built, if the app needs more of them; `crates/app/src/side/helpers.rs`,
  `side/tasks.rs`; tests `crates/ui/tests/all/helper_task.rs`, `crates/app/tests/all/helpers.rs`.
- **Given.** "Panes" and "Long cards" under "Window" and "Background tasks" in `PLAN.md`; Helper Task of `Components`; `helpers`, `tasks`; `printed.rs` of the app, `Ask::{StopHelper, StopTask}`;
  `Transcript` with a `helper` (task 13), which is empty until that is merged. The frames Helper Open, Helper Finished, Background Tasks Open.
- **Done when.**
  - Helpers: a list with the name, who works for whom, the time and "Stop" while it works. One that failed has "Failed" in orange in place of its time, and one that was stopped "Stopped". Below it the
    task as it was given (`HelperTask`, which the lines of task 13 begin with), with "Task from Claude Code" above it, the steps and the answer, as in a chat.
  - Background tasks: a list of those with `background`, with the command, whose it is, its time or how it ended, and "Stop" while it runs. Below it the output, which is followed while it is open. A
    command that is over but has left programs behind counts as running and says so.
  - Those that run come first. The one that was opened from a step or a card is the chosen one, else the first. Both lists show six and then "Show more" (`ui::rows::folding`), and the list and what
    is below it scroll on their own, as in the pane for changes. A pinned pane is also there in a chat that has none: "No helpers yet", "Nothing runs in the background".
  - "Stop" is busy until it is over. What the runner no longer has says so.
- **Not here.** The frame of a pane with its heading (task 21).

### 23. Settings: general and projects

- **Goal.** The settings in place of the chat, with their own sidebar, and their two simple pages.
- **Files.** `crates/ui/src/settings_sidebar.rs` with Settings Sidebar and `crates/handbook/src/pages/settings_sidebar.rs`, which task 41 has built, if the app needs more of them;
  `crates/app/src/settings.rs`, `settings/general.rs`, `settings/project.rs`; tests `crates/ui/tests/all/settings_sidebar.rs`, `crates/app/tests/all/general.rs`.
- **Given.** "Settings" under "Window" and "Modes and trusted folders" in `PLAN.md`; Settings Sidebar of `Components`; `Change::{StartWith, Mode, Theme, Trust, Distrust, ProjectStartWith,
  ProjectMode}`. The frames Settings General, Settings Project, Settings Project New.
- **Done when.**
  - The sidebar has the way back to the chats, the three pages and one for each project. Back and forward go through pages of the settings too. Coming from a chat one goes back to it.
  - Every change counts at once, without a button to save. One that is refused goes back and says why.
  - What new chats start with is chosen among all accounts, for all projects or for one, where "Same as General" says what that is now.
  - A trusted folder is added with `projects::trust` (task 11), which does nothing until that is merged, and can be taken away.
  - `Settings` puts every page, also those of tasks 24 and 26, into the column of the drawing, 800 wide in the middle and narrower with the window, and lets it scroll. A page itself brings neither.
  - Without a runner all of it is dimmed and cannot be used, except "Back to chats".
- **Not here.** Agents (tasks 24 and 25) and servers (26 and 27), which are shown in the same frame.

### 24. Settings: agents and their accounts

- **Goal.** All agents with their accounts: whether each works, and what one can do about it. Also on the page of the first start.
- **Files.** `crates/ui/src/accounts.rs` with Agent Heading, Account Row and Accounts Card and `crates/handbook/src/pages/accounts.rs`, which task 44 has built, if the app needs more of them;
  `crates/app/src/settings/agents.rs`, `first_start.rs`; tests `crates/ui/tests/all/accounts.rs`, `crates/app/tests/all/agents.rs`.
- **Given.** "Accounts", "Delegation" and "First start" under "Window" in `PLAN.md`; "Accounts" under "For step 3" in `modules/finish-core.md`; Agent Heading, Account Row and Accounts Card of
  `Components`; `agents()`, `standing(..)`, `limit(..)`, `mends(..)`, `desk.help(..)`, `sign_in_of(..)`; `Change::{RenameAccount, AccountModel, MoveAccount, RemoveAccount, Delegation}`. The frames
  Settings Agents, Settings Agents First Start, Agents Account Menu, Agents Account Renaming, Remove Account, First Start. An account that waits for the browser looks like the server in Settings MCP
  Servers Signing In.
- **Done when.**
  - Every agent with its accounts in their order, each with what the runner says of it: its plan as drawn, "Max plan", and the name it is signed in with while the pointer rests on that; without a plan
    the name, without both "Signed in", for Codex "Signed in with ChatGPT", for an API "Key saved" or "No key"; that it is being asked, its limit and until when, or what is wrong. For what a button
    mends the words are those of the drawing, "Signed out", "DeepSeek doesn't accept the key", "No key" in orange where one is needed, and "Not installed" beside the agent's name in place of its
    accounts; for everything else the runner's sentence. What is wrong and long is cut, and whole while the pointer rests on it. The version stands beside the agent as soon as one of its accounts has
    said it, and else is left out, unlike in Settings Agents First Start.
  - Beside it stands what helps: "How to install", "Sign in", "Replace key" or "Add key", as `PLAN.md` says. An API that works without a key says "No key" and needs nothing. While the browser is
    waited for, the row says so and can cancel it. Afterwards the row is asked again by itself. So is every account that does not work (`known.ask_again`) when this page or that of the first start is
    opened and when the window comes to the front, for an agent is installed and an API started outside the app.
  - Claude Code or Codex without any account has "No account" and "Add account" (`Dialog::AddAccount` for this agent), DeepSeek "No key yet" and "Add key" (`Dialog::DeepSeekKey`).
  - Where no button helps and no browser is waited for, the menu on the right has the model and effort that the chats of this account begin with, also for one that is at its limit or cannot be
    reached: `ModelMenu` of task 16, which is empty until that is merged.
  - The menu behind "…" renames in the row, puts first, replaces or adds the key, and removes. Removing asks first and says what goes with it. What new chats started with goes to the first account
    then, and the pages say so by themselves.
  - An API that the person added has "Edit". With its last account it is gone from the list.
  - Below the accounts stands the switch that lets agents hand work to each other.
  - The page of the first start is there as long as there is no project. It has the button that adds one, and a row for each agent, the APIs that were added among them, with what is said of its first
    account and what helps that one.
  - All accounts are asked at the same time, and a slow one does not keep the others waiting.
- **Not here.** The dialogs (task 25).

### 25. Adding accounts and APIs

- **Goal.** The dialogs with which an account or an API comes into the app, gets another key or another address.
- **Files.** `crates/app/src/settings/accounts.rs`; tests `accounts.rs`.
- **Given.** "Accounts" in `PLAN.md`; "Accounts" under "For step 3" in `modules/finish-core.md`; `NewAccount`, `Typed`, `try_account(..)`, `sign_in(..)`, `Change::{AccountKey, Api}`, `Ask::Standing`.
  The frames Add Account, Add Account Choosing an Agent, Add Account With a Key, Add Account Waiting, Add Account Failed, Add Account Key Refused, Replace Account Key, First Start, Add Another API,
  Add Another API Not Reached, Edit API.
- **Done when.**
  - An account of Claude Code or Codex is added with a sign-in in the browser. The dialog waits, can be cancelled, and says what went wrong, in the words of Add Account Failed and behind them the
    runner's sentence. It is sent with `own_folder: true`, and not with the `kind` that `agents()` gives, for that is of the first account and the runner refuses a second one like it. A sign-in that
    is no longer in `signing_in` is over but may not have succeeded, for the runner can be gone: the account is kept only once its `Standing` is good. One of an API takes a key, which is tried at
    once: "Checking".
  - What is given up or refused leaves no account behind, also when the dialog is closed in the middle, and the next try begins afresh. What was typed is still there, the key too, hidden, until the
    dialog is closed or the account is kept; this goes before what stands under "For every task".
  - "Another API" under "Agent" changes the fields within the same dialog, there and back, and keeps what was typed. `Dialog::AddApi` is this dialog with that choice made.
  - What is wrong with the name, that it is missing or that another account of this agent or another agent has it, the window finds before it asks, and it stands at the field of the name; so does what
    `try_account` refuses about it. A key that is refused is said at the field of the key in the words of Add Account Key Refused, whatever else at the field of the address, and where there is none,
    as with DeepSeek, above the buttons as in Add Account Failed. A model has to be named where the runner knows none. Another account of an API begins with the model of its first.
  - The first key of DeepSeek (`Dialog::DeepSeekKey`) makes its first account, called Main.
  - A key takes the place of the old one before it can be tried. If it is refused then, the dialog says that the old one is gone.
  - Another API has a name that no other agent has, its address, a key if it wants one, a model and whether its models can see pictures. It is added once it answers.
  - "Edit" looks first whether the runner would take the address: `http` or `https`, without a sign-in, a `?` or a `#`. For another site it says that the key is removed, or the keys if several
    accounts have one, and removes them only then. If none has a key it says nothing.
  - "Replace key" and "Add key" open the dialog for the key of an account that is there, from the settings, the menus and a chat. "Sign in" of such an account needs none.
  - A key is never shown after it was sent, is in no picture, log or signal that outlives the dialog, and is not offered to the clipboard.
- **Not here.** The list of accounts (task 24).

### 26. Settings: MCP servers

- **Goal.** All servers with what each is at and what it offers, and the built-in tools.
- **Files.** `crates/ui/src/servers.rs` with Server Row, Server Details and Built-in Tools and `crates/handbook/src/pages/servers.rs`, which task 44 has built, if the app needs more of them;
  `crates/app/src/settings/servers.rs`; tests `crates/ui/tests/all/servers.rs`, `crates/app/tests/all/servers.rs`.
- **Given.** "Your MCP servers" in `PLAN.md`; Server Row, Server Details and Built-in Tools of `Components`; `ServerStatus`, `link::tools::BUILT_IN`; `Change::{SwitchServer, RemoveServer}`,
  `Ask::{Reconnect, SignOutOfServer}`; `sign_in(..)`, `cancel(..)` and `sign_in_of(..)`. The frames Settings MCP Servers, Settings MCP Servers Failed, Settings MCP Servers Empty, Settings MCP Servers
  Signing In, Remove Server.
- **Done when.**
  - Every server with its address or command, its state and its switch. The command is written with `command_line::written`. Opened it has its tools, "Show all 18 tools", "Edit", "Remove", and "Sign
    out" where the person is signed in. "Reconnect" stands there for one that is on, and for one that failed in its row instead. Tools that the runner left out are said with the reason. One that is
    switched off has no number of tools, for the runner does not know it.
  - A server that failed has why it did in the opened row, in orange, and behind that whether it is tried again by itself or waits for the person. Below stands the end of its output with a copy
    button; a server on the web has none. What went wrong with a sign-in stands in the same place.
  - "Sign in" waits for the browser and can be cancelled. Removing asks first and says what goes with it.
  - The built-in tools stand in three groups by when they ask, from `BUILT_IN`.
  - A server that changes renders its own row.
  - In the world of the drawings GitHub has a locked header and no sign-in. For the pictures of Settings MCP Servers and Remove Server the test takes the header away and sets `signed_in`.
- **Not here.** The dialog for a server (task 27).

### 27. Adding and changing a server

- **Goal.** The dialog in which a server is described, on the web or on this computer.
- **Files.** `crates/ui/src/name_value.rs` with Name and Value and `crates/handbook/src/pages/name_value.rs`, which task 44 has built, if the app needs more of them;
  `crates/app/src/settings/server_form.rs`; tests `crates/ui/tests/all/name_value.rs`, `crates/app/tests/all/server_form.rs`.
- **Given.** "Your MCP servers" in `PLAN.md`; Name and Value of `Components`; `Server`, `Field`, `ServerForm`, `Typed`; `Change::{AddServer, ChangeServer, RemoveServer}`. The frames Add Server, Add
  Server Connecting, Add Server Refused, Add Server On This Computer, Add Server More Options, Edit Server.
- **Done when.**
  - On the web: address, headers, client ID, client secret, scopes. On this computer: the command with its arguments in one field, folder, environment variables. Both: name and the time limit for a
    call. Going from one to the other keeps what was typed.
  - `command_line.rs` takes the command apart and puts a saved one together again, so that nothing changes if nothing was typed.
  - Any number of headers or variables, each with its lock. A locked value that is saved is shown as such, can only be replaced, and is sent by the name it has. All locked values, the client secret
    among them, have to be typed again for another site (scheme, host and port), on this computer as soon as the command, one of its arguments or the folder is another one, and when the server moves
    between web and computer. The runner refuses it otherwise, and the dialog says so before it is sent. For another address of the same site they stay.
  - "Add server" adds it and waits until it is connected. From this first try on the runner has the server, and its row is in the list behind the dialog, other than drawn: "Try again" sends
    `ChangeServer`, for its own name would be taken, and giving up sends `RemoveServer`, also when the dialog is closed in the middle. One that is switched off is only saved.
  - Between a reply and the news there is no order: what `servers()` has right after the reply can be from before the change, `Connecting` may never be seen, and a second failure can have the same
    words as the first. So the dialog takes what comes after the reply, and what is there if nothing has changed for a second. The first `Failed` ends the waiting. If the runner connects the server
    after all while the dialog is open, the dialog closes.
  - If it fails, the dialog stays open and says at which field. `Failed` names none, but `why` has the name between backticks: "Check the header `Authorization`.", "The variable `X` needs the variable
    `Y`, which is not set.", "There is no program `uvx`.", "The folder to start in, `..`, does not exist.", "The server has nothing at this address (HTTP 404)." It is looked at before
    `words::sentence` takes the backticks away. The sentences stand in `crates/core/src/mcp/servers/`, `web.rs`, `program.rs` and `values.rs`, and the tests use them as they are. A header that was
    refused reads as in Add Server Refused, and what fits no field stands at the address or the command in the runner's words.
  - A server that wants a sign-in is added, and the browser opens (`sign_in(..)`).
  - A changed server that does not connect stays changed. The dialog says so, and its row what is wrong.
  - Once a `ChangeServer` was accepted, `known.cancel(&SignInTo::Server(..))` is called with the name the server had before, as `settings/servers/remove.rs` does after `RemoveServer`, and before a
    new sign-in begins. `known` keeps why the last one failed by the name of the server, and the runner ends one that is under way when the server is changed. So the opened row would still ask for
    what the person has just done, or say "The sign-in was cancelled.", and the next server that gets the old name would say it as well. A test: a sign-in fails, the server is changed, and the opened
    row no longer says why.
  - What is missing or cannot be right is said at its field before anything is sent.
  - A locked value that was typed stays in its field, hidden, until the dialog is closed or the server is connected. It is never shown, is in no picture, log or signal that outlives the dialog, and is
    not offered to the clipboard.
  - For the picture of Edit Server the test gives Postgres the two variables of the drawing, `DATABASE_URI` locked and `PGAPPNAME` open.
- **Not here.** The list of servers (task 26).

### 28. Without a runner, and closing

- **Goal.** What a person sees when the runner is gone, and what happens when they close the window.
- **Files.** `crates/app/src/runner_gone.rs`, `closing.rs`; tests `closing.rs`.
- **Given.** "Window and runner" in `PLAN.md`; `Connection`, `chats()`; `Ask::StopAll`; `dialogs.open_over(..)`. `closing::ask(&desk)` closes at once so far, `closing::watch(&desk)` is called when the
  window is made. The frames Runner Starting Again, Runner Not Started, Runner Not Started in a Chat, Closing While Working. In lurq `WindowHandle::on_close_requested`.
- **Done when.**
  - If starting the runner takes longer than a second, one line above the message box says so, and it goes when the runner is there. If it cannot be started, the reason stands there with "Try again".
    What was written stays.
  - When the window has just been opened and the start takes longer than a second, `RunnerPage` shows in the middle, with the turning ring and without a button, "Starting the runner, which does the
    work…". If it finds no runner that it can start, the reason stands there alone, with "Try again". A runner of another version says what that means.
  - With nothing running the window closes at once. Otherwise it lists the chats that wait for the person, then those in which an agent works, then those with only a command, in the words of the
    drawing, more than three of them behind "Show more", each with `Busy::words()`. "A question waits until you open simpleharness again." stands below them only if one of them waits.
  - "Close and keep working" closes. "Stop everything and close" is busy until the runner answers `StopAll`, for then all has stopped, and closes. A refusal is shown. `chats()` can still have what ran
    before and decides nothing here. The cross and Esc leave the window open. The list changes while the dialog is open, and if nothing runs any more the window closes at the next press.
  - With no runner the window closes at once.
  - The cross in the title bar, Alt+F4 and "Close window" in the taskbar do the same. If the window is minimized then and something runs, it is brought back first (`desk.window.set_minimized(false)`),
    or nobody would see the question.
- **Not here.** Reaching the runner again (task 1), dimming what needs it (10).

### 29. Put together, and tried with a real runner

- **Goal.** The window works from the first start to the last press with the runner to practise with, in tests that run every time.
- **Files.** `crates/app/tests/all/whole.rs`; in `crates/app/src` `start.rs`, `known/` and `story/`. Two tasks that do not fit together are the exception: that is mended wherever it is, in as few
  lines as it takes and with a test that fails without them. Whatever else is wrong in a file of tasks 30 and 31, which work at the same time, goes into the report with the steps that show it.
- **Given.** "Done when" of this file; `simpleharness-practice` (task 9), which the tests start as a program with a data folder of their own. The core saves an answer up to half a second after the
  window has shown it (`LONGEST_UNSAVED`): after a kill its end can be missing, and a turn that was over comes back as interrupted.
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
- **Files.** `crates/app/tests/all/drawn_chat.rs`; all of `ui` and the handbook but for what belongs to task 31; in `crates/app/src` `frame.rs`, `frame/`, `sidebar.rs`, `projects.rs`, `chats/`,
  `chat.rs`, `chat/`, `first_start.rs`, `runner_gone.rs` and `closing.rs`. What is wrong in a file of tasks 29 and 31, which work at the same time, goes into the report with its measure, and whoever
  runs the module mends it before wave 5.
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
- **Files.** `crates/app/tests/all/drawn_rest.rs`; in `crates/app/src` `side/`, `settings.rs` and `settings/`; of `ui` `details.rs`, `pane.rs`, `helper_task.rs`, `settings_sidebar.rs`, `accounts.rs`,
  `servers.rs`, `name_value.rs`, with their pages. What is wrong in a file of tasks 29 and 30, which work at the same time, goes into the report with its measure, and whoever runs the module mends it
  before wave 5.
- **Given.** All frames of the pages `Side Pane` and `Settings`; the rest as in task 30.
- **Done when.** The same four lines as in task 30, for these two pages.
- **Not here.** The page `Chat`, and the rest of `ui`, which belongs to task 30.

### 32. Nothing renders for nothing

- **Goal.** The window stays quick with a long chat, many projects and an agent that writes.
- **Files.** Any component in `crates/app/src` and `crates/ui/src` that renders for nothing; tests `quick.rs`.
- **Given.** `Screen::renders`; the skill `lurq-app-code` with `references/runtime.md`.
- **Done when.**
  - It is known, from counting and not from reading, what renders when one types a letter, a piece of a reply comes, a command prints, a step is opened, another chat is opened, the pointer moves over
    the sidebar, a second passes while an agent works, and a menu with three hundred models is searched. Each of these has a test that holds the number.
  - With 5,000 entries, 200 chats and three helpers each of them is as cheap as with ten entries.
  - A chat with 5,000 entries is shown within a second after the runner has sent it, in a debug build, and scrolling through it never takes longer than a frame at 30 a second.
  - All pictures are the same as before.
- **Not here.** Changing what the window does or how it looks.

### 33. The message box and the row under it

- **Goal.** The box in which a message is written and the row under it, as components of `ui` that one can try in the handbook. Tasks 15 and 17 put them into the chat.
- **Files.** `crates/ui/src/message_box.rs` with Message Box, `under_box.rs` with Settings Row; `crates/handbook/src/pages/message_box.rs`, `pages/under_box.rs`; tests
  `crates/ui/tests/all/message_box.rs`, `crates/ui/tests/all/under_box.rs`.
- **Given.** Message Box and Settings Row in the group `Chat` of `Components`; "Message box" under "Window" in `PLAN.md`; tasks 15 and 17, for what they will be filled with; `controls`,
  `picture::Attached`, `chat::your_message`, `rows::cut`, `menu::Handle`, `keys.rs`, `words.rs`. The frames New Chat, Agent Working, Approval Needed, Pictures Attached, Pictures Being Prepared,
  Picture Refused, Autopilot, Mode Menu. In lurq `Textarea`, `on_paste`, `on_file_drop`, `ClipboardImage::to_png`.
- **Done when.**
  - Both are as drawn, in every state that `Components` has. They take plain data and say what was pressed, as `question::Question` does. The button that opens the agent menu comes into the box from
    whoever shows it, and so do the menus of the row.
  - The field grows with its text and then scrolls. A press on the empty ground of the box puts the focus into it, and whoever shows the box can ask for that too. The words in the empty field are
    given.
  - Enter sends and Shift+Enter makes a new line. An Enter that only ends the writing of a Japanese or Chinese word does not send, nor does one that is held since before. Ctrl+Enter does neither. With
    neither text nor picture there is nothing to send, and the button is dimmed.
  - While an agent works the button stops it and Enter does nothing, but one can go on writing. While the message is on its way the text, the pictures and the plus are dimmed, and all but the text is locked, with pictures
    the ring and "Preparing 2 pictures" stand beside the plus, and the button takes the message back.
  - Pictures stand above the text, each with its cross, in as many rows as they need; after three rows they scroll. The box says that the plus was pressed, which pictures were pasted and which files
    were dropped, and reads none of them itself. "This model can't see pictures" stands beside the plus if the box is told so and has some. A refused one has the orange edge.
  - The row has the project, the account, the mode and, at its end, the tools that are on. Only what can be chosen has an arrow. Autopilot is orange. With less room first the words of the mode and of
    the tools go, while their symbols stay and say them in a tooltip, the wrench for the tools; then long names are cut. At a width of 320 nothing sticks out.
  - Typing renders the field and nothing else: not the pictures, not the row, not who shows the box.
  - In the handbook both can be tried as in a chat. What one sends stands above the box as a message, and then an agent is at work for some seconds, which the button stops. The plus adds one of the
    page's own pictures; others can be pasted and taken away. The menus of the row open and change it.
- **Not here.** What stands in the menus (tasks 16 and 17), what stands above the box (`notice::refused`, `chat::changes_line`), and all that is asked of a runner (15).

### 34. The row of an approval

- **Goal.** The row in which a person sees what an agent wants and allows or denies it, as a component of `ui` that one can try in the handbook. Task 18 puts it into the chat.
- **Files.** `crates/ui/src/approval.rs` with Approval; `crates/handbook/src/pages/approval.rs`; tests `crates/ui/tests/all/approval.rs`.
- **Given.** Approval in the group `Chat` of `Components`; "Approval" under "Window" in `PLAN.md`; `docs/tools/approval.md`; task 18 and `approval.rs` in `crates/link/src`, for what it will be filled
  with; `question.rs`, the card that stands in the same place; `controls`, `menu`, `rows::changed`, `clock.rs`, `keys.rs`. The frames Approval Needed, Approval Long Command, Approval Other Folder,
  Approval Server Tool, Approval Edit, Approval Web Page, Approval Web Search.
- **Done when.**
  - It is as drawn for each kind that a frame has, and for a helper, "DeepSeek, for Claude Code". It takes plain data: who asks, and for whom; what is wanted, one thing or several below each other,
    each with its verb, with what it is about (code, a link that can be pressed, or words) and with what stands beside it, such as a folder, a reason or the lines added and removed; what the arrow
    offers; whether it can be allowed already. It says what was pressed. Which words belong to which need is not its business.
  - All of it can be seen. The row grows up to half the window, then its text scrolls while the buttons stay. As long as a part is out of view or a line is cut, a line beside the buttons says how
    much, "84 more lines". Many spaces or empty lines in a row are shown as their number, so that nothing can stand behind them unseen. What the runner itself has left out is given as a number, and
    the row says it.
  - "Allow" and Ctrl+Enter (`keys::on_page`) allow once, "Deny" denies. The arrow opens the menu of the drawing: "Allow once" with its key, then what is offered, each with a note below it if it has
    one. The focus does not move by itself, and Enter alone presses only a button that has the focus.
  - What has only just come into view cannot be allowed by a press or a key that was meant for what was there before: for half a second after it has come, or another has taken its place, it takes
    neither.
  - Until it can be allowed "Allow" is dimmed, and "Deny" works. While the answer is on its way both are busy. If it is refused the sentence stands in the row, and both can be pressed again.
  - A command of 4,000 letters without a space, one of 300 lines, and one with right-to-left marks and 400 spaces before its end can be read to the end in a window of 720 x 480.
  - In the handbook every kind stands in its state, and some can be tried one after the other: once one is allowed or denied the next one comes.
- **Not here.** What is asked and what the answer brings about (task 18), the pane with the change (21).

### 35. Several questions on one card

- **Goal.** One can answer an agent's questions one after the other, in the handbook as later in the chat. So far the page `Questions` lets one choose answers, and "Next", "Skip", the arrows, the
  cross and "Answer" lead nowhere.
- **Files.** `crates/ui/src/question.rs`; `crates/handbook/src/pages/questions.rs`; tests `crates/ui/tests/all/parts.rs`, `crates/handbook/tests/all/window.rs`.
- **Given.** "Question of an agent" under "Window" in `PLAN.md`; task 19, which puts the card into the chat; `question.rs`, `step.rs` and `show::keeps`; how the tests of `parts.rs` press the card
  already. The frames Question, Question Several, Question Long, Question Answered.
- **Done when.**
  - `ui` has one plain type for what a card of several questions keeps and does: which question is shown, what is chosen and written for each, what each `Press` changes in it, and what is said in the
    end, an answer or nothing for each. It knows no runner and no screen. The chat keeps it with the chat, the handbook with its page, and the rules stand in this one place, with tests that need no
    screen.
  - The rules are those of task 19. The white button is "Next", and "Answer" at the last question, which sends all of them; it can be pressed once something is chosen or written here, and "Skip" only
    while nothing is. "Skip" at the last question sends the others. One that was passed over with the arrows counts as left out. One answer takes the place of the one before, several stand beside each
    other, and a second press takes one away. The own words stand in place of an answer or beside it. What was chosen and written is still there when one goes back and forth.
  - First on the page stands a card to be tried: three questions of one agent, the first with one answer to choose, the second with several, the third with own words only. All of it works as in a
    chat, by pressing and with the keys. After "Answer" the card is busy for a second, as with a runner. Then "Asked 3 questions" stands in its place with what was said, and after the cross "Asked 3
    questions closed without an answer". "Ask again" below brings the card back as it was at first.
  - The states that stand on the page now stay below it, and in them one can still choose and write.
- **Not here.** The question of a runner and the answer to it (task 19), the line in the chat (14).

### 36. Symbols from one place

- **Goal.** A symbol whose name the theme does not know fails the tests. Today it leaves an empty place without a word.
- **Files.** `crates/ui/src/theme.rs`, or a file of its own for the function, and every file in `crates/ui/src` that draws a symbol: `chat.rs`, `code/lines.rs`, `controls.rs`, `menu/line.rs`,
  `notice.rs`, `picture.rs`, `plan.rs`, `question.rs`, `rows.rs`, `step.rs`, `theme/controls.rs`. `clippy.toml`; `crates/handbook/src/pages/symbols.rs`; test `crates/ui/tests/all/symbols.rs`, with its
  line in `main.rs`.
- **Given.** lurq's `Icon::new` draws nothing for a name that it does not know. It stands in 17 places in these files, and in none of the handbook and the app. `theme::symbols()` has every name that
  there is. Some of lurq's own controls take the name of a symbol as well. `disallowed-methods` of clippy.
- **Done when.**
  - Every symbol that we draw comes from one function of `ui`. A name that the theme does not know ends a test there. In a build that a person uses it leaves the empty place, as today, and the window
    goes on.
  - `clippy.toml` forbids `Icon::new` and says which function to take instead, so that `check` fails for it. The one exception stands in that function.
  - Where a control of lurq gets the name of a symbol from us, the name goes through the same question.
  - A test goes through all names that come as data: `words::agent_symbol`, the symbols of the modes, of files, of what else `words.rs` names.
  - The page `Symbols` says what the drawing says: "Icons are Lucide's. A symbol always means the same thing. Claude Code, Codex and DeepSeek have the logos of their makers."
  - Nothing looks different otherwise: the pictures of all pages of the handbook are the same as before, byte for byte. If two runs of the same code differ already, say in which.
- **Not here.** New symbols. The message box, the row under it and the approval, which tasks 33 and 34 are still building: name the function in your report, so that they can be changed when they are
  merged.

### 37. One screen for what moves

- **Goal.** What the tests of movements and of the light theme need stands once, before the next wave writes more of them.
- **Files.** `crates/ui/src/screen.rs`; in `crates/ui/tests/all/` `support.rs`, `controls.rs`, `menus/` and `menus.rs`, `look.rs`, `window.rs`; `crates/handbook/tests/all/`;
  `crates/app/tests/all/support/screen.rs`; the comment at `pressed` in `crates/ui/src/keys.rs`.
- **Given.** `Paper` in `controls.rs` and `Sight` in `menus/sight.rs` are two screens that read what lurq hands to the graphics card. `NoWindow` with its `unsafe` is in both word for word, and `Pen`,
  `after`, the three seconds of rest, `bounds`, `hover` and the click with a clock that stands are nearly the same. `look.rs` and `window.rs` each build a screen that begins in the light theme by
  hand.
- **Done when.**
  - The engine without a window, its `unsafe`, the clock that stands and the pointer are there once, where the tests of the app can use them as well: the chat, the panes and the dialogs move too.
    `Paper` and `Sight` keep only how they read what was drawn, or have become one.
  - A screen begins in the light theme with one word, in the tests of `ui` as in those of the app, and none builds that by hand any more.
  - No test is gone, and none has become weaker: for each test that you have changed, take out what it is for and see it fail.
  - The comment at `Keys::pressed` says the one case in which a menu stays open: lurq tells nobody of a press of another button on a control that is off.
- **Not here.** Anything that a person sees.

### 38. Order, selection and large numbers

- **Goal.** Small faults that the reviews of the first tasks have found and left.
- **Files.** `Cargo.toml` and `Cargo.lock`, for this one feature; `crates/ui/src/output.rs`, `output/`, `code/reading.rs`, `words.rs`; `crates/core/src/agent/chat.rs`; tests
  `crates/ui/tests/all/code/`, `replies.rs`, `words.rs` and those of the core that go with it.
- **Given.** `Reading` in `code/reading.rs` keeps built what was in view since the last press, `beside`, when a person scrolls; a view that follows its end by itself does not raise that, and lurq
  forgets what is selected in a row that is no longer built. `usage.input + usage.output` and `number + unit / 2` add before anything has looked at how large they are. serde_json sorts the names of an
  object without `preserve_order`.
- **Done when.**
  - What a tool was sent and what it gave back is shown in the order in which it came, `title` before `labels` if it was sent so. That is the feature `preserve_order` of serde_json. Look first at what
    else reads, saves, compares or counts on such a value in all crates, such as what is allowed for a chat, and at what a saved chat of today gives afterwards. After the change of `Cargo.toml` run
    `python scripts/dev.py warm` once in your worktree.
  - What is selected in an output that still grows at its end can be copied, also after 100 more lines have come, and while the button is still down: in the same limit of 8,192 px that `Reading` has
    for what one scrolls oneself. Test: select in an output at its end, let 100 lines come, copy.
  - `tell_context` in `agent/chat.rs`, `words::short` and `words::size` take every number that there is. A server that sends the largest one ends neither the agent nor the window.
  - A test of the replies reaches the last reading before lurq gets a text, `can_be_given_to_lurq` in `reply/written.rs`, and fails without it: `[^$a]: x`, an empty line, then `[^$a] and [^$a]`. It is
    shown as it was written, and a hidden character in it is written out.
- **Not here.** Other faults: name them in your report.

### 39. Quicker checks and tests

- **Goal.** Whoever changes something waits less. Some thirty whole runs and hundreds of small ones are still to come in this module, and up to ten agents work at once.
- **Files.** `scripts/dev.py`; `.claude/workflows/build-module.js`; `.cargo/config.toml` if it helps; `AGENTS.md` where it says something else afterwards; tests in `crates/core/tests/all/` that wait
  for longer than they have to. The other tests belong to tasks 37 and 38.
- **Given.** With all dependencies built a whole `test` takes 160 to 185 s on this computer, and `check` 7 to 33 s. cargo runs one program of tests after the other, and nobody has measured where the
  time goes. Three builds run at a time over all worktrees (`turn` in `dev.py`), and one holds its turn while its tests run as well.
- **Done when.**
  - The report says, measured, where the time goes after one changed line in a component of `ui`: in the whole `test`, and in `check` followed by `test <filter>`. Compiling, linking and running each
    by itself, by program, and the ten slowest tests.
  - What takes long and can be made shorter is shorter. What may help: the programs of tests run side by side once all of them are built; a test that waits by the clock waits for what it wants
    instead; a turn is given back once nothing is built any more; the linker that comes with Rust, if no dependency is then built a second time and `seed` still works. Take what helps by the
    measurement and leave the rest. The report has the times before and after.
  - Nothing gets less reliable: the whole `test` passes five times one after the other, two of them while two other worktrees build. No test is left out, checks less or may fail. `dev.py test` still
    says which tests failed and why, how many passed, and which do not end.
  - A person works on this computer: it is never busier than with three builds of today.
  - `build-module` takes `merge: false`: it builds and reviews and then ends with the approved branches, what is open, what was decided and what is left, and neither merges nor tries the whole.
  - `temporary_folder` failed once with `FileExistsError` at `folder.mkdir()`, for what an earlier run with the same number had left could not be removed. A run then takes another folder.
- **Not here.** `-p`, `cargo clean`, another profile, `RUSTFLAGS`: `AGENTS.md` says why.

### 40. As it is drawn

- **Goal.** The components of the first wave look like their drawings to the pixel, before ten screens are built of them.
- **Files.** In `crates/ui/src/`: `theme.rs` (the heights of lines), `theme/dialogs.rs`, `picture.rs`, `page.rs`, `dialog.rs`, `rows.rs`, `rows/sidebar.rs`, `output.rs` and `reply/block.rs` (the
  button that copies), `menu.rs`, `controls.rs` (one more height of a button), `question.rs` (one colour). In `crates/handbook/src/pages/`: `dialogs.rs`, `settings.rs`, `menus.rs`, `pictures.rs`.
  Tests that hold a measure which changes here. At the same time task 36 changes each line with `Icon::new` in some of these files, task 37 the screens of the tests and task 38 how an output follows
  its end: leave those lines alone and keep yours few.
- **Given.** All pages of the handbook were laid beside the design on 2026-12-23. Colours, distances and corners of the theme are right; what differs stands below, drawn and built. Take each value
  from the design once more with `Get` before you change something.
- **Done when.**
  - Every line of text is as high as it is drawn, in whole pixels: 12 for the size 10, 15 for 12, 16 for 13, 17 for 14, 19 for 16, 27 for 22, and 20 for 13 where it wraps. Built are 12.1, 14.52,
    15.73, 16.94, 19.36, 26.62 and 19.5, so that everything below a text lies between two rows of pixels and its edge is smeared over both. The code type likewise. Then a button is 32 high, a field
    36, a notice 44, the menu of the modes 198, a choice in it 56 and the box of three answers 186. A test goes through all styles of text and holds it.
  - A picture in a chat and the opened one have their edge, 1 px in `$edge`, on all four sides, in the light too. `Picture` asks for it today and does not get it, for lurq paints the edge below the
    picture if the node has no children, and `OpenPicture` does not ask. A frame around the picture that has the edge is as good as one on it and works around nothing; name the fault of lurq in your
    report with its smallest example.
  - A card of settings, `page::section`, has no padding: each setting is 56 high with its text 16 from the edge, and each but the first has a line of 1 px in `$line` at its top. Built are a padding of
    4 and no line. A card of plain rows keeps its 4 (Folders, Modes, Chat Card).
  - What a dialog says is 13 in `$soft`, 20 from line to line, as in every drawn dialog. `dialog::says` is 14 in `$text`, and `dialog::note` is what is drawn: one of the two goes.
  - The arrows and the cross of `picture::Controls` are in `$text`, and an arrow that leads nowhere is dimmed by `NOT_NOW`.
  - The letters of a chat's name stay where they are when it is being changed: the field stands 4 from the top of the row, not 2.
  - The button that copies stands in the heading of an output as in `sent::sent` and in the code of a reply: level with the word beside it, its symbol 12 from the right edge. The box with a heading
    and this button is there once and not twice.
  - `Menu::back` has its chevron in a button of its own, 28 x 28 at x 6 with a corner of 8. At its right end it takes what stands there in the frames Agent Models and Agent Menu Account: the choice of
    the account, a menu button 24 high with a padding of 12, a gap of 8, `$raised-2` and a corner of 8. `controls` gets that height, the handbook shows the heading with it, and task 16 fills it.
  - A row 36 high has a corner of 8, as in all screens. Under the pointer a row of a pane is weaker than the chosen one, as in the sidebar, and pointing at the chosen one changes nothing. On a card
    and in a menu it is `$raised-2`, as drawn.
  - The tick of `dialog::choice` is 8 from the top, as in a menu, and where the choice stands on a card it is `$raised-2` under the pointer: `$raised` is not seen there.
  - A dialog has no shadow, only the dimmed page behind it.
  - On the page Settings the cross that removes a folder has a symbol of 14, its middle 15 from the right edge of the row.
  - The globe of an agent without a logo is `$soft` everywhere, as in the line that says who speaks. In a question it is `$text`.
  - The report says for each of these what was measured before and after, at 100 %, dark and light.
- **Not here.** The message box, the row under it and the approval, which tasks 33 and 34 are still building. They get the heights of the lines by the theme once they are merged.

### 41. Title bar, sidebars and search

- **Goal.** What stands around a chat, finished as components before the app fills them: the title bar, the sidebar of the chats, that of the settings, and the search.
- **Files.** `crates/ui/src/title_bar.rs`, `sidebar.rs`, `settings_sidebar.rs` and `search.rs`; in `crates/handbook/src/pages/` the pages of the same names; in `crates/ui/tests/all/` the tests of the
  same names. `search` is new: its lines in `lib.rs` of `ui`, in `pages.rs` of the handbook, where it stands in the group Window, and in `main.rs` of the tests are yours.
- **Given.** The group `Window` of `Components`; "What the screens share", "Sidebar" and "Search" under "Window" in `PLAN.md`. Tasks 10, 11, 12 and 23, which fill these four with what the runner says:
  all that a person sees, presses and types there has to be possible with yours. `rows::{sidebar_link, button, ProjectRow, ChatRow}`, `controls::Rename`, `ui::window::{title_bar, pressable}`; in lurq
  `ui::WindowControls`, `ui::CommandPalette` and `examples/own_title_bar.rs`. A symbol comes from `controls::symbol(..)` and never from `Icon::new`, which task 36 forbids. The frames Details, New
  Chat, Archived Chats, Archived Chats None, Sidebar Filter, Project Menu, Chat Menu, Chat Renaming, Changes Open Narrow, First Start, Runner Not Started, Runner Starting Again, Settings General,
  Settings Project, Search Chats Opened, Search Chats, Search Nothing Found.
- **Done when.**
  - The title bar takes what is drawn as data: the project and the name, whether the chat is archived, whether back and forward lead somewhere, and which of the buttons for the sidebar, the changes
    and the details are marked, dimmed or not there, as in Runner Not Started. Folder, project, name and arrow are one button on a `menu::Handle`. While a name is changed, what the app gives stands in
    place of the name and the arrow. With little room both names are cut, and no button gets smaller. The buttons of the window are not in it: the frame of the app puts them beside it.
  - The sidebar has its links with their keys, the heading with the filter and the plus, what stands below that, and Settings at the bottom. What is below the heading scrolls, and the rest stays. The
    rows in it are elements that the app makes, so that one can render without the others: the sidebar takes no list of chats. While the archived chats are shown it has their heading and "Back to
    chats". "Show more" with the number of what is hidden is `rows::sidebar_link("chevron-down", "Show more").detail(..)`, for `rows::show_more` has the height and the colours of a card. "No projects
    yet", what stands there without archived chats, and nothing at all as in Runner Not Started are states of it.
  - The sidebar of the settings has the way back, the pages and the projects, marks the one that is open, and scrolls with a hundred projects. Without a runner all but the way back is dimmed.
  - The search is a field with the chats below it, each with its mark, its name, its project and that it is archived. It takes what was found and says what was typed and which one was opened. The
    arrow keys go through the list, Enter opens, a press does the same, and the chosen one is always in view. Of 5,000 chats only those in view are built. It says so when nothing is found, dims
    nothing behind it, and stands where it is drawn, in a window of 720 x 480 as well.
  - A name of 200 letters, one from right to left, and what the pointer and the focus do, in each of the four.
- **Not here.** Asking the runner, what the menus hold, and where a press leads: tasks 10, 11, 12 and 23.

### 42. The last parts of a chat

- **Goal.** What is drawn in a chat and is no component yet: two parts of the agent menu, and the heading of a new chat.
- **Files.** `crates/ui/src/agent_menu.rs`; one more function in `crates/ui/src/chat.rs`; `crates/handbook/src/pages/agent_menu.rs` and `chat.rs`; tests `crates/ui/tests/all/agent_menu.rs` and
  `parts.rs`. At the same time task 40 gives `Menu::back` the choice of an account, which is Agent Page Heading, and task 46 builds the opened picture: leave both alone.
- **Given.** Agent Page Trouble and Typed Effort of `Components`; "Agent menu" under "Window" in `PLAN.md`. Tasks 15 and 16, which use yours. A symbol comes from `controls::symbol(..)` and never from
  `Icon::new`, which task 36 forbids. The frames Agent Menu Signed Out, Agent Menu Key Refused, Agent Menu Typed Model, Agent Menu Effort, New Chat.
- **Done when.**
  - In place of the models stands why an account cannot tell them, a sentence of any length, with the button that helps. While a browser is waited for it is the ring with "Waiting for your browser",
    and "Cancel".
  - The effort that one types: at rest "Default" or what was typed, and the field for it. Enter and leaving the field save it. Esc does not, and does not close the menu.
  - `chat::begins(project)` is the heading of a new chat, "What should we work on in ferry-times?", with a name of any length.
- **Not here.** The agent menu itself (task 16), and the opened picture (46).

### 43. Details and panes

- **Goal.** What stands beside a chat, finished as components: the cards of the details, the heading and the list of a pane, and the task of a helper.
- **Files.** `crates/ui/src/details.rs`, `pane.rs` and `helper_task.rs`; in `crates/handbook/src/pages/` the pages and in `crates/ui/tests/all/` the tests of the same names.
- **Given.** The group `Details and Panes` of `Components`; "Details", "Instructions", "Long cards", "Panes" and both tables under "Window" in `PLAN.md`. Tasks 20, 21 and 22, which fill these with
  what the runner says: all that a person sees and presses there has to be possible with yours. `rows::{row, card, card_heading, folding, show_more, changed, badge, help}`. A symbol comes from
  `controls::symbol(..)` and never from `Icon::new`, which task 36 forbids. The frames Details, Details States, Context Numbers, Changes Open, Changes Many Files, Changes Open Narrow, File Open,
  Approval Edit, Helper Open, Helper Finished, Background Tasks Open.
- **Done when.**
  - Each of the six cards takes plain data and says what was pressed: Environment with the folder, the trusted ones, the branch and the instructions, or "Add"; Changes; Context with its small bar,
    orange from 90 percent on, and opened with a row for each agent; Helpers; Background tasks; MCP servers with "Sign in" and "Reconnect". Each is a component with props that compare, so that one
    renders alone.
  - The heading of a pane has its title, what is said beside it, such as "2 files", "1 running" and "not applied yet", the pin, which can be on or dimmed, the button that makes it large and back, and
    the cross. With little room the name and what is beside it are cut, and no button gets smaller.
  - The list on top of a pane has six rows and then "Show more", and marks the chosen one. If that is among the hidden ones, the list is open from the start and scrolled to it. It scrolls on its own
    and leaves room for what is below it. A pane that has nothing says so in the words it is given.
  - The task of a helper is "Task from Claude Code" with a text of any length, as the frames show it.
  - A path of 250 letters, a command of 4,000, names from right to left, a hundred helpers, and what the pointer and the focus do.
- **Not here.** What the runner says, when a card or a pane is there, and what is below the list: tasks 10 and 20 to 22.

### 44. Accounts, servers, names and values

- **Goal.** What the pages of the settings are made of besides rows and switches, finished as components.
- **Files.** `crates/ui/src/accounts.rs`, `servers.rs` and `name_value.rs`; in `crates/handbook/src/pages/` the pages and in `crates/ui/tests/all/` the tests of the same names.
- **Given.** Agent Heading, Account Row, Accounts Card, Server Row, Server Details, Built-in Tools and Name and Value of the group `Settings` of `Components`; "Accounts" and "Your MCP servers" in
  `PLAN.md`; `link::tools::BUILT_IN`. Tasks 24, 26 and 27, which fill these with what the runner says: all that a person sees, presses and types there has to be possible with yours.
  `controls::{menu_button, switch, secret, Rename, working}`, `output`, `copy`. A symbol comes from `controls::symbol(..)` and never from `Icon::new`, which task 36 forbids. The frames Settings
  Agents, Settings Agents First Start, Agents Account Menu, Agents Account Renaming, First Start, Settings MCP Servers, Settings MCP Servers Failed, Settings MCP Servers Signing In, Add Server, Add
  Server More Options, Add Server On This Computer, Edit Server.
- **Done when.**
  - The heading of an agent has its logo, its name and what is said beside it, "version 2.1.312", "Not installed" or an address, and at its end a button or "Edit". An account has its name, what is
    said of it, quiet or orange, a button, a menu or the ring with "Cancel", and its "…". While its name is changed the field stands there, with the refusal beside it. A long state is cut and whole
    under the pointer.
  - A server has its name, its address or command, its state, what helps, and its switch. Opened it has its tools in columns, "Show all 18 tools", its buttons, and what it said when it failed, with a
    copy button. A server that changes renders alone. The built-in tools stand in three groups by when they ask.
  - A name and its value: locked, open, and saved, which can only be replaced; its lock, its cross, and what is wrong with it below it. What is typed into a locked one is never shown, read out or
    offered to the clipboard.
  - In a window of 720 x 480 nothing sticks out, with names of 200 letters, an address of 250 and forty tools.
- **Not here.** Asking the runner, the dialogs, and what the menus hold: tasks 24 to 27.

### 45. What two screens share

- **Goal.** What two tasks of the chat would write twice, or could not do without each other.
- **Files.** `crates/app/src/known.rs`, `known/`, `desk.rs`, `place.rs` and `chat/account_menu.rs`; `crates/ui/src/menu.rs`, `menu/line.rs` and `words.rs`; `crates/handbook/src/pages/menus.rs`; the
  tests that are there for these. At the same time task 40 changes `Menu::back`, task 36 the lines with `Icon::new`, and somebody gives `Menu` a way to stand beside its button: leave those alone.
- **Given.** `known.rs` with `goes_with()`, `models(..)` and `Draft`; `known/chats/sending.rs`; `place.rs` with `Seen`; `menu.rs` with `Handle`, and `Line::switch`. Tasks 10, 11, 14, 15, 16, 17, 18
  and 19 use these. The frames Account Menu, Servers Menu, Turn at the Limit.
- **Done when.**
  - `Known::with_account(&self, with: &With, account: &str) -> With` is what the next message goes with once another account is chosen. One of the same agent keeps model and effort as long as it is
    not known that it lacks them, also while its models are still being asked for. Else it is what chats with that account begin with.
  - `Desk::new_chat(&self)` opens a new chat in the project of the chat that was shown last, also from the settings. Without one, or if that project was removed since, it is the first project. Without
    any project nothing happens.
  - The pictures of a draft have their names with them, `Attached { image: Image, name: Option<String> }`, and `Seen::Attached` has the same. What is sent and what is kept stays as it was.
  - `AccountMenuProps` is `{ chat: OpenChat, handle: Handle }`.
  - `menu::Handle::open(&self)` opens a menu at its button as a press on that does, with the focus in it and every other menu closed, from another menu as well.
  - `Line::helps(words, press)` is for a line with a switch that needs something else first, such as "Sign in" in the frame Servers Menu. The words stand in orange before the switch, or quiet, as for
    "Cancel". A press on the line and Enter do what they say and leave the menu open; a press on the switch turns it, and Space if lurq lets the two keys be told apart.
  - `words::asked_by(&Who) -> Option<String>` is "DeepSeek, for Claude Code" for a helper, and nothing for the agent of the chat.
  - Each has its tests; the two of the menu are on the page Menus.
- **Not here.** The menus of the chat themselves (tasks 16 and 17).

### 46. A picture over the window

- **Goal.** A press on a picture shows it large over the window, wherever a picture stands. The person has pressed one in the handbook and nothing happened.
- **Files.** `crates/ui/src/picture/over.rs`, which is new, with its lines in `picture.rs`; `crates/handbook/src/pages/pictures.rs` and `message_box.rs`; tests `crates/ui/tests/all/pictures.rs` and
  `crates/handbook/tests/all/pictures.rs`, both new, with their lines in `main.rs`. At the same time task 40 changes the edge of a picture, the symbols of `Controls` and a little of the page
  `pictures.rs`: leave that alone and keep your lines few there.
- **Given.** What `PLAN.md` says under "Window": "A click on a picture opens it over the window", and of the message box "a click opens one". The frame Picture Open and the group `Pictures` of
  `Components`. `picture::{OpenPicture, Controls}` are what stands in it and are finished; `ui::dialogs` with `Dialog` and `Opened`, `ui::dialog`, and what `window.rs` and `keys.rs` do while a dialog
  is open; `pages/dialogs.rs` of the handbook for how a page opens one. In the app `Dialog::Picture { pictures, at }` and `PictureOver` in `chat/picture.rs` have their place already: task 13 fills
  them with yours, for the pictures of a chat and for those of a draft.
- **Done when.**
  - `picture::over(..)` takes what was opened, the pictures of one message, step or draft with their labels, and which of them comes first. What there is of one can come while it is open (`Got`), for
    in a chat its bytes are asked for only once it is needed, so whoever uses it hears which one is shown.
  - The page and the title bar are dimmed as behind every dialog. The bar with "2 of 2", the arrows and the cross stands right below the title bar, for lurq lets no dialog into that, and the picture
    below the bar: whole, in the middle, and never larger than it is. In the drawing the bar reaches into the title bar; that is the only thing in which yours differs.
  - The arrows and the arrow keys lead to the others and stop at both ends. One picture alone has only the cross. In its own size the arrow keys scroll first, as `OpenPicture` has it.
  - Esc, the cross and a press beside the picture close it, and so does a press beside the bar. The focus is in it, no key reaches the page behind it, and afterwards the focus is where it was, also if
    one has gone on to another picture.
  - It comes and goes with the movement of the other dialogs, and with none if Windows asks for less. Between two pictures nothing flickers and nothing jumps.
  - A window that changes its size, down to 720 x 480, shows it whole again. A label of 250 letters, a picture that cannot be shown and one that never came have their place in it.
  - In the handbook a press on any picture opens it: on the page Pictures each `Picture` and `Attached` that can be pressed, and on the page Message box those of each box and those that were sent
    there, each with the others of its own box or message and with its name, "2 of 2 · timetable.jpg". A test there presses one on each of the two pages.
  - `picture("handbook-picture-open")` is laid beside the frame Picture Open, dark and light.
- **Not here.** Where the pictures of a chat come from (tasks 13 and 15).

### 47. Code in the colours of its language

- **Goal.** Code is coloured by its language wherever one reads it: in what an agent writes, in files and in changes. The person has asked for it.
- **Files.** In `crates/ui/src/`: `theme/code.rs`, which is new, with its line and five more members of `Shade` in `theme.rs`; `reply.rs`, `reply/block.rs` and `reply/written.rs`; `code.rs`,
  `code/lines.rs`, `diff.rs` and `diff/`. In `crates/handbook/src/pages/`: `code.rs`, `code/`, `replies.rs` and `colours.rs`. Tests: `crates/ui/tests/all/coloured.rs`, which is new, with its line in
  `main.rs`, and those of `code.rs`, `replies.rs` and `look.rs` that go with a change of yours. At the same time task 40 changes the heights of lines in `theme.rs` and the copy button in
  `reply/block.rs`, and task 38 `code/reading.rs` and `output.rs`: leave those lines alone.
- **Given.** `lurq::code` with `tokens`, `tokens_by_line`, `tokenizer`, `knows` and `CodeLanguage::line_tokens`: lurq knows some fifteen languages and their other names. `app::theme::{CodeScheme,
  CodeStyle}` for the colours. `CodeBlock::language` and `CodeBlockView::tokens`, which lurq works out again only from the first line that has changed. The language of a block never stands in its
  fence, for lurq would put it into what is copied: `reply/block.rs` knows it and can say it to the block. The colours are drawn: `Foundations` has them in the group `Code`, `Components` has `Code
  Block` for a reply, and `Code in a Reply`, `Changes Many Files`, `File Open`, `Helper Open` and `Approval Edit` show code in them. These are the ones that count; the first version of this table had
  seven others:

  | Variable | For | Dark | Light |
  |---|---|---|---|
  | `code-keyword` | words of the language | `#B9A5E0` | `#6A4BB0` |
  | `code-string` | strings, regular expressions | `#B2CB8F` | `#5F6A14` |
  | `code-number` | numbers, constants, attributes | `#DCB380` | `#7A5010` |
  | `code-function` | functions, macros, tags | `#9FC7E8` | `#456294` |
  | `code-type` | types, namespaces | `#78C5BD` | `#0F706C` |

- **Done when.**
  - Comments are `$soft`, and names, keys, operators and punctuation have the colour of the text. Nothing is bold or slanted. The marks of Markdown get the nearest of these. lurq's own blocks of code
    have the same colours, for they are in our theme.
  - A block in a reply has the colours of the language that it names, also while it is being written: what stands there does not flicker, only its end is built again, and a further piece costs no more
    in a long block than in a short one. A language that lurq does not know, and a block without one, are plain.
  - The language of a file comes from its name. A file and both sides of a change are read as a whole, so that a comment or a string that begins above what is shown is known as one. The grounds of
    added and removed lines stay, and every colour can be read on them.
  - Colours hold nothing up and move nothing. What is large is worked out beside the thread of the window, and until then the text stands there plain. A file of 50,000 lines, a line of a megabyte and
    a change of both are on the screen as soon as they are today. Above a size that you measure it stays plain.
  - The colours belong to what is shown: where a character is written out, such as U+202E, no colour is shifted by it, and what is written out can be told from code as well as today.
  - What is selected, copied and read out is the same as without colours, over several of them.
  - Another theme changes them at once.
  - In the handbook the page Replies has a block in Rust, TypeScript, Python, JSON and a shell, one of a language that nobody knows, and one that grows while one looks; the page Code has a file and a
    change in colours; the page Colours has the five. Their pictures are looked at, dark and light.
- **Not here.** What a command prints, which has the colours of its program. The command of an approval and of a step, and what a tool was sent: there one reads what happens, letter by letter.

### 48. What a link says under the pointer

- **Goal.** A long address no longer lies over the whole window. The person has seen that in the handbook, on the page Replies.
- **Files.** `crates/ui/src/reply/leads.rs`; the function `links` in `crates/ui/src/theme/text.rs`; tests at the end of `crates/ui/tests/all/replies.rs`, and `crates/handbook/tests/all/` for the
  picture. If another hint turns out to need it, the place where that one is made. At the same time task 40 changes the tables in `links`, and task 47 the blocks of code and the page `replies.rs`:
  leave those lines alone.
- **Given.** lurq draws this hint itself, in `components/markdown/tooltip.rs`: a column as wide as its text and no narrower than that until the window ends, and `MarkdownBlockStyle` has no width to
  give. What the app gives is the text, `shown` in `reply/leads.rs`, and the look, `link_tooltip` and `link_tooltip_box`. A line end in the text is one on the screen. Every other hint is
  `controls::tip` in the look of `tips` in `theme/controls.rs`, 320 wide at most, that of a step 480. This one still has the light ground that hints had before.
- **Done when.**
  - It looks like every other hint, in both themes: ground, edge, corners, room inside and type.
  - It is as wide as its longest line and never wider than 480 px, whatever the address is made of: `%D0%9F%D1%80`, capital letters and Chinese ones as well. A longer address goes on in the next line,
    broken behind `/`, `?`, `&` or a sign of that kind where one stands near the end of the line, and anywhere if not. Nothing is added and nothing is lost in between.
  - It has eight lines at most and then ends with "…". The name of the server is always in it.
  - In a window of 720 x 480 it stands wholly inside, and it does not cover the link.
  - The other hints that can hold an address or a path without a space keep to their width with it too: a row that is cut, a step, the model beside the message box. One that does not is mended with
    it.
  - Its picture `handbook-link-hint` shows the pointer on the long address of the page Replies, dark and light, and is looked at.
- **Not here.** A width for this hint in lurq. What the reply itself shows of a link.

### 49. Words from i18n

- **Goal.** The app takes what a person reads from i18n. This is what all others build on, so it comes first and stays small.
- **Files.** `crates/ui/src/i18n.rs` with its line in `lib.rs`, and the texts in `crates/ui/i18n/en/` and `crates/app/i18n/en/`, all new; `clippy.toml`; the rule in `AGENTS.md`; the few lines where an
  `App` is made, in `start.rs` of the app, in the handbook and in `Screen` of `ui`; as the first who use it `approval.rs`, `message_box.rs` and `under_box.rs` of `ui`; tests
  `crates/ui/tests/all/i18n.rs`, `crates/app/tests/all/i18n.rs`, both new, and those of the three components. All other files are being changed by others at the same time.
- **Given.** In lurq `app/i18n.rs`, `App::i18n()` and `Ctx::i18n()`: texts by their language and key, `{{name}}` for what is filled in, a language to fall back on, and what reads a text while it
  renders is rendered again when the language changes. It takes pairs. Its reader for JSON needs a feature of lurq that we do not have, and another feature would build lurq again everywhere, so
  `serde_json` reads the files. It knows no forms for numbers, but `lurq::core::PluralRule::for_language(..).form(..)` says which one is needed. For a key that is missing it gives the key back without
  a word. It writes its signal while it still holds its lock, so a memo or an effect that reads a text would wait for ever once the language changes: show that with a small example, name it in the
  report, and say in one line of the code who may read texts. `core::Locale` and `App::set_locale` are for what lurq says by itself and for the names of days and months.
- **Done when.**
  - `Words::of(ctx)` in `create` or in a render gives what knows all texts: `t(key)`, `t_args(key, [("agent", name)])`, `t_count(key, many)` with or without more places, and `t_parts(key)` for a text
    of which a place is drawn in another way, such as a link: its pieces in the order of the language. It can be kept, given to a function without a `ctx` and used in a handler. The names are those of
    lurq, so whoever knows it knows this.
  - A number stands there as the language writes it, 1,234, and the word behind it has the right form. In the file the forms stand below the key: `one`, `few`, `many`, `other`. Tests with English and
    Ukrainian: 0, 1, 2, 5, 11, 21, 1,234.
  - Each file of components or of a screen has its own file of texts, nested, with keys in small letters: `approval.allow_once` is in `approval.json`. They are built into the program. Those for all
    files of `ui` and for the tasks 10 to 28 are there from the beginning, empty, and so is their list, so that nobody has to touch it. What is said in many places, "Cancel", "Close", is there once.
  - A key that is not there, a place that gets no value and a value without a place end a test, and name the key. For a person English stands there instead, or the key if there is not even that, and
    the log says so. `theme::icon` does the same for symbols.
  - One call at the start sets the language, for lurq's own words as well. English is the only one so far, and nobody can choose. A test brings a second, small one and changes to it while a component
    is shown: its words change, and what was written in it stays. `Ctx::t` and the other ways past `Words` are forbidden in `clippy.toml`.
  - A test for each of the two crates finds, with file and line: a key in the code that is in no file, a text that nobody uses, in a second language a key that is missing or has other places, and a
    text for a person that stands in the code. What is for a log, a panic or a test is none, nor is an `.id(..)`. The files that still have such texts are in one list, a file without any has to leave
    it, and 51 and 52 empty it. It takes less than a second.
  - The three components have no text in the code any more and look and read as before.
  - `AGENTS.md` says in a few lines under "The code" where texts come from and what stays in the code.
- **Not here.** Choosing a language, and another language than English. The words of the other components (51) and of the app (52), and what the runner tells (50). The labels of the handbook, which
  may stay in the code for now.

### 50. What the runner tells, as data

- **Goal.** The runner says what has happened, and the window has the words for it. Until now it sends whole English sentences.
- **Files.** `crates/link/src/told.rs` with its line in `lib.rs` and `crates/link/i18n/en.json`, all new; in `link` `messages.rs`, `turn.rs`, `server.rs`, `runner.rs` and `local/`, where a text for a
  person is; in `core` whatever makes a `Refusal`, a `Failure`, the reasons of a `ServerState` or a `SignInError`: `accounts.rs`, `settings.rs`, `event.rs`, `agent/`, `conversation/`, `mcp/`, `work/`
  and what belongs to them; `bin/practice/` as far as it has to follow; a line in the skill `core-code`; in the app only the places that read such a sentence today, `known.rs`, `known/`, `errand.rs`
  and `story/`; the tests of all of them. Task 38 changes `agent/chat.rs` at the same time, in other lines.
- **Given.** `refused(..)` in `settings.rs` and in `work/room/refusal.rs`, `event::sentence`, the errors that hold "a whole sentence for the person", `left_out` and `ServerState::Failed`. Only a
  window and a runner of the same version talk, so the messages may change. A saved chat has its failures as `{kind, sentence}` and has to stay readable. A model reads some of the same errors, in
  English, and so does the log.
- **Done when.**
  - `Told` in `link` is a key, the values for its places by their names, and the English sentence, for the log, for a model and for what was saved before there were keys. It stands wherever a text for
    a person stood in what the runner sends. A value can be a `Told` itself, and one that decides on the form of a word is called `count`, as in task 49.
  - Every sentence that the runner itself has for a person is in `crates/link/i18n/en.json`, once, with the same places and forms as in task 49, and the English sentence is made from there. What
    somebody else has said stays as it was said and is a value: the answer of a server, an error of Windows, the last words of a program.
  - One key is one whole sentence. Where several were put together, such as what was left out of a server, there are several.
  - What a person reads today reads the same afterwards, letter by letter: the tests that compare sentences need no other sentence.
  - No key, no locked value and no header is in a value, where it was kept out of the sentence. The tests for that look at the whole `Told`.
  - A chat that the runner of today has saved shows its failures as before.
  - A test finds a key of the code that is not in the file, one of the file that nobody uses, and places that are not the same.
  - The window shows the English sentence until task 52 has given it the words of its language.
- **Not here.** What a tool answers to a model, what is written into the log, and what an agent or a server says by itself.

### 51. The words of the components

- **Goal.** No text for a person stands in the code of `ui` any more.
- **Files.** `crates/ui/src/`, `crates/ui/i18n/en/` and the tests of `ui`; in the handbook only what no longer builds. It begins when 38 to 41 and 43 to 50 are merged, and takes the texts of 42 and 53
  out once these are as well.
- **Given.** Task 49, and its list of the files that still have texts; task 50 with `crates/link/src/told.rs` and `crates/link/i18n/en.json`.
- **Done when.**
  - First of all, and as a commit of its own that passes `check` and its tests, since task 52 begins with it: what a language says of times, days, sizes, counts and names are methods of `Words`, with
    the names of the functions in `words.rs` today: `ago`, `took`, `back`, `until`, `size`, `short`, `effort`, `mode`, `mode_says`, `asked_by` and `chat_name`. "back on Monday at 09:00" is one text.
    With them comes `told(&Told)`, which says what the runner tells: what stands in its places is written out if it comes from a stranger, backticks around a place are left out as `words::sentence`
    does it today, a text within another one follows `Told::whole()`, and what has no key or one that is not known shows its sentence. None of these gets another name or other arguments afterwards.
    The functions of `words.rs` that the app still calls stay beside them until task 52 has taken the last call away.
  - The list has no file of `ui` any more. What is put together from pieces today is one text with its places.
  - What was worked out on another thread or kept with a chat, such as the notes in a change, holds what it is about and gets its words when it is shown.
  - The pictures of the handbook are the same as before.
- **Not here.** The labels of the handbook, and the app.


### 52. The words of the app

- **Goal.** No text for a person stands in the code of the app any more, and what the runner tells is said in the language of the window.
- **Files.** `crates/app/src/` as far as it is merged when this begins, above all `story/steps/`, `known/`, `errand.rs`, `outside.rs`, `start.rs`, `command_line.rs` and the files of 13, 14, 17, 18 and
  19; `crates/app/i18n/en/`; the tests of the app; what is no longer called in `words.rs` of `ui`. The tasks that are built at the same time have their own files and already take their texts from
  i18n.
- **Given.** Tasks 49 and 50, and the first commit of task 51, which is built at the same time.
- **Done when.**
  - The list of files that still have texts is gone, and so is the exception for it.
  - What a step says is one text for each of its forms, wanted, going on and done, with places for the file, the command or the number: `t_parts`, for they are drawn in another way.
  - `Words::told(..)` of task 51 says what the runner tells, wherever the app shows it, and nothing reads `told.sentence` or calls `words::sentence` any more. `Opening::Lost` and `Connection::Gone`
    carry the `Told` instead of its sentence.
  - A dialog of Windows, the title of one and an error before the window is there are texts too.
  - Everything reads as before.
- **Not here.** Another language, and choosing one.

### 53. Small faults, once more

- **Goal.** What the reviews of tasks 38 to 45 and the whole tests have found and nobody has mended.
- **Files.** `crates/core/src/tools/commands/shell.rs`, with what it needs in `commands.rs` and `tasks.rs`; the sums in `crates/core/src/agent/claude_code.rs`; `named` in `crates/ui/src/rows.rs`;
  `clippy.toml` and the lines that call `current_theme`; `crates/handbook/src/show.rs`; tests beside them. At the same time others work on `crates/ui/src/picture/`, `reply/`, `code/`, `details.rs`,
  `pane.rs`, `agent_menu.rs` and on what the runner tells as data: stay away from those, and keep your lines in `claude_code.rs` few.
- **Given.** `git log --oneline | Select-Object -First 5` ends git as soon as five lines are there. PowerShell 5.1 then says `$?` False, `$LASTEXITCODE` -1 and nothing in `$Error`, just as for a
  program that ends itself with -1, as measured on 2026-12-24. Agents cut long output in this way all the time, and our tool calls it a failure. `commands_in_powershell_give_output_and_exit_code` has
  failed in two whole runs because of it: whether `cmd` ends by itself with 6 or is ended before that is a matter of milliseconds.
- **Done when.**
  - A command whose output was cut by `Select-Object -First`, `select -first`, `-Index` or the like, and that says -1 only for that reason, has succeeded: exit code 0, no failure for the agent or in
    the chat, in front and in the background. A program that ends itself with -1 has failed as before, and so has one that fails after the cut one. If the two cannot be told apart in some case, the
    report says which and what is said then.
  - The test holds each of these without counting on how quick a program is, and passes fifty times while other builds run.
  - The numbers of tokens in `claude_code.rs` take every number that there is, as those in `agent/chat.rs` do since task 38.
  - The dot between a name and its detail in `rows.rs` is a text of its own, as `search.rs` has it since task 41: with a name written from right to left it still stands between the two. Test: all four
    pairs of directions.
  - What is drawn follows the theme the moment it changes: `current_theme()` of lurq tells nobody to draw again, `ctx.theme()` does. `message_box.rs`, `approval.rs`, `search.rs` and `sidebar.rs` still
    call the first in a render. A test changes the theme while each of them is shown, and `clippy.toml` forbids the call with its reason, as it does with `Icon::new`.
  - A shadow is whole on the pages of the handbook: the columns of `show.rs` cut it off where a component stands at their edge.
- **Not here.** Other faults: name them in your report.

### 54. Saved before the runner goes

- **Goal.** What a turn has said is on the disk before anything goes on that waits for its end, and three tests of the runner no longer fail now and then.
- **Files.** `crates/core/src/conversation/shared.rs`, `conversation.rs`, `conversation/changes.rs`, `work/room.rs` and the tests beside them; `scripts/dev.py` and the test of the handbook that writes
  its pages. At the same time task 53 changes `tools/commands/` and `agent/claude_code.rs`.
- **Given.** `Shared::stop` returns at once when no turn goes on, also while the end of the last one is still being saved (`saved < ended`). `Room::open`, `Room::stop_all`, `Rooms::stop` and `work.rs`
  rely on it, so a runner that closes in that moment goes before the last entries are saved. `room_that_is_dropped_ends_all_that_runs_in_it` fails about once in a hundred runs because of it.
  `room_stops_everything_and_can_be_used_again` and `changes_that_were_compared_too_late_are_tried_again` have each failed once while other builds ran, and nobody knows why.
- **Done when.**
  - After `stop()` everything is saved that the turn has said, or the reason is known why it cannot be, also when the turn had ended a moment before. A test calls it right after the end was seen, many
    times. Where there is nothing to wait for it returns at once, and it never waits for a chat that is gone.
  - Each of the three tests passes a hundred times while all cores compute. The report names what made it fail. If that was the runner and not the test, the runner is mended.
  - `python scripts/dev.py picture handbook_pages` writes all pages on a busy computer too. Today one test writes them all, at three to four seconds a page, and is stopped after two minutes for having
    said nothing.
- **Not here.** What is said and how it looks.


### 55. Tests that do not mind a busy computer

- **Goal.** A whole test fails only because of what it tests, also while all cores compute.
- **Files.** The tests in `crates/core/src/store.rs`; `crates/core/src/agent/claude_code/sign_in.rs`; `crates/core/src/tools/read_file/pdf.rs` and `pdf/`; the tests beside them. At the same time task
  54 changes `conversation/`, `work/room.rs` and `scripts/dev.py`.
- **Given.** Each of these three tests has failed once on 2026-12-24 while others built, and passes alone. `store_is_never_locked_for_ten_chats_at_once`: nothing waits until the other program holds
  its first lock and each reader has read once, so all ten chats can be done before. `claude_code_says_which_version_it_is`: `GRACE` gives `claude --version` one second more than the answer about the
  account. `read_survives_a_pdf_that_ends_its_reader`: the 30 s of `LONGEST` also count the start of the program that reads.
- **Done when.**
  - Each of the three passes a hundred times while all cores compute, together with the tests beside it.
  - What a person sees stays as it is: an account does not wait long for a version that never comes, a PDF that never ends is given up after as much reading as today, and a reader that does not even
    start is given up as well.
  - The other tests of the core are read for the same mistake, a number of seconds within which something else has to have happened. What is found is mended where it takes a few lines, and named in
    the report where it does not.
- **Not here.** What tools and agents do.


### 56. What the reviews have left

- **Goal.** What earlier reviews have found behind the screens, and nobody has mended yet, is mended, each with a test that fails without it.
- **Files.** In `crates/app/src` `known.rs`, `known/`, `chat/message_box/sent.rs`, `chat/attached/`, `chat/models/choice.rs` and `chat/end/again.rs`; in `crates/core/src` `helpers.rs`,
  `work/limits.rs`, `process.rs` and the program of the runner; `Limit` in `crates/link`; the tests beside them. Task 29 goes through the same files with a real runner as soon as the frame is there;
  30 and 31 have the look.
- **Given.** `Stage` in `crates/app/tests/all/support/` plays the runner for the window; what the runner itself does is tried by the tests of `crates/core`.
- **Done when.**
  - A chat that was begun when the runner went right after `Ask::Begin` does not stay in the list as an empty one.
  - A message that waits for a picture notes its page at Enter and not when it goes. New chat in ferry-times, paste a large picture, Enter, open another chat before the picture is read: "Back" leads
    to the chat that was begun, and not to the next empty new chat.
  - A waiting message that is taken back, or not sent for another reason, leaves the page as a normal send does (`show_again`): the project of the page is the one of the place, and another one can be
    chosen.
  - A picture that is still being read is not lost when ten other chats are opened meanwhile (`known/chats/list.rs`).
  - A server that another window changes, renames or removes does not keep the reason of its last failed sign-in in this one.
  - A helper whose task panics ends as failed. Now `Helpers::give` only logs it, and the chat counts as working until everything in it is stopped.
  - Windows shows no message box of its own when the file of a program is none, as a broken `codex.exe` or browser: the runner would hang until somebody clicks it away.
    `SetErrorMode(SEM_FAILCRITICALERRORS)` at the start of the runner should prevent it, for all that it starts too. A runner that crashes is not kept for the crash report of Windows, which takes 5 to
    44 s, and its agents and commands with it (`leave_no_crash_report` in `process.rs`). Both are tried with a program that breaks, and no box ever comes on the screen: the person may sit there.
  - The runner says which model has met a limit (`ran_as` in `work/limits.rs`), so that Claude Code's "Default" is shown as used up in a new chat and in the settings as well when "Opus" is, and the
    window no longer finds it out from the ends of the same chat by their time.
  - These ways have a test: "Add project" under the message box with a folder that the runner refuses (`chat.refused`), and on the first page; a trusted folder that is added on the page of a project
    (`stage.picks(..)`); an account that is being tried while the whole window closes; a model that is chosen by presses in the menu of an account on the page Agents, and that its row shows it at
    once.
  - Two tests no longer fail now and then: `server_form_takes_news_that_come_after_the_reply`, whose `is_open` asserts inside `until` that the open dialogs and what is drawn are the same, and
    `conversation_keeps_the_order_in_which_a_tool_was_sent_what_it_was`, which changes an entry in the database before it is saved. Others with the same two mistakes are looked for.
- **Not here.** What only looks wrong (30, 31), and what a real runner shows (29).

### 57. What the first try has found: new chats, the sidebar and what the runner says

- **Goal.** A tester has clicked through the window with a real runner for the first time. What was wrong in new chats, in the sidebar and in the sentences of the runner is mended, each with a test
  that fails without it.
- **Files.** In `crates/app/src` `known/chats.rs`, `known/chats/`, `known/remembered.rs`, `known.rs` (`model_name`), `chat/new.rs`, `chat/under_box.rs`, `chat/account_menu.rs`, `chat/agent_menu/`,
  `story/steps.rs`, `story/steps/`, `chat/step/`, `sidebar/`, `projects.rs`; in `crates/ui/src` `under_box.rs`, `sidebar.rs`, `agent_menu.rs` and `menu.rs` for where a menu opens; in `crates/core/src`
  what makes the sentences below, with `crates/link/i18n/en.json`. The tests beside them.
- **Given.** `PLAN.md`, "Window"; `Stage` and `scene` in the tests of the app; the runner to practise with, whose words are in `.claude/agents/tester.md`. The pictures of the tester are in
  `E:/projects/simpleharness/.claude/worktrees/trial-rest/target/shots/`, named below.
- **Done when.**
  - **A mode holds for the project it was chosen in, and Autopilot never goes along into another one.** Now a draft that was written for Temp with Autopilot stands in ferry-times, still with
    Autopilot, after a look at a chat there (`draft-temp.png`, `draft-moved.png`; `goes_into` in `known/chats.rs` says so on purpose, which was wrong). Whoever or whatever moves a new chat to another
    project, its mode begins there as that project's chats do.
  - A new chat with a text or a picture in it stays in its project: "New chat", Ctrl+N and the way back bring it as it was left, with its project, its agent and its mode. An empty one begins in the
    project of the chat that was shown before. Only "New chat" in a project's own row and the menu under the message box move a draft, and its text goes along. After the window was closed and opened
    again a draft is in the project it was written for, and its mode begins as that project's chats do.
  - An account that is signed out, has no key or a refused one is known before a message is sent: its button under the message box says so in the colour of what needs the person, and its menu leads to
    the sign-in, as in the agent menu. Now nothing tells it (`nw-new.png`). After sending, the sentence names the account if the agent has several of them. The model is said by its name and not as
    `claude-opus-5-6`: what the account cannot tell is taken from another account of the same agent that knows the model. In the agent menu the account of the first line stays on that line, and the
    name of the model gives way (`nw-menu.png`).
  - A long name of a project hides nothing else under the message box: it is cut first, and mode, account and tools lose their words only when it is as short as it can be (`add-more.png`). The
    question above the box may take two rows, cuts the name and not itself, and keeps its question mark.
  - A step that has begun something in the background never shows a person the words that are for the agent ("`task_output` reads what it prints", `started-open.png`). While the runner knows the
    command, the step opens its pane, as now. If it no longer does, because the project was removed or the runner was started again, the step opens to one sentence of ours: that it no longer runs, and
    that what it printed is not kept.
  - The chat that is shown is always to be seen in the sidebar. If it is opened from the search, by back and forward or by a notice, its project unfolds, the list is made longer up to its row, and the
    row is scrolled to. If the person folds its project afterwards, the row of the project is marked as the place where one is. After "Show more" there is "Show less" (`folded-shown.png`,
    `search-opened.png`).
  - In a low window the agent menu does not cover its own button and does not reach to the edge of the window: it opens where there is more room and scrolls when that is not enough
    (`n720-agentmenu.png`). The first Esc always closes a menu that has opened at an account's page: it sometimes did not (7 of 25 runs of a test, probably the tooltip of the button in `Menu::back`).
  - What Windows or a library says of an error is not for a person: "No connection could be made because the target machine actively refused it. (os error 10061)". Nobody answers there, the name is
    not known, it took too long, the certificate is not trusted, the connection broke off: these have sentences of ours in `link/i18n/en.json`, for servers and for APIs alike, and any other is said
    without its number. The log keeps the whole. `access_denied` of a sign-in is what a server says when the person has refused, and is said so. "Give its whole path." goes from the sentence about a
    folder that is not there, for a person can only choose one.
- **Not here.** The pages of the settings (58), the look of the frames (30, 31), what a real runner shows in the chat itself (29).

### 58. What the first try has found: the settings

- **Goal.** What the same try has found in the settings is mended, each with a test that fails without it.
- **Files.** `crates/app/src/settings/`, `crates/app/src/settings.rs`; in `crates/ui/src` `accounts.rs`, `servers.rs`, `name_value.rs`, `page.rs`, `controls.rs`, `dialog.rs`, `details/servers.rs`;
  `crates/core/src/mcp` for the time limit alone. The tests beside them.
- **Given.** `PLAN.md`, "Window"; the frames Agents Account Menu, Model Search, Add Another API, Add Server More Options, Settings General. The pictures of the tester are in
  `E:/projects/simpleharness/.claude/worktrees/trial-rest/target/shots/`, named below.
- **Done when.**
  - The menu of an account's models has a field to search as soon as there are more models than it shows at first, the same as in the agent menu of a chat: what is typed goes into it wherever the
    focus is in the menu, and Enter takes the first that fits. Now three hundred models can only be scrolled (`or-more.png`), and typing jumps to a model that begins with some of the letters
    (`or-typed.png`). An effort that is typed and taken with Enter closes the menu as a click does (`or-effort2.png`).
  - "Add account", "Another API" and "Edit API" say all that is missing or wrong at once, each at its field, as the dialog for a server does, and the focus goes to the first of them. The same with a
    name that is taken (`api-2.png`, `api-3.png`, `ds-dup.png`, `add-noname.png`).
  - "More options" in the dialog for a server scrolls so that what it has opened can be seen (`srv-more.png`). A time limit is at least one second and at most 24 hours; anything else is said at its
    field, and the runner takes nothing else either.
  - Where one of several is chosen, "Mode for new chats" on General and on the page of a project, the group is one stop of Tab, the arrow keys move in it, and Enter or Space chooses: an arrow key
    alone never turns on Autopilot. "Start with" opens on the line that is chosen, and what a screen reader hears of each line has the agent and the account.
  - After something was removed, an account, a server, a trusted folder, a variable, the focus is on the same control of the next one, or on the button that adds one.
  - While a failed server is tried again, why it failed and what it printed stay to be read until it is known how it goes.
  - The ring of the focus keeps a distance from the word of a small button without a ground, such as "Sign in" in the details (`foc-sign.png`).
  - `in_one_line` stands once and not four times (`settings/agents/remove.rs`, `settings/servers/remove.rs`, `chat/models/choice.rs`, `ui/src/accounts.rs`). An empty `SIMPLEHARNESS_PICTURES` counts as
    none.
- **Not here.** What 57 mends; the look of the frames (31).

### 59. What the first try has found: the chat

- **Goal.** A second tester has tried the chat and all that happens in it with a real runner. What was wrong is mended, each with a test that fails without it.
- **Files.** In `crates/ui/src` `message_box.rs`, `approval.rs`, `question.rs`, `step.rs`, `chat.rs`, `menu.rs`, `presses.rs` (task 31); in `crates/app/src` `chat/` without `chat/new.rs`,
  `side/file.rs`, `side/panes.rs`, `side/panes/`, `known/busy.rs`, what of a chat was seen in `known/remembered.rs`, the times in `sidebar/`; `scripts/dev.py`. The tests beside them.
- **Given.** `PLAN.md`, "Window"; `Stage` and `scene` in the tests of the app; the runner to practise with, whose words are in `.claude/agents/tester.md`. The pictures of the tester are in
  `E:/projects/simpleharness/.claude/worktrees/trial-chat/target/shots/`, named below.
- **Done when.**
  - Whoever presses Stop twice stops and sends nothing. Now Send takes the place of Stop at once, and the second press sends the draft (`124-two-presses.small.png`). For a second after Stop has gone
    Send hears no press of the pointer; Enter in the box is heard as always.
  - A chat that waited for an approval or an answer when its runner ended has the orange dot in the sidebar until somebody has looked at it, as one has that was working (`104-marks-before.png`,
    `104-marks-after.png`). Now its dot goes and nothing tells that its work stands still.
  - An edit that asks and whose pane was closed says what to do: in the place of its numbers stands "Show the change", which opens the pane again, the tip of the dim "Allow" says that the change has
    to be seen first, and Ctrl+Enter opens the pane instead of doing nothing (`16-ctrl-enter-after-close.small.png`, `132-narrow-edit-esc.small.png`). No press or key that has opened the pane allows
    as well, also not a second one right after it.
  - A double click on "Show more" in the agent menu chooses no model (`76-double.small.png`). The same holds for every line that comes to lie under the pointer because a menu or a list has just grown:
    `Presses` of task 31 is for that.
  - After an agent, a model, an effort, an account, a mode, a project or a server was chosen in a menu of the message box or of the row under it, the message box has the focus, so that one can write
    at once (`77-autopilot-new.small.png`); in a chat that asks, it goes where it was before. Esc gives it back to the button. These menus open on the line that is ticked and not on the first one.
  - "Next" and the arrows between several questions put the focus into the next question also when they were pressed with the pointer, as Enter does (`47-questions-3.small.png`).
  - In the approval of a server's tool a long value goes on under itself and not under the name of the tool (`54-server-asks-2.small.png`; the frame Approval Server Tool).
  - "Allow edit_file in this chat" says what it allows in words for a person, and they are exactly true, for each of our own tools that can be offered (`13-offers.png`; `offers` in
    `chat/approval/words.rs`). The tools of a server keep their names.
  - The ring of the focus around the line of a step does not touch its first letter (`127-step-ring.png`).
  - A picture in the pane of a file has the distance to the edges that a text has, and the step that opened it is marked as any other (`08-picture-name-click.small.png`).
  - Esc makes an enlarged pane small again, and only the next one closes it, a pinned pane as well (`87-enlarged.small.png`, `87-after-esc.small.png`). A pinned file stays in the other chats of the
    same project; a chat of another project does not show it, and has it again when one comes back.
  - A step that is opened at the end of a chat scrolls so far that what it opened is seen, and its own line stays in view (`29-stopped-open.small.png`).
  - A message of one's own of more than twenty lines shows its first twelve and "Show more", then "Show less"; what is copied is always the whole.
  - The times in the sidebar go on together: a chat above never shows an older time than one below it.
  - A tooltip only comes when the pointer was moved onto its place, and not when a pane or a step opens under it (`161-light-helper.small.png`). If that is lurq's own, it is a fault to report and
    stays.
  - `python scripts/dev.py run fresh` leaves the folder of the project to practise on the disk, without adding it, so that it can be added. `run again` opens a window onto the runner that is still
    there from the last one, which `run` ends, to see what happened after "Close and keep working". Both stand in `AGENTS.md` and in `.claude/agents/tester.md`.
- **Not here.** New chats, the row under the box for a signed-out account, where the agent menu opens, the step of an old background command (57); the settings (58).

### 60. What is left of the small points

- **Goal.** What the builders, reviewers and testers have noted in passing and what no other task has, so that nothing known is left when the module ends.
- **Files.** `crates/link/i18n/en.json`; in `crates/app/src` `story/steps.rs`, `chat/refused.rs` with what sets it, `sidebar.rs` and `sidebar/`; in `crates/ui/src` `step.rs`, `pane.rs`,
  `pane/whole.rs`, `rows.rs`, `rows/`, `sidebar.rs`, `controls.rs`, `dialog.rs`; in `crates/core/src` `agent/claude_code.rs`, `tools/path.rs`; `scripts/dev.py`; `crates/handbook/tests/all/pages.rs`;
  the tests beside them.
- **Given.** The sections of the tasks named below. A point that no longer holds, or that needs much more than some lines, is told in the report and not built.
- **Done when.**
  - "The runner, which does the work, can't be started:" stands on a line of its own and the reason below it, so that `C:` is not torn off its path (frames Runner Not Started, Runner Not Started In A
    Chat).
  - While there is no runner nothing goes on on the screen: the last step that ran says "Ran .. broke off" as in the frames Runner Starting Again and Runner Not Started In A Chat, and not "Running .."
    with a ring and seconds that go on. The same holds for helpers and commands in the details and in their panes.
  - A refusal above the message box goes when the same thing goes well: another folder is accepted, another mode, account or server is chosen. Now it stays until it is closed or something is sent
    (56).
  - A long command in the card of a step and in a pane can be read to its end with the keyboard: the card is a stop of Tab and the arrow keys scroll it (`ui/src/step.rs`, `ui/src/pane/whole.rs`).
  - "Stop" in a row of a pane keeps a ground of its own while the pointer is on the row: now both have the same one.
  - The dot between a name and what is told of it stands between the two also when the name is written from right to left (`named` in `ui/src/rows.rs`; `search` has it right since 41).
  - No button in the sidebar lies under the scroll bar or within 4 px of it, because lurq takes a press there for the bar.
  - The dots of a hidden value are as far apart as they are drawn: `PasswordInputPart::Mask` without the letter spacing of the text (31).
  - A dialog may be as high as the window has room for, less the distance that it has to the edge now: at 2560 x 1440 a long form does not scroll while half of the window is empty (31).
  - Adding a folder that the person's own folder lies in does not call it their own folder: `FolderKind` tells the two apart, and the sentence about it is true (11).
  - `stage` can play a runner that is there and gives no answer, and a test shows what the window says then (27).
  - Whoever counts tokens in `agent/claude_code.rs` never overflows, as in `agent/chat.rs` since 38.
  - No test of the core waits for a fixed time and then takes for granted that something has happened: those that 55 has named (`runner/ends.rs`, `runner/projects.rs`, `tasks.rs`, `codex/calls.rs`,
    `sign_in.rs`, `web.rs`) wait for what they want to see, or prove with a fixed time only that something did not happen.
  - `python scripts/dev.py picture handbook` comes to its end on a busy computer: now all pages are one test that says nothing for more than two minutes and is stopped.
  - The second press of a double click does nothing in the questions whether to delete a chat and whether to close the window: Cancel in `chats/delete.rs` and the buttons of `closing.rs` ask `Presses`
    as all others do since 31.
  - `AGENTS.md` names `tests/all/whole/` beside `Stage` and `scene`, in one sentence.
- **Not here.** Faults of lurq; how often something renders (32).

### 61. The words of a reply as they are written

- **Goal.** What Claude Code writes appears word by word, as in its own app and as DeepSeek's words do here. A trial with the real agent has shown (24 December, 11:30): a long reply is there only when
  it is finished, for up to half a minute there is nothing but "Claude Code is working", and after Stop nothing is left of what it had written. The practising agents write word by word, so no test has
  seen it.
- **Files.** `crates/core/src/agent/claude_code.rs` with `claude_code/`, `crates/core/tests/all/claude_code.rs`, a new recording in `crates/core/tests/all/recordings/`; what goes on after a stopped
  turn, if it needs it: `crates/core/src/conversation/history.rs` and its tests; "Agents" in `PLAN.md`.
- **Given.** `claude --include-partial-messages` with `-p --output-format stream-json` writes a line `stream_event` for each piece, and after them the whole block as before. `Step::Text` in
  `crates/link/src/turn.rs`: pieces are joined as they are. `agent/chat.rs`, which does this for DeepSeek. The scripted model in `tests/all/support/model.rs` and in `src/bin/prove/`, against which the
  real Claude Code runs without an account.
- **Done when.**
  - The words of a reply come in pieces while they are written, and the whole text that is kept and shown in the end is letter by letter the same as before: nothing twice, nothing missing, the empty
    line between two messages, half an emoji at the edge of a piece. A test with a recording of the real program (2.1.312, against the scripted model) shows it, and one with a program that writes no
    pieces at all.
  - After Stop the chat keeps what was written until then, also when the window is opened anew. Whoever goes on in this chat, Claude Code itself or another agent, knows these words: a test against the
    real program and the scripted model shows what the model is told in the next turn. Claude Code's own session may not have half a message.
  - When a request breaks off in the middle and Claude Code asks again, the beginning does not stand there twice as if it had been said twice. If this needs a step that takes something back, it goes
    through `link`, the kept chat, the helpers and the window, with a test for each.
  - Pieces of what Claude Code thinks, of the arguments of a tool and of an agent below it are not shown. "Asks again", limits, refusals, how full the conversation is, and the end of a turn are told
    as before.
  - A reply of 3,000 words that comes in pieces of a few letters costs the runner and the window no more than one of DeepSeek does. What the runner writes and sends for it is counted before and after.
  - A helper does the same in its pane, and what it hands back to the agent that asked is the same as before.
  - No agent tells the person about the empty folder that it works in: the real Haiku has said "I read it from the ferry-times project, not the empty not-the-project folder". The sentence in
    `ClaudeCode::folders` asks it to keep that to itself; for Codex the same, if its instructions name one.
- **Not here.** Codex: `codex exec --json` gives whole messages only, and `codex app-server`, which gives pieces, is experimental and reads the person's own settings. What it would take is told in the
  report, from its help and its schema, and nothing is built for it.

### 62. What the plan promises

- **Goal.** Two readers have held every sentence of `PLAN.md` and `docs/tools.md` against the code (24 December, at 972f6ef). No promise is missing outright, and some are kept only in part. After this
  task they are kept.
- **Files.** Core: `mcp/servers/values.rs`, `agent/codex/catalogue.rs`, `agent/chat/models.rs`, `conversation/history.rs`, `conversation/keeper.rs`, `tools/commands.rs`, `tools/approval.rs`.
  `link/src/agent.rs`, `link/src/approval.rs`. App: `printed.rs`, `chat/end.rs`, `chat/message_box.rs`, `chat/approval.rs` with `approval/words.rs`, `known/connection.rs`, `side/changes.rs`,
  `side/details/work.rs`, `side/tasks.rs`, `story/steps/words.rs`. `ui`: `output/`, the tooltips of a command's line, `ui/tests/all/message_box.rs`. The texts and tests beside them,
  `docs/tools/servers.md`, `docs/tools/commands.md`, `PLAN.md`.
- **Given.** The sentences are quoted with each point.
- **Done when.**
  - "What it does, in a few words for you" (`docs/tools/commands.md`, `description` of `run_command`): what an agent says of a command can be read where the pointer or the focus rests on the command,
    in the chat, in the rows of the background tasks and in an approval: the agent's name and its words, and below them the whole command. It is never shown in the place of a command, and never alone,
    for it is only what the agent says. Without such words all is as now. No drawing changes.
  - "The runner keeps up to 64 MB of each output, the window shows you the last 4 MB": the line above a long output says that this much before it is not shown, and not that it is not kept. Where the
    runner itself has let go of the middle it goes on saying "not kept".
  - "With each file stands who changed it last, an agent or one of its helpers" (`docs/tools/writing.md`): a file that a helper has changed says for whom, "by Claude Code, for Codex", as the pane of
    background tasks does.
  - "An older runner that still works is left to finish" (`PLAN.md`): while the window waits for one, it looks again by itself every few seconds, goes on as soon as that one has ended or has nothing
    to do any more, and says meanwhile what it waits for. "Try again" stays. Nothing flickers while it looks.
  - "At a limit the row says which account it is" (`PLAN.md`): also when the agent gives no time, and when the money of an account is used up, as soon as an agent has more than one account. The button
    beside it stays as it is.
  - "`${NAME}` in a value reads an environment variable" (`PLAN.md`): in a locked value as well, as somebody expects who locks `Bearer ${GITHUB_TOKEN}`. An error names the field and the variable,
    never the value. What is filled in is hidden from the agent like the locked value itself. A `$` that begins no such name stays as it was typed. `docs/tools/servers.md` says it.
  - "This model can't see pictures", while the chosen one is known to see none (`PLAN.md`): `Model` in `link` says of each model whether it sees pictures, or that nobody knows. The runner takes it
    from the list of Codex and from that of an API (`input_modalities`), and the window no longer knows the name of a single model. A runner or a window without the field goes on working.
  - Changing the agent or the model never makes a message fail because of earlier pictures: a model that sees none is told in words that there was a picture, as is done with those that are too many.
    Only pictures of the message itself are refused, as now.
  - "An agent that works with it just then is not stopped" (`PLAN.md`, removing an account) has a test with a runner.
  - The second press of a double click that opens the large picture or the search does not close it again when it falls beside it (left over from 31).
  - The four tests of `ui/tests/all/message_box.rs` that show a picture hold `alone()` of `parts.rs`, because another test counts the pictures that lurq keeps.
- **Not here.** What 32, 59, 60 and 61 build. Another look for an approval or a step.

### 63. Scrolling with the wheel held down

- **Goal.** The person asked for it on 24 December: "add scroll when mouse wheel is held down". Whoever presses the wheel, holds it and moves the pointer away from there scrolls towards the pointer,
  faster the farther it is, as in a browser. The release ends it.
- **Files.** `ui`: `controls.rs` (`scroll`), `controls/scrolled.rs`, `sidebar.rs`, `settings_sidebar.rs`, `search.rs`, `picture.rs`, `question.rs`, `approval.rs`, `message_box.rs`, `reply/block.rs`,
  `screen.rs`, and the tests beside them; tests of the app: `transcript.rs`, `panes.rs`, `sidebar.rs`, `settings.rs`. `PLAN.md`, `docs/lurq-faults.md`.
- **Given.** lurq brings all of it, switched off: `middle_button_autoscroll(true)` on `ScrollVertical`, `ScrollHorizontal`, `ScrollBoth` and `VirtualizedList`. How it goes is in its
  `src/app/runtime/autoscroll.rs`, how it is tried without a window in `tests/runtime/middle_autoscroll.rs`. Its `ScrollArea` has no such switch, and a renderer of our own is not told its scroll
  state. So `controls::scroll` stands on `ScrollVertical` afterwards, and all who use it see and hear what they did before: the bar, the label with its stop for Tab, the keys, `id`, `key`, the scroll
  state, the sizes.
- **Done when.**
  - With the wheel held down one scrolls the chat, the changes, files, helpers and background tasks in the panes, a long output, code and diff, the details, the sidebar and that of the settings, every
    page of the settings, the search, the pictures above the message box, an approval, a question, and a picture in its own size, that one sideways too.
  - A box in the chat that can itself go up or down takes it, as in a browser. One that has nothing to scroll, or only sideways, leaves it to the chat.
  - The chat: pulled up while an agent writes, the view leaves the end and stays where one reads, with the button that leads back. Pulled down to the end it follows again. Through a chat of thousands
    of lines, also as fast as it goes, no frame shows an empty stretch and nothing jumps back.
  - Pressing and releasing the wheel does nothing else: no chat is opened, no step folded, nothing sent, no menu or pane closed, and the focus and what is selected stay. Esc while it scrolls ends the
    scrolling and nothing more: no turn is stopped, no pane, question or menu closes with it.
  - A link in a reply does with a press of the wheel what it did before.
  - What lurq itself scrolls without such a switch, so the body of a dialog, a menu, a text field, stays as it is. It is written into `docs/lurq-faults.md` under "What is missing", and also that
    `ScrollArea` has none and that the mark cannot take a colour of the theme. Nothing is built around it.
  - The box of twenty lines on the page of controls in the handbook shows it.
  - `PLAN.md` says it in a sentence, under "Chat" or where the window as a whole is described.
- **Not here.** Scrolling that goes on after a short click on the wheel. A mark of our own.

### 64. What the second try has found: the settings

- **Goal.** A tester has gone through everything beside the chat a second time (24 December, at 972f6ef). Nothing broke. This task mends what they found on the pages and in the dialogs of the
  settings, and 65 the rest.
- **Files.** `ui`: `servers.rs`, `accounts.rs`, `settings_sidebar.rs`, `dialog.rs` with `dialog/`, `page.rs`, `notice.rs`, `name_value.rs`. App: `settings.rs` with `settings/`, `server_form/`,
  `projects/`. Core: `reach.rs`, `agent/chat/` for the address of an API. Their texts and the tests beside them.
- **Given.** The pictures of the tester, `C:/Users/lurkm/AppData/Local/Temp/claude/s/919021017059/scratchpad/try2-rest/<name>.png`: 192-twice, 195-figma-off, 196-pg-off, 179-local-3, 140-start,
  149-pstart, 305-addkey-wrong, 45-removed, 76-acc-codex2, 91-api-odd, 151-twice, 240-gone-settings, 272-720-tab, 259-1200. The frames `settings-*`, `add-*`, `edit-*`, `replace-account-key`.
- **Done when.**
  - By keyboard, whoever presses "Reconnect" or "Sign in" of a server keeps the focus where a second Enter does no harm: on that button as long as it is there, also when it comes back, otherwise on
    the row. It never goes to the switch by itself. Now the second Enter switches the server off.
  - By keyboard, switching a server off or on leaves the focus on its switch, also when the button beside it comes or goes.
  - Whatever takes away the control that has the focus gives the focus to what stands for it then: "Reconnect", "Sign in", "Cancel" and "Sign out" on the pages of the settings, also when they were
    pressed with the pointer (then without a ring). Opening the settings or the page of a project by keyboard puts it on the entry of that page in the sidebar of the settings, and so does removing the
    project whose page is open.
  - "Add server" shows what a failing program printed, as the list of servers does, in the same box with its copy button.
  - "Start with", in General and on the page of a project, says beside each account that cannot work now what is the matter, in the words of the account menu of a chat: "Signed out", "Key refused",
    "No key", "Not installed". It can be chosen all the same.
  - A key that is refused is selected as a whole, in "Add account", "Add key" and "Replace key": the next one that is pasted takes its place.
  - "Add account" offers no agent that is not installed: its line in the choice is dim and says "Not installed". If the only thing one could add is such an agent, the page says so already.
  - The address of an API may end in `/chat/completions`, `/models` or a slash: that end is taken off, and the field and the list show what is kept. Everything else is told as now.
  - A folder that is trusted already is not added again, and the page says so where it says why a folder is refused: "`<folder>` is trusted already."
  - The page of a project whose folder is gone says so as its chat does, in the same words, and the trusted folders below can still be read and removed.
  - For a screen reader each "More", "Remove", "Edit", "Reconnect", "Sign in" and each switch of the settings names whose it is, as in "Remove Postgres". What is seen stays as it is.
  - `runner.log` names in "a server or an API was not reached" which server or API it was, by its name. No address, for a key can stand in one.
  - The ring around "More options" leaves the arrow room. In a notice a path breaks after a folder and not after "E:". The same thing is said in the same words in the settings and in the chat:
    "doesn't accept".
  - A press on the note under a name that is refused is not heard by what lies under it.
- **Not here.** The sidebar of the chats, the menus of a chat and what stands under the message box (65). Another look for a page or a dialog.

### 65. What the second try has found: the sidebar, the menus and the message box

- **Goal.** The other half of what the tester found beside the chat (24 December, at 972f6ef), with what the reviews of 59 and 60 left over.
- **Files.** `ui`: `controls.rs` (`tip`), `rows.rs` with `rows/`, `sidebar.rs`, `menu.rs` with `menu/`, `agent_menu.rs`, `under_box.rs`, `search.rs`, `message_box.rs`, `question.rs`, `pane/list.rs`,
  `details.rs`. App: `sidebar/`, `chats/`, `chat/project_menu.rs`, `chat/servers_menu.rs`, `chat/message_box.rs`, `chat/end.rs`. Their texts and the tests beside them.
- **Given.** The pictures of the tester, `C:/Users/lurkm/AppData/Local/Temp/claude/s/919021017059/scratchpad/try2-rest/<name>.png`: 317-tip, 318-tip-after, 22, 23, 11-hover-website, 156-untrust,
  65-or-none, 232-agentmenu-after, 213-deleted, 215-archived, 221-brought, 123-agentmenu, 127-accmenu, 17-project-menu, 226-search, 18-project-menu-tip, 61-n720-new-agent, 137-removed-acc,
  251-pg-press, 324-sent-none, 326-old-none, 135-chat-replaced, 60-n720-side. The frames `servers-menu`, `details-states`, `project-menu`, `agent-menu`. lurq's `Tooltip` takes the pointer on purpose,
  so that one can move onto it; it has `placement`, `over` and `offset`.
- **Done when.**
  - A tip never lies over something one may want to press next. For the rows of the sidebar and of its sister in the settings it stands to the right of the row, over the page. In a menu it stands
    beside the menu, for a button in a list beside that button. Whoever rests on a row until its tip shows, goes to the next row and clicks at once has clicked that row, up and down, in the sidebar
    and in every menu. Where the window has no room beside, it stands below the last row or above the first.
  - Enter in a menu with a search that finds nothing does nothing: one types on, Backspace works, Esc closes it and gives the focus back.
  - After a chat that is not shown was deleted, archived or brought back by keyboard, the focus stands on the row that has taken its place, or on the last one, or on "New chat" if there is none. After
    "Show more" it is on the first row that was not there before, after "Show less" on "Show more". After "Replace key" from a turn that failed it is in the message box.
  - Under the message box long names give way first: that of the project, then that of the account, each down to a few letters. Mode and tools keep their words until that is not enough. Nobody has to
    guess whether it is Autopilot.
  - Of two projects whose folders have the same name each one says in the quiet colour, behind its name, the nearest folder above in which they differ, as in "website · client-a": in the sidebar, in
    that of the settings, in the search and under the message box. Others look as before. A path in the project menu is cut so that its end can be read.
  - A turn that failed because of an account that was removed since says that this account has been removed, and not that the agent is signed out.
  - In the tools menu a server that can't connect has "Reconnect" in the place and the look of "Sign in", as in the details of a chat; its tip says why it can't. It connects anew and switches nothing.
  - Without any account the message box says why nothing is sent: Enter puts the focus on "Add an account", which stands there in the attention colour then, and the tips of the dim "Send" and "Try
    again" say "Add an account first".
  - Two questions wait in a chat and somebody double clicks the cross of the first: only the first is dropped (left over from 59: `Question::turns` in `ui/src/question.rs`).
  - In the lists of the panes and in the details a press on the last pixels of a row beside the scroll bar is one on the row, as it is in the sidebar since 60.
  - The tip in the project menu does not begin with "·". The scroll bar of the agent menu leaves room to what stands beside it.
  - In a window of 720 by 480 the sidebar that is laid over the page shows the open chat each time it opens, also after another chat was opened or the window was made smaller meanwhile. The tester saw
    it once at an old place: if that cannot be brought about, a test for these cases is enough.
- **Not here.** The pages and dialogs of the settings (64). Scrolling with the wheel held down (63). What a second try of the chat will find.

### 66. Time and copy under messages

- **Goal.** The person said on 24 December, with two pictures of the Claude Code desktop app: "we are missing actions and timestamps below user and agent messages". Under each message of theirs and
  under each reply a quiet row says when it was, and copies the words. The row has room for what tasks 68 and 69 add to it.
- **Files.** `ui`: a new `under_message.rs` with its texts, `chat.rs`, `clock.rs`, `copy.rs`, `theme.rs` (symbols), the pages of the handbook for a chat. App: `chat/transcript/` (`yours.rs`, `row.rs`,
  `lines.rs`, `reading.rs`), `story.rs`, `story/lines.rs` with `story/lines/`. The tests beside them, also `quick.rs`.
- **Given.** Frames, as pictures in `E:/projects/simpleharness/target/frames/`: `components-chat.png` ("Under your message and under a reply"), `tests-passed.png`,
  `earlier-message-under-the-pointer.png`, `components-controls.png` ("Tip"). Each entry has its time already, `Entry::at`; nothing changes in the runner. `Clock::by_the_minute` ticks, and
  `Clock::zone` knows the zone. `copy.rs` has the button that says for two seconds that it has copied.
- **Done when.**
  - Under a message of the person, at the right: when it was sent, then copy. Under a reply, at the left: copy, then when the reply ended. The order of the buttons is that of the drawing, and those
    that nothing stands behind yet are not there.
  - The row of a reply stands below the last line of its turn, whatever that line is, and only once the turn has ended, however it ended. Copy takes the last text of the turn, as the agent wrote it. A
    turn without words, or a message of pictures alone, has the time and no copy.
  - (Changed by task 74.) The row of the last message and of the last reply is always there. An earlier one shows while the pointer is anywhere on that message or reply or on the row itself, and while
    the focus is in it. Tab reaches its buttons.
  - The row stands in the space between two messages that is there anyway: nothing moves when it comes or goes, and the distances stay as they are. Below the last line of a chat there is room for it.
  - The time: "just now" for less than a minute, then "1 minute ago", "3 minutes ago", "1 hour ago", "5 hours ago", "1 day ago", up to "6 days ago"; from then on the date, "17 December", with the year
    if it is another one. The tip over it says the day and the time of day in full. It goes on by itself, by the minute.
  - Whoever listens to the window instead of seeing it hears what each button does and to which message it belongs.
  - A long message of the person had a copy button of its own since task 59: the row takes its place.
  - The pane of a helper has no such rows.
  - The tests that count renderings (`quick.rs`) say that a minute that passes, a word that comes in and a pointer that moves over the chat render nothing but the rows that change.
  - `PLAN.md` says it, under "Chat".
- **Not here.** Edit, going back and a new chat from here: tasks 67 to 69. Pinning a message, reading it aloud and a side chat.

### 67. The runner goes back in a chat, and begins one from another

- **Goal.** What stands behind "edit", "go back" and "new chat from here" under a message. An agent that goes on afterwards knows only what is still in the chat.
- **Files.** `link`: `messages.rs`, `chat.rs`. `core`: `conversation.rs` with `conversation/` but for `changes.rs`, `work.rs` with `work/`, the program of the runner, `bin/practice/`. The app only
  where a new entry or answer has to be known so that it builds, and `story/lines/`. The tests beside them.
- **Given.** The transcript is ours: an agent that has no session of its own in a chat is told the chat as text (`conversation/history.rs`), and a session that turned out to be gone is kept as `NULL`
  with the turn in which that was seen. The window takes back what stands behind a number when it hears `Next::Back`, which came only after a crash until now. No number of an entry is ever given
  twice. `Ask::Say` begins a turn. What the command lines of Claude Code and Codex can do is not enough: the one has no documented way to go on from the middle of a session, the other copies only
  whole ones. So all agents are told the chat as text.
- **Done when.**
  - `Say` can take the place of a message: it names the number of an entry `Said`, and this message and all that came after it go out of the chat as the new one comes in, in one step. If the new
    message is refused, for a picture say, nothing has gone.
  - One can go back without saying anything: the message with that number and all after it go, and the answer brings back its words and pictures. A chat of which nothing is left stays, empty and with
    its name.
  - Both are refused in plain words while a turn runs, a question waits or a helper works, and if the number is not that of a message that is still there. A command in the background goes on and stays
    in the list of tasks.
  - After that every window that has the chat open shows it so, one that opens it later as well, and after a restart of the runner it is still so. The mark and the time of the chat in the list are
    those of the turn that is the last now.
  - An agent whose last turn began behind that point loses its session, for it would remember what is gone; one that has worked only before it keeps it. The next turn tells the first what is still in
    the chat and nothing else, pictures included. A test with the scripted Claude Code, Codex and API agents holds the words against it.
  - The changed files of the chat stay as they are, and so does its list of changes: the files are as they were changed. (Putting them back is task 69.)
  - A new chat begins from another one, up to and with a given entry: a message of the person is asked for as "all before it", a reply as "all up to its end". It is in the same project, with the same
    mode, a name with the next free number, "Last CSV row missing 2" (the name is cut first if it is too long), the entries with their times, the pictures they name, and of the list of changes the
    files that these entries tell of. No agent has a session in it. The two chats have nothing to do with each other from then on: one can be deleted, renamed or gone back in without the other.
  - It begins with an entry that says which chat it goes on from, at the end of what was copied. If a reply of the other chat still goes on, all before that turn can be copied.
  - A chat of 20,000 entries is copied, and gone back in, in less than half a second, and the runner answers others meanwhile.
  - A window or a runner of the version before this one is not misled: what it does not know is refused in words, as now.
  - The practice runner can do all of it, for the tests of the whole.
- **Not here.** The buttons (68) and the files (69).

### 68. Edit a message, and a new chat from here

- **Goal.** The pencil and the fork in the row under messages do what they show.
- **Files.** `ui`: `under_message.rs`, `message_box.rs`, `chat.rs` with their texts, the handbook. App: `chat/message_box.rs` with `chat/message_box/`, `chat/attached.rs` with `chat/attached/`,
  `chat/transcript/`, `known/chats/sending.rs`, `known/chats.rs`, `story/lines/`, `chats.rs`. The tests beside them, one of the whole among them.
- **Given.** Task 66 has the row, task 67 what the runner does. Frames, as pictures in `E:/projects/simpleharness/target/frames/`: `message-under-the-pointer.png`, `editing-a-message.png`,
  `new-chat-from-a-reply.png`, `components-chat.png` ("An earlier message being edited", "Where a chat goes on from another one").
- **Done when.**
  - The pencil puts the words and pictures of that message into the message box, with the focus at their end. The box says that a message is being edited, what goes when it is sent and that files stay
    as they are. The message stands as it is in the chat, and all after it stand dimmed.
  - Sending puts the new message in the place of the old one and begins the turn, with the agent, model and account that are chosen in the box at that moment. If the runner refuses it, everything is
    as before, the words are still in the box and the reason stands above it.
  - Esc in the box, the cross in it, and a second press on the pencil end it: nothing in the chat has changed, and what stood in the box before is there again. Whoever goes to another chat and comes
    back finds it as it was. After a restart of the window the box has its old draft.
  - The fork opens a new chat at once and shows it. Under a reply it holds everything up to there, with an empty box. Under a message it holds everything before it, and the message stands in the box,
    ready to be changed and sent. Under the first message this is a new chat that has only the box filled.
  - The new chat says at the end of what was copied which chat it goes on from; a click on the name opens that one. If it is gone by then, the name is no link.
  - While an agent works in the chat, its edit buttons are dimmed and their tip says that the agent has to be stopped first; the fork works for everything before that turn. The same holds in a chat
    that waits for an answer.
  - Both work by keyboard. Pressing twice in a row does not make two chats.
  - Nothing of this is there in the pane of a helper.
  - `PLAN.md` says it, under "Chat".
- **Not here.** Going back with the files: task 69.

### 69. Going back to before a message, with the files

- **Goal.** The curved arrow under a message takes the chat back to before it and, if the person wants, puts the files back as they were then.
- **Files.** `link`: `messages.rs`, `changes.rs`. `core`: `conversation/changes.rs` with `conversation/changes/`, `conversation/database.rs`, `conversation/shared.rs`, `conversation.rs`, `work.rs`,
  `tools/change.rs`. `ui`: a new `going_back.rs` with its texts, `under_message.rs`, the handbook. App: a new `chat/going_back.rs`, `chat/transcript/`. The tests beside them, one of the whole among
  them.
- **Given.** Task 67 takes the chat back. The frame is `E:/projects/simpleharness/target/frames/going-back.png`. The runner knows of each file that an agent changed with our tools how it was before
  the chat and how it is, `chat_files` and `chat_texts`; how it was in between it does not keep yet. What a command changes nobody knows.
- **Done when.**
  - From now on the runner keeps, for each turn, how every file was before the first change that our tools made to it in that turn: its text, or that it was not there. What holds now for kept texts
    holds here too: nothing of a file that is likely to hold keys, nothing over 1 MB. All of a chat together stays within 64 MB, the oldest go first. It goes with the chat.
  - The arrow asks first, in the dialog of the drawing: the message and when it was, what goes out of the chat, a switch for the files, on, and each file with what happens to it. "Cancel" is the white
    button. Without files there is no switch.
  - A file is put back only if it still is as an agent has left it. One that somebody else has changed since, one that is too large, may hold keys or is no longer within reach is in the list with the
    reason and stays as it is. Those come first and do not count in "Put 2 files back as they were"; of many files the last ones are behind "Show more". `components-chat.png` shows it, "Going back
    with many files". Where there is no room, the path is cut first, then the name, never the reason. What was new is deleted, what was deleted comes back, what was moved goes back to its place. The
    end of lines and the encoding are as they were.
  - All files are looked at once more at the moment of the press. If one cannot be written, the others and the chat are not left half done: either all is as before, or the answer names what could not
    be put back, and the chat has gone back.
  - Then the message's words and pictures stand in the message box. If something else is written there, they come before it, with an empty line between: nothing is lost.
  - The list of changes of the chat, the panes and the lines of the steps that remain agree with the files afterwards.
  - While something works in the chat the arrow is dimmed like the pencil. It works by keyboard.
  - It never touches a file outside the project and its trusted folders, and in "Workspace read" it puts files back all the same: the person has pressed the button, not an agent.
  - `PLAN.md` says it, also that changes made by commands stay.
- **Not here.** Taking a step back back again. Files that other programs changed.

### 70. What the second try has found: writing, choosing and answering

- **Goal.** What a tester found on 24 December at 1702ab1 when they wrote messages, chose models and answered questions, is mended, each with a test that fails without it.
- **Files.** `ui`: `presses.rs`, `keys.rs`, `menu.rs` with `menu/`, `agent_menu.rs`, `message_box.rs`, `question.rs`, `picture.rs`, `clock.rs`. App: `chat.rs`, `chat/message_box.rs` with
  `chat/message_box/`, `chat/attached.rs` with `chat/attached/`, `chat/refused.rs`, `chat/agent_menu.rs`, `chat/account_menu.rs`, `chat/question.rs`. Their texts and the tests beside them.
- **Given.** The tester's pictures and notes: `C:/Users/lurkm/AppData/Local/Temp/claude/s/919021017059/scratchpad/try2-chat/`. `Presses` (`crates/ui/src/presses.rs`) keeps the second press of a double
  click from what has just come into the place of the first. It goes by the time at which the window hears a press, not by the time at which it was made.
- **Done when.**
  - A double click on "Show more" in a long list of models only shows more. Now: the frame that makes 300 lines takes 0.3 seconds, the second press waits behind it, is taken for a new one and chooses
    the model that has just come under the pointer: the chat goes to another agent unasked. In the end no press reaches a line, a button or a row that was not yet on the screen when it was made,
    however long a frame takes. This holds for all that stands on `Presses`.
  - A press on Send is heard as soon as the button looks as if it were. Now it is deaf for a second whenever Stop has gone, also when the agent has ended by itself and nobody has pressed anything. In
    the end: after a press on Stop it stays a second, for the next press can still be meant for Stop; when the agent has ended by itself it is as long as a double click. In both cases the button is
    dimmed for as long.
  - A double click on Send does not stop the turn it has begun: that stays as it is.
  - Several questions: with Ctrl+Enter the next one comes and the focus is in it, where one writes or chooses, also if the answer before was chosen with the pointer. Now nothing has the focus and what
    is typed is lost.
  - Esc in the message box closes or stops what it closes or stops now. If there is nothing, the focus stays in the box, and the draft too.
  - What is said above the box about a picture goes with that picture when it is removed, and with the message when it is sent. Now "notes-not-a-picture.txt was left out" still stands there after
    three messages.
  - Pictures can be dropped anywhere on the chat, and on the page of a new chat. The box shows that it takes them as it does now.
  - Whoever chooses a signed-out account with the pointer sees no ring in the settings that open. The ring is for the keyboard, everywhere.
  - The dot in the chosen circle of a question is half as wide as the circle, so that one sees it at a glance, dark and light.
- **Not here.** Tooltips that come though the pointer stands still: a fault of lurq. Editing an earlier message: task 68.

### 71. What the second try has found: steps, panes and times

- **Goal.** What a tester found on 24 December at 1702ab1 in the steps of an agent, in the panes and after the runner had ended, and what was left over from tasks 55 to 62, is mended, each with a test
  that fails without it.
- **Files.** `ui`: `explained.rs`, `step.rs`, `details.rs`, `accounts.rs`. App: `story/steps.rs` with `story/steps/`, `chat/step.rs` with `chat/step/`, `chat/approval.rs`, `side.rs` with `side/`,
  `frame/room.rs` with `frame/room/`. `core`: the start of a runner in `conversation/database.rs`, `work.rs`, the tool that reads pages. `scripts/dev.py`. Their texts and the tests beside them.
- **Given.** The tester's pictures and notes: `C:/Users/lurkm/AppData/Local/Temp/claude/s/919021017059/scratchpad/try2-chat/`, above all `s-262-kb-card-end.png` and `035-planned.png`.
- **Done when.**
  - The card over a long command shows it as it is, line by line, whether the agent has said something about it or not. Now thirty lines run together into one paragraph, and what stands behind a `#`
    looks like a comment. The ring stands around the text and not on it, and no letter is under the scroll bar.
  - Whoever opens a pane from the details with Enter has the focus in the pane, and Esc closes it and gives the focus back to where it was. Now the pane opens, the details go, nothing has the focus
    and Esc does nothing. The same after "Show the change" in an approval, also with a double click.
  - Steps that only read are one line, "Explored 2 folders, 8 searches", also if the agent has changed its plan between them, for that is not shown there. Now ten such lines stand below each other.
  - "Wrote csv_rows.rs" leads to the change as "Edited csv.rs" does, and looks like it.
  - The step of a page that was read shows what stands on the page, and not what is written around it for the agent.
  - What broke off because its runner ended has ended when it was last heard of: a helper that had worked for a second does not say "broke off, 11 s" after the restart, and the end of such a turn does
    not have the time of the restart, for the row under a reply shows it (task 66).
  - An approval for `send_to_task` shows the words of the agent at once. `chat/approval.rs` reads `chat.tasks` without following it, and the question can come before the task.
  - What a window is refused because an agent is not installed or signed out is no line in the log of the runner: it is no fault, and it hides what is.
  - `python scripts/dev.py ui` begins a new session by itself when the window has forgotten the old one after some minutes and answers with 404.
  - The heading of the first start has the type `Large`, as drawn (`first_start_heading` in `accounts.rs`), if it does not yet.
- **Not here.** Words that were on the screen and not yet saved when a runner was killed: they are gone, less than a second of them, and that stays.

### 72. Replies as the models write them

- **Goal.** A reply looks as the model meant it, also where strict Markdown reads it in another way. Found by the person on 24 December: DeepSeek had listed its tools under bold headings and counted
  on from group to group. The first group was a list, all others ran together into one paragraph each.
- **Files.** `ui`: `reply.rs` with `reply/`, above all `reply/written.rs` and `reply/unfinished.rs`; tests `replies.rs`. Handbook: `pages/replies.rs`. App: only a test and a picture, in `tests/all/`.
- **Given.** `written` changes the text before lurq reads it, by the places that `pulldown-cmark` gives, and does so already for pictures, tags and formulas. Two rules of Markdown are behind the
  fault: a list can begin right below a line of text only if its first number is 1, and a single line break is a space. Neither lurq nor `pulldown-cmark` has a switch for them.
- **Done when.**
  - A line that begins with a number of one to three digits, a `.` or `)`, and a space begins a list, also right below a line of text, and counts on from that number: `**Shell**`, then `7. ...`, `8.
    ...` in the next lines. The same in a quote and in an item of a list. A year at the beginning of a line begins none.
  - A single line break in a reply is a line break, in paragraphs, quotes and items. Agents write for a terminal, where it is one.
  - A line of dashes right below a text is a line across. It makes no heading of that text.
  - A table right below a line of text is a table, also one without `|` at the ends of its lines.
  - Points and numbers that are indented by two spaces or more below a numbered item belong to it, also below the tenth and later ones, where Markdown asks for four.
  - `**Note:**text` is bold and shows no stars. `**/*.rs`, `2**8` and names with `_` stay as they are written.
  - Blocks of code, code in a line and addresses are not touched by any of this.
  - While the words come in, nothing jumps: a line is a list as soon as its number and the space are there, and in the end the reply looks as if it had come at once, wherever it was cut. The test that
    cuts a reply at every place has the new forms in its texts.
  - The button that copies a reply gives what the model wrote. What was marked and copied has the line breaks that one sees.
  - The page of the handbook has a reply with all of these forms.
- **Not here.** Formulas: they stay as they are written. Files and web pages in the panes: they show their source.

### 73. The line around the window goes round its corners

- **Goal.** The person said on 24 December, with a picture: "app window corners are broken". The thin line around the window ends before each corner, and the round part has no edge.
- **Files.** `ui`: `window.rs`, tests `window.rs`. App: `frame.rs`, `start.rs`, `outside.rs` if Windows has to be asked. Handbook: `frame.rs`, `start.rs`. `docs/lurq-faults.md`.
- **Given.** `chrome` in `ui/window.rs` lets lurq draw the line (`ChromeBorderPolicy::Visible`): four straight strips along the edges, `border_layers` in lurq's `components/window_chrome.rs`. Windows
  11 rounds the window itself, for we ask it to with `with_rounded_corners(true)`: by 8 pixels at a scale of 100%, more at a larger one. So it cuts off the ends of the strips, and in the curve nothing
  is drawn. The line that Windows could draw is switched off by lurq (`set_border_color(WindowBorderColor::None)`).
- **Done when.**
  - The line goes around the window in one piece, through all four corners, in the colour and width it has now, dark and light, in the app and in the handbook.
  - It follows the rounding of Windows at every scale: nothing of the line is cut off, and nothing of the window stands outside of it.
  - A window that fills the screen has no line, as those of other programs.
  - Where Windows does not round, the corners of the line in the app are square as well: beside another window (snapped), and on Windows 10.
  - It is drawn over the title bar, the page and what dims them, and takes no press: the outermost pixels still resize the window, and in a window that fills the screen the button to close still hears
    the very corner.
  - It renders only when the window's size or state changes: `quick` holds that.
  - The fault is in `docs/lurq-faults.md`, with a small example, for lurq is the user's.
- **Not here.** Another shadow or another radius of the window. Square corners in the handbook: it asks Windows nothing, and a second copy of these calls costs more than the fault. So beside another
  window and on Windows 10 its line stays round, and a bit of the title bar's and the page's ground stands outside of it in the corners.

### 74. The row under a message shows only under the pointer, and fades

- **Goal.** The person said on 24 December, after they had tried task 66: "actions and timestamp should only show when I hover over the component that combines actions + timestamp and a message with
  appear/disappear anim like in claude code".
- **Files.** `ui`: `under_message.rs`, its tests, the page of the handbook for a chat. App: `chat/transcript/under.rs`, `chat/transcript/lines.rs`, `chat/transcript/row.rs`, tests `under_messages.rs`,
  `quick.rs`, `quick/`. `PLAN.md`, under "Chat".
- **Given.** Now the rows of the last message and of the last reply are always there (`Under::stays`), and any other one shows while the pointer is somewhere on the lines of its message or reply, over
  the whole width of the chat. It is there or not, without a way between. lurq moves the opacity of an element by itself (`.transition(..)`), and menus have their times from `theme/menus.rs`.
- **Done when.**
  - No row is always there, that of the last message and of the last reply neither.
  - A message and its row are one block, and the row shows while the pointer is in that block. For a message of the person the block is as wide as the wider of the bubble and the row, and has the
    pictures above the bubble in it: in the empty space beside a bubble nothing shows. For a reply it is the width of the text, from the line with the agent's name down to the row, with all steps and
    the spaces between them.
  - From the message one gets to the buttons without the row going, and from one line of a reply to the next without a flicker.
  - It fades in and fades out, each in 160 milliseconds, the time in which a menu opens. If the pointer comes back while it fades out, it comes back from where it is. Where the person has switched
    animations off in Windows, it is there and gone at once.
  - With the focus in it, it shows as well, and Tab reaches its buttons. Whoever listens to the window finds them at any time.
  - Nothing moves: the row stands in the space that is there anyway, and below the last line there is room for it.
  - The fade renders nothing. A pointer that goes over a long chat, or a chat that is scrolled under it, renders only the rows that come and go.
  - `quick_a_pane_renders_of_the_chat_only_the_step_that_opens_it` failed once in the run of all tests, with one `LineRow` more in one of the two chats that it compares, and passes alone. Find out
    which row that is, and make the test say what it means without failing on a busy computer.
  - `PLAN.md` says when the row shows.
- **Not here.** The drawings: they are changed at the same time. The other buttons: tasks 68 and 69.

### 75. Every control shows the hand, and the message box the text cursor only where one writes

- **Goal.** The person said on 24 December, trying the app: "controls inside chat composer (where I write the message) should change cursor to pointer on hover, right now no matter where inside the
  composer - I see caret cursor".
- **Files.** `ui`: `theme/controls.rs`, `message_box.rs`, `screen.rs` for what a test needs, and any component in which the new test finds a wrong cursor; tests of `ui` and of the handbook.
- **Given.** lurq shows the cursor of the innermost element under the pointer that names one, and its `Button` names none (`ui/button.rs`; `ui/segmented.rs` and `ui/toggle.rs` neither). So each of our
  buttons shows whatever is around it: the arrow in most places, the text cursor in the message box, where the whole box names it, and in a reply, where the text does (`reply.rs`).
- **Done when.**
  - Everything one can press shows the hand, wherever it stands: every kind of button (main, quiet, plain, with a symbol only, of a menu, chooser), segments, switches, rows, lines of menus, links,
    pictures that open. That comes from the look of the component, not from each place that uses it.
  - What cannot be pressed now shows the arrow, also in the message box and in a reply.
  - In the message box the text cursor shows over the place where one writes, with the room around the text, and nowhere else: between the controls and around them it is the arrow. A click there still
    goes to the text, as before.
  - Other fields to write in, those of the settings and of the dialogs, have the text cursor over their text, and the hand or the arrow over what else stands in them.
  - A test of the handbook goes over every page and holds that whatever can be pressed shows the hand and whatever is disabled does not, so that a new component cannot forget it.
- **Not here.** Cursors for dragging a pane wider or moving the window.

### 76. The last small things

- **Goal.** What the reviews of the other tasks have left is mended, so that nothing known is left in the window.
- **Files.** Those that are named with each point. Of the other tasks only 91, 93 and 94 of `modules/everyday.md` are still being built, and they touch little of the window.
- **Done when.**
  - *Focus.* With a pane open in a window of 836 to 1363 pixels, the settings that were opened from the sidebar lying over the page keep the focus on their entry (`frame/room/focus.rs`, `is_way_there`: the sidebar asks for its button only where the sidebar of the settings has no place). A test at 1180 pixels.
  - *Focus.* If a change to be allowed takes the place of a pane that has the focus, the focus goes into the new pane, never onto a button that allows (`chat/asking.rs`, `opens_what_is_proposed`).
  - *Approval.* What an agent wants to type into a running command is shown as a command is: whole, in a card over the row, if it has several lines or does not fit into one.
  - *Wheel.* With the wheel held down one scrolls in the body of a dialog (`ui/dialog/sheet.rs`) and in the card of the agent menu (`ui/agent_menu.rs`) as everywhere else.
  - *Sidebar.* A jump to a chat far down shows no frame in which the other rows are missing. Five comments that say what something is give way to names: `ui/sidebar/near.rs` (`STEP`, `and`), `app/sidebar/chat.rs` (`Held`), `scrolls_away` in the app's tests, `HIGHER` in those of `ui`.
  - *The row under a message.* A row that is made under a pointer at rest, exactly where the copy button or the time comes, is not drawn whole for one frame before it fades in (`chat/transcript/under.rs`, `ui/under_message.rs`: `within_style` lights it before `is_drawn`; lurq `runtime.rs` 3588 to 3617, `node.rs` 6180). The test holds the first frame that has the row, with the pointer on `under-2-copy`.
  - *A long message.* Unfolding one that moves the view by more than 256 pixels at once keeps what was selected in it (`ui/controls/scrolled.rs`: the row that the list holds on to can be dropped then). Try it first: if nothing is lost, leave the code and write the test.
  - *Handbook.* On the page `agent_menu`, in the menu `not-listed`, the account opens its own menu instead of closing the whole one (`handbook/pages/agent_menu.rs`: the menu `accounts` stands beside the other one and not in it, unlike in `menus.rs`).
  - *Tests.* `whole_asks_nobody_any_more_when_the_runner_was_killed` waits until the runner has written the question before it ends it. A test holds that the details of a chat are scrolled as before after a visit to the settings.
  - *Time.* `Guard` in `crates/ui/src/approval.rs` and `leads_on_after_a_second_press` in `crates/app/src/frame/room/focus.rs` measure by the time of day, so a clock that is set back lets Allow through too early. `Clock::passed()` of `ui` serves both, once it can be seen from the app.
  - From 78: in the card of usage "Week, Sonnet" (85 px) loses its last letters when it is at 100 % and resets on a Monday or a Wednesday, for about 80 px are left; it is whole under the pointer. Look whether the column can have 6 px more there.
  - From 72, found besides: points far in right below a plain line (`Files:\n    - a.rs\n    - b.rs`) are shown as words with a dash; models write that often, so it belongs into this task. Rarer and left: `1. a\n  - b`, then a block of code with two spaces, then `  - c`: the point `c` is not inside item 1; `999. a\n  1. b\n1000. c` shows 1000 as words; a closing fence left alone inside a paragraph is taken for an opening one.
  - From 79, look once: the new handbook state "Extra usage, and a plan that is not known" as a picture, and the frames of usage beside their pictures in light.
  - From 65: in a narrow window "Remove from list" in a project's menu by keyboard, then Esc, leaves the focus nowhere. 529d444c mended this for chats only.
  - From 65, look: `crates/app/src/settings/lines.rs:55` reads `is_attached` as "is there now". Can a control there go while its line stays? If so, as `Dialogs::has_or_still_draws` does it.
  - From 65, for `docs/lurq-faults.md`, once 92 is in and only if 0.87.0 still has it: what another thread writes can stay undrawn until something beside it changes (`Ctx::mark_dirty_targets` against `refresh_dirty_subtrees`). The example is `E:/projects/simpleharness/target/handover/tools/task-65/lurq-lost-update.rs`: it lost 27 of 185,493 writes.
  - From 92: `whole_names_puts_away_and_deletes_a_chat` fails now and then under load (4 of 32 on lurq 0.85, 5 of 28 on 0.87). "Bring back" keeps its menu open until the answer comes, the test waits only for `chat-1`, and its next press on `title-bar-name` closes that menu. Probably `window.awaits_that_it_is_gone("chat-bring-back")` after `window.awaits_id("chat-1")` in `crates/app/tests/all/whole/work.rs`. This is the test that failed on 24 December at 20:31 as well.
  - From 88: a row for `dev.py notice <number> [away]` in the table of commands in `AGENTS.md`. It is no part of the task any more: that file steers every agent, so the user decides.
- **Not here.** Anything new. What concerns the runner alone is task 95 of `modules/everyday.md`.

### 77. The runner knows how much of an account is used

- **Goal.** A window can show of every account how much of its limits is used, when they reset, and how much money or how many credits are left, as its maker last said it.
- **Files.** `link`: `agent.rs`, `messages.rs`, its sentences. `core`: `agent/mod.rs`, `agent/claude_code.rs` with a new `agent/claude_code/usage.rs`, `agent/codex.rs` with a new
  `agent/codex/usage.rs` and what it shares with `agent/codex/sign_in.rs`, `agent/chat.rs`, `agent/chat/models.rs`, a new `work/usage.rs` beside `work/limits.rs`, `work.rs`, `work/windows.rs`,
  `bin/practice/accounts.rs`. The tests of both crates.
- **Given.** All of this was tried on 24 December with Claude Code 2.1.312 and Codex 0.164.0, and started no model.
  - Claude Code answers `claude -p "/usage" --output-format stream-json --verbose` with an `assistant` line of the model `<synthetic>` that has `usage_report`: `rate_limits.limits[]` with `kind`
    (`session`, `weekly_all`, `weekly_scoped`), `percent` (used, 0 to 100), `resets_at` (ISO), `scope.model.display_name`; and `extra_usage` with `is_enabled`, `monthly_limit` and `used_credits` in
    cents, `currency`. It takes about 15 s and costs nothing. `rate_limits` and `limits` can be `null`: not known. The shape is marked experimental by its maker. Its `system/init` line names `usage`
    in `slash_commands`; where it does not, the text would go to the model.
  - While a turn runs it writes `rate_limit_event`: `rate_limit_info` with `rateLimitType` (`five_hour`, `seven_day`, `seven_day_opus` and so on), `resetsAt` in seconds and only sometimes
    `utilization`, from 0 to 1.
  - Codex: `codex app-server`, spoken to as the sign-in does, `account/rateLimits/read` with `{"excludeResetCreditDetails": true}`. `rateLimitsByLimitId` is a map of `{limitName, primary, secondary,
    credits, planType}`; a window is `{usedPercent, windowDurationMins, resetsAt}`, in seconds, or `null`; `credits` is `{hasCredits, unlimited, balance}`, the balance a text without a currency. Two
    seconds. With a key it answers an error.
  - DeepSeek: `GET /user/balance`, asked already for `standing`: `balance_infos[]` with `currency`, `total_balance`, `granted_balance`, `topped_up_balance`, all texts. OpenRouter: `GET
    {base}/credits`, `total_credits` less `total_usage`, in dollars; where that is refused with 403, `GET {base}/key` with `limit_remaining`, which can be `null`.
- **Done when.**
  - What a window hears of an account is plain data: limits, each with its length in minutes, the model it is for if only one, the share used in whole percent and the time at which it resets if that
    is known; extra usage, how much is spent of how much; money, how much is left and what of it was paid in and given; credits, a number or unlimited; when all this was said; whether it is asked just
    now; and why it could not be said, or that this account does not say it at all. Money is never a float. What is missing is "not known" and never 0.
  - A window asks for an account and says whether an answer from before will do. All windows hear the answers, all of them whenever one has changed, and once after `Follow`, as with the limits. An
    answer from before will do for five minutes with Claude Code and Codex and for one with an API, unless one of its limits has reset since. "Refresh" asks again, but no account twice within 20 s. By
    itself the runner asks only after a turn, for the account of that turn, and only while a window is there. Two asks at once for the same account are one, and never more than two programs run for
    this at a time.
  - Claude Code is asked without tools, servers, settings of the person and a kept session, in an empty folder, and ended at its first line if that does not name `usage`: nothing ever reaches a model.
    A `rate_limit_event` with `utilization` renews that one limit.
  - A window of Codex is known by its length, not by being the first or the second. `account/rateLimitResetCredit/consume` would spend something: it is never sent, and a test holds that.
  - DeepSeek can name money in two currencies: both are told, one with nothing left only if the other has nothing either.
  - An API of which we do not know how to ask is not asked and says so.
  - A refusal, a program that does not answer in time and one that is too old each give a sentence. What was known before stays, with its time.
  - What was last said is there again after a restart. An account that was removed, signed in anew or given another key has nothing from before.
  - No account id, no mail address and no key or token from such an answer goes into a log, an error, the database or a test. The answers in the tests have invented numbers.
  - The practice agents say what the drawings show, so that `dev.py run` has something to see.
  - `PLAN.md` says it, under "Accounts".
- **Not here.** Anything that is seen. What a turn or a chat has cost. Going on by itself after a reset.

### 78. The card, the rows and the menu lines of usage

- **Goal.** Every part of the drawings of usage is a component of `ui` and stands in the handbook in each of its states.
- **Files.** `ui`: a new `usage.rs`, a new `details/usage.rs`, `details.rs`, `details/context.rs`, `settings_sidebar.rs`, `under_box.rs`, `agent_menu.rs`, their texts. The handbook: `pages/details.rs`
  with `pages/details/`, `pages/settings.rs`, `pages/settings_sidebar.rs`, `pages/under_box.rs`, `pages/agent_menu.rs`. The tests of both.
- **Given.** The frames, as pictures in `E:/projects/simpleharness/target/frames/`: `settings-usage.png`, `usage-numbers.png`, `usage-with-money.png`, `usage-states.png`, `usage-nearly-used-up.png`,
  `usage-turn-at-the-limit.png`, `usage-account-menu.png`, `usage-agent-menu-model-at-the-limit.png`, and the components in `usage-components-settings.png` ("Usage of an account", "Usage of all
  accounts"), `usage-components-details.png` and `usage-components-chat.png` (the last row under "Settings row"). The components take what they show as plain data of their own; what the runner says is
  task 77.
- **Done when.**
  - The card "Usage" stands below "Context" and is built like it: heading with an arrow, the value, a small bar; a click opens its rows, and whether it is open is kept outside. The heading names the
    limit and says "used" of a share and "left" of money. For money there is no bar. The bar is the one of "Context", made once for both.
  - A limit is orange from 90 percent on, in the heading, in its row and in the bar. Money is orange below 1 dollar or 7 yuan, or below 1 of another currency.
  - The rows of an account on the page: name, limit, bar, share, when it resets. The bar takes what room is left, so that in a narrow window no text is cut but the name, which ends in "…" and is whole
    under the pointer. Money and credits have no bar. Without numbers there is one line with what to say and at most one button.
  - An account that is asked just now for the first time turns; one with numbers keeps them while it is asked again. What was not answered stands below the old numbers with their time.
  - Shares, times and money are written in one place, by `Words`: "46% used", "resets at 16:40", "resets tomorrow at 09:00", "resets on Monday at 09:00" and the short form of the card, "resets Mon at
    09:00"; "$8.42 left", "¥56.10 left", another currency with its letters. 100 percent only if it is used up: 99.6 is 99. Less than a cent is not "$0.00 left".
  - In the row under the message box and in the menus a long name of an account gives way with "…"; the time, the share and the money are never cut.
  - The settings have the entry "Usage" between "Agents" and "MCP servers".
  - Everything can be reached and read out: a bar says its share, a row reads as one sentence.
- **Not here.** Where the numbers come from, and the page itself: task 79.

### 79. Usage in the window

- **Goal.** One sees how much of the quota is used and how much money is left: in the details of a chat, under the message box when it gets short, in the menus of accounts, and of all accounts in the
  settings.
- **Files.** App: a new `known/usage.rs`, `known.rs`, a new `side/details/usage.rs`, `side/details.rs`, a new `settings/usage.rs`, `place.rs`, `chat/under_box.rs`, `chat/account_menu.rs`,
  `chat/agent_menu/`, `chat/models/instead.rs`, their texts; the tests beside them and one of the whole. `PLAN.md`.
- **Given.** Task 77 says it, task 78 shows it. The frames are named there.
- **Done when.**
  - The card stands in the details of every chat whose chosen account says something, and shows the account in the message box: change the account or the model there, and it follows. In its heading
    and under the box count only the limits that hold for the chosen model; the opened card lists all. While nothing is known there is no card.
  - From 90 percent on, or with little money, the account under the message box says it in orange, "Work · 92% used", "Main · $0.42 left". At its limit it says when it is back. If extra usage is on,
    it says what is left of it instead, "Work · $16.80 left", for there the work goes on and costs money.
  - Each account in the menu under the box and at the top of the agent menu says how much is used or left, in grey. What it says now, "Signed out" or "back at 16:00", goes before.
  - The page "Usage" in the settings lists the agents and accounts in the order of the page "Agents". "Sign in", "Replace key", "Add key" and "How to install" do what they do there. "Add money" opens
    the page of the maker in the browser: DeepSeek https://platform.deepseek.com/top_up, OpenRouter https://openrouter.ai/settings/credits. "Refresh" asks all of them again and turns while it does.
    Below stands when the oldest of the shown numbers was said, and which APIs do not say anything.
  - The window asks when something is about to be shown: the account of the open chat, the accounts of a menu that opens, all of them for the page. It never asks while nothing of it can be seen, and
    does not ask more often because something renders.
  - Without an account the page says so and leads to "Agents".
  - A new number renders the card and nothing else of the chat; a test counts it.
  - `PLAN.md` says it: the card in the table of the details, the page in the settings, the lines of the menus.
- **Not here.** What a turn or a chat has cost. A notice of Windows. Going on by itself after a reset.

### 80. More room between a message and its row

- **Goal.** The person said on 24 December, trying the app: "we need bigger gap between message bubble and status". The status is the row with the time and the buttons.
- **Files.** App: `chat/transcript/` and the tests that measure it. `ui`: `under_message.rs`, only if a measure belongs there.
- **Given.** The row is 24 high and fills all of the distance between two blocks: the bubble ends where the row begins, and the next block begins where the row ends. The drawings show how it is meant
  to be, `message-under-the-pointer.png` and `editing-a-message.png` in `E:/projects/simpleharness/target/frames/`: the row 8 below its message and 8 above what follows.
- **Done when.**
  - From one block to the next it is 40: 8, the row, 8. The same after a message, after a reply and where a block has no row, and whether the row shows or not, so nothing moves when it comes. Above
    the first block it stays as it is.
  - On its way from the message to the row the pointer never leaves them: the 8 between the two belong to them. The 8 below the row do not.
  - While a turn goes on, there is as much room below its last line as its row will take, so nothing moves when it ends, and below the row of the last reply it is as far to the message box as before.
  - What is guessed of a line that has not been measured yet counts the new distances too: a chat of 5,000 entries opens at its end without a jump, and a place in the middle is found again.
  - The pane of a helper stays as it is.
- **Not here.** Anything else of the row.

## Left out

Known before the building begins. None of it is drawn or planned for this step.

- A program to install, a release build, updates, and a symbol of our own for the taskbar. `dev.py open` starts it from the project.
- A log of the window. What goes wrong is said on the screen, and the runner has a log of its own.
- A message of Windows when a chat needs the person and another window is in front.
- Messages that wait in a row while an agent works.
- A reason for the agent when something is denied. The runner would take one.
- Searching what was said in chats. The runner finds chats by their list alone.
- Making the sidebar or a pane wider by hand.
- Several windows at once: they work, for the runner allows it, but nothing is done for them.
