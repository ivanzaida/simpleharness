# Messages sent later

Part of [the built-in tools](../tools.md).

A message goes at a time that was chosen, once or again and again, and begins a turn in its chat although nobody may be there. You plan
one yourself, with the clock beside the plus in the message box, or an agent does it with `schedule`. All that is planned stands in rows
above the box, where you can send it now, change it or remove it, whoever has planned it.

With nothing in the message box, Ctrl+Enter, on a Mac Cmd+Enter, sends the first message that waits there and can go: it steers while its
agent works. What is planned is passed over, also when it was missed. That goes at its time, or with the arrow in its row.

The Up key, with the caret in the first line of the message box, goes back through the messages that wait and then through those that you
have sent in this chat, and Down, in the last line, goes forward again to what you were writing. One that waits is that message itself: go on
without having changed it, or press Esc, and it stays as it was. "Don't send" beside the cross takes it back, and so does Enter with nothing in
the box. One that was sent is a copy, and Enter sends it as a new message. What is planned is not among them.

You choose the day, the time and how often from lists, in which nothing that is over can be chosen. What an agent has planned for 9:07 or
every 45 minutes, which is in none of them, has a row there too, and stays as it is until you choose something else.

## `schedule`

| Argument | | |
|---|---|---|
| `action` | `plan`, `list` or `take_back` | plan a message, list what is planned in this chat, or take one back |
| `message` | text | for `plan`: what the agent has to know and do then |
| `at` | text, optional | when it goes, or goes first: `2026-12-10T09:00`, `09:00` for the next time that the clock says so, or `in 30 minutes` |
| `every` | text, optional | repeat it: `day`, `weekday` for Monday to Friday, or `30 minutes`, five at least |
| `until` | text, optional | the last day of what repeats, or a day and a time |
| `times` | number, optional | how often it goes in all, in place of `until` |
| `number` | number | for `take_back`: the number that `plan` or `list` has given |

It is not in the list of every request; an agent finds it through [`find_tools`](finding-tools.md). A helper does not have it.

**Planning asks you**, each time anew, with all the words of the message, when it goes, how often, and when it ends. Only in Autopilot it
does not. If your yes takes long, the times stay those that you have read: what was over by then is left out, and if nothing is left,
the agent is told to take a later time. What is hidden in the words is written out as its number, and goes like that.

**What an agent repeats has an end:** after seven days, unless it names another one, a year ahead at the most. The question says how
often it goes and when for the last time, and also when for the first, unless that is the very next time of a series by the day. A day
in another year stands there with its year.

Planned, the agent reads its number and all of its times with the day, and what time it is now:

```
Planned with the number 3221225473: it goes every weekday at 09:00, next on Thursday, 10 December 2026, 09:00, 5 times, the last on
Wednesday, 16 December 2026, 09:00. It is Wednesday, 9 December 2026, 14:20 (Europe/Berlin) now.
```

`list` and `take_back` ask nothing. An agent takes back what an agent has planned in this chat. What you have planned only you take out.

It refuses, without asking you anything,

- a time that is over or more than a year away, a day that does not exist, such as 29 February in 2027, and one with a time zone;
- what goes more often than every five minutes or only every few days, and a series that ends before it begins;
- a message that is empty, or longer than 32 KB;
- one more where 20 are planned already.

## When it goes

At its time a message goes as if it were sent then: with the agent, the account, the model and the effort that were chosen with it, in
the mode that the chat has by then. If an agent works there, it waits like any other message. An agent that plans one is chosen with it
as it works at that moment.

- **The time is that of the clock on this computer.** 9:00 stays 9:00 when summer time begins or ends, and in another time zone it is 9:00
  there. "In an hour" is an hour from now, whatever the clock says then. A time that summer time leaves out goes as much later; one that
  comes twice goes once, the first time.
- **If the clock is set** right by some minutes, nothing goes a second time. If it was days ahead, a series goes on from the right time.
- **More than ten minutes late** it is not sent by itself, for example because the computer slept or was off, but stands there as not
  sent, and you can send it. The chat has the orange dot in the sidebar until you have looked at it. Of a series only the last one that was missed stands there, and the series goes on.
- **Every five minutes, while a turn takes ten:** as long as one of a series still waits, no second one joins it.
- **If it cannot go**, because its account is gone or signed out, or the project's folder is not there, it stands there with the reason. The
  others that are due go all the same, and a series tries again at its next time.
- **It keeps the runner**, also without a window, but not the computer: that may sleep. After the computer was off, it goes on once you open
  the app.
- **"Stop everything and close" stops this too.** Nothing begins from then on, and the runner ends with its last window. All that is planned
  is kept: what comes later goes if the app is open by then, and the rest stands there as not sent. In a second window that is still open
  nothing goes either, until you send or plan something there.
