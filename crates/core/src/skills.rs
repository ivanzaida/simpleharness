use std::borrow::Cow;
use std::collections::{HashSet, VecDeque};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use simpleharness_link::told;
use simpleharness_link::told::Told;

use crate::instructions::project::{beginning, folders};
use crate::tools::path::{Place, Workspace, holds_keys, plain};

mod front_matter;
mod offered;
mod words;

use front_matter::FrontMatter;
pub(crate) use offered::Own;
pub use offered::offered;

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
  /// It continues "it was left out: ". Without a key it is in the words of the system.
  why: Told,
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
    let (folder, why) = (self.folder(), self.why.sentence.trim_end_matches('.'));
    format!("The one in the folder `{folder}` was left out: {why}.")
  }

  /// Not which one: the log holds no names.
  pub fn log(&self) {
    match self.why.key.is_empty() {
      false => tracing::warn!(kind = self.why.sentence, "left out a skill"),
      true => tracing::warn!("left out a skill"),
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
  let mut hear = |folder: &Path, file: Reached| {
    let Reached::Here(file) = file else { return false };
    let left_out = |name, why| LeftOut {
      name,
      folder: folder.to_owned(),
      why,
    };
    match read(&file, MOST_FRONT) {
      None => return false,
      Some(Ok((text, _))) => match Entry::read(folder, file, &text) {
        Ok(skill) => found.skills.push(skill),
        Err(why) => found.left_out.push(left_out(called(&text), why)),
      },
      Some(Err(why)) => found.left_out.push(left_out(None, why)),
    }
    true
  };
  for folder in folders(project, trusted, data) {
    for place in PLACES {
      look(&|path| within(&folder, path), Path::new(place), &mut hear);
    }
  }
  own.iter().for_each(|place| look(&wherever, place, &mut hear));
  let mut names = HashSet::new();
  found.skills.retain(|skill| names.insert(skill.name.to_lowercase()));
  found
}

enum Reached {
  Here(Place),
  /// Then nobody has looked whether anything is there.
  Outside,
  Nowhere,
}

/// A project can come from anywhere, so a link in it brings in nothing that an agent would have to ask for.
fn within(folder: &Workspace, path: &Path) -> Reached {
  match folder.find(&plain(path)) {
    Ok(place) if !place.outside => Reached::Here(place),
    _ => Reached::Outside,
  }
}

/// Follows every link: what the person has put into their own folder is meant to be there.
fn wherever(path: &Path) -> Reached {
  let find = || {
    let real = path.canonicalize().ok()?;
    let folder = Workspace::open(real.parent()?, &[], None).ok()?;
    folder.find(real.file_name()?.to_str()?).ok()
  };
  find().map_or(Reached::Nowhere, Reached::Here)
}

/// `None` if there is no such file.
fn read(file: &Place, most: usize) -> Option<Result<(String, u64), Told>> {
  if holds_keys(&file.full) {
    return file.full.exists().then(|| Err(told!("skill.holds_keys")));
  }
  match beginning(file, most) {
    Ok(read) => Some(Ok(read)),
    Err(error) if error.kind() == io::ErrorKind::NotFound => None,
    Err(error) if error.raw_os_error().is_none() => Some(Err(told!("skill.no_utf_8"))),
    Err(error) => Some(Err(Told::said(told::without_number(&error.to_string())))),
  }
}

type Reach<'a> = dyn Fn(&Path) -> Reached + 'a;

/// Level by level: all that is directly in the place comes first, and no big folder there uses up the limit. `hear` says
/// whether it is a skill, and then nothing below it is.
fn look(reach: &Reach, place: &Path, hear: &mut dyn FnMut(&Path, Reached) -> bool) {
  let mut waiting = VecDeque::from([(place.to_owned(), 0)]);
  let mut left = MOST_FOLDERS;
  while let Some((path, depth)) = waiting.pop_front() {
    if left == 0 {
      tracing::warn!(folder = %place.display(), "not all folders were searched for skills: there are too many");
      return;
    }
    left -= 1;
    let folder = match reach(&path) {
      Reached::Here(folder) => folder,
      Reached::Outside if depth == 1 => {
        hear(&path, Reached::Outside);
        continue;
      }
      Reached::Outside | Reached::Nowhere => continue,
    };
    if depth > 0 && hear(&folder.full, reach(&folder.full.join(FILE))) {
      continue;
    }
    if depth < DEEPEST {
      let mut below = folders_in(&folder.full);
      below.sort();
      waiting.extend(below.into_iter().map(|folder| (folder, depth + 1)));
    }
  }
}

fn is_hidden(name: &OsStr) -> bool {
  name.as_encoded_bytes().starts_with(b".")
}

fn folders_in(folder: &Path) -> Vec<PathBuf> {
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

fn is_yes(value: Option<String>) -> bool {
  value.is_some_and(|value| ["true", "yes", "on", "1"].contains(&&*value.to_lowercase()))
}

fn too_long(name: &str) -> Option<Told> {
  (name.chars().count() > LONGEST_NAME).then(|| told!("skill.long_name", most = LONGEST_NAME))
}

impl Entry {
  fn read(folder: &Path, file: Place, text: &str) -> Result<Self, Told> {
    let (front, _) = FrontMatter::split(text)?;
    let of_folder = || folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let name = front.get("name")?.unwrap_or_else(of_folder);
    if let Some(why) = too_long(&name) {
      return Err(why);
    }
    let description = front.get("description")?;
    let mut description = description.ok_or_else(|| told!("skill.no_description"))?;
    if let Some(when) = front.get("when_to_use")? {
      description = format!("{description} {when}");
    }
    Ok(Self {
      name,
      description,
      by_name_only: is_yes(front.get("disable-model-invocation")?),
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
    let (_, body) = FrontMatter::split(&text).map_err(|why| gone(why.sentence))?;
    let folder = plain(&self.folder);
    let body = with_folder(body, &folder);
    let cut = cut_at(missing, &self.file);
    Ok(format!(
      "The skill `{name}` is in `{folder}`. A relative path in it begins there.\n\n{body}\n{cut}"
    ))
  }
}

/// Claude Code puts the folder there, and skills that are written for it count on that.
fn with_folder(body: &str, folder: &str) -> String {
  body.trim().replace("${CLAUDE_SKILL_DIR}", folder)
}

fn cut_at(missing: u64, file: &Place) -> String {
  match missing {
    0 => String::new(),
    _ => format!("\n[Cut here: {missing} more bytes are in `{}`.]\n", plain(&file.full)),
  }
}

#[cfg(test)]
mod temporary {
  use super::*;
  #[test]
  fn temporary_timing() {
    let folder = tempfile::tempdir().unwrap();
    let app = folder.path().canonicalize().unwrap().join("app");
    for n in 0..500 {
      let f = app.join(format!(".claude\\skills\\{n:03}"));
      fs::create_dir_all(&f).unwrap();
      fs::write(f.join(FILE), format!("---\nname: s{n}\ndescription: What it does\n---\n{}", "Do it.\n".repeat(300))).unwrap();
    }
    let ws = Workspace::open(&app, &[], None).unwrap();
    let paths: Vec<_> = (0..500).map(|n| app.join(format!(".claude\\skills\\{n:03}"))).collect();
    let t = std::time::Instant::now();
    let folders: Vec<_> = paths.iter().map(|p| ws.find(&plain(p)).unwrap()).collect();
    println!("folders {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let files: Vec<_> = folders.iter().map(|p| ws.find(&plain(&p.full.join(FILE))).unwrap()).collect();
    println!("files {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let texts: Vec<_> = files.iter().map(|p| read(p, MOST_LOADED).unwrap().unwrap()).collect();
    println!("read {:?}", t.elapsed());
    let t = std::time::Instant::now();
    for (text, _) in &texts { FrontMatter::split_if_there(text).unwrap(); }
    println!("front {:?}", t.elapsed());
    let t = std::time::Instant::now();
    for (text, _) in &texts { words::has_commands(text); }
    println!("commands {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let all = offered(&app, &[], None, None);
    println!("all {} {:?}", all.len(), t.elapsed());
  }
}
