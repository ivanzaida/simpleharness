//! Writes a whole text file, new or not.

use serde::Deserialize;
use serde_json::json;

use super::ToolDefinition;
use super::change::FileChange;
use super::path::Place;
use super::text::{BYTE_ORDER_MARK, Text, arguments};
use super::tool::{Act, Call, Plan, Tool};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  path: String,
  content: String,
}

/// `write_file`.
pub struct WriteFile;

impl Tool for WriteFile {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "write_file".into(),
      description: "Writes a whole text file: a new one, with the folders on the way to it, or in place of one that you \
                    have read. To change a part of a file, edit it instead. A file that is already there keeps its kind \
                    of line ends."
        .into(),
      parameters: json!({
        "type": "object",
        "properties": {
          "path": {"type": "string", "description": "The file, relative to the workspace or absolute."},
          "content": {"type": "string", "description": "All that will be in the file."},
        },
        "required": ["path", "content"],
        "additionalProperties": false,
      }),
    }
  }

  fn changes_files(&self) -> bool {
    true
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments { path, content } = arguments(call.arguments)?;
    let place = call.workspace.find(&path)?;
    let change = written(call, place, content)?;
    let shown = &change.place.shown;
    let answer = if change.changes_nothing() {
      format!("`{shown}` already has exactly this text. Nothing was changed.")
    } else {
      let lines = change.after.iter().flat_map(|after| after.body().lines()).count();
      let done = if change.before.is_none() { "Made" } else { "Replaced" };
      let lines = if lines == 1 {
        "1 line".into()
      } else {
        format!("{lines} lines")
      };
      format!("{done} `{shown}`. It has {lines}.")
    };
    Ok(Plan {
      needs: Vec::new(),
      act: Act::Change {
        changes: vec![change]
          .into_iter()
          .filter(|change| !change.changes_nothing())
          .collect(),
        answer: answer.into(),
      },
    })
  }
}

/// What a file is to be, whole. One that is there keeps its line ends and its byte order mark, which the model does not
/// see. The error is for the model.
pub(super) fn written(call: &Call, place: Place, content: String) -> Result<FileChange, String> {
  let before = Text::open_if_there(call, &place)?;
  let after = match &before {
    None => Text::to_write(&place.shown, content)?,
    Some(before) => {
      let wanted = match before.whole.starts_with(BYTE_ORDER_MARK) {
        true => before.with_body(content.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&content)),
        false => content,
      };
      let flat = wanted.replace("\r\n", "\n");
      if before.whole.replace("\r\n", "\n") == flat {
        // Also in a file that has both kinds of line ends.
        before.clone()
      } else {
        let whole = match before.line_end() {
          None => wanted,
          Some("\n") => flat,
          Some(end) => flat.replace('\n', end),
        };
        Text::to_write(&place.shown, whole)?
      }
    }
  };
  Ok(FileChange {
    place,
    before,
    after: Some(after),
    moved_from: None,
  })
}
