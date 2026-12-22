# Writing files

Part of [the built-in tools](../tools.md).

## `edit_file`

| Argument | | |
|---|---|---|
| `path` | text | the file |
| `old_string` | text | what to replace, exactly as it is in the file, without the line numbers |
| `new_string` | text | what takes its place; empty to remove it |
| `replace_all` | yes or no, optional | replace it everywhere; otherwise it has to be there exactly once |

It changes only the text that differs. Line ends and a byte order mark stay as they were, also in a file that mixes both kinds
of line ends. It replaces the file in one move, so a crash leaves the old file or the new one. If the file has a second
name (a hard link), that one keeps the old text.

It changes nothing and says why when

- this agent has not read the file yet; reading a part of it is enough;
- the file has changed since then, for example because you saved it in your editor;
- `old_string` is empty, so an empty file cannot be filled with this tool;
- `old_string` is not in the file, or there more than once without `replace_all`;
- `old_string` and `new_string` are the same;
- the file is one that `read_file` refuses, or would grow beyond 128 MB;
- the file is write-protected, or its access rights cannot be carried over;
- another program has the file open and does not share it, which can happen even if it only reads.

It cannot create a file. That is what `write_file` is for.
