Searches the contents of files for a regular expression, in a folder and all below it. It answers with the lines and their numbers, below the path of each file, or with the files or counts alone. Hidden files are searched. What `.gitignore` names is left out unless you ask for it; `.git`, binary files and files that hold keys are always left out, and links are not followed. A file still has to be read before it can be edited. Take this rather than a command such as `rg`, `grep` or `findstr`.

## pattern

The regular expression, in the syntax of ripgrep: `\{` is a literal brace, and there is no look-around. `^` and `$` are the beginning and the end of a line.

## path

The folder or the file to search, relative to the workspace or absolute. Without it, the project's folder.

## glob

Search only these files: `*.rs` at any depth, `src/**/*.{ts,tsx}` counted from the folder that is searched. `!*.min.js` searches all others. Brackets and braces also stand for themselves: `app/[slug]/*` means what is in a folder called `[slug]`.

## output_mode

`content` gives the lines and is what you get without it, `files_with_matches` only the paths, `count` the number of matching lines in each file.

## context

How many lines to show before and after each match, at most 100.

## before

How many lines to show before each match.

## after

How many lines to show after each match.

## ignore_case

Take upper and lower case for the same.

## multiline

Let a match go over several lines: `.` then also matches the end of a line, and `\n` is the end of a line in every file.

## include_ignored

Also search what `.gitignore` names, such as build results and installed packages.
