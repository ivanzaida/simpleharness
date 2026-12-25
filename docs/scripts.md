# Scripts in JavaScript

Commands of your own, workflows, extensions and the short scripts of agents all run JavaScript. This page is the one API for all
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
| **Command** | you, with `/name` | `.simpleharness/commands/name.js` | runner |
| **Workflow** (v2) | you or an agent | `.simpleharness/workflows/name.js` | runner |
| **Script of an agent** | an agent: `browser`, `computer`, later `run_script` | nowhere, it is thrown away | runner |
| **Extension** (v2) | the app | a folder with `extension.json`: `actions.ts`, `window.tsx` | runner, and the window for its UI |

A command, a workflow and an agent's script are the same thing for the engine: a file with an async function. A workflow is a
command that starts agents and shows its steps. So a workflow can be started with `/fix-bug` too, and an extension can bring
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
| `input` | what one writes after the name, shown in grey. For a workflow or an action one line for each value: `{ bug: "What goes wrong" }` |
| `uses` | all that it can do, see below. What is not there fails |
| `when` | v2: `{ hidden: true }` keeps it out of the menu, `{ agents: true }` lets agents call it as a tool |

```ts
uses: {
  chat?: "read" | "send";                          // send includes read
  chats?: "open";                                  // new chats, in which its text waits for you
  project?: {
    read?: string[];  write?: string[];            // paths and patterns inside the workspace: "src/**", "*.md"
    run?: string[];                                // a program and how its arguments begin: "git log", "npm run build"
  };
  // v2
  web?: string[];                                  // sites: "api.github.com"
  agents?: number;                                 // how many it may start at most
  browser?: true;  computer?: string[];            // programs by name: "Paint"
  secrets?: Record<string, Secret>;                // extensions only
}
```

- **It is plain data.** It is read without running the file, so it holds no variables and no functions. If it is not that, the
  command is in the menu in grey and says why.
- **Asked for at once.** `import { project } from "app"` without `uses.project` is an error when the file is loaded, and not in
  the middle of the third step.
- **No manifest at all** is fine for a small command: then it has only `args`, `you`, `show`, `store` and `chat.fill`, none of
  which can do harm.
- **`run` has no shell.** Program and arguments are given apart, so `git log` in the manifest can never become `git log; del *`. A
  script that needs a shell names it: `"powershell"`, and that is said to you as a warning.
- **It is a limit, not a key.** The mode of the chat still counts: in "Workspace read" a command asks before it changes or runs
  something, also what you have allowed.
- **A program is a big permission.** Even `git log` can write a file, with the right option, and `node` or `npx` can do anything.
  So the question shows every program in orange, "It can do anything that you can", but for a few that we know to be harmless, and
  of those only with arguments that we know.
- **At most 12 entries of a kind.** Else a bad one could hide in a long list.
- **A pattern** stands in the question as it is, with how many files it is now: `docs/**`, 14 files. One that takes in everything
  says "every file of the project".
- **Opening a chat gives no orders.** In v1 the text of a new chat waits in its box, for else a command could set an agent to work
  in another chat without having asked for it.
- **Names** have small letters, digits and hyphens only, so that no two look alike.
- **An extension has the same manifest**, as `extension.json`, for it is a whole folder. A workflow has it too; one copied from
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
  id: string; name: string; agent: string; model: string; mode: Mode;
  send(text: string, options?: { agent?: string; model?: string; plan?: boolean; skill?: string; files?: string[] }): Promise<Reply>;  // when the turn is over
  fill(text: string): void;                          // only into the message box
  last(): Promise<Reply | null>;
  changes(): Promise<{ path: string; added: number; removed: number }[]>;
};
export const chats: {
  open(text?: string): Promise<void>;                // a new chat in this project; the text waits in its box, and you send it
};

