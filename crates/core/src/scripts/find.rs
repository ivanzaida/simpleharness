//! Nothing of a command runs in here.

use std::collections::HashSet;
use std::fs;
use std::path::{MAIN_SEPARATOR, MAIN_SEPARATOR_STR, Path, PathBuf};
use std::sync::Arc;

use simpleharness_link::commands::{Offered, Whose};
use simpleharness_link::told;
use simpleharness_link::told::Told;

use super::engine::{Source, look};
use super::manifest::{Manifest, Top, Unusable};
use super::uses::{PARTS, Uses};
use crate::instructions::project::beginning;
use crate::skills::one_line;
use crate::tools::log::hash;
use crate::tools::path::{OwnData, Place, Workspace, holds_keys, plain};

const FOLDER: &str = ".simpleharness/commands";
const ENDING: &str = ".js";
const MOST_COMMANDS: usize = 500;
const MOST_FILES_OF_ONE: usize = 50;
const MOST_BYTES_OF_ONE: usize = 1024 * 1024;
const LONGEST_NAME: usize = 64;
const LONGEST_DESCRIPTION: usize = 1000;

#[derive(Clone)]
pub struct Folder {
  pub whose: Whose,
  /// It ends at the folder itself: a link in it leads nowhere else.
  inside: Arc<Workspace>,
  shown: String,
}

/// All of it as it was read at one moment. What is asked about, kept and run is this and not the file.
#[derive(Clone, Debug)]
pub struct Loaded {
  pub name: String,
  pub whose: Whose,
  pub file: String,
  pub code: Vec<Source>,
  pub manifest: Option<Manifest>,
}

struct Read {
  loaded: Loaded,
  has_default: bool,
}

impl Loaded {
  /// Of all its files, for a change in one that it imports is a change of the command.
  pub fn hash(&self) -> String {
    let mut files: Vec<_> = self.code.iter().collect();
    files.sort_by(|one, other| one.name.cmp(&other.name));
    let all: String = files
      .iter()
      .map(|file| format!("{}\n{}\n{}\n", file.name, file.text.len(), file.text))
      .collect();
    hash(all.as_bytes())
  }

  pub fn uses(&self) -> Uses {
    let manifest = self.manifest.as_ref();
    manifest.map(|manifest| manifest.uses.clone()).unwrap_or_default()
  }
}

pub struct Found {
  pub name: String,
  pub file: String,
  pub loaded: Result<Loaded, Unusable>,
}

impl Found {
  pub fn description_and_input(&self) -> (String, String) {
    let (description, input) = match &self.loaded {
      Ok(loaded) => match &loaded.manifest {
        Some(manifest) => (&*manifest.description, &*manifest.input),
        None => ("", ""),
      },
      Err(unusable) => (&*unusable.description, &*unusable.input),
    };
    let shown = |text| one_line(text, LONGEST_DESCRIPTION);
    (shown(description), shown(input))
  }

  fn offered(self, whose: &Whose) -> Offered {
    let (description, input) = self.description_and_input();
    Offered {
      description,
      input,
      name: self.name,
      whose: whose.clone(),
      file: self.file,
      has_commands: false,
      is_script: true,
      why_not: self.loaded.err().map(|unusable| unusable.why),
    }
  }
}

/// It blocks, like all in here.
pub fn offered(project: &Path, data: Option<&OwnData>, home: Option<&Path>) -> Vec<Offered> {
  offered_in([Folder::of_project(project, data), home.and_then(Folder::of_person)])
}

pub fn offered_by_the_person(home: Option<&Path>) -> Vec<Offered> {
  offered_in([home.and_then(Folder::of_person)])
}

fn offered_in(folders: impl IntoIterator<Item = Option<Folder>>) -> Vec<Offered> {
  let mut files = HashSet::new();
  let mut all = Vec::new();
  for folder in folders.into_iter().flatten() {
    let found = folder.all().into_iter();
    // Somebody can have their own folder as a project.
    let new = found.filter(|found| files.insert(found.file.clone()));
    all.extend(new.map(|found| found.offered(&folder.whose)));
  }
  all
}

