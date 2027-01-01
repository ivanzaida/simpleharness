# Worktrees

A chat works in the project's folder, or in a worktree of its own: a second folder with all that is committed, and with a branch of
its own. So two chats can change the same project and never write over each other. You choose it for a new chat, and it stays so. An agent
can also give one to [a helper](tools/helpers.md#in-a-worktree-of-its-own), and [make some beside its chat](#one-that-an-agent-makes). Part of what the runner does is git's own `git worktree`, with the
git that is installed.

| Word | Means |
|---|---|
| **Worktree** | the folder `.simpleharness/worktrees/<name>` in the project, with its part of `.git` |
| **Its branch** | `<name>` as well. It begins at the commit that the project is at when the worktree is made |
| **Merged nowhere** | on no other branch of this computer and on none of a remote. What was squashed or picked is counted as not merged, for nobody can tell that all of it is there |

## Beginning in one

- The first message makes it, for its name comes from the title that the chat gets from that. Meanwhile the message waits in the
  chat. Stop ends the making and leaves nothing of it. If it cannot be made, the message stands there with the reason, and can be sent
  again. The window that shows the chat puts it back into the box of a new one. It stays in its row if something is planned in the chat,
  if it was for a time that is over, or while another message of the chat is being changed.
- A [command in JavaScript](scripts.md) cannot wait in the chat. If the worktree cannot be made for it, or is stopped, it is refused with
  the reason: nothing of it is in the chat, and its text stays in the message box.
- Nothing is made in vain. A command of the project that is not committed, or not in the commit that you chose, is refused first, for a
  worktree would not have it. So is one that imports such a file, one that comes with a picture, a skill of the project that is not
  committed, and everything for an account that is gone. If it waits in the chat already, it stands there with the reason.
- A name has small letters and numbers of ASCII, and at most 40 of them: a shell of Windows gives an agent others back wrongly. If
  nothing is left of a title, it is `chat-12`. A [secret](tools/commands.md#secrets) that the app knows by then is `hidden` in it. A title
  that was cut before can end with half of one, so then the name is `chat-12` as well. One that a branch, a tag, a branch of a remote or a folder has already gets a number, also
  if the two differ only in their capitals.
- What is not committed in the project is not in it, and neither is what git ignores, such as `.env` or `node_modules`. Nothing is
  copied. The agent is told so.
- Git leaves the folder out of the project by a line in `.git/info/exclude`, so no file of the project changes.
- If the project is a folder within a repository, the worktree has all of the repository, and the chat works in the same folder there.

There is none, and the app says why, without git, without a repository, before the first commit, if nothing of the project's folder is
committed, for a repository without files of its own (bare), and for one that git does not trust because it belongs to another account.
Neither is there one as long as git knows a name in the repository that no file on Windows can have, such as `a:b.txt` or `aux.c`, that
is not UTF-8 or that leads out of the folder. A path that gets longer than git allows takes back what was made; `core.longpaths` in the
settings of git helps with that.

## Working in one

- It is a chat of its project like any other. Its workspace is the worktree with the trusted folders. A change in the project's own
  folder [asks](tools/approval.md), by whatever path. If you trust that folder from such a question, it holds for this chat only, and
  there for the agents: a command in JavaScript still asks each time.
- Rules, skills and commands of the project are those that are committed in the worktree. A [command in JavaScript](scripts.md) works
  there as well. As the first message it runs once the worktree is made. A command or a skill of your own that you pick is the one in your
  user folder as it is now, also if that is itself the repository around the project and the worktree has a copy of it.
- What you allowed a command holds for the same code in the project and in all its worktrees, whichever of them you were asked in. Another
  version of it on another branch asks, and [each keeps its yes](scripts.md#trust). What you take back asks again in all of them.
- Changes and commands wait for each other by folder: two chats in one folder take turns, whatever name each has for it, and a chat in a
  worktree waits for none of them. While one waits for your answer it holds up only its own chat.
- "Undo", and going back with files, puts back files in the worktree and nowhere else, so not in a trusted folder either. Once the
  worktree is gone, all files stay: that of another chat can lie in the same folder by then.
- A chat that begins from another one works in the same worktree.
- Agents commit and merge with git by themselves, as anywhere. If one gives the branch another name, or deletes it and goes on with
  another branch, the worktree goes on with that.
- Once its folder or the file `.git` in it is gone, no tool changes anything there: git would take what is in it for a part of the
  project around it.

## One that an agent makes

With `worktree_add` an agent makes a worktree beside its chat, as many as it needs. The chat stays where it is: the agent is told the path,
and names it to its tools. `worktree_delete` deletes one. Both take only `branch_name`.

- The branch begins at the commit that the folder of the chat is at. If the chat works in a worktree, that is the commit of this one, and the new
  one lies in the project beside it.
- The name follows the rules [above](#beginning-in-one), but is not changed for the agent. One that breaks a rule is refused with one that would do,
  and one that is taken is refused with that as the reason.
- The answer has the path, the branch and the commit, and what is not in it: the files that are not committed, up to 20 by name, and how many
  a filter such as LFS still has to make. Files that git was told to look away from are named with those that are not committed.
- It belongs to [the workspace of the chat](tools/approval.md#trusted-folders), so files and commands in it ask as they do in the folder of the
  chat. Once it is gone, nothing is written where it was, and what lies there instead, such as a link to another folder, does not belong
  to the workspace.
- `worktree_delete` takes only what `worktree_add` has made in the same chat, whichever agent did it. The worktree of the chat itself, that of a
  helper, of another chat, or one made with git is refused, and the answer says whose it is. That holds too for one that git has put
  where one of the chat was.
- If nothing would be lost, it goes without a question. Before files that are not committed or that git ignores, and commits that are merged
  nowhere, you are asked, in Autopilot too, and the question names them. The yes holds for what was named: if more has been added since, you
  are asked again. If nobody can say what is in it, you are asked as well.
- The branch stays if it has commits that are merged nowhere, and the answer says so.
- It is not deleted while a command or a helper works in it. Of a helper without a worktree of its own that counts as soon as its task names the
  folder or it has used a tool there. While it is looked through and deleted, no tool of any chat begins in it: such a call is refused
  and can be tried again.
- After `/plan` both are refused, and so they are for every helper: it tells its agent that it needs one.
- If you go back in the chat to before it was made, it stays with the chat. A chat that begins from another one has it as well, and then
  deleting one of the two leaves it there.
- Deleting the chat takes it along, with what is lost in it named first, as for those of helpers.

## All of them

"Worktrees" in the settings lists those of every project: of chats, of helpers, those that an agent has made, and those that were made
with `git worktree add`. Each says whose it is and what is in it and nowhere else.

- The newest stand first. Before them stand those whose folder is gone, with "Restore". One that you have removed is not in the list.
- What the app has made is there at once. What git and the disk have to say comes for each project by itself, so one whose git does not
  answer holds up none of the others. After 30 seconds the page says so, below the project or in the line of the worktree, and shows what
  it knows.
- The list follows what agents do. For what somebody does with git meanwhile it looks again every 10 seconds, behind another window once a
  minute, and when you come back to it.
- "Remove worktree" there does what it does in the chat. Where the folder is gone, nothing can be lost in it, so it only takes the line
  away, without a question. Its branch stays, also if another one has all of it.
- One that was made with git is only shown, with its folder and its path: the app neither removes it nor restores it, and no chat can
  take it over. Its commits are counted from the beginning of its branch, as far back as git's log of the branch goes. A worktree that is
  itself a project in the settings is no line here.

## When it is over

Nothing goes by itself, also not when a chat is archived. "Remove worktree", and deleting the chat, first say what is lost.

- **Named is** each file that is not committed. So are files that git was told to look away from, with `--assume-unchanged` or
  `--skip-worktree`, and the folder of a submodule as soon as something is in it: its commits may be nowhere else, and nobody looks into
  it. If git has got a name in it since that no file on Windows can have, nobody can say what is not committed, and it goes unseen once
  you say so.
- **What git ignores** goes too, and is told apart, for git does not count it as a change.
- The yes holds for what was named, what git ignores included, and for each file in a folder that is named as a whole. If something has
  been added since, nothing is removed and the question comes again.
- The branch goes only if another one has all of it, and only the one that was made for the worktree, whatever it is called by then. One
  that was there before, or that an agent has made, stays. So does one whose log git has cleared, as it does after 90 days, for nobody can
  say any more who has made it. If the agent was at no branch, as in the middle of a rebase, commits that no branch has get one,
  `<name>-2`.
- It is not removed while an agent or a command works in it, a helper of another chat included, while another program has something
  open there, and while another worktree lies in it. Then nothing of it is removed, not a half.
- What a link or a junction in it leads to stays.
- If another chat works in it as well, deleting one of them leaves it there.
- The worktrees of its helpers go with a chat too, each with what is lost in it. If something was added to one of them since you were told, all
  of them stay. That of one helper can be removed while the agent or other helpers work, but not while that helper does.

If the folder has gone some other way, the chat can still be read, and whatever you send there is refused with that as the reason, a
command too. "Restore" makes it again from its branch, with the commits but
without what was not committed. If the branch is in use somewhere else by then, because somebody has moved the worktree, the new one gets a
branch of its own from the same commit. The same if its branch is gone and somebody else has made one of that name: then it goes on from
its last commit. Where git has cleared the log of the branch, it goes on with that if its last commit is in it. If something else lies in
its place, that stays and the new one lies beside it. If only git has forgotten the folder, as after a `git worktree prune` in Linux on the
same disk, it is connected again with all that is in it. Until then it is not removed, for nobody can say what in it is not committed. If
it cannot be connected either, because the repository of the project was deleted or made anew, it goes unseen once you say so.

One that you have removed yourself is nothing wrong: its row says "removed", and "Restore" is in its menu.

After a crash the next start finishes what was being removed. What was only half made it takes back if its folder is gone or empty. If
anything is in the folder, be it only `.git`, all of it stays: the folder, git's part of it and the branch, for somebody can have worked
there since. From then on it counts as one made with git, and whoever does not want it removes it with git.

## What a repository cannot do

A repository can come from a stranger, and git runs much of what is written in one. What the runner itself asks of git therefore

- runs no hook, none of a file and none of the settings, no `core.fsmonitor`, no filter, no `textconv` or `diff.external`, no pager, no
  editor and no helper for passwords. That goes for those in your own settings as well;
- fetches nothing: if the repository was cloned without a part of its files, the app says so;
- goes to no network share outside the project, for Windows would send your sign-in there. So before each question the runner looks through
  `.git` itself: links, `commondir`, `alternates`, the other worktrees, and what the settings include or name. What it cannot read counts
  as leading away. Git also asks each folder with a `.git` in it what it is at, so the runner goes through the folders of the project
  first. Submodules, files that have become such a folder, and any other one that leads away are kept from git and named as not committed.
  An ignored one git would look into all the same: if that leads away, the app names it and asks git nothing, and so it does for a link in
  the place of a folder that is committed;
- does not change what git trusts.

What agents run is another matter: that goes through the [approval](tools/approval.md).

**Git LFS and other filters.** A filter makes the real file of what git keeps, and LFS gets it from a server that the repository names.
So in a new worktree such a file is as git keeps it, for LFS a few lines that name the real one. The app says how many there are of
which filter, and the agent is told how to get them: `git lfs pull`, which asks like every command. Until then `git status` does not show
them as changed.
