//! Reads a part of a text file.

use std::fmt::Write;
use std::num::NonZeroUsize;

use serde::Deserialize;
use serde_json::json;

use super::ToolDefinition;
use super::approval::Need;
use super::path::Place;
use super::text::{Text, arguments};
use super::tool::{Act, Answer, Call, Plan, Tool};

const NAME: &str = "read_file";
/// The most that one answer holds. The bytes are those of the file, without the numbers.
const MOST_LINES: usize = 2000;
const MOST_BYTES: usize = 256 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  path: String,
  offset: Option<NonZeroUsize>,
  limit: Option<NonZeroUsize>,
}

/// `read_file`.
pub struct ReadFile;

impl Tool for ReadFile {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: NAME.into(),
      description: format!(
        "Reads a text file of the workspace. Each line comes as its number, a tab and the line itself. One call gives at \
         most {MOST_LINES} lines or {} KB; if there is more, the answer ends by saying how to read on. A file has to be \
         read before it can be edited.",
        MOST_BYTES / 1024
      ),
      parameters: json!({
        "type": "object",
        "properties": {
          "path": {"type": "string", "description": "The file, relative to the workspace or absolute."},
          "offset": {"type": "integer", "minimum": 1, "description": "The first line to read, counted from 1."},
          "limit": {"type": "integer", "minimum": 1, "description": "How many lines to read."},
        },
        "required": ["path"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments { path, offset, limit } = arguments(call.arguments)?;
    let place = call.workspace.find(&path)?;
    let first = offset.map_or(1, NonZeroUsize::get);
    let limit = limit.map_or(MOST_LINES, NonZeroUsize::get).min(MOST_LINES);
    Ok(Plan {
      needs: vec![Need::Read(place.clone())],
      act: Act::look(move |_| read(place, first, limit)),
    })
  }
}

fn read(place: Place, first: usize, limit: usize) -> Result<Answer, String> {
  let text = Text::open(&place)?;
  Ok(Answer {
    text: numbered(&place.shown, text.body(), first, limit)?,
    seen: vec![(place.full, text.hash)],
    ..Answer::default()
  })
}

fn numbered(shown: &str, body: &str, first: usize, limit: usize) -> Result<String, String> {
  let lines = || body.split_inclusive('\n');
  let last = lines().count();
  if last == 0 {
    return Ok(format!("`{shown}` is empty."));
  }
  if first > last {
    return Err(format!("`{shown}` ends with line {last}. Take a smaller `offset`."));
  }

  let mut answer = String::new();
  let mut notes = String::new();
  let mut room = MOST_BYTES;
  let mut next = first;
  for line in lines().skip(first - 1).take(limit) {
    if line.len() > room {
      // Lines cannot be read in parts, so the first one is given as far as it goes.
      if next == first {
        let kept = line.floor_char_boundary(MOST_BYTES);
        let _ = writeln!(answer, "{next}\t{}", &line[..kept]);
        let _ = writeln!(
          notes,
          "[Line {next} has {} bytes, and these are the first {kept}. `{NAME}` cannot show the rest of it.]",
          line.len()
        );
        next += 1;
      }
      break;
    }
    room -= line.len();
    let line = line.strip_suffix("\r\n").or(line.strip_suffix('\n')).unwrap_or(line);
    let _ = writeln!(answer, "{next}\t{line}");
    next += 1;
  }
  if next <= last {
    let _ = writeln!(
      notes,
      "[This is line {first} to {} of {last}. To read on, call `{NAME}` with offset {next}.]",
      next - 1
    );
  }
  if !notes.is_empty() {
    answer.push('\n');
    answer.push_str(&notes);
  }
  Ok(answer)
}
