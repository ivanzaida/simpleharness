## read_file, search

Find the place with `search` and read what is around it before you decide anything.

## read_file, run_command

Look for files and read them with the tools for that, not with commands.

## apply_patch, run_command

Change text files with the file tools so the user sees the edits. Rename, move or delete them with `apply_patch`, never by command (Remove-Item, del, rm, mv). Builds, git and formatters are fine.

## run_command

After a change, run what the project has to check it, such as its tests, and say what came out.

## update_plan

For work of several steps, keep the list in `update_plan` up to date.

## ask_user

What only the user can decide, ask with `ask_user`. What you can find out, find out.

## skill

If a skill that `skill` lists fits the task, load it before you begin.
