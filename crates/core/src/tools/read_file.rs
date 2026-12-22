//! Reads a file, as far as a model can make sense of it: text, images, PDFs and notebooks.

use std::fmt::Write;
use std::io::Read;
use std::num::NonZeroUsize;
use std::path::Path;

use image::ImageFormat;
use serde::Deserialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::ToolDefinition;
use super::approval::Need;
use super::path::{self, Place};
use super::text::{LARGEST_FILE, Text, arguments};
use super::tool::{Act, Answer, Call, Plan, Tool};

mod notebook;
mod parts;
pub mod pdf;
mod picture;

use parts::Pages;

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
  pages: Option<Pages>,
}

/// `read_file`.
pub struct ReadFile;

impl Tool for ReadFile {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: NAME.into(),
      description: format!(
        "Reads a file of the workspace.\n\
         - Text: each line comes as its number, a tab and the line itself. One call gives at most {MOST_LINES} lines or \
         {} KB; if there is more, the answer ends by saying how to read on. A file has to be read before it can be \
         edited.\n\
         - An image (PNG, JPEG, GIF, WebP): you see it. A large one is made smaller.\n\
         - A PDF: the text of its pages. Choose them with `pages`.\n\
         - A Jupyter notebook (.ipynb): its cells with their outputs and images. Choose them with `pages`. With `offset` \
         or `limit` it is read as the text it is, JSON, and only that allows you to edit it.",
        MOST_BYTES / 1024
      ),
      parameters: json!({
        "type": "object",
        "properties": {
          "path": {"type": "string", "description": "The file, relative to the workspace or absolute."},
          "offset": {"type": "integer", "minimum": 1, "description": "The first line to read, counted from 1."},
          "limit": {"type": "integer", "minimum": 1, "description": "How many lines to read."},
          "pages": {
            "type": "string",
            "description": "For a PDF the pages to read, for a notebook the cells: `3`, `10-20`, or `10-` for all from there.",
          },
        },
        "required": ["path"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let asked: Arguments = arguments(call.arguments)?;
    let place = call.workspace.find(&asked.path)?;
    if asked.has_lines() && asked.pages.is_some() {
      return Err("`pages` is for PDFs and notebooks, `offset` and `limit` are for text. Give only what fits.".into());
    }
    Ok(Plan {
      needs: vec![Need::Read(place.clone())],
      act: Act::look(move |stop| read(place, &asked, stop)),
    })
  }
}

impl Arguments {
  /// Whether it asks for lines, which only a text has.
  fn has_lines(&self) -> bool {
    self.offset.is_some() || self.limit.is_some()
  }

  fn lines(&self, shown: &str, body: &str) -> Result<String, String> {
    let first = self.offset.map_or(1, NonZeroUsize::get);
    let limit = self.limit.map_or(MOST_LINES, NonZeroUsize::get).min(MOST_LINES);
    numbered(shown, body, first, limit)
  }
}

/// What is not simply a UTF-8 text.
enum Other {
  /// UTF-16, turned into what we have everywhere else.
  Wide(String),
  Picture(ImageFormat, Vec<u8>),
  Pdf(Vec<u8>),
  Notebook(Vec<u8>),
}

fn read(place: Place, asked: &Arguments, stop: &CancellationToken) -> Result<Answer, String> {
  let shown = &place.shown;
  let pages = asked.pages.unwrap_or(Pages::ALL);
  let no_pages =
    || format!("`{shown}` has no pages: those are for PDFs and notebooks. Choose with `offset` and `limit`.");
  match other(&place) {
    Some(Other::Pdf(_)) if asked.has_lines() => Err(format!(
      "`{shown}` is a PDF, which has pages and no lines. Choose with `pages` instead of `offset` and `limit`."
    )),
    Some(Other::Pdf(bytes)) => pdf::read(&bytes, shown, pages, stop),
    Some(Other::Notebook(bytes)) if !asked.has_lines() => notebook::read(&bytes, shown, pages, stop),
    Some(Other::Picture(format, bytes)) => match picture::see(&bytes, format) {
      Ok(seen) => Ok(Answer {
        text: format!("`{shown}` is {}. It follows this text.", seen.said),
        images: vec![seen.image],
        ..Answer::default()
      }),
      Err(problem) => Err(format!(
        "`{shown}` cannot be shown: {problem}. Work without it, or ask the user for another copy."
      )),
    },
    Some(Other::Wide(_)) if asked.pages.is_some() => Err(no_pages()),
    Some(Other::Wide(body)) => {
      let lines = asked.lines(shown, &body)?;
      Ok(Answer::from(format!(
        "{}\n\n[This file is UTF-16. The file tools can show it but not change it. To edit it, turn it into UTF-8 with a \
         command first.]\n",
        lines.trim_end_matches('\n')
      )))
    }
    _ => {
      let text = Text::open(&place)?;
      if asked.pages.is_some() {
        return Err(no_pages());
      }
      Ok(Answer {
        text: asked.lines(shown, text.body())?,
        seen: vec![(place.full, text.hash)],
        ..Answer::default()
      })
    }
  }
}

/// `None` for everything that is text, and also for what cannot be read: [`Text::open`] then says why.
fn other(place: &Place) -> Option<Other> {
  let mut file = path::open(place).ok()?;
  if file.metadata().ok()?.len() > LARGEST_FILE {
    return None;
  }
  let mut bytes = Vec::new();
  file.by_ref().take(16).read_to_end(&mut bytes).ok()?;
  let picture = picture::format(&bytes);
  let is_pdf = bytes.starts_with(b"%PDF-");
  let is_wide = bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]);
  let is_notebook = !bytes.is_empty()
    && Path::new(&place.shown)
      .extension()
      .is_some_and(|ending| ending.eq_ignore_ascii_case("ipynb"));
  if picture.is_none() && !is_pdf && !is_wide && !is_notebook {
    return None;
  }
  // It may have grown since it was measured.
  file.take(LARGEST_FILE).read_to_end(&mut bytes).ok()?;
  match picture {
    Some(format) => Some(Other::Picture(format, bytes)),
    None if is_pdf => Some(Other::Pdf(bytes)),
    None if is_wide => utf_16(&bytes).map(Other::Wide),
    None => Some(Other::Notebook(bytes)),
  }
}

/// `None` if it only begins like one.
fn utf_16(bytes: &[u8]) -> Option<String> {
  let (mark, text) = bytes.split_first_chunk::<2>()?;
  let unit = match mark {
    [0xff, 0xfe] => u16::from_le_bytes,
    _ => u16::from_be_bytes,
  };
  let (units, rest) = text.as_chunks::<2>();
  let text: Result<String, _> = char::decode_utf16(units.iter().map(|two| unit(*two))).collect();
  text.ok().filter(|text| rest.is_empty() && !text.contains('\0'))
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
