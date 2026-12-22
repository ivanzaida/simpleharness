# Modes, approvals and trusted folders

Part of [the built-in tools](../tools.md).

## When you are asked

The mode of the chat decides, for every agent and for the helpers it starts.

| | Workspace read | Workspace write | Autopilot |
|---|---|---|---|
| `read_file`, `list_files`, `search` | runs | runs | runs |
| `edit_file`, `write_file`, `apply_patch` | asks | runs | runs |
| changing anything in a `.git` folder | asks | asks | runs |
| `run_command`, `send_to_task` to a command | asks | asks | runs |
| `web_search`, `web_fetch` | asks | asks | runs |
| tools of your MCP servers, `list_mcp_resources`, `read_mcp_resource` | asks | asks | runs |
| reading a file that is likely to hold keys, such as `.env` or `id_ed25519` | asks | asks | runs |
| any file outside the workspace | asks | asks | runs |

The other everyday tools never ask: they change nothing by themselves, and what a helper does goes through the same check. The
web asks because an address or a search can carry something out of your project. For the tools of step 4 this is decided when
they are built. Git runs what lies in `.git/hooks` and what `.git/config` names, so writing there is like running a command. That
counts in the project and in trusted folders, and for a file named `.git` too. It goes by the name of the real folder: if `.git` is
itself a link to one that is called otherwise, writing there does not ask.

- A call asks if one part of it asks, and then you see all of it: each file before and after, the command, or what is typed into
  one and whether its input is closed after that. A program that reads to the end, such as `sort`, begins only then.
- What is too large to be shown is left out, and the question says so. Of a file you then see how large it is before and after,
  but not what is changed. One question shows up to 16 MB.
- You can change the mode while an agent works. It counts from the next call on; a question that is already there stays.
- While a change to files waits for your answer, other changes wait behind it. Reading goes on.
- When you press Stop, the question goes away and its call never runs.
- What you allowed is what is done. If a file was saved in the meantime, or a folder on the way was replaced, nothing happens and
  the agent is told to try again.

## What you can allow with it

"Allow" is for this one call. The menu beside it has what else fits, for the rest of the chat and for helpers too:

| Offer | Allows | Offered for |
|---|---|---|
| this command | exactly this text, in the same folder and shell | a command |
| this file | reading it, or also changing it if that was the question | a call with one file |
| this tool | everything it does inside the workspace, but nothing in a `.git` folder | changes to files in "Workspace read", and web searches |
| this tool of a server | that tool with any arguments | a tool of an MCP server |
| all of a server | its tools and documents | a tool or a document of an MCP server |
| this site | every page of the same host and port | a web page |
| trust this folder | everything in it, as if it were a part of the project | files outside the workspace |

- Each offer is enough for the whole call, or it is not there. Only "trust this folder" is offered in any case. In "Workspace read" a
  change in that folder then still asks, like one in the project.
- All commands at once cannot be allowed, and neither can typing into one: that is what Autopilot is for.
- A whole drive and your own user folder are never offered as a folder to trust, nor is a folder around it.
- A file that is likely to hold keys, or one in a `.git` folder, can only be allowed by itself. It also asks in a trusted folder.

## Trusted folders

The workspace is the project folder and its trusted folders. You add those in the project's settings, or from a question. For the
agents a file in one is like a file in the project, except that its path is shown whole.

Links, junctions, `..` and short names are followed before a path is compared, so what counts is where a file really is. The
question shows that place too, not what the agent wrote.

- **Network shares.** A path on a network share is refused in every mode, also in Autopilot, unless it is in the project or in a
  trusted folder. Windows would send your sign-in to that server just for looking. So the path is told by its spelling, a network
  drive by what its letter stands for, and a link that leads to a share is not followed.
- **No question helps** with a path that names no file: `C:a.txt`, which depends on the current folder of a drive, `a.txt:notes`, a
  stream inside a file, and devices such as `NUL`.
- A trusted folder that is not there when you send a message is left out until the next one. Its files then ask.

## In the log

Each record of a call says in `decided` who let it run:

| | |
|---|---|
| `{"mode": "write"}` | in this mode the call does not ask |
| `"earlier"` | you, with something you allowed for the rest of the chat |
| `"person"` | you, when you were asked about this call |
| `"refused"` | you said no, or nobody was there to answer |

`decided` is missing where the tool itself refused the call, where the call had become another one while you were asked, and in older
records.

The log is a plain text file, so what is in a file that is likely to hold keys does not go into it. A call that has to do with one
is logged with the path and the hashes before and after, and with a note in place of every text in the arguments and of the answer,
which names the files. This cannot be told of a command: what `run_command` prints is logged as it is, up to 2 KB.
