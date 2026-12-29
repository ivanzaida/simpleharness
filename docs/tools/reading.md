# Reading files

Part of [the built-in tools](../tools.md).

## `read_file`

| Argument | | |
|---|---|---|
| `path` | text | the file |
| `offset` | number, optional | the first line to read, counted from 1 |
| `limit` | number, optional | how many lines to read |
| `pages` | text, optional | of a PDF the pages, of a notebook the cells: `3`, `10-20`, or `10-` for all from there |

What a file is, its content decides and not its name; only a notebook is known by its ending, `.ipynb`.

### Text

Each line comes with its number and a tab. One answer holds at most 2,000 lines or 256 KB of the file; if there is more, it ends
by saying how to read on:

```
1	name,price
2	apple,3

[This is line 1 to 2 of 40. To read on, call `read_file` with offset 3.]
```

A single line over 256 KB is shown only as far as that. Text in UTF-16, which Windows PowerShell writes, is shown too if it begins
with a byte order mark. The answer then says that the tools cannot change such a file.

In a reply, `![Desert](design/desert.png)` shows a small picture. A press opens it with a button for its folder.
The runner reads the file when it comes into view, up to 20 MB, and again when the person comes back to the chat: a file that has
changed is then shown as it is, and one that is gone as its name and path. The path of a helper with a worktree of its own begins
there. It must be in the workspace or a trusted folder and not be
[likely to hold keys](approval.md#files-that-are-likely-to-hold-keys). Any other path, a share (`\\server\...`), an SVG and
another scheme are a link, and nobody looks at what is there. For addresses on the web see [there](web.md#pictures-in-replies).

### Images

The person sees each image that a step brought, of this tool as of any other, small at the right end of the line of the step: three at
most, then `+2`, also when steps are put together. A press opens it over the window, and the opened step shows it large. The small ones
are made a few at a time as they come into view, and no line keeps the picture in its full size. Under the pointer, one that cannot be
shown says why.

The model sees a PNG, JPEG, GIF or WebP, and is told its size. The file on disk stays as it is, but what the model gets may
differ, and the answer says how:

- An image over 2,576 pixels on its longer side, or over 3.75 million pixels in all, is made smaller. That is the most Claude looks
  at; GPT looks at 2,048 pixels on a side unless it is asked for the original.
- Of an animation the model gets the first picture.
- A photo that only notes that the camera was turned is turned upright.
- A JPEG that breaks off is shown as far as it goes. What is missing is grey, or blurred if the picture comes in several passes.

One over 3.75 MB is packed again as JPEG, for that is the most every provider takes. The answer does not speak of it, because the
model sees the same picture.

A broken image is refused, for it would make every later request of the chat fail. So is one with over 65,535 pixels on a side, and
one that takes over 256 MB of memory while it is unpacked:

| In colour | takes 256 MB with about |
|---|---|
| PNG, or a JPEG as cameras write it | 89 million pixels |
| JPEG in several passes, called progressive | 30 million pixels, or 18 million if one colour comes after the other |
| WebP | 22 million pixels |
| PNG with transparency | 67 million pixels |
| GIF | 53 million pixels |

A file can say one size at first and a larger one further on. All of them count, so that a small image can be refused too.

All images that are unpacked at the same time share 256 MB, whichever chat or tool they are for. The share of each is worked out from
the file before anything of it is unpacked. So large ones are unpacked one after the other, and an answer can take a moment longer.
Some can take more than the 256 MB, and are unpacked while no other is:

- A large one can take twice as much when it is turned or made smaller afterwards, or when its file alone has many megabytes.
- A lossless WebP of over 1 MB does not tell what its tables take. It is seldom much, but one made on purpose takes 660 MB.

### PDFs

The text comes page by page, as many pages as fit in the 2,000 lines and 256 KB. `offset` and `limit` do not count here.

```
[Page 1 of 12]
Invoice 7
...

[This is page 1 to 4 of 12. To read on, call `read_file` with pages "5-".]
```

Images and drawings in a PDF are not shown, and columns or tables come in the order in which the file has them. If no page has text,
the answer says that it is a scan. A page that is broken says so, and the others are read. Refused are a broken PDF and one that is
locked with a password.

One call reads for at most 30 seconds. If they are over, the answer has the pages read so far and says at which one to read on. A page
that takes longer than that by itself is refused.

A PDF is read by a program of its own, `simpleharness-pdf.exe`, which has to be beside the runner. A PDF can be made so that whatever
reads it crashes, never ends or fills the memory. That then happens to this program, which may take 1 GB, and not to the runner
with all its chats.

### Notebooks

A Jupyter notebook comes as its cells, each with its number, its kind, its text and its output, without the JSON around them.
Images in the output are shown like others. For one answer at most 20 are looked at, broken ones counted, and at most 8 MB are
shown. A cell whose images would be too many for this answer comes whole in the next one; if it alone has too many, the answer says
where one is left out. Of an output that is there in several forms, such as a table as HTML and as text, the text is given,
unless it only names the object, such as `<IPython.core.display.Markdown object>` or
`<pandas.io.formats.style.Styler at 0x1f2a3b>`.

```
[Cell 2 of 9, code in python, run 7]
sales.plot()
[Output]
<Axes: >
[Image 1: a PNG image of 640 x 480 pixels]
```

With `offset` or `limit` the file is read as the text it is, and only then can `edit_file` change it. Notebooks in the format from
before 2015 can only be read that way.

### Refused

It refuses a folder, a file that does not exist, a file over 128 MB, and everything else that is not UTF-8 text, such as a program.

After an image, a PDF, the cells of a notebook or UTF-16 text, a file does not count as read, so it cannot be edited.

When Codex calls the tool from inside one of its scripts, Codex itself cuts a long answer in the middle, at about 40,000
characters, and says so. Called directly, the answer arrives whole.