impl Folder {
  /// `None` if there is none. One that is a link is none either: agents could change what is behind it without a question.
  pub fn of_project(project: &Path, data: Option<&OwnData>) -> Option<Self> {
    let project = Workspace::open(project, &[], data).ok()?;
    let folder = project.find(FOLDER).ok()?;
    Self::is_itself(&project)
      .then(|| Self::at(&folder.full, Whose::Project))
      .flatten()
  }

  /// Whether the folder is no link, or is not there yet.
  pub fn is_itself(project: &Workspace) -> bool {
    let place = project.find(FOLDER);
    place.is_ok_and(|place| !place.outside && place.shown.eq_ignore_ascii_case(FOLDER))
  }

  /// What the person has put there is meant to be there, so this one can be a link.
  pub fn of_person(home: &Path) -> Option<Self> {
    Self::at(&home.join(FOLDER), Whose::Person)
  }

  pub(super) fn at(folder: &Path, whose: Whose) -> Option<Self> {
    let inside = Workspace::open(folder, &[], None).ok()?;
    let shown = plain(&inside.find(".").ok()?.full);
    let inside = Arc::new(inside);
    Some(Self { whose, inside, shown })
  }

  pub fn path(above: &Path) -> PathBuf {
    above.join(FOLDER.replace('/', MAIN_SEPARATOR_STR))
  }

  /// Those that others in the folder import and that are no commands themselves are left out.
  pub fn all(&self) -> Vec<Found> {
    let mut names: Vec<_> = fs::read_dir(&self.shown)
      .into_iter()
      .flatten()
      .flatten()
      .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_dir()))
      .filter_map(|entry| entry.file_name().into_string().ok())
      .filter(|name| name.to_ascii_lowercase().ends_with(ENDING))
      .collect();
    names.sort();
    if names.len() > MOST_COMMANDS {
      tracing::warn!(
        folder = self.shown,
        "not all files were looked at for commands: there are too many"
      );
      names.truncate(MOST_COMMANDS);
    }
    let mut imported = HashSet::new();
    let mut all = Vec::new();
    for file in names {
      let name = &file[..file.len() - ENDING.len()];
      let loaded = self.load_file(name, &file);
      if let Ok(Read { loaded, .. }) = &loaded {
        imported.extend(loaded.code.iter().skip(1).map(|file| file.name.to_lowercase()));
      }
      all.push((file, loaded));
    }
    let found = all.into_iter().filter_map(|(file, loaded)| {
      let (loaded, is_command) = match loaded {
        Ok(Read { loaded, has_default }) if has_default => (Ok(loaded), true),
        Ok(Read { loaded, .. }) => (Err(unusable(told!("script.no_default"), loaded.manifest)), false),
        Err(why) => (Err(why), false),
      };
      let is_left_out = !is_command && imported.contains(&file.to_lowercase());
      (!is_left_out).then(|| Found {
        name: one_line(&file[..file.len() - ENDING.len()], LONGEST_NAME),
        file: self.shown(&file),
        loaded,
      })
    });
    found.collect()
  }

  pub fn load(&self, name: &str) -> Result<Loaded, Told> {
    let folder = self.clone();
    self.load_as_read_by(name, move |file| folder.read(file))
  }

  pub fn load_as_read_by(
    &self,
    name: &str,
    read: impl FnMut(&str) -> Result<String, Told> + 'static,
  ) -> Result<Loaded, Told> {
    match self.load_with(name, &format!("{name}{ENDING}"), read) {
      Ok(Read { loaded, has_default }) if has_default => Ok(loaded),
      Ok(_) => Err(told!("script.no_default")),
      Err(unusable) => Err(unusable.why),
    }
  }

  pub fn shown(&self, file: &str) -> String {
    format!("{}{MAIN_SEPARATOR}{file}", self.shown)
  }

  fn load_file(&self, name: &str, file: &str) -> Result<Read, Unusable> {
    let folder = self.clone();
    self.load_with(name, file, move |file| folder.read(file))
  }

  fn load_with(
    &self,
    name: &str,
    file: &str,
    mut from: impl FnMut(&str) -> Result<String, Told> + 'static,
  ) -> Result<Read, Unusable> {
    can_be_a_name(name)?;
    if !file.ends_with(ENDING) {
      return Err(told!("script.name").into());
    }
    let mut bytes = 0;
    let mut files = 0;
    let mut read = move |file: &str| -> Result<String, Told> {
      files += 1;
      if files > MOST_FILES_OF_ONE {
        return Err(told!("script.too_many_files", count = MOST_FILES_OF_ONE));
      }
      let text = from(file)?;
      bytes += text.len();
      match bytes > MOST_BYTES_OF_ONE {
        true => Err(too_large()),
        false => Ok(text),
      }
    };
    let text = read(file)?;
    let top = Top::read(&text)?;
    let uses = top.manifest.as_ref().map(|manifest| manifest.uses.clone());
    let parts = uses.unwrap_or_default().parts();
    if let Some((part, line)) = top.parts.iter().find(|(part, _)| !parts.contains(&&**part)) {
      let why = match PARTS.contains(&&**part) {
        true => told!("script.not_named_line", name = part, line = u64::from(*line)),
        false => told!(
          "script.no_such_part",
          name = one_line(part, LONGEST_NAME),
          line = u64::from(*line)
        ),
      };
      return Err(unusable(why, top.manifest));
    }
    let main = Source {
      name: file.into(),
      text,
    };
    let looked = match look(main, &parts, read) {
      Ok(looked) => looked,
      Err(why) => return Err(unusable(why, top.manifest)),
    };
    if looked.has_manifest && top.manifest.is_none() {
      return Err(told!("script.manifest_elsewhere").into());
    }
    let loaded = Loaded {
      name: name.into(),
      whose: self.whose.clone(),
      file: self.shown(file),
      code: looked.files,
      manifest: top.manifest,
    };
    Ok(Read {
      loaded,
      has_default: looked.has_default,
    })
  }

  fn read(&self, file: &str) -> Result<String, Told> {
    let leads_out = || told!("script.leads_out", file);
    let place = self.inside.find(file).map_err(|_| leads_out())?;
    if place.outside {
      return Err(leads_out());
    }
    if holds_keys(&place.full) {
      return Err(told!("skill.holds_keys"));
    }
    // Git changes the ends of the lines on the way into a worktree, and for JavaScript they are the same.
    text_of(&place, file).map(|text| text.replace("\r\n", "\n"))
  }
}

