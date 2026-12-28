# Writing files

Part of [the built-in tools](../tools.md).

## What is true for all three

- **Only what was read.** A file that is changed, moved or deleted has to have been read by the same agent, and not have changed
  since, for example because you saved it in your editor. Reading a part of it is enough.
- **Not what another chat holds.** A file that another chat keeps [for itself](chats.md#hold_file) is refused, with who has it, since when
  and why.
- **All or nothing.** If one file of a call cannot be written, those before it are as they were, new files and folders are gone,
  and the log has no change. If you save one of them in just that moment, your version stays, and the answer names the file and
  where its old version is.
- **One move for each file.** The new version is written beside the old one, under a name that begins with `.simpleharness-`, and
  then takes its place in one move. A crash leaves the old file or the new one, never half of one.
- **A crash hides nothing.** Before anything is written, the chat takes a note of what the call is about to do. If that cannot be
  saved, the call is refused. If simpleharness itself crashes in the middle of a call with several files, some may be done and
  others not. The next start looks at each of them: what was done is shown in the chat like every other change, and what was left
  beside the files is removed. At most an empty folder stays that was made for a new file. A file that somebody has changed since
  the crash counts as done, and so does one on a disk that does not answer within two seconds.
- **What the file had, it keeps:** Windows or Unix line ends, a byte order mark, access rights, attributes, and streams such as the
  mark of a download. If it has a second name (a hard link), that one keeps the old text.
- **Text only,** in UTF-8, up to 128 MB.
- **Names that Windows knows.** A new file or folder whose name ends with a dot or a space is refused, for other programs could
  neither open nor delete it.

They also refuse a file that is write-protected, whose access rights cannot be carried over, or that another program has open and
does not share, which can happen even if that program only reads.

## What the chat shows of it

With each call stands which files it has changed and by how many lines, and beside the chat are all files that its agents have
changed and that are not as they were. Each opens as a comparison of what it was before the first change and what it is after the
last one.

- A file that an agent has put back as it was goes from the list, and so does one that it made and deleted again.
- A file that was moved stays one file, and the list says where it was. If it took the place of another one from the list, that one
  is changed and the moved one is deleted.
- With each file stands who changed it last, an agent or one of its helpers.
- Lines are counted as `git diff` counts them.

The texts are saved with the chat and deleted with it, but not those of files that are likely to hold keys, such as `.env`, or that
are over 1 MB. The same goes for a file that was moved from such a place or to one. It is in the list as well, only without numbers
and with nothing to compare. If it takes over 5 seconds to count the lines, or 2 at a start after a crash, the numbers are missing
too.

Use the three file tools for direct edits. Use `apply_patch` to rename, move or delete text files. It takes no
folders, pictures or other files that are not UTF-8 text: those are moved and deleted with a command. Builds, git and
formatters can still run as commands.

Only these tools add files to Changes. After a command, a server tool, a background task or a turn ends, and when the chat
or Changes opens, the runner checks the listed paths in the background. It checks size and modification time before reading.
A slow disk or a file it cannot reach leaves the last known state in place.

A new file that has disappeared and one that is back in its first place with its first contents leave the list and its totals. If an older file
disappears it says “deleted”. A file that comes back with different contents appears again. When the disk differs from
what the tools left, the row has no agent or line counts and the comparison leaves out the new text. The chat keeps the
tool history for going back.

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
Empty lines at the end of a piece, without the space in front, only part it from what comes next.

It changes nothing and says why when

- a piece is not in the file, or fits in several places; the answer has its number and its first line;
- a file is named twice, also as the new name of another one. So the letter case of a name cannot be changed;
- what is to be deleted or moved is a link: the file it leads to would be gone, and the link would stay;
- the patch does not end with `*** End Patch`, because the rest of it may be missing;
- a line has no place in the format.

This differs from Codex, which takes the first place that fits, puts new lines alone at the end of the file even with a line behind
`@@`, and writes over files that were not read.
