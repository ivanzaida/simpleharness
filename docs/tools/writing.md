# Writing files

Part of [the built-in tools](../tools.md).

## What is true for all three

- **Only what was read.** A file that is changed, moved or deleted has to have been read by the same agent, and not have changed
  since, for example because you saved it in your editor. Reading a part of it is enough.
- **All or nothing.** If one file of a call cannot be written, those before it are as they were, new files and folders are gone,
  and the log has no change.
- **One move for each file.** The new version is written beside the old one, under a name that begins with `.simpleharness-`, and
  then takes its place in one move. A crash leaves the old file or the new one, never half of one. If simpleharness itself
  crashes in the middle of a call with several files, some may be done and others not. The log names them all.
- **What the file had, it keeps:** Windows or Unix line ends, a byte order mark, access rights, attributes, and streams such as the
  mark of a download. If it has a second name (a hard link), that one keeps the old text.
- **Text only,** in UTF-8, up to 128 MB.

They also refuse a file that is write-protected, whose access rights cannot be carried over, or that another program has open and
does not share, which can happen even if that program only reads.

## `edit_file`

| Argument | | |
|---|---|---|
| `path` | text | the file |
| `old_string` | text | what to replace, exactly as it is in the file, without the line numbers |
| `new_string` | text | what takes its place; empty to remove it |
| `replace_all` | yes or no, optional | replace it everywhere; otherwise it has to be there exactly once |

It changes only the text that differs. Line ends stay as they were, also in a file that mixes both kinds.

It changes nothing and says why when

- `old_string` is empty, so an empty file cannot be filled with this tool;
- `old_string` is not in the file, or there more than once without `replace_all`;
- `old_string` and `new_string` are the same.

It cannot create a file. That is what `write_file` is for.

## `write_file`

| Argument | | |
|---|---|---|
| `path` | text | the file |
| `content` | text | all that will be in it |

It makes a new file, with the folders on the way to it, or replaces one. In a file that is already there, all lines get the kind of
line end that most of them had. If the text is the same as before, nothing is written and the answer says so.

A file that appears under the name of a new one at the last moment is not written over.

## `apply_patch`

| Argument | | |
|---|---|---|
| `patch` | text | the patch |

The format is the one that Codex uses:

```
*** Begin Patch
*** Update File: src/a.rs
@@ fn main() {
   let x = 1;
-  let y = 2;
+  let y = 3;
*** Update File: src/old_name.rs
*** Move to: src/new_name.rs
*** Add File: src/new.rs
+first line
+second line
*** Delete File: src/gone.rs
*** End Patch
```

An update consists of pieces that begin with `@@`, in the order of the file; the first `@@` can be left out. In a piece, a line that
stays begins with a space, one that goes with `-` and a new one with `+`. So the lines that stay and go say where the piece
belongs. If that is not clear, a whole line from further up behind `@@` helps, several `@@` lines one after the other, or
`*** End of File` behind a piece that ends the file. New lines alone go below the line behind `@@`, or to the end of the file.

A piece is also found if it differs from the file in spaces at the beginning or the end of its lines, or in typographic quotes,
dashes and spaces, as with Codex. A place that fits exactly goes first.

It changes nothing and says why when

- a piece is not in the file, or fits in several places; the answer has its number and its first line;
- a file is named twice, also as the new name of another one. So the letter case of a name cannot be changed;
- the patch does not end with `*** End Patch`, because the rest of it may be missing;
- a line has no place in the format.

This differs from Codex, which takes the first place that fits, puts new lines alone at the end of the file even with a line behind
`@@`, and writes over files that were not read.
