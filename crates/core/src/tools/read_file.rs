use std::fmt::Write;
use std::io::Read;
use std::num::NonZeroUsize;
use std::path::Path;

use serde::Deserialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;

use super::ToolDefinition;
use super::approval::Need;
use super::path::{self, Place, shortened};
use super::picture;
use super::text::{LARGEST_FILE, Text, arguments, utf_16};
use super::tool::{Act, Answer, Call, Plan, Tool};

mod notebook;
mod parts;
pub mod pdf;

use parts::Pages;

const NAME: &str = "read_file";
const MOST_LINES: usize = 2000;
const MOST_BYTES: usize = 256 * 1024;
const MOST_FOR_A_SCRIPT: u64 = 4 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  path: String,
  offset: Option<NonZeroUsize>,
  limit: Option<NonZeroUsize>,
  pages: Option<Pages>,
}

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
    let picture = call.script.is_some() && call.arguments["picture"] == true;
    let asked: Arguments = if picture {
      arguments(&json!({"path":call.arguments["path"]}))?
    } else {
      arguments(call.arguments)?
    };
    let place = call.workspace.find(&asked.path)?;
    if asked.has_lines() && asked.pages.is_some() {
      return Err("`pages` is for PDFs and notebooks, `offset` and `limit` are for text. Give only what fits.".into());
    }
    Ok(Plan {
      needs: vec![Need::Read(place.clone())],
      act: match call.script {
        Some(_) if picture => Act::look(move |stop| {
          let not_shown = |why: &str| format!("`{}` cannot be shown: {why}.", shortened(&place.shown));
          let Some(Other::Picture(bytes)) = other(&place) else {
            return Err(not_shown(&why_no_picture(&place)));
          };
          let seen = picture::see(&bytes, stop).map_err(|problem| not_shown(&problem.to_string()))?;
          Ok(Answer {
            images: vec![seen.image],
            ..Answer::from(seen.said)
          })
        }),
        Some(_) => Act::look(move |_| read_whole(&place)),
        None => Act::look(move |stop| read(place, &asked, stop)),
      },
    })
  }
}

impl Arguments {
  fn has_lines(&self) -> bool {
    self.offset.is_some() || self.limit.is_some()
  }

  fn lines(&self, shown: &str, body: &str) -> Result<String, String> {
    let first = self.offset.map_or(1, NonZeroUsize::get);
    let limit = self.limit.map_or(MOST_LINES, NonZeroUsize::get).min(MOST_LINES);
    numbered(shown, body, first, limit)
  }
}

enum Other {
  Wide(String),
  Picture(Vec<u8>),
  Pdf(Vec<u8>),
  Notebook(Vec<u8>),
}

fn read(place: Place, asked: &Arguments, stop: &CancellationToken) -> Result<Answer, String> {
  let shown = &shortened(&place.shown);
  let pages = asked.pages.unwrap_or(Pages::ALL);
  let no_pages =
    || format!("`{shown}` has no pages: those are for PDFs and notebooks. Choose with `offset` and `limit`.");
  match other(&place) {
    Some(Other::Pdf(_)) if asked.has_lines() => Err(format!(
      "`{shown}` is a PDF, which has pages and no lines. Choose with `pages` instead of `offset` and `limit`."
    )),
    Some(Other::Pdf(bytes)) => pdf::read(&bytes, shown, pages, stop),
    Some(Other::Notebook(bytes)) if !asked.has_lines() => notebook::read(&bytes, shown, pages, stop),
    Some(Other::Picture(bytes)) => match picture::see(&bytes, stop) {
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

fn why_no_picture(place: &Place) -> String {
  match path::open(place).and_then(|file| file.metadata()) {
    Err(error) if path::is_nothing_there(&error) => "there is no such file".into(),
    Err(_) => "it cannot be opened".into(),
    Ok(file) if file.len() > LARGEST_FILE => format!(
      "it has {} MB, and {} MB is the most",
      file.len().div_ceil(1 << 20),
      LARGEST_FILE >> 20
    ),
    Ok(_) => "it is no picture, or none in PNG, JPEG, GIF or WebP".into(),
  }
}

/// Of a PDF or a notebook it is what the file itself has in it.
fn read_whole(place: &Place) -> Result<Answer, String> {
  let bytes = path::open(place)
    .and_then(|file| file.metadata())
    .map_or(0, |file| file.len());
  if bytes > MOST_FOR_A_SCRIPT {
    return Ok(Answer::too_much_for_a_script(format!(
      "`{}` has {} MB, and a command can read {} MB at most.",
      shortened(&place.shown),
      bytes.div_ceil(1 << 20),
      MOST_FOR_A_SCRIPT >> 20
    )));
  }
  let body = match other(place) {
    Some(Other::Wide(body)) => body,
    _ => Text::open(place)?.body().to_owned(),
  };
  Ok(Answer {
    text: format!(
      "`{}` was read, all {} bytes of it.",
      shortened(&place.shown),
      body.len()
    ),
    value: Some(body.into()),
    ..Answer::default()
  })
}

/// `None` also for what cannot be read: [`Text::open`] then says why.
fn other(place: &Place) -> Option<Other> {
  let mut file = path::open(place).ok()?;
  if file.metadata().ok()?.len() > LARGEST_FILE {
    return None;
  }
  let mut bytes = Vec::new();
  file.by_ref().take(16).read_to_end(&mut bytes).ok()?;
  let is_picture = picture::is_one(&bytes);
  let is_pdf = bytes.starts_with(b"%PDF-");
  let is_wide = bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]);
  let is_notebook = !bytes.is_empty()
    && Path::new(&place.shown)
      .extension()
      .is_some_and(|ending| ending.eq_ignore_ascii_case("ipynb"));
  if !is_picture && !is_pdf && !is_wide && !is_notebook {
    return None;
  }
  // It may have grown since it was measured.
  file.take(LARGEST_FILE).read_to_end(&mut bytes).ok()?;
  if is_wide {
    return utf_16(&bytes).map(Other::Wide);
  }
  Some(if is_picture {
    Other::Picture(bytes)
  } else if is_pdf {
    Other::Pdf(bytes)
  } else {
    Other::Notebook(bytes)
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
