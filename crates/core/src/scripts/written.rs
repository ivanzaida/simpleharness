//! What an agent is told that has written a command: how one is made, and whether this one can be used.

use std::path::{Path, PathBuf};

use simpleharness_link::commands::Whose;

use super::find::Folder;

const HOW: &str = "\
This folder has the user's commands in JavaScript: `name.js` is started with `/name`, and only by the user.
- At the top, above all code but its imports: `export const manifest = { api: 1, description: \"...\", input: \"what one writes \
behind the name\", uses: { chat: \"send\", chats: \"open\", project: { read: [\"docs/**\"], write: [\"CHANGELOG.md\"], run: [\"git \
log\"] } } };`, with plain values only. The user is asked to allow exactly what `uses` names, and all else fails, so name no more \
than it needs. Of a pattern `*` stays within a name, and `**` is any number of folders. `run` has the program and how its \
arguments begin. Leave out `uses` if it needs none of this.
- Then `export default async function () { ... }`.
- `import { args, chat, chats, you, project, store, show } from \"app\";`, and of other files only `.js` in the same folder, \
`./dates.js`. There is no npm, no Node, no console, no timer and no network.
- `args.text` and `args.words`: what stands behind the name. `show(value)` and `you.tell(text)`: a line in the chat.
- `await you.ask(question)`, `you.choose(question, [\"a\", \"b\"])`, `you.confirm(question)`: `null` or `false` if it is closed.
- `await chat.send(text)` tells the agent something and gives `{ text, ended }` when its turn is over, with `ended` as `done`, \
`stopped`, `failed` or `limit`. `chat.fill(text)` only puts it into the message box.
- `await project.read(path)`, `write(path, text)`, `edit(path, from, to)`, `find(\"docs/**\")`, `search(pattern)`, and \
`run(\"git\", [\"log\", \"--oneline\"])`, without a shell, which gives `{ code, output }`.
- `await store.get(key)` and `store.set(key, value)` keep something until the next run.
- What fails throws an error with a `code`, such as `denied` or `not-found`.";

/// `is_first` if this agent has not been told how a command is made.
pub fn told(files: &[&Path], is_first: impl FnOnce() -> bool) -> Option<String> {
  let commands: Vec<_> = files.iter().filter_map(|file| command_in(file)).collect();
  if commands.is_empty() {
    return None;
  }
  let mut told: Vec<_> = commands
    .iter()
    .filter_map(|(folder, name)| state(folder, name))
    .collect();
  told.dedup();
  if is_first() {
    told.push(HOW.into());
  }
  (!told.is_empty()).then(|| told.join("\n\n"))
}

/// The folder of the commands, and the name of the file directly in it if it is one.
fn command_in(file: &Path) -> Option<(PathBuf, Option<String>)> {
  let is_code = file.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("js"));
  let is = |folder: &Path, name: &str| folder.file_name().is_some_and(|own| own.eq_ignore_ascii_case(name));
  let mut above = file.ancestors().skip(1);
  let folder =
    above.find(|folder| is(folder, "commands") && folder.parent().is_some_and(|above| is(above, ".simpleharness")));
  let folder = folder.filter(|_| is_code)?;
  let is_directly_in_it = file.parent() == Some(folder);
  let name = file.file_stem().filter(|_| is_directly_in_it);
  Some((folder.into(), name.map(|name| name.to_string_lossy().into_owned())))
}

fn state(folder: &Path, name: &Option<String>) -> Option<String> {
  let name = name.as_ref()?;
  let folder = Folder::at(folder, Whose::Project)?;
  Some(match folder.load(name) {
    Ok(_) => format!("The user can start it with `/{name}` now, and is asked first."),
    Err(why) if why.key == "script.no_default" => {
      format!("`/{name}` is no command so far, for {why}. That is as it should be if others only import it.")
    }
    Err(why) => format!("`/{name}` cannot be used so far: {why}."),
  })
}
