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

const PLACES: [&str; 3] = [".agents/skills", ".claude/skills", ".codex/skills"];
const FILE: &str = "SKILL.md";
/// As deep as Codex looks.
const DEEPEST: usize = 6;
const MOST_FOLDERS: usize = 1000;
const MOST_FRONT: usize = 32 * 1024;
const LONGEST_NAME: usize = 64;
const MOST_LOADED: usize = 256 * 1024;

#[derive(Clone, Debug)]
pub struct Entry {
  pub name: String,
  pub description: String,
  pub by_name_only: bool,
  folder: PathBuf,
  file: Place,
}

#[derive(Clone, Debug, Default)]
pub struct Found {
  pub skills: Vec<Entry>,
  pub(crate) left_out: Vec<LeftOut>,
}

#[derive(Clone, Debug)]
pub(crate) struct LeftOut {
  name: Option<String>,
  folder: PathBuf,
  /// It continues "it was left out: ".
  why: String,
  /// `why` is in our words, and not in those of the system.
  is_ours: bool,
}

impl LeftOut {
  fn folder(&self) -> Cow<'_, str> {
    self.folder.file_name().unwrap_or_default().to_string_lossy()
  }

  pub fn is_called(&self, name: &str) -> bool {
    let is_it = |other: &str| other.to_lowercase() == name.to_lowercase();
    is_it(&self.folder()) || self.name.as_deref().is_some_and(is_it)
  }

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

pub fn kept_in(home: &Path) -> Vec<PathBuf> {
  PLACES.map(|place| home.join(place)).into()
}

/// Of several with the same name the first one counts, so the project's before the person's own. It blocks.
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

/// Level by level: all that is directly in the place comes first, and no big folder there uses up the limit.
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

fn folders_in(folder: &Path) -> Vec<PathBuf> {
  let is_hidden = |name: &OsStr| name.as_encoded_bytes().starts_with(b".");
  let entries = fs::read_dir(folder).into_iter().flatten().flatten();
  entries
    .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_file()) && !is_hidden(&entry.file_name()))
    .map(|entry| entry.path())
    .collect()
}

fn called(text: &str) -> Option<String> {
  let mut lines = text.lines().skip(1).take_while(|line| line.trim_end() != "---");
  let name = lines.find_map(|line| line.strip_prefix("name:"))?;
  Some(name.trim_matches(['"', '\'', ' ', '\t']).into())
}

impl Entry {
  fn read(folder: &Path, file: Place, text: &str) -> Result<Self, String> {
    let (front, _) = FrontMatter::split(text)?;
    let of_folder = || folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let name = front.get("name")?.unwrap_or_else(of_folder);
    if name.chars().count() > LONGEST_NAME {
      return Err(format!("its name is longer than {LONGEST_NAME} characters"));
    }
    let mut description = front.get("description")?.ok_or("it has no `description`")?;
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
