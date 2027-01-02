# Modes, approvals and trusted folders

Part of [the built-in tools](../tools.md).

New chats start in Autopilot unless you set another mode in Settings under General or for the project.
A whole drive or your user folder starts in Workspace read. Existing chats keep their mode. In Autopilot agents
can read and change files and run commands without asking, even outside the project. The first run of
[a command of your own](../scripts.md) still asks.

## When you are asked

The mode of the chat decides, for every agent and for the helpers it starts.

| | Workspace read | Workspace write | Autopilot |
|---|---|---|---|
| `read_file`, `list_files`, `search` | runs | runs | runs |
| `edit_file`, `write_file`, `apply_patch` | asks | runs | runs |
| changing [what other programs run by themselves](#what-other-programs-run-by-themselves), such as anything in `.git` or `.vscode` | asks | asks | runs |
| `run_command`, `send_to_task` to a command | asks | asks | runs |
| [`send_to_terminal`](terminal.md#send_to_terminal), which types into your terminal | asks each time | asks each time | runs, unless you have taken over |
| `web_search`, `web_fetch` | asks | asks | runs |
| `browser` at an address of this computer | asks | runs | runs |
| `browser` at any other address | asks | asks | runs |
| [`computer`](computer.md#when-you-are-asked): each program once in a chat, and once your mouse and keyboard | asks | asks | runs |
| `computer` in a terminal, a password manager, Windows' own questions about security, or simpleharness itself | refused | refused | refused |
| planning a message with [`schedule`](later.md) | asks | asks | runs |
| tools of your MCP servers, `list_mcp_resources`, `read_mcp_resource` | asks | asks | runs |
| reading a file that is [likely to hold keys](#files-that-are-likely-to-hold-keys), such as `.env` or `id_ed25519` | asks | asks | runs |
| any file outside the workspace | asks | asks | runs |
| a command that names one of your [secrets](commands.md#secrets) | asks | asks | asks, until you allow that secret for the chat |
| a [message to another chat](chats.md#what-asks-you) that may do no more than this one | asks | asks | runs |
| one to a chat that may do more than this one | asks | asks | asks each time |

The other everyday tools never ask: they change nothing by themselves, and what a helper does goes through the same check. The
web asks because an address or a search can carry something out of your project. An address of this computer is mostly what the
agent builds, so `browser` opens it in "Workspace write" without a question, but not if a page from the web leads there. For the
other tools of step 4 this is decided when they are built. To write a file with keys is like writing any other: only reading it
asks in "Workspace write".

- A call asks if one part of it asks, and then you see all of it: each file before and after, the command, or what is typed into
  one and whether its input is closed after that, or each key that would be pressed in your terminal. A program that reads to the end, such as `sort`, begins only then.
- `browser` asks in the middle of its script, once that comes to the address, and you see both. The script waits for your answer. So does
  `computer` when its script comes to a program.
- What is too large to be shown is left out, and the question says so. Of a file you then see how large it is before and after,
  but not what is changed. One question shows up to 16 MB.
- What nobody could see is written out as its number: `\u{202E}` for the character that turns the direction of the writing, and
  the same for control characters, for those without a width and for what only looks like a space. So `txt.exe` cannot look like
  `exe.txt`, and nothing hides in a command. Accents, Japanese spaces and emoji in the name of a file stay as they are, and so do
  letters that only look like others, such as a Cyrillic `а`. The texts of a file before and after are as they are, and the window
  has to show such characters in them.
- After [`/plan`](questions.md#a-plan-that-holds-plan) everything but reading is refused until you say yes to a plan, whatever this table
  says.
- You can change the mode while an agent works. It counts from the next call on; a question that is already there stays.
- While a change to files waits for your answer, other changes of the same agent wait behind it. Reading goes on, and so do changes of a
  helper, or of another chat, in the same folder.
- Only one at a time changes a folder: what you have allowed begins once the change of another one there is over. A command
  counts as a change until it is over or goes on in the background. The question itself comes at once.
- If several helpers ask, their questions stand beside each other. If you allow one of them something for the rest of the chat that is enough
  for another question too, that one goes away and its call runs. A change of the mode answers none.
- When you press Stop, the question goes away and its call never runs.
- What you allowed is what is done. If a file was saved in the meantime, or a folder on the way was replaced, nothing happens and
  the agent is told to try again.

## What other programs run by themselves

Git runs what lies in `.git/hooks` and what `.git/config` names, an editor runs the tasks of a project when it opens it, Claude
Code obeys the settings that it finds in one, and Explorer shows the icons that a folder asks for. So writing there is like
running a command, only later and outside of this check. It asks in "Workspace write" too, in the project and in trusted folders
alike, for making, changing, moving and deleting, and the question says because of which name. These are

- everything in a folder `.git`, `.config/git`, `.simpleharness`, `.claude`, `.codex`, `.agents`, `.aws`, `.vscode`, `.idea`,
  `.cursor`, `.husky`, `.githooks`, `.cargo`, `.devcontainer`, `.yarn` or `.mvn`, and a file that is called so;
- of git `.gitconfig` and `.gitmodules`; of agents and editors `.mcp.json`, `.claude.json`, `.devcontainer.json` and
  `pyrightconfig.json`;
- of package managers `.npmrc`, `.yarnrc`, `.yarnrc.yml`, `.pnp.cjs`, `.pnp.loader.mjs`, `.pnpmfile.cjs` and `bunfig.toml`, also
  with a dot in front;
- of what builds, checks and searches `.bazelrc`, `.bazelversion`, `.bazeliskrc`, `gradle-wrapper.properties`,
  `maven-wrapper.properties`, `.pre-commit-config.yaml`, `.ripgreprc`, and `lefthook.yml` or `.yaml`, also with a dot in front;
- what a shell reads when it starts: `.envrc`, `.profile`, `.bashrc`, `.bash_profile`, `.bash_login`, `.bash_aliases`,
  `.bash_logout`, `.zshrc`, `.zprofile`, `.zshenv`, `.zlogin`, `.zlogout`, and for PowerShell what ends with `profile.ps1`;
- what Explorer obeys: `desktop.ini`, `autorun.inf` and what ends with `.url`, `.website`, `.lnk`, `.pif`, `.scf`,
  `.library-ms`, `.searchconnector-ms`, `.search-ms` or `.theme`. For most of these Windows looks up the icon that the file
  names as soon as somebody opens the folder, and if that is on the server of a stranger, they get your sign-in;
- a file `HEAD`, and everything in a folder with `HEAD`, `objects` and `refs` or with `HEAD` and `commondir`: git takes each such
  folder for a repository, whatever it is called, and runs its hooks and what its `config` names. If a folder has only the file
  `HEAD`, then what would make more of it does: the files `config`, `config.worktree` and `commondir`, and all in `hooks`,
  `objects` and `refs`;
- in a folder with `objects` and `refs`, also without a `HEAD`, the files `config` and `config.worktree`, in its `hooks` each file
  without an ending or with `.exe`, and `objects/info/alternates`, which can send git to another computer. A `commondir` can name
  such a folder, and then git takes the `config`, the hooks and the `alternates` from there and not from beside the `commondir`.
  If one of these files is there first, the one that brings the second of `objects` and `refs` asks.

The files of one call are looked at together. If a patch brings the parts of such a repository, each of its files in that folder
asks, although the folder was none before.

If they come one by one in a chat, at least one question comes after the `config` or the hook is there, whatever the order. While
there is neither a `HEAD` nor both `objects` and `refs` beside it, such a file is like any other and does not ask. Then the file
that completes the folder asks, and that question does not show what git would run. So before you allow a `HEAD`, or a file in
`objects` or `refs`, look at what else is in the folder that the question names. And before you allow a `commondir` or an
`alternates`, look at the folder that it leads to, for from there git can go on: to the folders that an `alternates` there names,
and to the addresses in its `remotes`, `branches` and `worktrees`. Those do not ask by themselves, also not when they are written
after you have allowed it. Two chats with different projects that write into the same folder at the same moment do not see
each other's file yet, and then it can happen that neither asks; only a `HEAD` always does.

Two things are like any other project and do not ask because of where they are: a worktree in
`.simpleharness/worktrees/<name>`, or one that another agent keeps in `.claude/worktrees/<name>`, or the same below `.codex`
or `.cursor`, and a project with a `.git` of its own inside a repository without files. What is in the `.git` of these asks as
everywhere, and so does a worktree that is itself called like one of the folders above.

The names are those of the real place, in any case of the letters. If `.git` is itself a link to a folder that is called otherwise,
writing there does not ask. And the list is no wall: a script of your project that you run yourself is an ordinary file, and an
agent in "Workspace write" may change it.

## Files that are likely to hold keys

Reading one asks, a search leaves it out and says so, and its text does not go into the log. These are

- `.env`, what begins with `.env.` or ends with `.env`, such as `.env.local` and `prod.env`, and `.envrc` and `.envrc.local`;
- private keys: what begins with `id_rsa`, `id_dsa`, `id_ecdsa` or `id_ed25519`, or ends with `.pem`, `.pfx`, `.p12`, `.ppk`,
  `.key`, `.jks` or `.keystore`;
- everything in a folder `.ssh`, `.gnupg`, `.aws` or `.kube`, and `config.json` in `.docker`;
- sign-ins of programs: `.netrc`, `_netrc`, `.npmrc`, `.pypirc`, `.pgpass`, `pgpass.conf`, `.git-credentials`, `credentials`,
  `credentials.json`, `.credentials.json`, `auth.json`, `.htpasswd`, `.dockercfg`, `.vault-token`, `kubeconfig`, `wp-config.php`,
  and the JSON files that begin with `service-account` or `service_account`;
- `secrets.yaml`, `.yml`, `.json` and `.toml`, what ends with `.tfvars`, `.tfstate` or `.tfstate.backup`, and `.kdbx`, where
  KeePass keeps passwords;
- a copy of one of these, with `~`, `.bak`, `.old`, `.orig`, `.save` or `.swp` behind it.

None of them are what ends with `.pub`, `known_hosts`, and an example: `.env.example`, `secrets.template.yaml`, `.env.sample`.

Only the name of a file says that it holds keys. A copy or a hard link under another name does not ask.

## What you can allow with it

"Allow" is for this one call, and for a [message to another chat](chats.md#what-asks-you) also for its answer. The menu
beside it has what else fits, for the rest of the chat and for helpers too. Once the runner has ended, which it does when no window is open and nothing works any more, the chat asks again for all but a folder that you trust:

| Offer | Allows | Offered for |
|---|---|---|
| this command | exactly this text, in the same folder and shell | a command |
| this file | reading it, or also changing it if that was the question | a call with one file |
| this tool | everything it does inside the workspace, except for files with keys and what other programs run | changes to files in "Workspace read", and web searches |
| this tool of a server | that tool with any arguments | a tool of an MCP server |
| all of a server | its tools and documents | a tool or a document of an MCP server |
| this site | every page of the same host and port, for `web_fetch` and `browser` | a web page |
| trust this folder | everything in it, as if it were a part of the project | files outside the workspace |

- For a program that `computer` uses, and for your mouse and keyboard, there is no offer: "Allow" itself holds for the rest of the chat, until
  somebody goes back in it to before that.
- Each offer is enough for the whole call, or it is not there. Only "trust this folder" is offered in any case. In "Workspace read" a
  change in that folder then still asks, like one in the project.
- All commands at once cannot be allowed, and neither can typing into one or into your terminal: that is what Autopilot is for. Each message that an agent
  plans is asked for by itself as well.
- A whole drive and your own user folder are never offered as a folder to trust, nor is a folder around it.
- A file that is likely to hold keys, or one that other programs run, can only be allowed by itself. It also asks in a trusted
  folder.
- "This command" holds for the same folder. In the worktree of a helper that is the same place in there, or you would be asked once for
  each of them. "This tool" holds there as well. So it is in a worktree that the [agent has made](../worktrees.md#one-that-an-agent-makes).
- What you allow a helper in its worktree holds in those of the other helpers too, but not in the folder of the chat: `git reset --hard` in a
  copy is one thing and in your project another. There "this command", and "this tool" for changes to files, ask once more.
- "This command" allows its text, not what it does. An agent that may write in the project can still change the script that the
  command starts.
- What you allow for a server is for that server as it is set up now. If its address, its headers, its command, the arguments, the
  folder or the variables change, or if you remove it and add another one of the same name, it asks again.

## A command in JavaScript

[A command of your own](../scripts.md) goes through the same check, with its manifest before it: what that does not name fails without a
question, in every mode. What it names is then asked about like this:

| | Workspace read | Workspace write | Autopilot |
|---|---|---|---|
| reading, finding and searching files | runs | runs | runs |
| changing files | asks | runs | runs |
| programs | asks | runs | runs |
| `git log`, `describe`, `tag`, `status` or `branch` with an argument that is not known to be harmless, unless the manifest names it | asks | asks | asks |
| reading or changing a file that is likely to hold keys, and changing what other programs run by themselves | asks | asks | asks |
| anything in a folder that only the agents of this chat were let into, if the manifest names every file, `**` | asks | asks | asks |

Programs run in "Workspace write", other than for an agent, because you have said yes to them by name. The last three rows ask in
Autopilot too, for the question before the first run did not speak of them. There are no offers beside "Allow", and nothing that you have
allowed an agent in the chat counts for a command.

This holds as well if [an agent has called the command](../scripts.md#when-an-agent-calls-a-command), but for a secret: its first use in
the chat asks, also in Autopilot, and there you can allow it for the chat.

The last row is a folder that you trusted from a question of an agent and that is not in the project's settings, such as the project's
own folder for a chat in a [worktree](../worktrees.md). For a command it is outside, and the question says so. Even an answer about a
call that changes nothing would tell what is there, so it asks to read the file first: for an edit that finds nothing, a write of just
what is in the file, a search with a wrong pattern. Such a write to a file that is likely to hold keys asks too, wherever it is. All
else outside of the workspace fails without a question, for no manifest can name it.

An agent that writes a file in `.simpleharness/commands` is told whether it can be used as a command, and the first time how one is made.

## Trusted folders

The workspace is the project folder and its trusted folders. You add those in the project's settings, or from a question. For the
agents a file in one is like a file in the project, except that its path is shown whole.

Links, junctions, `..` and short names are followed before a path is compared, so what counts is where a file really is. The
question shows that place too, not what the agent wrote.

- **Network shares.** A path on a network share is refused in every mode, also in Autopilot, unless it is in the project or in a
  trusted folder. Windows would send your sign-in to that server just for looking. So the path is told by its spelling, a network
  drive by what its letter stands for, and a link that leads to a share is not followed.
- **The folder where simpleharness keeps its own data** is never a part of the workspace, not even if your project is around it or
  you trust it: there are your chats, the settings, the logs, and the sign-ins of accounts with a folder of their own. Each file in
  it asks, can only be allowed by itself, and is shown with its whole path. A search or a listing that begins above it leaves it
  out and says so.
- **No question helps** with a path that names no file: `C:a.txt`, which depends on the current folder of a drive, `a.txt:notes`, a
  stream inside a file, and devices such as `NUL`. Whether `aux.c` or `nul.txt` is a device your Windows decides; for Windows 11
  they are files like any others.
- A trusted folder that is not there when you send a message is left out until the next one. Its files then ask.
- **A chat in a [worktree](../worktrees.md)** has the worktree in place of the project folder. The project's own folder is outside then, by
  whatever path one comes to it. If you trust it, or a folder in it or around it, from a question there, that holds for the rest of this
  chat and is not kept: every worktree of the project would else lead into it. It holds for the agents of the chat, and
  [not for a command in JavaScript](#a-command-in-javascript).
- **A worktree that an agent of the chat [has made](../worktrees.md#one-that-an-agent-makes)** with `worktree_add` belongs to the workspace of
  the chat like the folder it works in, also if that is a worktree itself. Deleting it with `worktree_delete` asks in every mode if something
  would be lost, and there is no offer beside "Allow".
- **A helper in a worktree of its own** has that in place of the folder of its agent, in the same way.
- **A helper that can only read** is never asked about for a change or a command: those are refused. Reading outside the workspace or a file
  with keys, and the web, ask as always.

## In the log

Each record of a call says in `decided` who let it run:

| | |
|---|---|
| `{"mode": "write"}` | in this mode the call does not ask |
| `"earlier"` | you, with something you allowed for the rest of the chat, or with your yes to a command in JavaScript |
| `"person"` | you, when you were asked about this call |
| `"refused"` | you said no, or nobody was there to answer |

Each site that `browser` opens, each file that it gives to a page and each program that `computer` uses has a record of its own, with the
site or the path in `needed`, beside the one of the whole call.

`decided` is missing where the tool itself refused the call, where the call had become another one while you were asked, and in older
records.

The log is a plain text file, so what is in a file that is likely to hold keys does not go into it. A call that has to do with one
is logged with the path and the hashes before and after, and with a note in place of every text in the arguments and of the answer,
which names the files. This cannot be told of a command: what `run_command` prints is logged as it is, up to 2 KB.
