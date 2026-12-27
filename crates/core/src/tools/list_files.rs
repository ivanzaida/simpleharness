use std::cmp::Reverse;
use std::sync::{Mutex, PoisonError};

use ignore::DirEntry;
use serde::Deserialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::ToolDefinition;
use super::approval::Need;
use super::path::shortened;
use super::text::arguments;
use super::tool::{Act, Answer, Call, Plan, Tool};
use crate::scripts::uses::Uses;
use answer::{Kept, many};
use walk::{Files, Start};

pub(super) mod answer;
mod ignored;
pub(crate) mod walk;

const NAME: &str = "list_files";
pub const MOST_FOUND_FOR_A_SCRIPT: usize = 10_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  path: Option<String>,
  pattern: Option<String>,
  include_ignored: Option<bool>,
}

pub struct ListFiles;

impl Tool for ListFiles {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: NAME.into(),
      description: "Lists a folder: first the folders in it, marked with `/`, then the files. With `pattern` it finds \
                    files instead, in the folder and in all below it, those changed last first. Hidden files are \
                    found. What `.gitignore` names is left out unless you ask for it, `.git` always, and links are \
                    not followed. Take this rather than a command such as `ls`, `dir` or `find`."
        .into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "path": {
            "type": "string",
            "description": "The folder, relative to the workspace or absolute. Without it, the project's \
                            folder.",
          },
          "pattern": {
            "type": "string",
            "description": "Which files to find. `*.rs` or `Cargo.toml` finds them at any depth, `src/**/*.{ts,tsx}` \
                            counts from the folder, `/*.md` finds only those directly in it. Brackets and braces \
                            also stand for themselves: `app/[slug]/*` finds what is in a folder called `[slug]`. \
                            Letter case does not matter.",
          },
          "include_ignored": {
            "type": "boolean",
            "description": "Also what `.gitignore` names, such as build results and installed packages.",
          },
        },
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments {
      path,
      pattern,
      include_ignored,
    } = arguments(call.arguments)?;
    let start = Start::find(call, path.as_deref(), include_ignored == Some(true))?;
    let files = pattern.as_deref().map(Files::matching).transpose()?;
    let script = call.script.cloned();
    Ok(Plan {
      needs: vec![Need::Read(start.place.clone())],
      act: Act::look(move |stop| match files {
        Some(files) => find(&start, &files, script.as_deref(), stop),
        None => list(&start, stop),
      }),
    })
  }
}

fn list(start: &Start, stop: &CancellationToken) -> Result<Answer, String> {
  let shown = &start.place.shown;
  is_folder(start)?;
  let names = Mutex::new(Kept::default());
  let missed = start.walk(Some(1), stop, || {
    |entry: DirEntry| {
      let Some(kind) = entry.file_type() else { return };
      let name = entry.file_name().to_string_lossy().into_owned();
      // A link to a folder is not one for `is_dir`.
      let folder = kind.is_dir() || links_to_a_folder(kind, entry.path());
      let line = format!(
        "{name}{}{}\n",
        if folder { "/" } else { "" },
        if kind.is_symlink() { " (link)" } else { "" }
      );
      let mut names = names.lock().unwrap_or_else(PoisonError::into_inner);
      names.add((!folder, name.to_lowercase(), name), line);
    }
  })?;
  let names = names.into_inner().unwrap_or_else(PoisonError::into_inner);

  let count = names.count;
  let (mut text, whole) = names.text();
  if count == 0 {
    text = format!("There is nothing in `{shown}`.{}\n", start.left_out());
  }
  let mut notes = String::new();
  if !whole {
    notes =
      format!("[Cut here: there are {count} names in `{shown}`. Give a `pattern`, such as `/a*`, to see fewer.]\n");
  }
  notes += &missed.notes();
  Ok(answer::with_notes(text, &notes).into())
}

fn find(start: &Start, files: &Files, script: Option<&Uses>, stop: &CancellationToken) -> Result<Answer, String> {
  let shown = &start.place.shown;
  is_folder(start)?;
  let found = Mutex::new(Kept::default());
  let paths = Mutex::new(Vec::new());
  let missed = start.walk(None, stop, || {
    |entry: DirEntry| {
      if !entry.file_type().is_some_and(|kind| kind.is_file()) || !files.contain(start, entry.path()) {
        return;
      }
      let changed = entry.metadata().ok().and_then(|data| data.modified().ok());
      let path = start.below(entry.into_path()).shown;
      if let Some(uses) = script {
        let mut paths = paths.lock().unwrap_or_else(PoisonError::into_inner);
        if !uses.may_read(&path) || paths.len() > MOST_FOUND_FOR_A_SCRIPT {
          return;
        }
        paths.push(path.clone());
      }
      let line = format!("{path}\n");
      let mut found = found.lock().unwrap_or_else(PoisonError::into_inner);
      found.add((Reverse(changed), path), line);
    }
  })?;
  let found = found.into_inner().unwrap_or_else(PoisonError::into_inner);

  let count = found.count;
  let (mut text, whole) = found.text();
  if count == 0 {
    text = format!(
      "No file matches. The pattern counts from `{shown}`.{}\n",
      start.left_out()
    );
  }
  let mut notes = String::new();
  if !whole {
    notes = format!(
      "[Cut here: {} match, and these were changed last. Narrow it with `path` or a longer `pattern`.]\n",
      many(count, "file")
    );
  }
  notes += &missed.notes();
  let mut paths = paths.into_inner().unwrap_or_else(PoisonError::into_inner);
  if paths.len() > MOST_FOUND_FOR_A_SCRIPT {
    return Ok(Answer::too_much_for_a_script(format!(
      "More than {MOST_FOUND_FOR_A_SCRIPT} files match. Take a pattern for fewer."
    )));
  }
  paths.sort();
  Ok(Answer {
    value: script.map(|_| paths.into()),
    ..answer::with_notes(text, &notes).into()
  })
}

fn is_folder(start: &Start) -> Result<(), String> {
  if start.metadata()?.is_dir() {
    return Ok(());
  }
  Err(format!(
    "`{}` is a file. Read it with `read_file`, or give the path of a folder.",
    shortened(&start.place.shown)
  ))
}

pub(crate) fn links_to_a_folder(kind: std::fs::FileType, _link: &std::path::Path) -> bool {
  #[cfg(windows)]
  return std::os::windows::fs::FileTypeExt::is_symlink_dir(&kind);
  // Only Windows says so of the link itself.
  #[cfg(unix)]
  return kind.is_symlink() && _link.is_dir();
}
