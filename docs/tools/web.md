# The web

Part of [the built-in tools](../tools.md).

Both tools use one browser without a window: the installed Microsoft Edge, or else Google Chrome. It starts with the first call, serves all
chats, and ends after five minutes without one, or with the runner. Its profile is new and empty and is removed afterwards, so it has none
of your sign-ins or cookies, and each call begins without what the one before left. Four pages can be open at once; further calls wait.

It says what it is: a browser without a window that a program drives. Some sites refuse that, and the answer then says so. Nothing is done to
get around it.

Both ask you first, except in Autopilot. What comes back stands between two lines with a random code and is named as coming from
outside, so that an agent does not take what a page says for your words. That makes it less likely, not impossible. Addresses that a page
names stand there too, and of one with more than 2,000 letters only the host.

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

## `web_fetch`

| Argument | | |
|---|---|---|
| `url` | text | the whole address, with `https://` or `http://` |
| `part` | number, optional | to read on in a long page, counted from 1 |

It opens the page, waits until its scripts have run and nothing changes any more, and gives what is shown as Markdown: without menus, bars and
questions that lie over the page, where the page says which they are, and without what is hidden. Text and JSON come as they are, and PNG,
JPEG, GIF and WebP as a picture. One with a side over 2,048 pixels or over 3.7 MB is made smaller, and of a GIF only the first
picture is shown. A broken one is refused, and a JPEG that breaks off is shown as far as it goes.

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
| `sites` | list of texts, optional | only results from these hosts, such as `docs.rs` |

It opens the first page of results of Google, in English, and gives the title, the address and the summary of each. What you are asked to allow is
all that goes out, the sites included. If Google asks about cookies, it is told no.

Google often gives its results only as links through itself. The answer then shows below the link where it leads, as Google writes it, and
`web_fetch` answers such a link with the real address.

There is one search at a time over all chats, with two seconds between them. No results, a page that looks different than expected and a
refusal are three different answers. After a refusal no other search engine is asked; pages whose address is known can still be read.

## What does not work

- A computer that reaches the web only through a proxy. The browser's connections are made by simpleharness itself, which does not use one.
- Pages that need a sign-in, a click or typing before they show anything.
- A certificate that Windows does not trust, such as that of a development server that signed its own. Use its `http` address.
