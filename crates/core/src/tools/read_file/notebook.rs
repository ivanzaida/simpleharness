//! Jupyter notebooks as their cells, without the JSON around them.

use std::collections::BTreeMap;
use std::iter;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::Deserialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::NAME;
use super::parts::{MOST_IMAGE_BYTES, MOST_IMAGES, Naming, Pages, Part, Parts, fit_together};
use super::picture;
use crate::tools::Image;
use crate::tools::tool::Answer;

const NAMING: Naming = Naming {
  one: "cell",
  many: "cells",
  rest: "The rest is in the file as text: read it with `offset`.",
};

/// Of version 4 of the format, in use since 2015. What an older one looks like, its text shows.
#[derive(Deserialize)]
struct Notebook {
  cells: Vec<Cell>,
  #[serde(default)]
  metadata: Metadata,
}

#[derive(Default, Deserialize)]
struct Metadata {
  language_info: Option<Language>,
}

#[derive(Deserialize)]
struct Language {
  name: String,
}

#[derive(Deserialize)]
struct Cell {
  cell_type: String,
  source: Lines,
  execution_count: Option<u64>,
  #[serde(default)]
  outputs: Vec<Output>,
  /// Images that were pasted into a text, by name.
  #[serde(default)]
  attachments: BTreeMap<String, Data>,
}

/// One text, or a list of its lines, each with its end.
#[derive(Default, Deserialize)]
#[serde(untagged)]
enum Lines {
  #[default]
  None,
  One(String),
  Many(Vec<String>),
}

impl Lines {
  fn joined(&self) -> String {
    match self {
      Self::None => String::new(),
      Self::One(text) => text.clone(),
      Self::Many(lines) => lines.concat(),
    }
  }
}

/// The same thing in several forms, by media type.
type Data = BTreeMap<String, Value>;

/// What a cell printed, showed or failed with. Each kind has some of the fields.
#[derive(Deserialize)]
struct Output {
  #[serde(default)]
  text: Lines,
  #[serde(default)]
  data: Data,
  #[serde(default)]
  ename: String,
  #[serde(default)]
  evalue: String,
  #[serde(default)]
  traceback: Vec<String>,
}

pub fn read(bytes: &[u8], shown: &str, pages: Pages, stop: &CancellationToken) -> Result<Answer, String> {
  let bytes = bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(bytes);
  let notebook: Notebook = serde_json::from_slice(bytes).map_err(|error| {
    // It can hold a whole value of the file.
    let mut said = error.to_string();
    said.truncate(said.floor_char_boundary(300));
    format!("`{shown}` cannot be shown as a notebook: {said}. To see it as text, call `{NAME}` with offset 1.")
  })?;
  if notebook.cells.is_empty() {
    return Ok(format!("`{shown}` is a notebook without cells.").into());
  }
  let language = notebook.metadata.language_info.map(|language| language.name);
  let mut parts = Parts::new(&NAMING, shown, notebook.cells.len(), pages)?;
  while let Some(number) = parts.next() {
    let part = part(&notebook.cells[number - 1], language.as_deref(), parts.images(), stop)?;
    if !parts.add(part) {
      break;
    }
  }
  Ok(parts.finish(iter::once(format!(
    "The JSON around the cells is left out. Before you edit the file, read it as text: call `{NAME}` with offset 1."
  ))))
}

/// `images_before`: how many there are in the answer already.
fn part(cell: &Cell, language: Option<&str>, images_before: usize, stop: &CancellationToken) -> Result<Part, String> {
  let mut about = format!(", {}", word(&cell.cell_type));
  if cell.cell_type == "code" {
    if let Some(language) = language {
      about += &format!(" in {}", word(language));
    }
    if let Some(count) = cell.execution_count {
      about += &format!(", run {count}");
    }
  }
  let mut text = cell.source.joined();
  let mut images = Images {
    before: images_before,
    images: Vec::new(),
    stop,
  };
  for (name, data) in &cell.attachments {
    push(&mut text, &format!("[Attached as {name}]"));
    push(&mut text, &images.of(data)?);
  }
  if !cell.outputs.is_empty() {
    push(&mut text, "[Output]");
  }
  for output in &cell.outputs {
    push(&mut text, &output.shown(&mut images)?);
  }
  Ok(Part {
    about,
    text,
    images: images.images,
  })
}

/// A word for the title of a cell. In a file that is broken it can be anything.
fn word(text: &str) -> String {
  text.chars().filter(|letter| !letter.is_control()).take(40).collect()
}

/// Adds it on a line of its own.
fn push(text: &mut String, more: &str) {
  if !text.is_empty() && !text.ends_with('\n') && !more.is_empty() {
    text.push('\n');
  }
  text.push_str(more);
}

