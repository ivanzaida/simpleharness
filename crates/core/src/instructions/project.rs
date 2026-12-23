//! What the files of a project tell the agents: its `AGENTS.md`, or `CLAUDE.md` where there is none.
//!
//! They are read without asking anybody, and a project can come from anywhere. So what they say can bring in nothing that
//! an agent would have to ask for.

use std::collections::HashSet;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::tools::path::{Place, Workspace, holds_keys, open, plain};
use crate::tools::text::{BYTE_ORDER_MARK, utf_8};

/// For all files together, in bytes. Codex 0.164.0 stops at 32 KB, so a project that is made for it fits.
const MOST: usize = 64 * 1024;
/// How many files deep `@file` goes, as in Claude Code.
const DEEPEST: usize = 4;
/// Of a file of git's that holds one line, in bytes.
const MOST_OF_A_LINE: usize = 4 * 1024;

const INTRODUCTION: &str = "# The rules of this project\n\nThey come from its files, the general ones first. If two \
                            contradict each other, the later one counts, and what the user says counts more than any. \
                            A folder further down can have an `AGENTS.md` of its own: read it before you change \
                            something there.";

/// `None` if the project has no rules.
pub(super) fn rules(folder: &Path, trusted: &[PathBuf], data: Option<&Path>) -> Option<String> {
  let files = files(&folders(folder, trusted, data));
  // The nearest folder is told last.
  let parts: Vec<_> = files.iter().rev().flatten().map(Told::written).collect();
  (!parts.is_empty()).then(|| format!("{INTRODUCTION}\n\n{}", parts.join("\n\n")))
}

/// Which files [`rules`] tells, for the person: those of the nearest folder first, each followed by what it brings in.
pub(crate) fn paths(folders: &[Workspace]) -> Vec<String> {
  files(folders).into_iter().flatten().map(|file| file.path).collect()
}

/// The files with rules that an agent gets, of each of these [`folders`].
fn files(folders: &[Workspace]) -> Vec<Vec<Told>> {
  let Some(workspace) = folders.first() else {
    return Vec::new();
  };
  let mut rules = Rules {
    workspace,
    room: MOST,
    told: HashSet::new(),
  };
  // The nearest folder first: its rules fit best, so they are the last to be cut.
  folders.iter().map(|folder| rules.of(folder)).collect()
}

/// The project's folder, then those above it up to the root of its repository. Each is a workspace of its own, so that a
/// link in one of them leads no further than into that folder or a trusted one. `data` is the runner's own folder, which is
/// in none of them.
pub(crate) fn folders(project: &Path, trusted: &[PathBuf], data: Option<&Path>) -> Vec<Workspace> {
  let opened = project.canonicalize().and_then(|project| {
    let above = project.ancestors().position(is_repository).unwrap_or(0);
    let folders = project.ancestors().take(above + 1);
    folders.map(|folder| Workspace::open(folder, trusted, data)).collect()
  });
  opened.unwrap_or_else(|error| {
    tracing::warn!(%error, "the project's folder cannot be read");
    Vec::new()
  })
}

/// Whether a repository begins in this folder. Nobody looks where a link called `.git` leads.
pub(crate) fn is_repository(folder: &Path) -> bool {
  folder.join(".git").symlink_metadata().is_ok()
}

/// The folder that git keeps for the repository with this root, as Git 2.56 finds it. In a worktree and in a submodule `.git`
/// is a file that names it. `find` looks a path up like one that a model wrote, for a project can come from anybody: whoever
/// asks says which folders on a network share may be looked at.
pub(crate) fn git_folder(root: &Path, find: impl Fn(&Path) -> Option<Place>) -> Option<PathBuf> {
  let git = root.join(".git");
  match git_line(&find(&git)?) {
    Some(line) => Some(root.join(line.strip_prefix("gitdir:")?.trim())),
    None => Some(git),
  }
}

/// The first line of a file of git's.
pub(crate) fn git_line(file: &Place) -> Option<String> {
  let (text, _) = beginning(file, MOST_OF_A_LINE).ok()?;
  Some(text.lines().next()?.trim().to_owned())
}

/// A text file as far as `most` bytes, and how many are missing after that.
pub(crate) fn beginning(place: &Place, most: usize) -> io::Result<(String, u64)> {
  let no_text = || io::Error::new(io::ErrorKind::InvalidData, "it is not UTF-8 text");
  let mut file = open(place)?;
  let mut bytes = Vec::new();
  file.by_ref().take(most as u64).read_to_end(&mut bytes)?;
  // Measured afterwards: if it became shorter while it was read, nothing is missing.
  let size = file.metadata()?.len();
  let is_cut = size > bytes.len() as u64;
  let text = utf_8(&bytes).filter(|text| is_cut || text.len() == bytes.len());
  let text = text.ok_or_else(no_text)?;
  let missing = size.saturating_sub(text.len() as u64);
  Ok((text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(text).to_owned(), missing))
}

/// A file as the agents get it.
struct Told {
  /// From the project's folder on, or whole if it is not in there.
  path: String,
  text: String,
  /// So many bytes had no room.
  missing: u64,
}

impl Told {
  fn written(&self) -> String {
    let Self { path, text, missing } = self;
    let cut = match missing {
      0 => String::new(),
      missing => format!("\n[Cut here for lack of room: {missing} more bytes are in the file. Read it for the rest.]"),
    };
    format!("<file path=\"{path}\">\n{}{cut}\n</file>", text.trim())
  }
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
  fn of(&mut self, folder: &Workspace) -> Vec<Told> {
    let found = ["AGENTS.md", "CLAUDE.md"].into_iter().find_map(|name| {
      let mut files = Vec::new();
      let brings_in = if name == "CLAUDE.md" { DEEPEST } else { 0 };
      self.add(&folder.find(name).ok()?, brings_in, &mut files);
      (!files.is_empty()).then_some(files)
    });
    found.unwrap_or_default()
  }

  /// Adds a file, and after it those that it names. One that is not there, is no text or leads elsewhere adds nothing.
  fn add(&mut self, place: &Place, brings_in: usize, files: &mut Vec<Told>) {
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

    let path = match self.workspace.find(&plain(&place.full)) {
      Ok(own) if !own.outside => own.shown,
      _ => plain(&place.full),
    };
    let named = if brings_in > 0 { named_files(&text) } else { Vec::new() };
    files.push(Told { path, text, missing });

    let folder = PathBuf::from(plain(place.full.parent().unwrap_or(&place.full)));
    for named in named {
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