/** You. Each gives null if you close it. */
export const you: {
  ask(question: string, options?: { placeholder?: string }): Promise<string | null>;
  choose<T>(question: string, choices: (T | { label: string; about?: string; value: T })[]): Promise<T | null>;
  confirm(question: string, options?: { yes?: string; no?: string }): Promise<boolean>;
  tell(text: string): void;                          // a line in the chat
  notify(title: string, text?: string): void;        // a notice of Windows
};

/** The folder of the project and its trusted folders. */
export const project: {
  name: string; folder: string;
  read(path: string): Promise<string>;
  write(path: string, text: string): Promise<void>;
  edit(path: string, from: string, to: string): Promise<void>;
  find(pattern: string): Promise<string[]>;
  search(pattern: string, options?: { in?: string }): Promise<{ path: string; line: number; text: string }[]>;
  run(program: string, args?: string[], options?: { folder?: string; seconds?: number; background?: boolean }): Promise<{ code: number; output: string }>;
};

/** Kept between two runs, for this script alone: in this project, or everywhere. */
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

/** Into the answer: of a tool, or of a command as a line in the chat. */
export function show(value: any): void;
```

What fails throws an `AppError` with a `code`: `denied`, `stopped`, `not-in-manifest`, `not-found`, `limit`, `offline`.

## Who gets which part

| | Command | Workflow | Agent's script | Extension: `actions.ts` | Extension: `window.tsx` |
|---|---|---|---|---|---|
| `args`, `show`, `store` | yes | yes | yes | yes | yes |
| `you` | yes | yes | in the browser pane | no, it has a UI | no, it has a UI |
| `chat`, `chats` | yes | its result goes there | no | no | `chats.open`, fills the box only |
| `project` | yes | yes | by tools of its own | no | no |
| `agent`, `parallel`, `phase` | yes | yes | no | no | no |
| `web` | yes | yes | yes | `fetch`, only the sites it names | no |
| `browser`, `computer` | yes | yes | the one it was started for | no | no |
| `secrets` | no | no | no | those it names | no |
| UI from `"lurq"` | no | no | no | no | yes |

That an extension reads no files and runs no commands was decided when extensions were planned. Commands may, for they are yours
or your project's, and ask.

## Trust

- **Every command asks once before its first run**, with what its manifest says, whether it is yours or the project's. Only one
  without a manifest runs at once, for it can do no harm.
- **Yours**, in `C:\Users\you\.simpleharness`, asks again only when it wants more. So you can work on it in peace.
- **A project's**, in `.simpleharness` of the project, asks again after every change of its code, also in a file that it imports,
  for somebody else may have written it. What you allowed is kept with the app's data, never in the project, so a cloned
  repository brings nothing in unseen.
- **Written by an agent**: every change in `.simpleharness` asks, also in "Workspace write".
- **In Autopilot** this one question is asked all the same: it is about the code and not about a step.
- **What a command shows says whose it is**: a question, a line, a notice. So none can look like the app.
- **Files with keys, and files that run by themselves**, ask each time, as for an agent.
- **Taken back** in the settings, at any time.

## The engine

- QuickJS in the runner, one for each run: 64 MB, ended by Stop at once, and no files, network or programs but through `"app"`. It
  is the engine that computer use has already.
- `import` of other files in the same folder. No npm, no Node, no `require`.
- Plain JavaScript at first, with types for the editor from an `app.d.ts` that the app writes beside your scripts. TypeScript
  comes with extensions: the compiler in `lurq_js` needs Rust 1.98, and we build with 1.95.
- The scripts of `browser` run in a page of the hidden Edge today. They would move into QuickJS, so that all scripts are alike.
  Nothing changes for agents.

## What would be built when

| v1 | v2 |
|---|---|
| the module `"app"` with `args`, `chat`, `chats`, `you`, `project`, `store`, `show` | `agent`, `parallel`, `pipeline`, `phase` with workflows |
| commands in the slash menu, the manifest, trust | extensions with `secrets`, `web.fetch`, UI on `lurq_js`, TypeScript |
| `computer` as it is | `browser` and `computer` inside commands, `run_script` for agents |
