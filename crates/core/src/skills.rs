//! The skills of a project and of the person: folders with a `SKILL.md`, as agentskills.io describes them.

use std::borrow::Cow;
use std::collections::{HashSet, VecDeque};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::instructions::project::{beginning, folders};
use crate::tools::path::{Place, Workspace, plain};

mod front_matter;

use front_matter::FrontMatter;

/// Where skills are kept, in a project as in the person's own folder. The first is what several makers of agents have
/// agreed on. Claude Code 2.1.312 and Codex 0.164.0 have one each beside it.
const PLACES: [&str; 3] = [".agents/skills", ".claude/skills", ".codex/skills"];
const FILE: &str = "SKILL.md";
/// Below a place for skills, as in Codex. Claude Code puts those it has downloaded two levels down.
const DEEPEST: usize = 6;
/// How many folders are looked at below one place, so that a wrong link does not hold up a turn.
const MOST_FOLDERS: usize = 1000;
/// The front matter has to be within this. The format allows a description of 1,024 characters.
const MOST_FRONT: usize = 32 * 1024;
const LONGEST_NAME: usize = 64;
/// What one skill can say when it is loaded, as much as `read_file` gives at once.
const MOST_LOADED: usize = 256 * 1024;

/// A skill, as its front matter describes it.
#[derive(Clone, Debug)]
pub struct Entry {
  pub name: String,
  /// What it is for, and when to take it. In one line.
  pub description: String,
  /// Its author wants it to be loaded only when the person names it.
  pub by_name_only: bool,
  /// With whatever else belongs to it.
  folder: PathBuf,
  file: Place,
}

/// What is in the places for skills.
#[derive(Clone, Debug, Default)]
pub struct Found {
  pub skills: Vec<Entry>,
  pub(crate) left_out: Vec<LeftOut>,
}

/// A skill that cannot be offered.
#[derive(Clone, Debug)]
pub(crate) struct LeftOut {
  /// What it calls itself, if that can be read.
  name: Option<String>,
  folder: PathBuf,
  /// It continues "it was left out: ".
  why: String,
  /// The reason is in our words. Otherwise it is in those of the system.
  is_ours: bool,
}

impl LeftOut {
  /// The name of its folder.
  fn folder(&self) -> Cow<'_, str> {
    self.folder.file_name().unwrap_or_default().to_string_lossy()
  }

  /// Whether somebody who asks for this name means it.
  pub fn is_called(&self, name: &str) -> bool {
    let is_it = |other: &str| other.to_lowercase() == name.to_lowercase();
    is_it(&self.folder()) || self.name.as_deref().is_some_and(is_it)
  }

  /// For the model.
  pub fn told(&self) -> String {
    let (folder, why) = (self.folder(), self.why.trim_end_matches('.'));
    format!("The one in the folder `{folder}` was left out: {why}.")
  }

  /// Not which one: the log holds no names.
  pub fn log(&self) {
    match self.is_ours {
      true => tracing::warn!(kind = self.why, "left out a skill"),
      false => tracing::warn!("left out a skill"),
    }
  }

  pub fn is_same(&self, other: &Self) -> bool {
    self.folder == other.folder && self.why == other.why
  }
}

/// Where a person keeps skills, by their own folder: `C:\Users\me`.
pub fn kept_in(home: &Path) -> Vec<PathBuf> {
  PLACES.map(|place| home.join(place)).into()
}

/// The skills as they are on disk now, each name once: those of the project's folder, of the folders above it up to the
/// root of its repository, and then those in `own`, the folders where the person keeps theirs. `data` is the runner's own
/// folder, in which there are none for an agent. It blocks.
pub fn find(project: &Path, trusted: &[PathBuf], data: Option<&Path>, own: &[PathBuf]) -> Found {
  let mut found = Found::default();
  for folder in folders(project, trusted, data) {
    // A project can come from anywhere, so a link in it brings in nothing that an agent would have to ask for.
    let inside = |path: &Path| folder.find(&plain(path)).ok().filter(|place| !place.outside);
    for place in PLACES {
      look(&inside, Path::new(place), &mut found);
    }
  }
  for folder in own {
    look(&wherever, folder, &mut found);
  }
  let mut names = HashSet::new();
  found.skills.retain(|skill| names.insert(skill.name.to_lowercase()));
  found
}

