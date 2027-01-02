# Scripts in JavaScript

Commands of your own, pipelines, extensions and the short scripts of agents all run JavaScript. This page is the one API for all
of them. The user agreed to it on 25 December 2026. What is marked v2 is only written down, so that nothing of v1 has to be
changed for it, and is built when the user asks for it.

## Five rules

1. **One module, `"app"`.** `import { chat, project } from "app"`, as `lurq_js` already does it. UI comes from `"lurq"`.
2. **The same name means the same thing everywhere.** What kind of script it is decides which parts it gets, never how a part
   behaves.
3. **Every function is one of our tools, or a question to you.** `project.run` is the tool `run_command`, `web.read` is
   `web_fetch`. So modes, approvals, trusted folders, the log and Stop work by themselves, and nothing is built twice.
4. **A script can do nothing that is not in its manifest.** `export const manifest` stands at its top. You see it before the first
   run, before any code has run.
5. **It has a version.** `api: 1` stays as it is. What is added later breaks nothing.

## Who runs what

| | Started by | Lives in | Where it runs |
|---|---|---|---|
| **Command** | you with `/name`, or an agent if the command allows it | `.simpleharness/commands/name.js` | runner |
| **Pipeline** (v2) | you or an agent | `.simpleharness/pipelines/name.js` | runner |
| **Script of an agent** | an agent: `browser`, `computer`, later `run_script` | nowhere, it is thrown away | runner |
| **Extension** (v2) | the app | a folder with `extension.json`: `actions.ts`, `window.tsx` | runner, and the window for its UI |

A command, a pipeline and an agent's script are the same thing for the engine: a file with an async function. A pipeline is a
command that starts agents and shows its steps. So a pipeline can be started with `/fix-bug` too, and an extension can bring
commands.

## A command

```js
// .simpleharness/commands/changelog.js  ->  /changelog
import { args, chat, project, you } from "app";

export const manifest = {
  api: 1,
  description: "Prepares the notes for a new version",
  input: "patch, minor or major",
  uses: {
    chat: "send",
    project: {
      read: ["docs/**", "*.toml"],
      write: ["CHANGELOG.md"],
      run: ["git log", "git tag"],
    },
  },
};

export default async function () {
  const kind = args.text || await you.choose("Which version?", ["patch", "minor", "major"]);
  if (!kind) return;
  const log = await project.run("git", ["log", "--oneline", "v0.4.0..HEAD"]);
  await chat.send(`Write the notes for a ${kind} version into CHANGELOG.md:\n${log.output}`);
  if (await you.confirm("Shall I tag it?")) await project.run("git", ["tag", "v0.4.1"]);
}
```

## The manifest

| Field | Means |
|---|---|
| `api` | the version of this API that the script is written for |
| `description` | stands in the slash menu |
| `input` | what one writes after the name, shown in grey. For a pipeline or an action one line for each value: `{ bug: "What goes wrong" }` |
| `uses` | all that it can do, see below. What is not there fails |
| `when` | `{ agents: true }` lets agents call it as a tool. In v2, `{ hidden: true }` keeps it out of the menu |

```ts
uses: {
  chat?: "read" | "send";                          // send includes read
  chats?: "open";                                  // new chats, in which its text waits for you
  project?: {
    read?: string[];  write?: string[];            // paths and patterns inside the workspace: "src/**", "*.md"
    run?: string[];                                // a program and how its arguments begin: "git log", "npm run build"
  };
  secrets?: Record<string, string>;                // its name and what it is for: { GITHUB_TOKEN: "publishes releases" }
  // v2
  web?: string[];                                  // sites: "api.github.com"
  agents?: number;                                 // how many it may start at most
  browser?: true;  computer?: string[];            // programs by name: "Paint"
}
```

- **It is plain data.** It is read without running the file, so it holds no variables and no functions. If it is not that, the
  command is in the menu in grey and says why.