fn unusable(why: Told, manifest: Option<Manifest>) -> Unusable {
  let Manifest { description, input, .. } = manifest.unwrap_or_default();
  Unusable {
    why,
    description,
    input,
  }
}

fn text_of(place: &Place, file: &str) -> Result<String, Told> {
  match beginning(place, MOST_BYTES_OF_ONE) {
    Ok((text, 0)) => Ok(text),
    Ok(_) => Err(too_large()),
    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(told!("script.not_there", file)),
    Err(error) if error.raw_os_error().is_none() => Err(told!("script.no_utf_8", file)),
    Err(error) => Err(told!("script.not_read", file, why = &error)),
  }
}

fn too_large() -> Told {
  told!("script.too_large", most = MOST_BYTES_OF_ONE >> 20)
}

/// So that no two look alike.
pub fn can_be_a_name(name: &str) -> Result<(), Told> {
  let is_in = |letter: char| letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '-';
  if name.is_empty() || name.len() > LONGEST_NAME || !name.chars().all(is_in) || name.starts_with('-') {
    return Err(told!("script.name"));
  }
  // On older versions of Windows no file can be called so, whatever its ending.
  let is_port = |port: &str| {
    let number = name.strip_prefix(port);
    number.is_some_and(|number| number.len() == 1 && number.bytes().all(|digit| digit.is_ascii_digit()))
  };
  if matches!(name, "con" | "prn" | "aux" | "nul") || is_port("com") || is_port("lpt") {
    return Err(told!("script.reserved_name"));
  }
  Ok(())
}
