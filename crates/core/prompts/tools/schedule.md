Sends a message to yourself in this chat at a later time, once or again and again, as a reminder, a timer or a regular look at something. When its time comes, it begins a turn if you are not at work, also if the user is not there. `plan` asks the user first, with the whole message. `list` says what is planned in this chat and what time it is now. `take_back` ends what an agent has planned; what the user has planned is theirs. It goes only while this computer is on and awake: what is more than ten minutes late is not sent. For a command that runs in the background use the tools for that, and do not plan to look at it every few minutes.

## message

For `plan`: all that you have to know and do then, for somebody who has forgotten this moment.

## at

For `plan`: when it goes, or goes first. `2026-12-10T09:00`, `09:00` for the next time that the clock says so, or `in 30 minutes`, a year ahead at the most. It is the clock of this computer, without a time zone.

## every

For `plan`, to repeat it: `day`, `weekday` for Monday to Friday, or `30 minutes`, {least_minutes} at least. `day` and `weekday` need `at`.

## until

The last day of what repeats, `2026-12-16`, or a day and a time. Without this and `times` it ends after {days_without_an_end} days.

## times

How often it goes in all, in place of `until`.

## number

For `take_back`: the number that `plan` or `list` has given.
