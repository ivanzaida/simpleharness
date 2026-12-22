//! Replaces a piece of text in a file.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::TempPath;

use super::ToolDefinition;
use super::files::{BYTE_ORDER_MARK, Known, LARGEST_FILE, Outcome, Text, arguments};
use super::log::{Change, hash};
use super::path::Workspace;

pub const NAME: &str = "edit_file";

#[derive(Deserialize)]
struct Arguments {
  path: String,
  old_string: String,
  new_string: String,
  replace_all: Option<bool>,
}

pub fn definition() -> ToolDefinition {
  ToolDefinition {
    name: NAME.into(),
    description: "Replaces text in a file of the workspace that you have read. `old_string` is the text exactly as it \
                  is in the file, without the line numbers, and with enough around it to be there only once. Line ends \
                  stay as they are in the file."
      .into(),
    parameters: json!({
      "type": "object",
      "properties": {
        "path": {"type": "string", "description": "The file, relative to the workspace or absolute."},
        "old_string": {"type": "string", "description": "The text to replace."},
        "new_string": {"type": "string", "description": "What takes its place. Empty to remove it."},
        "replace_all": {"type": "boolean", "description": "Replace it everywhere in the file, not only once."},
      },
      "required": ["path", "old_string", "new_string"],
      "additionalProperties": false,
    }),
  }
}

pub fn run(workspace: &Workspace, given: &Value, known: &Known) -> Result<Outcome, String> {
  let Arguments {
    path,
    old_string,
    new_string,
    replace_all,
  } = arguments(given)?;
  let place = workspace.find(&path)?;
  let text = Text::open(&place)?;
  let shown = &place.shown;
  match known.get(&place.full) {
    None => return Err(format!("You have not read `{shown}`. Read it, then edit it.")),
    Some(known) if *known != text.hash => {
      return Err(format!(
        "`{shown}` has changed since you read it. Read it again, then edit it."
      ));
    }
    Some(_) => {}
  }

  let body = text.body();
  let edited = replace(body, &old_string, &new_string, replace_all.unwrap_or(false))
    .map_err(|why| format!("Nothing was changed in `{shown}`: {why}"))?;
  let mut whole = String::with_capacity(edited.text.len() + BYTE_ORDER_MARK.len_utf8());
  if body.len() < text.whole.len() {
    whole.push(BYTE_ORDER_MARK);
  }
  whole.push_str(&edited.text);

  let new = write_beside(&place.full, whole.as_bytes())
    .map_err(|error| format!("`{shown}` cannot be written: {error}. Nothing was changed. Tell the user."))?;
  let after = hash(whole.as_bytes());
  Ok(Outcome {
    answer: match edited.places {
      1 => format!("Replaced the text in `{shown}`, on line {}.", edited.line),
      places => format!(
        "Replaced the text in `{shown}` in {places} places, first on line {}.",
        edited.line
      ),
    },
    hash: after.clone(),
    edit: Some((
      Change {
        path: place.shown,
        before: Some(text.hash),
        after: Some(after),
      },
      new,
    )),
    file: place.full,
  })
}

/// The new contents in a file of their own, in the same folder: only on the same disk can one move put it in place.
fn write_beside(file: &Path, contents: &[u8]) -> io::Result<TempPath> {
  if fs::metadata(file)?.permissions().readonly() {
    return Err(io::Error::new(io::ErrorKind::PermissionDenied, "it is write-protected"));
  }
  let folder = file.parent().unwrap_or(file);
  // Opened by ourselves, because tempfile marks its own files as temporary, and the mark would stay.
  let mut new = tempfile::Builder::new()
    .prefix(".simpleharness-")
    .make_in(folder, |path| {
      OpenOptions::new().write(true).create_new(true).open(path)
    })?;
  new.write_all(contents)?;
  // Otherwise a power cut after the move could leave a file without its contents.
  new.as_file().sync_all()?;
  Ok(new.into_temp_path())
}

struct Edited {
  text: String,
  places: usize,
  /// Where the first one begins.
  line: usize,
}

/// Models write `\n` whatever the file has, so the search knows only that. What the edit does not touch keeps its line
/// ends, also in a file that has both kinds.
fn replace(body: &str, old: &str, new: &str, all: bool) -> Result<Edited, String> {
  let (old, new) = (&old.replace("\r\n", "\n"), &new.replace("\r\n", "\n"));
  if old.is_empty() {
    return Err("`old_string` is empty. Give the text to replace.".into());
  }
  if old == new {
    return Err("`old_string` and `new_string` are the same.".into());
  }

  // The text with `\n` only, and where in it a `\r` was left out.
  let mut flat = String::with_capacity(body.len());
  let mut left_out = Vec::new();
  for line in body.split_inclusive('\n') {
    if let Some(line) = line.strip_suffix("\r\n") {
      flat.push_str(line);
      left_out.push(flat.len());
      flat.push('\n');
    } else {
      flat.push_str(line);
    }
  }
  let in_body = |at: usize| at + left_out.partition_point(|&end| end < at);
  let line_of = |at: usize| flat[..at].matches('\n').count() + 1;

  let first = flat
    .find(old)
    .ok_or("`old_string` is not in it. Read the place again and copy the text exactly, without the line numbers.")?;
  let places: Vec<usize> = if all {
    flat.match_indices(old).map(|(at, _)| at).collect()
  } else {
    // From the next character on, not from the end of the first: `}\n}\n` is in `}\n}\n}\n` twice.
    let next = flat.ceil_char_boundary(first + 1);
    if let Some(again) = flat[next..].find(old) {
      return Err(format!(
        "`old_string` is in it more than once, on line {} and on line {}. Add text from around the one you mean, or \
         set `replace_all`.",
        line_of(first),
        line_of(next + again)
      ));
    }
    vec![first]
  };
  // Asked before the memory is taken: a long text in place of every space is more than there is.
  if (body.len() - places.len() * old.len() + places.len() * new.len()) as u64 > LARGEST_FILE {
    return Err(format!("it would grow beyond {} MB.", LARGEST_FILE >> 20));
  }

  // Only what differs is replaced.
  let head = in_common(old.chars(), new.chars());
  let tail = in_common(old[head..].chars().rev(), new[head..].chars().rev());
  let new = &new[head..new.len() - tail];
  let mostly_crlf = left_out.len() * 2 > flat.matches('\n').count();
  let mut text = String::with_capacity(body.len());
  let mut copied = 0;
  for at in &places {
    let (from, to) = (in_body(at + head), in_body(at + old.len() - tail));
    text.push_str(&body[copied..from]);
    let gone = body[from..to].split_inclusive('\n');
    let mut ends = gone
      .filter(|line| line.ends_with('\n'))
      .map(|line| line.ends_with("\r\n"));
    for (number, line) in new.split('\n').enumerate() {
      if number > 0 {
        let crlf = ends.next().unwrap_or(mostly_crlf);
        text.push_str(if crlf { "\r\n" } else { "\n" });
      }
      text.push_str(line);
    }
    copied = to;
  }
  text.push_str(&body[copied..]);
  Ok(Edited {
    text,
    places: places.len(),
    line: line_of(first),
  })
}

/// How many bytes both begin with.
fn in_common(one: impl Iterator<Item = char>, other: impl Iterator<Item = char>) -> usize {
  one
    .zip(other)
    .take_while(|(one, other)| one == other)
    .map(|(char, _)| char.len_utf8())
    .sum()
}
