//! Replaces a piece of text in a file.

use serde::Deserialize;
use serde_json::json;

use super::ToolDefinition;
use super::change::FileChange;
use super::text::{BYTE_ORDER_MARK, LARGEST_FILE, Text, arguments};
use super::tool::{Act, Call, Plan, Tool};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  path: String,
  old_string: String,
  new_string: String,
  replace_all: Option<bool>,
}

/// `edit_file`.
pub struct EditFile;

impl Tool for EditFile {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "edit_file".into(),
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

  fn changes_files(&self) -> bool {
    true
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments {
      path,
      old_string,
      new_string,
      replace_all,
    } = arguments(call.arguments)?;
    let place = call.workspace.find(&path)?;
    let before = Text::open_known(call, &place)?;
    let shown = &place.shown;

    let body = before.body();
    let edited = replace(body, &old_string, &new_string, replace_all.unwrap_or(false))
      .map_err(|why| format!("Nothing was changed in `{shown}`: {why}"))?;
    let mut whole = String::with_capacity(edited.text.len() + BYTE_ORDER_MARK.len_utf8());
    if body.len() < before.whole.len() {
      whole.push(BYTE_ORDER_MARK);
    }
    whole.push_str(&edited.text);

    let answer = match edited.places {
      1 => format!("Replaced the text in `{shown}`, on line {}.", edited.line),
      places => format!(
        "Replaced the text in `{shown}` in {places} places, first on line {}.",
        edited.line
      ),
    };
    let change = FileChange {
      place,
      before: Some(before),
      after: Some(Text::new(whole)),
    };
    Ok(Plan {
      needs: Vec::new(),
      act: Act::Change {
        changes: vec![change],
        answer: answer.into(),
      },
    })
  }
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
