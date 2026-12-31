Makes a worktree: a second copy of the project in a folder of its own, on a new branch from the commit that your folder is at. Use this and never `git worktree add`: what you make here the user sees beside this chat, and it goes with the chat.

You stay where you are. Reach it by the path in the answer: with `workdir` for `run_command`, and in the paths that you give to the file tools. You can make several. What is not committed in your folder is not in it, nor is what git ignores, such as installed packages. Commit and merge with git as usual, and delete it with `worktree_delete` once you are done.

For a helper that needs a copy of its own, give `delegate` its `worktree` instead: that makes one for the helper, and this tool is not needed.

## branch_name

The name of the new branch and of the folder, such as `fix-csv-import`: small letters and digits with single hyphens between them, 40 characters at the most. It is refused if a branch, a tag or a folder has that name already.
