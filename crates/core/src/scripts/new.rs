use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use simpleharness_link::told;
use simpleharness_link::told::Told;

use super::find::{Folder, can_be_a_name};
use crate::tools::path::{Workspace, plain};

const TYPES: &str = include_str!("app.d.ts");
const TYPES_FILE: &str = "app.d.ts";
/// By this we know our own from what somebody else has put there.
const FIRST_LINE: &str = "// Written by simpleharness";

fn first_one(name: &str) -> String {
  format!(
    r#"/// <reference path="./app.d.ts" />
import {{ args, show, you }} from "app";

export const manifest = {{
  api: 1,
  description: "Says hello",
  input: "a name",
  // What it may do beside talking to you, such as: uses: {{ chat: "send", project: {{ read: ["docs/**"] }} }}
}};

export default async function () {{
  const name = args.text || (await you.ask("Who is it for?"));
  if (name) show(`Hello ${{name}}, this is /{name}.`);
}}
"#
  )
}

/// It blocks.
pub fn write(project: Option<&str>, home: Option<&Path>, name: &str) -> Result<String, Told> {
  can_be_a_name(name).map_err(|why| told!("script.no_new_name", name, why))?;
  let folder = prepare(project, home)?;
  let not_written = |error: &io::Error| told!("script.not_written", why = error);
  let file = folder.join(format!("{name}.js"));
  let made = OpenOptions::new().write(true).create_new(true).open(&file);
  let mut made = made.map_err(|error| match error.kind() {
    io::ErrorKind::AlreadyExists => told!("script.is_there", name),
    _ => not_written(&error),
  })?;
  made
    .write_all(first_one(name).as_bytes())
    .map_err(|error| not_written(&error))?;
  // Without the types it works as well.
  if let Err(error) = write_types(&folder.join(TYPES_FILE)) {
    tracing::warn!(%error, "the types for commands were not written");
  }
  Ok(plain(&file))
}

/// Anew with each command, for a later version of the app has others.
fn write_types(file: &Path) -> io::Result<()> {
  match fs::read_to_string(file) {
    Ok(there) if !there.starts_with(FIRST_LINE) => return Ok(()),
    Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
    _ => {}
  }
  if file.symlink_metadata().is_ok_and(|found| found.is_symlink()) {
    return Ok(());
  }
  fs::write(file, TYPES)
}

pub fn prepare(project: Option<&str>, home: Option<&Path>) -> Result<std::path::PathBuf, Told> {
  let above = project.map(Path::new).or(home);
  let above = above.ok_or_else(|| told!("script.no_home"))?;
  let not_written = |error: &io::Error| told!("script.not_written", why = error);
  let folder = Folder::path(above);
  // Through a link in a project it would be written into a folder of somebody else's choice.
  if project.is_some() {
    let inside = Workspace::open(above, &[], None).map_err(|error| not_written(&error))?;
    let is_itself = Folder::is_itself(&inside);
    if !is_itself {
      return Err(told!("script.folder_is_a_link", folder = plain(&folder)));
    }
  }
  fs::create_dir_all(&folder).map_err(|error| not_written(&error))?;
  Ok(folder)
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn script_types_are_known_as_ours() {
    assert!(TYPES.starts_with(FIRST_LINE), "{}", &TYPES[..60]);
  }
}
