# The web

Part of [the built-in tools](../tools.md).

`web_search` is done by Claude Code or Codex, with an account that is signed in there. `web_fetch` and `browser` open pages in
[a browser](#the-browser-itself) without a window: the one reads a page once, the other uses it as a person does. `browser` can also
use [pages beside the chat](#pages-beside-the-chat), which you see.

All ask you first, except in Autopilot, and `browser` has [its own rules](#what-it-asks) for this computer. What comes back stands
between two lines with a random code and is named as coming from outside, so that an agent does not take what a page says for your
words. That makes it less likely, not impossible. Addresses that a page names stand there too, and of one with more than 2,000 letters
only the host.

## Pictures in replies

`![Map](https://example.com/map.png)` in a reply is loaded once it comes into view: by itself in Autopilot, or from a site that you
allowed for `web_fetch` in this chat. Else its name and site stand there with **Show**, which loads this one and allows nothing else.
Three kinds of address always wait for it, and are seen whole before, because an address can carry something away: one of more than
500 characters, one with a user name or a password, and one that may hold a key, which is one of yours or looks like one.
In what a command has shown, Autopilot loads none by itself and the whole address is always seen: see [commands](../scripts.md).

- The runner loads it, never the window: over HTTP or HTTPS, as `simpleharness`, without cookies, sign-ins or a referrer.
- After each lookup of a name and each redirect the address has to be on the web, not on this PC, in its network or a service of a
  cloud. It follows ten redirects at most, and to another host only in Autopilot, and never for a command.
- It may have 20 MB and take 40 seconds. Four load at a time in a chat. Stop ends them, and no turn waits for them.
- Only a PNG, JPEG, WebP or GIF by its content is shown, of a GIF the first picture. A program of its own unpacks it.
- It is kept with the chat, up to 64 MB for all of them, and copied with it. An address that has failed waits for Show from then on.
- What came before the runner was started asks no site by itself, whether it is kept or not.

The log of the chat has a record `reply_picture` for each, with the address, the agent or helper that wrote it or `user` for Show,
and what became of it. Of an address that may hold a key only the site is written.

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

## `browser`

| Argument | | |
|---|---|---|
| `code` | text | a script: the body of an `async` function in JavaScript, at most 64 KB |

It uses a page as a person does, above all what an agent has built itself: it opens the page, looks at it, presses, types and takes
screenshots. An agent writes a short script for that instead of making one call for each click. The functions have the names of Playwright,
which models know, but Playwright is not in it, and those in this table are all there are.

```js
await page.goto("http://localhost:8080");
show(await page.look());
await page.fill(3, "Ada");
await page.click("text=Save");
await page.waitForSelector("text=Saved");
await page.screenshot();
```

| | |
|---|---|
| `page.goto(address)` | opens an address with `http://` or `https://`, also a relative one once a page is open |
| `page.look()` | what the page shows, as text, and each control with a number |
| `page.look(12)`, `page.look({ part: 2 })` | only what is in one control or selector; the next part of a long page |
| `page.click(target)` | also with `{ button: "right" }`, `{ clickCount: 2 }` or `{ modifiers: ["Control"] }` |
| `page.fill(target, text)` | replaces what stands in a field, also in one for a date or a slider |
| `page.press(key)`, `page.press(target, key)` | a key such as `Enter` or `Control+a` |
| `page.selectOption(target, choice)` | the words of the choice, its value, `{ index: 0 }`, or a list of them |
| `page.hover(target)`, `page.mouse.wheel(0, 600)` | moves the mouse there; scrolls |
| `page.setInputFiles(target, path)` | gives a field one file, or several as a list |
| `page.waitForSelector(selector)`, `page.waitForURL(address)`, `page.waitForTimeout(500)` | waits; `{ state: "hidden" }` until something is gone, and `**` in an address for anything |
| `page.setViewportSize({ width, height })` | 1280 × 900 pixels if it is left out |
| `page.screenshot()` | what is in sight; of all with `{ fullPage: true }`, or of one target |
| `page.evaluate(function)` | runs in the page itself, and gives back what can be written as JSON, at most 1 MB |
| `page.problems()` | what the page has written to its console as an error, what it could not load and what broke in it, since the last time |
| `browser.newPage()`, `browser.pages()`, `page.close()` | further pages, each with cookies of its own; five at most for one agent |
| `browser.show(address)`, `browser.shown()` | [pages beside the chat](#pages-beside-the-chat): opens one, and gives those that are open there |
| `show(value)` | puts something into the answer |

A target is a number from the last look, a CSS selector, or `text=` with words that stand on the page. If a selector fits several things that
can be seen, the script fails and the answer lists them. Of `text=Home` the one that says just that is meant, and not "Send home".

The answer has what was shown and the screenshots, in their order, then the address and the title of the page and its new problems. If a
function fails, the script ends there, unless it catches the error. The answer then says in which line that was and what was there instead,
such as the controls that come nearest to a selector that fits nothing.

### What it sees

`look` shows headings, words, lists, tables and controls the way a person finds them:

```
# Sign in
[1 text field "Name" = "Ada"] [2 password field "Password" filled] [3 checkbox "Stay signed in"]
[4 button "Go on" disabled]
```

What is hidden is left out, and what stands in a field for a password, a one-time code, the number of a card or its CVC is never shown,
also when the page has a button that makes it readable or calls the field something else later. A
control keeps its number for as long as it is there, and a number is never given to another one. Frames of the same site are looked into,
others are only named. A long page comes in parts of at most 36 KB.

A picture has the size that [an image in a file](reading.md#images) gets, and only goes to models that see; the others are told that they
have none. A whole page is shown down to 8,000 pixels.

### How it presses and types

With real events of the browser, which a page cannot tell from those of a person. A press waits until the control is in sight, stands still
and can be used, for up to 5 seconds, and `{ timeout: 20000 }` waits longer. It is let go only where it was meant to land: if something else lies
over the control, or it moves or vanishes in that moment, nothing is pressed, and the answer says what is in the way. A frame of another site
is pressed in its middle, once, and what that did is only to be seen in a screenshot.

Then it waits until the page is loaded and has come to rest, for up to 10 seconds. A page that never does, such as one that asks its server
for news all the time, costs these 10 seconds once: after that a press waits only for what it has set off itself.

### What it asks

Nothing before the script runs, for which sites it opens is known only once it does. Opening one asks in the middle of it, and the script
waits. The question shows the address and the script, and what you can allow is the same as for `web_fetch`: this site, for the rest of the chat
and for both tools.

- An address of this computer, `localhost` or `127.0.0.1`, does not ask in "Workspace write", for it is mostly what the agent builds. In
  "Workspace read" it does.
- If a page leads to another site, by a link, a form or by itself, that is asked too. If it happens while no script runs, it is stopped,
  and the next answer says so.
- What a page only loads from elsewhere is not asked. So once a page of this computer is open, its scripts, and what the agent runs in it,
  can also send something out into the web without a question.
- A page from the web that leads to this computer asks in "Workspace write" too, and it cannot send a form there.
- A yes holds for the script, and after it for as long as the page stays at that site. After a no the script gets an error that says so, and
  the same site is not asked about again in it.
- The name of a site that a page has chosen stands only between the two lines, for it could be a sentence. The last line there then lists
  all sites that the pages are at, and from it the step in the chat has them. A site counts as chosen by the agent once a script that has
  its host in it has opened it, also if a page leads there later.
- `page.setInputFiles` gives a file away, so it follows the rules of [`read_file`](reading.md): a file outside the workspace and one that
  is likely to hold keys ask.

### Pages beside the chat

`page` and those of `browser.newPage()` are hidden: an agent takes them for its own checks, and nobody sees what it does there. What
you should see, or have to do yourself, belongs into a page beside the chat.

```js
const shown = await browser.show("http://localhost:8080");
show(await shown.look());
await shown.click("text=Import");
if (await shown.ask("Please choose the file. Then I look at what it says.")) show(await shown.look());
```

The script runs where every other one does. Only single acts go to the window, each once, and no script of an agent ever runs in a
page that you see, for it could read a password while you type it. The window sends back only what was asked for: the text or the
picture, where the page is, its title and its problems. It says itself whether an agent may be in a page, and its no is a no. What a
page complains of at a site that is not allowed, or while you have it to yourself, no agent hears, also not once the page is back.

| | |
|---|---|
| `browser.show(address)` | opens a page there; agents of one chat have five at most |
| `browser.shown()` | the pages that are open there and that agents of this chat may use, also some that you have opened. Those that are yours alone are not named |
| `look`, `click`, `fill`, `press`, `selectOption`, `mouse.wheel`, `waitForSelector`, `waitForURL`, `screenshot`, `close` | as above, with a number from the last look at this page or `text=`. No other selectors, one choice at a time, and the left button only, once or with `{ clickCount: 2 }`. `{ timeout: 20000 }` waits longer here too, and the time in which you have the page does not count |
| `goBack`, `goForward` | one step through what the page has shown, as with the arrows. Without a page to go to they say so |
| `goto(address)` | goes to a whole address or one like `/settings` in the same page, if it is of the same site: scheme, host and port. For any other the agent is told to take `browser.show` |
| `await shown.problems()` | as above, but asked of the window |
| `await shown.ask("Please sign in.")` | shows you the words over the page and waits for as long as you take: `true` for "Done", `false` for "Not now". The chat waits for you meanwhile, with the dot and the notice of Windows. If another agent is asking you in the same page, this one comes after it |

Everything else is only for hidden pages, and the error says what to do instead: `evaluate`, files, `hover` and sizes. The keys for
copying and pasting are refused, for what is in the clipboard is yours, and `F5` loads a page anew without sending its form again.
Keys that are for the browser and not for the page, such as `Alt+ArrowLeft` or `Control+t`, are refused here and in hidden pages, and
the error names the call to take instead.

`goBack`, `goForward` and `goto` wait until the page has come, for up to 30 seconds or as long as `{ timeout: 45000 }` says, and send no
form a second time. In a page of your own they stay at the site that you have let agents into: a step or a redirect that would lead to
another one is stopped, and the agent is told so, without the name of the other site if you had the page meanwhile. That holds until the
page has come, also when you take it over or the call is stopped. In a page that an agent has opened a step can lead to another site, and then you are
asked before anything is done or read there.

What you type into a field for a password, a one-time code, the number of a card or its CVC reaches no agent, also when you or the page
make it readable, when the page shows it elsewhere or has it in its next address: `***` stands there, and `text=` finds nothing of it. The
number of a card is found however its digits are grouped, and its last four alone stay readable. What is shorter than four characters, as
most CVCs are, is hidden in its field and where it is a whole value in an address, but not in the text of a page, where a price can be the
same. Except for a password, a field is known only by its `autocomplete`, such as `one-time-code`, `cc-number` or `cc-csc`: one for a card
that does not say so there is read like any other. As long as such a field in
sight has something in it that the agent has not written itself, there is no picture, for the eye that the browser puts into the field
leaves no sign by which one could tell. The same holds for a frame of another site that you have typed in.

A picture also comes of a page that is not in sight: behind another tab, in a chat that is not open, with the pane put away or the window
minimized. Nothing comes to the front for it. If the page answers but draws nothing, as while it waits for its stylesheet, the agent is told
that, and not that a script of it hangs.

What it asks is [the same](#what-it-asks), with these differences. A page can go to another site between two acts, for you use it as
well. Then nothing is done or read there before you have allowed that site, and until then the agent is told only the site, such as
`https://login.example`, for the rest of an address can hold the key to a sign-in. You are asked only if the page is still there: if
it has gone back to the site that was allowed, the agent goes on there. If a press has led there by way of others, such as from one
server of this computer over the web to another one, each of them is asked about as if the page stood there. Where you have led the
page yourself counts only if it has gone on from there by itself. `waitForURL` compares the whole address, so it asks too.
Closing a page asks nothing at any site, and neither does `ask`, which only shows you the agent's words. A page of your own that you
have let agents into does not ask again for the site where it is. An agent cannot take it to another one, and once it goes there the
agents are out.

The page is in the window and ends with it. An agent is told each of these, and its turn goes on:

| | |
|---|---|
| no window is open | there is no page that you could see. It uses hidden ones, and says in its answer what only you can do |
| the window goes while an act runs | nobody knows whether that was still done, so the agent does not simply repeat it. The page is gone, with what was typed. It is never done in a hidden page instead |
| you close the tab of the page, or keep it for yourself | it goes on without it |
| you put the side pane away, or look at another tab | nothing changes for it: the page stays, and it works on there |
| you come into the page in the middle of a press | nobody knows whether that was still done, so the agent looks before it goes on |
| you use the page, have taken it over or are asked something there, by an agent or by the page itself | the call waits for you, and its 60 seconds stand still. The agent is told that the page may be at another place by then. Only `browser.shown()` does not wait: it says that the page is there, and where |
| you have the keyboard in a field of the page, at a button or a link that you have come to with Tab, or in the address | `click`, `fill`, `press`, `selectOption`, `goBack`, `goForward`, `goto` and `close` wait until you have left it, for your next key would go elsewhere. All else goes on |
| the window does not answer | after these 60 seconds the script ends |

If the page asks you something by itself, or you stay in a field, the chat waits for you after a moment as it does with `ask`, with the
dot and the notice of Windows, until the page has its answer or you have left it. Once you take the page over the chat asks nothing about
it, for then the agent goes on only when you give it back.

On a Mac the page is one of WebKit, and all of this holds there as well, with three differences. `Control+a` goes to the beginning of the
line there, as in every app of the Mac, and `ControlOrMeta+a` selects all. A page never asks whether it may be left with something
written in it, so `F5` and a link leave it at once. If the address
names a place in the page, such as `#today`, an agent that loads it anew comes to its beginning, for only so is no form sent again.

A page stays open after the turn, and when a turn is stopped. The next call finds it with `browser.shown()`, also that of a helper.
All pages that agents of one chat open there, those of its helpers too, share their cookies and sign-ins, also with the pages of servers
on this computer that you open in that chat. They stay when the pages are closed and when the app is started again, and are deleted with
the chat. No other chat has them, and neither do the hidden pages and `web_fetch`. Pages of the web that you open yourself have your own
sign-ins, which no agent gets by this.
With several windows, further pages open where the chat has some already, or else where you look at the chat.

### What script and page may do

The script does not run in the page but in an empty one of its own, without network, files or windows. It reaches nothing but the functions
above. The page finds nothing of simpleharness in itself, and what it does to its own functions does not change what `look` says.

| | |
|---|---|
| run on and on, in the script or in the page | ended with a sentence; a page that gives no answer any more is closed |
| take more than 2 GB of memory | the page breaks and is closed, and the others stay |
| open windows | closed at once, and the answer says which address was to be opened |
| show a dialog | answered with "Cancel", and the answer has its words |
| hand out a file, or lead to one, such as a PDF | nothing is downloaded, and the answer says so |
| ask for the camera, the place, notifications or what is in the clipboard | no; what a page copies does not get into your clipboard either |
| reach this computer or the local network from the web | no, as with `web_fetch` |
| start another program with an address such as `mailto:` | no, and the answer says so |

A call has 60 seconds, without the time that you take to answer a question. What was opened by then stays open. Stop ends it at once.

### Between two calls

A page stays open for the chat that has opened it, with what was typed, where it was scrolled and its sign-ins. Each helper has pages of its
own, and no chat sees anything of another one, cookies included. All of a chat's agents together keep ten at most.

They are closed when nobody has used them for five minutes and the chat does not work any more, and when the runner ends. If you go back
in the chat, those of the agent that you talk to are closed, and those of each helper that did something behind that point. The next call
is told that they are gone.

## The browser itself

`web_fetch` and `browser` share it: the installed Microsoft Edge, or else Google Chrome. It starts with the first call, serves all chats, and
ends once no page has been open for five minutes, or with the runner. Its profile is new and empty and is removed afterwards, so it has none
of your sign-ins or cookies. Each call of `web_fetch` begins without what the one before left. Four of its pages can be open at once; further
calls wait. What `browser` opens [stays open](#between-two-calls).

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
- For `web_fetch`, pages that need a sign-in, a click or typing before they show anything. `browser` can do that, but it has none of your
  sign-ins.
- For `browser`, downloads, PDFs and files from the disk. To look at an HTML file, an agent starts a server for its folder.
- For `browser`, what is in a frame of another site. Only a press into its middle gets there.
- A certificate that Windows does not trust, such as that of a development server that signed its own. Use its `http` address.