- **Closing the window asks** if an agent has planned something, as it does while one works. If only you have, it closes, and your messages
  go without it.
- If the runner is killed at the very moment, the next one sends the message, and never a second time.

## Whose word it is

What you have planned is your word. What an agent has planned is not, also after your yes: the agent that gets it is told who has planned
it, that you have not written it, and that you may not be there. It allows nothing by itself: what asks you in the mode of the chat asks
then as well, and waits for you.

In the chat such a message is a line of its own: its words, "planned by Codex" and, of a series, which one it is, "3 of 6", those that
were missed counted too. A click shows all of its words. If you go back to before it, nothing of it comes into the message box, and
copied it says who has planned it. What you change of a planned message makes it yours.

**What you have allowed goes until its end**, at each of its times, however long you say nothing. You have allowed it

- with your yes when the agent asked, whatever began the turn in which it did;
- in Autopilot, where nothing asks, if the agent has planned it in a turn that a message of yours began, also one that you had planned, or
  that you have tried again. A turn that began by itself does not count, such as after a task, for a
  [goal](#a-goal) or with a message that an agent has planned.

That is kept with the message, also when the runner begins anew. What was planned before the app kept it counts as not allowed.

What an agent has planned without that is not sent any more after 20 turns that began by themselves without a word from you, and says so.
Nor does an agent read it then in the middle of a turn that something else began. So an agent that plans one message after the other does not use up an account overnight. The turns of what you have allowed do not count
among these 20, and are no word from you either: tasks that end and [commands](../scripts.md) are stopped after 20 as they are without
them. While a [goal](#a-goal) is at work, this limit does not hold.

## What becomes of it

- 20 can be planned in a chat. The next one is refused.
- A chat that you have archived is back in the list when one goes there, or was missed there. With a chat that you delete goes what is
  planned in it.
- If you go back to before the message in whose turn an agent has planned something, that is gone too, also if it stands there as not
  sent. What you have planned stays.
- A chat that begins from another one has nothing of it, or it would go twice.
- In a project that you remove from the list nothing goes. If you add it again, it is all there.

## A goal

`/goal All tests pass` in the message box has an agent work on by itself, turn after turn, until that holds. Enter starts it, and nothing
asks. The runner leads it, in the same way for every agent, and goes on with the window closed. A chat has one goal, several chats can
have one each, and a helper has none. A line above the message box shows it, with "Pause", "Go on", "Change the goal" and "End the goal".
`/goal` alone puts the condition into the box to change it. An agent has no tool for any of this: it can neither say that the goal is
reached, nor change it or how it is checked.

**After each turn it is checked**, in one of two ways, which you choose in the line at any time:

- **A model judges**, unless you choose otherwise. It gets the goal and what was said and done in the chat since, and can do nothing but
  answer. It is the model that works in the chat, on the same account. It costs what it reads after each turn, about 30,000 tokens at
  the most, and the check in the chat says how many it was. It can be wrong, so what it has judged always says who has judged it.
- **A command**, such as `cargo test`: if it ends with 0, the goal is reached. The menu has the commands that ran in this chat, and
  "Another command…". It runs under the mode of the chat and with its questions, like any other command. One from the menu runs in the
  folder in which it ran before, and the menu, the line and the chat name that where it is not the folder of the chat. One that you
  type runs in the folder of the chat. What a check has started and left running, such as a server, ends with it. If the command fails,
  the agent gets what it has printed.

While a helper or a command in the background works, nothing is checked, and the goal waits. That holds also for a server that never
ends: stop it, and it goes on.

**There is no limit** of turns, time or tokens. The line says how long it was at work and what the last check has said. It stops, with
the reason in the line and a notice of Windows,

- when it is reached;
- when nothing moves any more: three times in a row neither the files of the project, without those that git ignores, nor what the check
  says have changed. Times and the order of lines do not count, nor does a file that only another chat has written with its tools for
  files. What a command of another chat writes while this one works, nobody can tell from its own, so that counts;
- when the account is at its limit, or the agent fails;
- when the check cannot run, or you have not allowed it;
- when you wanted a plan first, with `/plan`, and have not said yes to one: until then an agent can only read, also for a goal.

It waits for you, and says so, while a question or an approval is open. "Workspace read" asks before the command of the check as before
any other.

**What you write goes first** and does not end it: a check that runs is broken off, and the goal goes on after your message, with the
agent that has answered it. After it has stopped by itself, "Go on" or a message has it go on. Stop pauses it, and then only "Go on"
does. Compacting the chat and another agent or account keep it. If you go back to before its message, it is gone; if to a later one, it
is paused.

If the runner ends or crashes, the goal is kept and says so, but it goes on only with "Go on" or your next message.