/// Follows every link: what the person has put into their own folder is meant to be there.
fn wherever(path: &Path) -> Option<Place> {
  let real = path.canonicalize().ok()?;
  let folder = Workspace::open(real.parent()?, &[], None).ok()?;
  folder.find(real.file_name()?.to_str()?).ok()
}

/// Looks through one place for skills. `reach` says where a path leads, if it may lead there.
///
/// It goes level by level. So all that is directly in the place comes first, and no big folder there uses up the limit.
fn look(reach: &dyn Fn(&Path) -> Option<Place>, place: &Path, found: &mut Found) {
  let mut waiting = VecDeque::from([(place.to_owned(), 0)]);
  let mut left = MOST_FOLDERS;
  while let Some((folder, depth)) = waiting.pop_front() {
    if left == 0 {
      tracing::warn!(folder = %place.display(), "not all folders were searched for skills: there are too many");
      return;
    }
    left -= 1;
    let Some(folder) = reach(&folder) else { continue };
    if depth > 0
      && let Some(file) = reach(&folder.full.join(FILE))
    {
      let left_out = |name, why, is_ours| LeftOut {
        name,
        folder: folder.full.clone(),
        why,
        is_ours,
      };
      match beginning(&file, MOST_FRONT) {
        Ok((text, _)) => {
          match Entry::read(&folder.full, file, &text) {
            Ok(skill) => found.skills.push(skill),
            Err(why) => found.left_out.push(left_out(called(&text), why, true)),
          }
          continue;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
          let is_ours = error.raw_os_error().is_none();
          found.left_out.push(left_out(None, error.to_string(), is_ours));
          continue;
        }
      }
    }
    if depth < DEEPEST {
      let mut below = folders_in(&folder.full);
      below.sort();
      waiting.extend(below.into_iter().map(|folder| (folder, depth + 1)));
    }
  }
}

/// Without the hidden ones, where programs keep what is their own.
fn folders_in(folder: &Path) -> Vec<PathBuf> {
  let is_hidden = |name: &OsStr| name.as_encoded_bytes().starts_with(b".");
  let entries = fs::read_dir(folder).into_iter().flatten().flatten();
  entries
    .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_file()) && !is_hidden(&entry.file_name()))
    .map(|entry| entry.path())
    .collect()
}

/// The name in a front matter that may be broken.
fn called(text: &str) -> Option<String> {
  let mut lines = text.lines().skip(1).take_while(|line| line.trim_end() != "---");
  let name = lines.find_map(|line| line.strip_prefix("name:"))?;
  Some(name.trim_matches(['"', '\'', ' ', '\t']).into())
}

impl Entry {
  /// From the beginning of its file. The error says what is wrong with that, without a word of it.
  fn read(folder: &Path, file: Place, text: &str) -> Result<Self, String> {
    let (front, _) = FrontMatter::split(text)?;
    let of_folder = || folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let name = front.get("name")?.unwrap_or_else(of_folder);
    if name.chars().count() > LONGEST_NAME {
      return Err(format!("its name is longer than {LONGEST_NAME} characters"));
    }
    let mut description = front.get("description")?.ok_or("it has no `description`")?;
    // These two only Claude Code has.
    if let Some(when) = front.get("when_to_use")? {
      description = format!("{description} {when}");
    }
    let by_name_only = front.get("disable-model-invocation")?;
    Ok(Self {
      name,
      description,
      by_name_only: by_name_only.is_some_and(|value| ["true", "yes", "on", "1"].contains(&&*value.to_lowercase())),
      folder: folder.into(),
      file,
    })
  }

  /// Its instructions, for the model, as they are on disk now. The error is for the model too.
  pub(crate) fn load(&self) -> Result<String, String> {
    let name = &self.name;
    let gone = |problem: String| {
      format!("The skill `{name}` can no longer be read: {problem}. Work without it, and tell the user.")
    };
    let (text, missing) = beginning(&self.file, MOST_LOADED).map_err(|error| gone(error.to_string()))?;
    let (_, body) = FrontMatter::split(&text).map_err(gone)?;
    let folder = plain(&self.folder);
    // Claude Code puts the folder there, and skills that are written for it count on that.
    let body = body.trim().replace("${CLAUDE_SKILL_DIR}", &folder);
    let mut told = format!("The skill `{name}` is in `{folder}`. A relative path in it begins there.\n\n{body}\n");
    if missing > 0 {
      told.push_str(&format!(
        "\n[Cut here: {missing} more bytes are in `{}`.]\n",
        plain(&self.file.full)
      ));
    }
    Ok(told)
  }
}
