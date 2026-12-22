# Reading files

Part of [the built-in tools](../tools.md).

## `read_file`

| Argument | | |
|---|---|---|
| `path` | text | the file |
| `offset` | number, optional | the first line to read, counted from 1 |
| `limit` | number, optional | how many lines to read |

Each line comes with its number and a tab. One answer holds at most 2,000 lines or 256 KB of the file; if there is more, it ends
by saying
how to read on:

```
1	name,price
2	apple,3

[This is line 1 to 2 of 40. To read on, call `read_file` with offset 3.]
```

It refuses a folder, a file that does not exist, a file over 128 MB, and a file that is not UTF-8 text, such as an image or a
program. A single line over 256 KB is shown only as far as that.

When Codex calls the tool from inside one of its scripts, Codex itself cuts a long answer in the middle, at about 40,000
characters, and says so. Called directly, the answer arrives whole.
