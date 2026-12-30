Reads a file of the workspace.
- Text: each line comes as its number, a tab and the line itself. One call gives at most {most_lines} lines or {kilobytes} KB; if there is more, the answer ends by saying how to read on. A file has to be read before it can be edited.
- An image (PNG, JPEG, GIF, WebP): you see it. A large one is made smaller.
- A PDF: the text of its pages. Choose them with `pages`.
- A Jupyter notebook (.ipynb): its cells with their outputs and images. Choose them with `pages`. With `offset` or `limit` it is read as the text it is, JSON, and only that allows you to edit it.

## path

The file, relative to the workspace or absolute.

## offset

The first line to read, counted from 1.

## limit

How many lines to read.

## pages

For a PDF the pages to read, for a notebook the cells: `3`, `10-20`, or `10-` for all from there.
