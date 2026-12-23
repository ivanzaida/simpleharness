# Listing and searching files

Part of [the built-in tools](../tools.md).

Both tools see a folder the same way:

- What `.gitignore` names is left out, also in a folder without git, unless the agent asks for it. In a repository
  `.git/info/exclude` counts too, also in a worktree or a submodule, where `.git` is a file that names the folder. A folder that
  is named itself is looked into, even if `.gitignore` names it.
- Of each such file the first 160 KB count, up to 5,000 lines, and of all of them together 1 MB. How a line ends does not matter
  and is not counted. The longest file that we know of in a real project has 126 KB and 2,405 lines. If there is more, the answer
  names the file and says that some of what git ignores is not left out.
- If such a `.git` file or a link leads to a [network share](approval.md#trusted-folders) that is neither in the project nor in a
  trusted folder, nobody looks there, and what git would have left out because of it is shown.
- `.git` is always left out. Other hidden files are found.
- Links and junctions are not followed.
- The folder where simpleharness keeps its own data is left out if it is below the one that is looked through, and the answer says
  so. [Give its path](approval.md#trusted-folders) to look into it; you are asked then.
- What cannot be read, because it is locked for example, does not end the search. The answer names it.
- What is deeper than 1,000 folders below the drive is left out, and the answer says that there is such a folder. No tool takes a
  path that leads further down.

One answer holds at most 20 KB. If there is more, it ends by saying how much there was and how to ask for less. What was found
does not count as read: before an edit the agent still has to read the file.

## `list_files`

| Argument | | |
|---|---|---|
| `path` | text, optional | the folder; without it, the project's folder, but not those that you trust |
| `pattern` | text, optional | which files to find |
| `include_ignored` | yes or no, optional | also what `.gitignore` names |

Without a pattern it lists the folder itself: first the folders in it, marked with `/`, then the files. A link is marked with
`(link)`.

With a pattern it finds files, in the folder and in all below it, those changed last first:

| Pattern | Finds |
|---|---|
| `*.rs`, `Cargo.toml` | files of that name at any depth |
| `src/**/*.{ts,tsx}` | files of both kinds below `src`, counted from the folder that is searched |
| `/*.md` | only files directly in the folder |
| `src/`, `node_modules` | everything in a folder of that name |
| `app/[slug]/*` | the files in the folder `[slug]`, and in `s`, `l`, `u` and `g`: brackets and braces also stand for themselves |
| `!*.min.js` | all other files |

Letter case does not matter, and `\` is the same as `/`. A pattern cannot lead out of the folder; for that there is `path`. One of
more than 8,000 bytes, or with more than five braces in one another, is refused.

## `search`

| Argument | | |
|---|---|---|
| `pattern` | text | a regular expression, in the syntax of ripgrep |
| `path` | text, optional | the folder or the file; without it, the project's folder, but not those that you trust |
| `glob` | text, optional | search only these files; a pattern as in `list_files` |
| `output_mode` | text, optional | `content` for the lines, which is the default, `files_with_matches` for the paths alone, `count` for the number of matching lines in each file |
| `context`, `before`, `after` | numbers, optional | how many lines to show around, before or after each match, at most 100 |
| `ignore_case` | yes or no, optional | take upper and lower case for the same |
| `multiline` | yes or no, optional | let a match go over several lines |
| `include_ignored` | yes or no, optional | also search what `.gitignore` names |

The lines come below the path of their file, sorted by path. A line that matches has a `:` after its number, a line around it a
`-`:

```
src/main.rs
3-
4:fn main() {
5-  run();
```

- A line of more than 500 bytes is cut to the part with the match, and the answer says how long it is.
- Files that are [likely to hold keys](approval.md#files-that-are-likely-to-hold-keys), such as `.env` or `server.pem`, are never
  searched, not even one that is named as `path`. The answer names the first five and says how many more there are; `read_file`
  shows one if you allow it.
- Binary files are skipped, with one exception: `files_with_matches` leaves a file at its first match, so one that shows only
  further on that it is binary is listed all the same. Text in UTF-16 is searched if it has a byte order mark, as PowerShell
  writes it.
- `^` and `$` are the beginning and the end of a line, whichever line ends the file has. With `multiline`, `\n` is the end of a
  line in every file.
- A file with a line of more than 32 MB is not searched, and with `multiline` none of more than 32 MB. The answer says so.

It refuses a pattern of more than 8,000 bytes, and one that is no regular expression, and says what is wrong with it. Look-around,
such as `(?=...)`, is not part of ripgrep's syntax.