- **Asked for at once.** `import { project } from "app"` without `uses.project` is an error when the file is loaded, and not in
  the middle of the third step.
- **No manifest at all** is fine for a small command: then it has only `args`, `you`, `show`, `store` and `chat.fill`, none of
  which can do harm. The question before its first run then says that it wants nothing.
- **`run` has no shell.** Program and arguments are given apart, so `git log` in the manifest can never become `git log; del *`. A
  script that needs a shell names it: `"powershell"`, and that is said to you as a warning. A program is named without a path and
  without quotation marks, and as the script starts it: `git` is not `git.exe`, and `git log` is not `git -c x log`.
- **It is a limit, not a key.** The mode of the chat still counts: in "Workspace read" a command asks before it changes or runs
  something, also what you have allowed.
- **A program is a big permission.** Even `git log` can write a file, with the right option, and `node` or `npx` can do anything.
  So the question shows every program in orange, "It can do anything that you can", but for a few that we know to be harmless, and
  of those only with arguments that we know: `git log`, `git describe`, `git tag`, `git status` and `git branch`. With any other
  argument one of these asks each time, in every mode, for you have been told that it can do no harm. Git then starts no program that
  the settings of the repository name, but for one: a filter for the files, as Git LFS has it, that `git status` needs.
- **A secret goes to a program and never to the script.** `uses.secrets` names each with what it is for, and
  `project.run("gh", ["release", "create"], { secrets: ["GITHUB_TOKEN"] })` gives it to that program, in the environment variable of the
  same name. What the program prints of the value is `[hidden]`, also in what the script gets, shows, keeps or tells the agent; see
  [secrets](tools/commands.md#secrets) and what that cannot do. The question before the first run names them, in orange. It names the
  secret of the project in which the command runs, and only then one for every project. That a file of the project names a secret gives
  nobody a right to it: nothing happens before your yes.
- **What the script reads of the chat** has `[hidden]` for each of your secrets, also for one that no program was given yet: what an agent
  has answered, as `chat.send` and `chat.last` give it, `chat.name`, and the paths of `chat.changes`. If the secrets cannot be read, the
  call fails, and a script that may read the chat does not begin.
- **A value that the script has read from a file** goes on as it is to `project.write`, `project.edit` and `project.run`. The step, the
  question, the task and the log show `[hidden]` for it, and so does what the script shows and what `store` keeps. That is so for each of
  your secrets, also for one that no program was given yet. A file with a value in its name is not changed, for the chat keeps the names of
  files.
- **A secret that you type after the command**, as in `/deploy <secret>`, reaches the script as you wrote it, in `args`. Your message, the
  title of the chat and all that is saved have `[hidden]` for it, and so has what the script shows, keeps or sends, as if a program had
  been given the value. If you go back, the box has the text with `[hidden]`, and the command does not begin until you have written the
  value there again. If the secrets cannot be read, it does not begin and says why. This is for secrets that the app knows, and for what
  you have sent: a text that is still in the box is saved as you wrote it.
- **If a secret is not there**, "Add secret" opens with its name. The command goes on once it is saved, and gets the error `denied` if you
  close that.
- **At most 12 entries of a kind.** Else a bad one could hide in a long list.
- **A pattern** stands in the question as it is, with how many files it is now: `docs/**`, 14 files. One that takes in everything
  says "every file of the project". It counts from the project's folder and is compared with where a file really is: `*` and `?` stay
  within a name, so `*.md` are those at the top, and `**` is any number of folders. There is no `..`, no drive and no `\` in it.
  Capital and small letters of a to z are the same. Files of a trusted folder are only in a pattern for everything, `**`. A folder that
  only the agents of this chat were let into is no trusted folder for a command: what it does there asks each time, in every mode, and
  also with `**`.
- **Opening a chat gives no orders.** In v1 the text of a new chat waits in its box, for else a command could set an agent to work
  in another chat without having asked for it.
- **Names** have small letters, digits and hyphens only, so that no two look alike. A name that Windows keeps for itself, such as
  `con`, cannot be one, and a skill or a command of ours of the same name is another entry in the menu.
- **An extension has the same manifest**, as `extension.json`, for it is a whole folder. A pipeline has it too; one copied from
  Claude Code, which has `meta`, is read as well.

What you see before the first run is made from it, in our words, with what could do harm first and in orange. It is drawn as
`Command First Run`, `Command Changed` and `Command Item` on the page `Chat`:

> **/changelog** from ferry-times wants to
> **tell** the agent what to do, and read this chat · **run** `node scripts/notes.js …` (it can do anything that you can) · **run** `git log`, `git tag` · **change** `CHANGELOG.md` · **read** `docs/**`, `*.toml` (17 files now)
> `Deny`  `Allow until it changes`

## The parts

```ts
/** What you wrote after the name. */
export const args: { text: string; words: string[] };

/** The chat in which the script was started. */
export const chat: {
  id: string; name: string; agent: string; model: string | null; mode: Mode;   // as they were when it began
  send(text: string, options?: { agent?: string; model?: string; plan?: boolean; skill?: string; files?: string[] }): Promise<Reply>;  // when the turn is over
  fill(text: string): void;                          // only into the message box
  last(): Promise<Reply | null>;
  changes(): Promise<{ path: string; added: number; removed: number }[]>;
};
export const chats: {
  open(text?: string): Promise<void>;                // a new chat in this project; the text waits in its box, and you send it
};

/** What became of a turn, also of one that did not end well. */
type Reply = { text: string; agent: string; model: string | null; ended: "done" | "stopped" | "failed" | "limit"; error: string | null };

/** You. Each gives null if you close it. */
export const you: {
  ask(question: string, options?: { placeholder?: string }): Promise<string | null>;
  choose<T>(question: string, choices: (T | { label: string; about?: string; value: T })[]): Promise<T | null>;
  confirm(question: string, options?: { yes?: string; no?: string }): Promise<boolean>;
  tell(text: string): void;                          // a line in the chat
  notify(title: string, text?: string): void;        // a notice of Windows
};

/** The folder of the project and its trusted folders. In a worktree `folder` is the one there, and `name` stays that of the project. */
export const project: {
  name: string; folder: string;
  read(path: string): Promise<string>;
  write(path: string, text: string): Promise<void>;
  edit(path: string, from: string, to: string): Promise<void>;
  find(pattern: string): Promise<string[]>;
  search(pattern: string, options?: { in?: string }): Promise<{ path: string; line: number; text: string }[]>;
  run(program: string, args?: string[], options?: { folder?: string; seconds?: number; background?: boolean; secrets?: string[] }): Promise<{ code: number | null; output: string }>;  // null while it goes on in the background
};

/** Kept between two runs, for this script alone: in this project with all its worktrees, or everywhere. */
export const store: { get(key: string): Promise<any>; set(key: string, value: any): Promise<void>; delete(key: string): Promise<void> };

// From here on v2.

/** Another agent works on something and gives its answer back. The names are those of the workflows of Claude Code, so that theirs can be copied over. */
export function agent<T = string>(task: string, options?: { agent?: string; model?: string; label?: string; schema?: object; isolation?: "worktree" }): Promise<T>;
export function parallel<T>(tasks: (() => Promise<T>)[]): Promise<(T | null)[]>;
export function pipeline(items: any[], ...steps: Function[]): Promise<any[]>;
export function phase(name: string): void;

export const web: { read(url: string): Promise<string>; search(words: string): Promise<Result[]>; fetch(url: string, init?: RequestInit): Promise<Response> };
export const browser: Browser;                       // as in docs/tools/web.md, with the names of Playwright
export const computer: Computer;                     // as in docs/tools/computer.md
export const secrets: { get(name: string): Promise<string> };   // extensions only, each named in the manifest

/**
 * Into the answer: of a tool, or of a command as a line in the chat. `{ image: "out/boat.png" }` is a picture of the project and
 * `{ markdown: "**Done.**" }` a text as a reply has it; anything else that is no text is shown as JSON.
 */
export function show(value: any): void;
```

What fails throws an `AppError` with a `code`:

| Code | |
|---|---|
| `denied` | you have said no, or wait for a plan |
| `stopped` | the chat has ended |
| `not-in-manifest` | `uses` does not name it |
| `not-found` | there is no such file, program, agent or skill |
| `limit` | it is too much, see [below](#how-much-a-command-can-do) |
| `offline` | it needs a window, and none is open: all of `you`, `chat.fill`, `chats.open` |
| `failed` | anything else, such as a text that `project.edit` does not find |

That a program ends with another code than 0 is no error: `project.run` gives the code. Neither is a turn that was stopped or has met
a limit: `chat.send` says so in `ended`.

## When an agent calls a command

Add `when: { agents: true }` beside `api: 1` in the manifest. That permission has its own line in the first question.
Adding it later asks again, even for a command in your own folder. You can still run the command yourself.

An agent or helper finds [use_command](tools/skills.md#use_command) through `find_tools`. Its step says **Used /image**.
Open it to see the steps of the command, what went in and what came back. Stop ends the call.
The agent gets the lines of `show` and the return value, in order. A line of `you.tell` is for you: it stands in the chat, and the agent
is not told of it. A returned promise is awaited. A picture that the command shows with `show({ image: "out/boat.png" })`, or returns
as that object, goes to the agent with the answer. Of `{ markdown: "..." }` it gets the text as it is written, without the pictures
that are named in it. A failure gives the agent the error code and the reason.

The command can use only what its manifest names and the caller may do in this chat. In "Workspace write" the programs that it names run
without another question, as when you start it. The first use of a secret asks even
in Autopilot. A helper that only reads cannot call a command that names writes or programs, change the store or send a notice.
Questions from `you.ask`, `you.choose` and `you.confirm` go to you with the command and agent names.
`chat.send`, `chat.fill` and `chats.open` fail with `not-in-manifest`, even when named. That limits a chain to two commands.
One you start can wait for an agent, which can call a second command while the first waits. That second one cannot start another turn.

## A run

- **Refused** before it begins, nothing of it is in the chat, and its text stays in the message box with the reason: with a picture, with
  an account that is gone, if its file is gone or cannot be used, or if the [worktree](worktrees.md) of the chat is gone or would not have
  it. Once it has its line in the chat, that says what became of it, also that you have not allowed it.
- **In the chat.** A command you start stands there as your message, with all that you wrote, also while it waits for its first question.
  It is no turn. Below it is one line, folded: "Running /name 10 s", then "Ran /name 14 s". Opened, it shows whose command it is and each of
  its steps, and of a fault the file and the line. The reason of a fault stands below all that it has shown, in the words of the command.
  One that was stopped before it began says "Run /name" with "not started".
  No agent is told of any of it: else a command could give it orders without having asked for that. What it says with `chat.send` the
  agent gets with a line that names the command and says that you have not written it yourself.
- **What it shows** stands below that line, one after the other.
  - A text is shown as it is. A line of it that is nothing but the path of a file of the project is a link that opens the file.
  - `show({ image: "out/boat.png" })`, or that object returned, is a picture of the project. The path has to be in `uses.project.read`,
    and the checks and limits are those of `read_file`. One that is too large, broken or not there throws, with the reason. The picture
    is kept with the chat, also when the file is gone.
  - `show({ markdown: "**Done.**" })`, or that object returned, is drawn like the reply of an agent: headings, lists, tables, code,
    links, and pictures as `![Lion](generated-images/lion.jpg)`. One from the web waits for
    "Show" in every mode, also in Autopilot, with its whole address to be seen, for an address can carry away what the command has read.
    Only one from a site that you allowed in this chat loads by itself. A file has to be in `uses.project.read`, else there is only
    its name.
  - One object holds either `image` or `markdown`; both throw. `you.tell` always shows plain text.
- **One after the other.** Commands you start wait for each other. Calls by agents in the chat have their own queue. While an agent works, the message of a command
  waits as one of yours does, and begins a turn of its own. After 20 turns without a word from you the chat waits for you, as it does
  for an agent that goes on by itself.
- **It is over** when its function has ended and all that it has begun is done, also a call without an `await`.
- **What runs is what you saw.** The files are read once, before the question. Whoever changes one after that changes the next run.
- **Stop** ends the command and the turn. What it has written stays, and a file is written whole or not at all. If the runner ends, the
  chat says that the command was cut off. While one runs, the chat cannot go back.
- **A plan first.** After `/plan` a command can only read until you have said yes, also after a restart, and what it tells the agent
  does not lift that. If you close the plan without a yes, that ends with the turn of the agent, also for a command that has run since
  before.
- **Each call is a call of the tool**, with its limits: `project.read` reads files with text up to 4 MB, `project.find` and
  `project.search` leave out what `.gitignore` names and what `read` does not name, and a search does not look into files with keys.
  A search in a file or folder that `read` does not name, or behind a link that leads out of the project and its trusted folders, finds
  nothing, whether it is there or not, and with a wrong pattern it fails without saying which.
  `project.edit` needs the file in `read` and in `write`, for whether it finds a text tells what is in the file. One that is likely to
  hold keys it does not edit at all.
  A pattern for `find` is one of [`list_files`](tools/finding.md#list_files), where `*.md` are those in every folder. So `find` can
  only name fewer files than the manifest, never more.

### How much a command can do

| | At most |
|---|---|
| its files | 1 MB, 50 of them |
| memory | 64 MB, and with that 4,194,304 places in a list |
| uses of the parts of `app` in one run | 5,000; of those of `project` 8 work at a time |
| lines of `show` and `you.tell`, one Markdown text is one | 1,000, and 256 KB in all |
| pictures of `show({ image })` | 20, and 8 MB in all |
| `you.notify`, `chats.open` | 20, and 10 |
| a question, a label | 2,000 characters, and 200 |
| a text for the agent or the message box | 256 KB |
| found files, found lines | 10,000 |
| the output of a program | 1 MB; of more the middle is missing |
| `store` | 1 MB |
| commands in one chat that run or wait | 10 |

## Who gets which part

| | Command | Pipeline | Agent's script | Extension: `actions.ts` | Extension: `window.tsx` |
|---|---|---|---|---|---|
| `args`, `show`, `store` | yes | yes | yes | yes | yes |
| `you` | yes | yes | in the browser pane | no, it has a UI | no, it has a UI |
| `chat`, `chats` | yes | its result goes there | no | no | `chats.open`, fills the box only |
| `project` | yes | yes | by tools of its own | no | no |
| `agent`, `parallel`, `phase` | yes | yes | no | no | no |
| `web` | yes | yes | yes | `fetch`, only the sites it names | no |
| `browser`, `computer` | yes | yes | the one it was started for | no | no |
| `secrets.get` | no | no | no | those it names | no |
| UI from `"lurq"` | no | no | no | no | yes |

That an extension reads no files and runs no commands was decided when extensions were planned. Commands may, for they are yours
or your project's, and ask.

## Trust

- **Every command asks once before its first run**, with what its manifest says, whether it is yours or the project's. One without a
  manifest asks as well, although it can do no harm: no line of it runs before your yes.
- **Yours**, in `C:\Users\you\.simpleharness`, asks again only when it wants more. So you can work on it in peace. One that names secrets
  asks once in each project, for it gets those of the project in which it runs.
- **A project's**, in `.simpleharness` of the project, asks again after every change of its code, also in a file that it imports,
  for somebody else may have written it. `\r\n` in place of `\n` is no change, for git makes that on Windows. What you allowed is
  kept with the app's data, never in the project, so a cloned repository brings nothing in unseen.
- **Of each version** of a project's command that you allow the yes stays, so that two branches with two of them do not ask in turn. One
  that comes back later runs without a question. There are 20 for a command at most, and the one that you gave first goes first. A
  question about a new version shows what is different from the one that you allowed last.
- **Written by an agent**: every change in `.simpleharness` asks, also in "Workspace write".
- **In Autopilot** this one question is asked all the same: it is about the code and not about a step.
- **"Allow once"** is for this run and kept nowhere. What you allow in one project is for that folder alone, also if another one has the
  same files in it. Its [worktrees](worktrees.md) belong to it: what you allow in one of them holds for the same code in all, and in the
  project's own folder. One of your own is allowed for all projects.
- **What you allow an agent** in a chat does not give a command you start any more rights, or the other way round.
- **Only a folder of the project itself**: `.simpleharness` is not looked for further up, and one that is a link to somewhere else is not
  used.
- **What a command shows says whose it is**: a question and a notice name it, and what it shows stands below its own line. If something
  else has come between, or an agent has called it, the name stands above. So none can look like the app or an agent, also in Markdown.
- **Files with keys, and files that run by themselves**, ask each time and in every mode, also in Autopilot. So does `.simpleharness`
  itself.
- **Taken back** in the settings, at any time, with the project's folder or that of a worktree: all versions of the command then ask again
  everywhere, and so does every command of a project that you remove. A run that goes on is not ended, and a yes that you give after that,
  to a question that was open already, is a new one. A command whose code has changed since stands there as one that asks again. What
  stands there is about the file in the folder that was asked about, for in another worktree it can be another one.
- **A folder that you trust no longer** is closed to the next run, also in a chat that is open, and to one that still waits for its yes.

## The engine

- QuickJS in the runner, one for each run: 64 MB, ended by Stop at once, and no files, network or programs but through `"app"`. It
  is the engine that computer use has already.
- **What Stop cannot cut short** is what the engine does between two looks for a stop. It looks every 10,000 steps, and for it some
  functions of the language are one step, however long that takes: a search for a long text in another of many MB, sorting long texts,
  calculating with numbers of a hundred thousand digits. The command is over at once there as well, and can do nothing any more. But its
  thread computes on until the next look, after all other programs, and that can take hours if somebody has meant it so. It ends with
  the runner at the latest.
- **Going through lists**, those of numbers such as `Int32Array` too, is cut short: one with more places than fit into the 64 MB is
  refused, and what goes through a whole list, or through many as `concat` does, looks for a stop before each or at each place. Left are
  lists whose places take long themselves, for the long texts in them or for a long chain of prototypes behind them, a large object that
  is copied again and again, `{ ...a }`, and a long list whose names are gone through again and again, `for (const name in list)`.
  An object that a `Proxy` makes up has 1,000 names at most, for the engine compares each with all others.
- `import` of other files in the same folder and below it, `./lib/dates.js`. No npm, no Node, no `require`.
- No `eval`, no `new Function`, no timers and no `console`. A command that waits for something that never comes ends with an error.
- Plain JavaScript at first, with types for the editor from an `app.d.ts` that the app writes beside your scripts when you press "New command". TypeScript
  comes with extensions: the compiler in `lurq_js` needs Rust 1.98, and we build with 1.95.
- The scripts of `browser` run in a page of the hidden Edge today. They would move into QuickJS, so that all scripts are alike.
  Nothing changes for agents.

## What would be built when

| v1 | v2 |
|---|---|
| the module `"app"` with `args`, `chat`, `chats`, `you`, `project`, `store`, `show` | `agent`, `parallel`, `pipeline`, `phase` with pipelines |
| commands in the slash menu and through `use_command`, the manifest, trust | extensions with `secrets`, `web.fetch`, UI on `lurq_js`, TypeScript |
| `computer` as it is | `browser` and `computer` inside commands, `run_script` for agents |
