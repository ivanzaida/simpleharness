//! The format is Codex's, and so is most of what is forgiven: `codex-rs/apply-patch/src/` in github.com/openai/codex.

use crate::tools::path::shortened;

const BEGIN: &str = "*** Begin Patch";
const END: &str = "*** End Patch";
const ADD: &str = "*** Add File:";
const DELETE: &str = "*** Delete File:";
const UPDATE: &str = "*** Update File:";
const MOVE: &str = "*** Move to:";
const END_OF_FILE: &str = "*** End of File";

pub struct Section<'a> {
  pub path: &'a str,
  pub what: What<'a>,
}

pub enum What<'a> {
  Add {
    content: String,
  },
  Delete,
  Update {
    to: Option<&'a str>,
    pieces: Vec<Piece<'a>>,
  },
}

#[derive(Default)]
pub struct Piece<'a> {
  pub below: Vec<&'a str>,
  pub lines: Vec<(Kind, &'a str)>,
  pub at_end: bool,
  /// Blank lines without a sign: a part of the piece if more of it follows, otherwise what parts it from the next one.
  gap: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
  Stays,
  Goes,
  New,
}

impl<'a> Piece<'a> {
  fn push(&mut self, kind: Kind, text: &'a str) {
    self.fill_gap();
    self.lines.push((kind, text));
  }

  fn fill_gap(&mut self) {
    let blank = std::iter::repeat_n((Kind::Stays, ""), self.gap);
    self.lines.extend(blank);
    self.gap = 0;
  }
}

pub fn parse(patch: &str) -> Result<Vec<Section<'_>>, String> {
  let lines: Vec<&str> = patch.trim().lines().collect();
  let lines = match &lines[..] {
    ["<<EOF" | "<<'EOF'" | "<<\"EOF\"", inner @ .., last] if last.ends_with("EOF") => inner,
    lines => lines,
  };
  if lines.first().is_none_or(|first| first.trim() != BEGIN) {
    return Err(format!(
      "The patch has to begin with the line `{BEGIN}`. Nothing was changed."
    ));
  }
  let [_, lines @ .., last] = lines else {
    return Err(no_end());
  };
  if last.trim() != END {
    return Err(no_end());
  }

  let mut reader = Reader { lines, at: 0 };
  let mut sections = Vec::new();
  while let Some(line) = reader.next() {
    let line = line.trim();
    if line.is_empty() {
      continue;
    }
    let markers = [ADD, DELETE, UPDATE];
    let (path, what) = match markers
      .into_iter()
      .find_map(|marker| Some((marker, line.strip_prefix(marker)?.trim())))
    {
      None if line == END => return Err(reader.wrong("ends the patch, but there is more behind it")),
      None => {
        return Err(reader.wrong(&format!(
          "is none of `{ADD} <path>`, `{UPDATE} <path>` and `{DELETE} <path>`, and belongs to none of them. In a \
           new file every line begins with `+`, a blank one too"
        )));
      }
      Some((_, "")) => return Err(reader.wrong("names no file")),
      Some((ADD, path)) => (path, reader.new_file()),
      Some((DELETE, path)) => (path, What::Delete),
      Some((_, path)) => (path, reader.update(path)?),
    };
    sections.push(Section { path, what });
  }
  if sections.is_empty() {
    return Err("The patch names no file. Nothing was changed.".into());
  }
  Ok(sections)
}

fn no_end() -> String {
  format!("The patch has to end with the line `{END}`. Nothing was changed; send the whole patch.")
}

struct Reader<'a, 'b> {
  lines: &'b [&'a str],
  at: usize,
}

impl<'a> Reader<'a, '_> {
  fn next(&mut self) -> Option<&'a str> {
    let line = self.lines.get(self.at)?;
    self.at += 1;
    Some(line)
  }

  fn next_if(&mut self, wanted: impl FnOnce(&str) -> bool) -> Option<&'a str> {
    let next = self.lines.get(self.at).filter(|line| wanted(line))?;
    self.at += 1;
    Some(next)
  }

  fn wrong(&self, what: &str) -> String {
    let line = self.lines.get(self.at - 1).copied().unwrap_or_default();
    format!(
      "Line {} of the patch, `{}`, {what}. Nothing was changed.",
      self.at + 1,
      short(line)
    )
  }

  fn new_file(&mut self) -> What<'a> {
    let mut content = String::new();
    while let Some(line) = self.next_if(|line| line.starts_with('+')) {
      content.push_str(&line[1..]);
      content.push('\n');
    }
    What::Add { content }
  }

  fn update(&mut self, path: &str) -> Result<What<'a>, String> {
    let to = self.next_if(|line| line.trim().starts_with(MOVE));
    let to = to.map(|line| line.trim()[MOVE.len()..].trim());
    if to == Some("") {
      return Err(self.wrong("names no file"));
    }
    let mut pieces: Vec<Piece> = Vec::new();
    while let Some(line) = self.next_if(|line| line.trim_end() == END_OF_FILE || !line.starts_with("***")) {
      let trimmed = line.trim_end();
      let open = pieces.last_mut();
      if line.is_empty() {
        if let Some(piece) = open {
          piece.gap += 1;
        }
        continue;
      }
      if trimmed == END_OF_FILE {
        match open {
          Some(piece) if !piece.lines.is_empty() => {
            piece.fill_gap();
            piece.at_end = true;
          }
          _ => return Err(self.wrong("comes behind no lines")),
        }
        continue;
      }
      if trimmed == "@@" || trimmed.starts_with("@@ ") {
        // Several of them in a row lead to one place.
        if open.is_none_or(|piece| !piece.lines.is_empty()) {
          pieces.push(Piece::default());
        }
        if let (Some(piece), Some(line)) = (pieces.last_mut(), trimmed.strip_prefix("@@ ")) {
          piece.below.push(line);
          piece.gap = 0;
        }
        continue;
      }
      let (kind, text) = match line.split_at_checked(1) {
        Some((" ", text)) => (Kind::Stays, text),
        Some(("-", text)) => (Kind::Goes, text),
        Some(("+", text)) => (Kind::New, text),
        _ => {
          return Err(self.wrong(
            "begins neither with `@@` nor with a space, `-` or `+`, the signs for a line that stays, goes or is new",
          ));
        }
      };
      match open {
        Some(piece) if !piece.at_end => piece.push(kind, text),
        Some(_) if trimmed.is_empty() => {}
        Some(_) => return Err(self.wrong(&format!("comes behind `{END_OF_FILE}`. Begin a new piece with `@@`"))),
        None => pieces.push(Piece {
          lines: vec![(kind, text)],
          ..Piece::default()
        }),
      }
    }
    if let Some(empty) = pieces.iter().position(|piece| piece.lines.is_empty()) {
      return Err(format!(
        "Piece {} for `{}` has no lines. Nothing was changed.",
        empty + 1,
        shortened(path)
      ));
    }
    if pieces.is_empty() && to.is_none() {
      return Err(format!(
        "The patch does not say what to change in `{}`. Nothing was changed.",
        shortened(path)
      ));
    }
    Ok(What::Update { to, pieces })
  }
}

pub fn short(line: &str) -> &str {
  &line[..line.floor_char_boundary(120)]
}
