# The web

Part of [the built-in tools](../tools.md).

`web_search` is done by Claude Code or Codex, with an account that is signed in there. `web_fetch` opens a page in a browser without a window.

Both ask you first, except in Autopilot. What comes back stands between two lines with a random code and is named as coming from
outside, so that an agent does not take what a page says for your words. That makes it less likely, not impossible. Addresses that a page
names stand there too, and of one with more than 2,000 letters only the host.

## `web_fetch`

| Argument | | |
|---|---|---|
| `url` | text | the whole address, with `https://` or `http://` |
| `part` | number, optional | to read on in a long page, counted from 1 |

It opens the page, waits until its scripts have run and nothing changes any more, and gives what is shown as Markdown: without menus, bars and
questions that lie over the page, where the page says which they are, and without what is hidden. Text and JSON come as they are, and PNG,
JPEG, GIF and WebP as a picture. What is made smaller and what is refused is the same as for
[an image in a file](reading.md#images), and the answer says it.

A long page comes in parts of at most 36 KB:

```
[This is part 1 of 3. To read on, call `web_fetch` with the same `url` and `part` 2.]
```

The page is kept for 15 minutes for that. A call without `part` loads it anew.

What a page may do:

| | |
|---|---|
| go to another address of the same host and port, or from `http` to `https` | yes, up to ten times |
| go to another host, also `www.example.com` from `example.com` | no; the answer has the address after `Leads to:`, and a new call can ask for it |
| load scripts and data from other hosts | yes |
| reach this computer or the local network | only if it comes from there itself. One with a public name and a valid certificate, as companies have them, reaches only its own host there |
| lead to another place than when it was asked for, such as from the web to this computer | no |
| show pictures, videos or other pages inside it | not loaded; the addresses of the pages stand after `Frame:` if there is little else |
| download, ask for permissions, make a sound, open a dialog that waits | no |

It refuses an address with a name or password in it, a name anybody can register that leads to this computer or the local network over
`http`, and files of other kinds, such as PDF or ZIP. A page has 30 seconds. After that, or once it has loaded 100 MB, unpacked 64 MB, or is
itself larger than 12 MB, what it shows by then is given, and the answer says so. At most 3 million letters are read of it. Text and
pictures may have 16 MB.

## `web_search`

| Argument | | |
|---|---|---|
| `query` | text | what to search for, up to 500 letters |
| `count` | number, optional | how many results, up to 10, which it is if left out |
| `sites` | list of texts, optional | only results from these hosts, such as `docs.rs`, at most 10 |

Who searches, for every agent alike:

1. the account chosen in the settings, under General, Web search;
2. or else the account that asks, if it is one of Claude Code or Codex;
3. or else the first one that is signed in, Claude Code before Codex.

One that is signed out, at its limit or not installed is passed over, and so is one that does not say within 10 seconds whether it is
signed in. The next one does it, and for five minutes the other is asked only if nobody else can. The question names the account whose turn
it is, and the step in the chat the one that did it, also if it found nothing. If nobody can search, the agent is told so, and that it can
still read a page whose address it knows. DeepSeek and other APIs have no search of their own and need such an account. Each search is a
short turn of that program, and counts towards what its account may use.

What you are asked to allow is all that simpleharness sends: the words and the sites. The program is started for this one search, in an
empty folder, with the smallest model of the account and with nothing but its search: no other tool, no MCP server, no file of the project
and none of your skills, even if the words name one. Claude Code gets none of your instructions either. Codex does: an `AGENTS.md` or
`AGENTS.override.md` in the folder of its account, normally `~/.codex`, still reaches the model with every search, as in every turn of Codex,
and Codex has no setting against it.

The program is ended as soon as the results are there. The words are handed to it as something to search for. If its model searches for
something else, or does not search at all, there are no results and the answer says why.

The agent gets the number, title and address of each result, and the piece of the page where the search gives one: Codex does, Claude Code
writes a text about all of them instead, which stands below. Addresses with a user name and others than `http` and `https` are left out.
So is what comes from other hosts than those in `sites`, and the answer says how many that were.

Two searches run at a time over all chats, further ones wait. A search ends after 60 seconds, and at once when the chat is stopped.

## The browser

The installed Microsoft Edge, or else Google Chrome. It starts with the first call of `web_fetch`, serves all chats, and ends after five
minutes without one, or with the runner. Its profile is new and empty and is removed afterwards, so it has none of your sign-ins or cookies,
and each call begins without what the one before left. Four pages can be open at once; further calls wait.

It says what it is: a browser without a window that a program drives. Some sites refuse that, and the answer then says so. Nothing is done to
get around it.

simpleharness drives the browser through a pipe that nobody else on this computer can open, not through a port.

### What the browser sends by itself

Seen with Edge 159 on 2026-12-22, with pages of this computer only. Chrome was not looked at.

| | |
|---|---|
| updates, its start page, news and suggestions | it tries; simpleharness lets none of it out |
| SmartScreen, which asks Microsoft about pages that are opened | switched off |
| a question to `www.bing.com` in the name of a page, probably about shopping | no switch stops it, so simpleharness does. A page with something from there in it is shown without that |
| a search for screens in the local network | switched off |
| **an encrypted connection to a server of Microsoft 365** | **not stopped.** Edge makes it past everything it is told to use. What it sends is not known; most likely it looks up the Microsoft account of Windows. It was there in every run, whatever was read |

## What does not work

- A computer that reaches the web only through a proxy. The browser's connections are made by simpleharness itself, which does not use one.
- Pages that need a sign-in, a click or typing before they show anything.
- A certificate that Windows does not trust, such as that of a development server that signed its own. Use its `http` address.