impl Output {
  fn shown(&self, images: &mut Images) -> Result<String, String> {
    let mut shown = without_colours(&self.text.joined());
    if !self.traceback.is_empty() {
      push(&mut shown, &without_colours(&self.traceback.join("\n")));
    } else if !self.ename.is_empty() {
      push(&mut shown, &format!("{}: {}", self.ename, self.evalue));
    }
    if self.data.is_empty() {
      return Ok(shown);
    }
    // The first of these that there is says it best. A table comes as HTML and as text.
    let kinds = [
      "text/plain",
      "text/markdown",
      "text/latex",
      "text/html",
      "application/json",
    ];
    let plain = self.data.get("text/plain").map(text);
    let name = plain.filter(|plain| is_only_a_name(plain));
    let mut kinds = kinds.iter().filter(|kind| name.is_none() || **kind != "text/plain");
    let best = kinds.find_map(|kind| self.data.get(*kind)).map(text);
    if let Some(best) = &best {
      push(&mut shown, &without_colours(best));
    }
    let words = images.of(&self.data)?;
    push(&mut shown, &words);
    if best.is_none() && words.is_empty() {
      push(&mut shown, &name.unwrap_or_default());
      let others = self
        .data
        .keys()
        .map(String::as_str)
        .filter(|kind| *kind != "text/plain");
      let others: Vec<_> = others.collect();
      if !others.is_empty() {
        push(&mut shown, &format!("[Not shown: {}]", others.join(", ")));
      }
    }
    Ok(shown)
  }
}

/// Whether the plain text says no more than what kind of object it is: `<IPython.core.display.Markdown object>`, or with
/// its address `<pandas.io.formats.style.Styler at 0x1f2a3b>` and `<folium.folium.Map object at 0x1f2a3b>`. What it shows
/// is in another form beside it.
fn is_only_a_name(text: &str) -> bool {
  let name = text.trim().strip_prefix('<').and_then(|text| text.strip_suffix('>'));
  let Some(name) = name.filter(|name| !name.contains('\n')) else {
    return false;
  };
  let address = name.rsplit_once(" at 0x").map(|(_, address)| address);
  let has_address = address.is_some_and(|address| address.chars().all(|digit| digit.is_ascii_hexdigit()));
  has_address || name.ends_with(" object")
}

struct Images<'a> {
  before: usize,
  images: Vec<Image>,
  stop: &'a CancellationToken,
}

impl Images<'_> {
  /// Keeps the images among the data and gives the words that stand for them.
  fn of(&mut self, data: &Data) -> Result<String, String> {
    let mut words = String::new();
    // An SVG is a text, and no model takes it as an image.
    let images = data
      .iter()
      .filter(|(kind, _)| kind.starts_with("image/") && *kind != "image/svg+xml");
    for (_, image) in images {
      if self.stop.is_cancelled() {
        return Err("The call was given up.".into());
      }
      if self.images.len() == MOST_IMAGES {
        push(&mut words, &left_out());
        continue;
      }
      let base64: String = text(image).split_whitespace().collect();
      let bytes = BASE64_STANDARD.decode(base64).unwrap_or_default();
      let seen = match picture::format(&bytes) {
        Some(format) => picture::see(&bytes, format),
        None => Err("it is broken, or neither PNG, JPEG, GIF nor WebP".into()),
      };
      match seen {
        Ok(seen) if !fit_together(self.images.iter().chain([&seen.image])) => push(&mut words, &left_out()),
        Ok(seen) => {
          self.images.push(seen.image);
          let number = self.before + self.images.len();
          push(&mut words, &format!("[Image {number}: {}]", seen.said));
        }
        Err(problem) => push(&mut words, &format!("[An image that cannot be shown: {problem}]")),
      }
    }
    Ok(words)
  }
}

fn left_out() -> String {
  let megabytes = MOST_IMAGE_BYTES >> 20;
  format!("[An image left out: one answer holds {MOST_IMAGES} images, or {megabytes} MB of them]")
}

fn text(value: &Value) -> String {
  match value {
    Value::String(text) => text.clone(),
    Value::Array(lines) if lines.iter().all(Value::is_string) => lines.iter().filter_map(Value::as_str).collect(),
    other => other.to_string(),
  }
}

/// Leaves out what sets colours in a terminal, `ESC [ 0 ; 31 m`. Errors of Python are full of it.
fn without_colours(text: &str) -> String {
  let mut parts = text.split("\u{1b}[");
  let mut plain = parts.next().unwrap_or_default().to_owned();
  for part in parts {
    let end = part.find(|letter: char| ('@'..='~').contains(&letter));
    plain.push_str(end.map_or("", |end| &part[end + 1..]));
  }
  plain
}
