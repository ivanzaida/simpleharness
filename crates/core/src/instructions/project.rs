//! What the files of a project tell the agents: its `AGENTS.md`, or `CLAUDE.md` where there is none.
//!
//! They are read without asking anybody, and a project can come from anywhere. So what they say can bring in nothing that
//! an agent would have to ask for.

use std::collections::HashSet;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::tools::path::{Place, Workspace, holds_keys, open, plain};
use crate::tools::text::BYTE_ORDER_MARK;

/// For all files together, in bytes. Codex 0.164.0 stops at 32 KB, so a project that is made for it fits.
const MOST: usize = 64 * 1024;
/// How many files deep `@file` goes, as in Claude Code.
const DEEPEST: usize = 4;

const INTRODUCTION: &str = "# The rules of this project\n\nThey come from its files, the general ones first. If two \
                            contradict each other, the later one counts, and what the user says counts more than any. \
                            A folder further down can have an `AGENTS.md` of its own: read it before you change \
                            something there.";

/// `None` if the project has no rules.
pub(super) fn rules(folder: &Path, trusted: &[PathBuf]) -> Option<String> {
  let folders = folders(folder, trusted);
  let mut rules = Rules {
    workspace: folders.first()?,
    room: MOST,
    told: HashSet::new(),
  };
  // The nearest folder first, though it is told last: its rules fit best, so they are the last to be cut.
  let mut parts: Vec<_> = folders.iter().flat_map(|folder| rules.of(folder)).collect();
  parts.reverse();
  (!parts.is_empty()).then(|| format!("{INTRODUCTION}\n\n{}", parts.join("\n\n")))
}

/// The project's folder, then those above it up to the root of its repository. Each is a workspace of its own, so that a
/// link in one of them leads no further than into that folder or a trusted one.
pub(crate) fn folders(project: &Path, trusted: &[PathBuf]) -> Vec<Workspace> {
  let opened = project.canonicalize().and_then(|project| {
    let is_root = |folder: &Path| folder.join(".git").symlink_metadata().is_ok();
    let above = project.ancestors().position(is_root).unwrap_or(0);
    let folders = project.ancestors().take(above + 1);
    folders.map(|folder| Workspace::open(folder, trusted)).collect()
  });
  opened.unwrap_or_else(|error| {
    tracing::warn!(%error, "the project's folder cannot be read");
    Vec::new()
  })
}

/// A text file as far as `most` bytes, and how many are missing after that.
pub(crate) fn beginning(place: &Place, most: usize) -> io::Result<(String, u64)> {
  let no_text = || io::Error::new(io::ErrorKind::InvalidData, "it is not UTF-8 text");
  let file = open(place)?;
  let size = file.metadata()?.len();
  let mut bytes = Vec::new();
  file.take(most as u64).read_to_end(&mut bytes)?;
  let is_cut = size > bytes.len() as u64;
  let text = match str::from_utf8(&bytes) {
    Ok(text) => text,
    // In the middle of a character.
    Err(error) if is_cut && error.error_len().is_none() => {
      str::from_utf8(&bytes[..error.valid_up_to()]).map_err(|_| no_text())?
    }
    Err(_) => return Err(no_text()),
  };
  if text.contains('\0') {
    return Err(no_text());
  }
  let missing = size.saturating_sub(text.len() as u64);
  Ok((text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text).to_owned(), missing))
}

struct Rules<'a> {
  /// Of the project. A file that another one names has to be in it.
  workspace: &'a Workspace,
  /// How many bytes can still be told.
  room: usize,
  /// The files that are told already, by [`Place::full`].
  told: HashSet<PathBuf>,
}

impl Rules<'_> {
  /// What this folder has to say.
  fn of(&mut self, folder: &Workspace) -> Option<String> {
    ["AGENTS.md", "CLAUDE.md"].into_iter().find_map(|name| {
      let mut files = Vec::new();
      let brings_in = if name == "CLAUDE.md" { DEEPEST } else { 0 };
      self.add(&folder.find(name).ok()?, brings_in, &mut files);
      (!files.is_empty()).then(|| files.join("\n\n"))
    })
  }

  /// Adds a file, and after it those that it names. One that is not there, is no text or leads elsewhere adds nothing.
  fn add(&mut self, place: &Place, brings_in: usize, files: &mut Vec<String>) {
    // The person is asked before an agent sees keys, so they cannot come this way either.
    if place.outside || holds_keys(&place.full) || self.told.contains(&place.full) {
      return;
    }
    let (text, missing) = match beginning(place, self.room) {
      Ok(read) => read,
      Err(error) => {
        if error.kind() != io::ErrorKind::NotFound {
          tracing::info!(path = plain(&place.full), %error, "left out a file with rules of the project");
        }
        return;
      }
    };
    if text.trim().is_empty() && missing == 0 {
      return;
    }
    self.room -= text.len();
    self.told.insert(place.full.clone());

    let shown = match self.workspace.find(&plain(&place.full)) {
      Ok(own) if !own.outside => own.shown,
      _ => plain(&place.full),
    };
    let cut = match missing {
      0 => String::new(),
      missing => format!("\n[Cut here for lack of room: {missing} more bytes are in the file. Read it for the rest.]"),
    };
    files.push(format!("<file path=\"{shown}\">\n{}{cut}\n</file>", text.trim()));

    if brings_in == 0 {
      return;
    }
    let folder = PathBuf::from(plain(place.full.parent().unwrap_or(&place.full)));
    for named in named_files(&text) {
      if let Ok(place) = self.workspace.find(&folder.join(named).to_string_lossy()) {
        self.add(&place, brings_in - 1, files);
      }
    }
  }
}

/// The files a `CLAUDE.md` brings in with `@path`, by the rules of Claude Code: at the start of a word, not in code, with
/// a backslash before a space in the path.
fn named_files(text: &str) -> Vec<String> {
  let mut named = Vec::new();
  let mut fence = None;
  for line in text.lines() {
    let marks = ["```", "~~~"]
      .into_iter()
      .find(|marks| line.trim_start().starts_with(marks));
    if marks.is_some() && (fence.is_none() || fence == marks) {
      fence = if fence.is_none() { marks } else { None };
      continue;
    }
    if fence.is_some() {
      continue;
    }
    // Every other piece is code, except the last one if nothing closes it.
    let pieces: Vec<_> = line.split('`').collect();
    let is_text = |at: usize| at.is_multiple_of(2) || at + 1 == pieces.len();
    let pieces = pieces.iter().enumerate();
    let words: Vec<_> = pieces
      .map(|(at, piece)| if is_text(at) { *piece } else { "" })
      .collect();
    let words = words.join("`").replace("\\ ", "\0");
    let paths = words.split_whitespace().filter_map(|word| word.strip_prefix('@'));
    let paths = paths.map(|path| {
      path
        .trim_end_matches(['.', ',', ';', ':', '!', '?', ')'])
        .replace('\0', " ")
    });
    named.extend(paths.filter(|path| !path.is_empty()));
  }
  named
}
