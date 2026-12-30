Lists a folder: first the folders in it, marked with `/`, then the files. With `pattern` it finds files instead, in the folder and in all below it, those changed last first. Hidden files are found. What `.gitignore` names is left out unless you ask for it, `.git` always, and links are not followed. Take this rather than a command such as `ls`, `dir` or `find`.

## path

The folder, relative to the workspace or absolute. Without it, the project's folder.

## pattern

Which files to find. `*.rs` or `Cargo.toml` finds them at any depth, `src/**/*.{ts,tsx}` counts from the folder, `/*.md` finds only those directly in it. Brackets and braces also stand for themselves: `app/[slug]/*` finds what is in a folder called `[slug]`. Letter case does not matter.

## include_ignored

Also what `.gitignore` names, such as build results and installed packages.
