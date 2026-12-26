use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use simpleharness_link::commands::{Offered, Whose};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_link::visible::seen;

use super::words::{has_commands, put_in};
use super::{
  DEEPEST, FrontMatter, LONGEST_NAME, MOST_FOLDERS, MOST_LOADED, PLACES, Reach, Reached, cut_at, is_hidden, look, read,
  too_long, wherever, with_folder, within,
};
use crate::instructions::project::folders;
use crate::tools::path::{Place, plain};

const COMMANDS: &str = ".claude/commands";
const MOST_FILES: usize = 2000;
const LONGEST_DESCRIPTION: usize = 1000;

const PICKED: &str =
  "The user has picked this for the message above. So it is loaded already, and you do what it says.";
const WORDS_ARE_IN_IT: &str = "What the user has written behind the name stands in it where it belongs.";
const NOT_RUN: &str = "Where it has a command, as in !`git status`, the output of that was to stand there. None of them was \
                       run. If you need what one of them gives, run it yourself with `run_command`.";

#[derive(Clone, Debug)]
pub struct Own {
  pub offered: Offered,
  skill_folder: Option<PathBuf>,
  file: Option<Place>,
}

/// It blocks.
pub fn offered(project: &Path, trusted: &[PathBuf], data: Option<&Path>, home: Option<&Path>) -> Vec<Own> {
  let mut all = Vec::new();
  for (above, folder) in folders(project, trusted, data).iter().enumerate() {
    let whose = match folder.find(".") {
      Ok(place) if above > 0 => Whose::Above(plain(&place.full)),
      _ => Whose::Project,
    };
    in_places(&|path| within(folder, path), Path::new(""), &whose, &mut all);
  }
  all.extend(home.map(of_person).unwrap_or_default());
  // One that cannot be used does not stand in the way of another one with its name.
  let mut names = HashSet::new();
  let mut is_first = |Offered { name, why_not, .. }: &Offered| names.insert((name.to_lowercase(), why_not.is_some()));
  all.retain(|own| is_first(&own.offered));
  all
}

/// Also those that are behind one of the project with the same name.
pub fn of_person(home: &Path) -> Vec<Own> {
  let mut all = Vec::new();
  in_places(&wherever, home, &Whose::Person, &mut all);
  all
}

fn in_places(reach: &Reach, base: &Path, whose: &Whose, all: &mut Vec<Own>) {
  let mut hear = |name: &str, folder: Option<&Path>, path: &Path, file: Reached| match file {
    Reached::Nowhere => false,
    Reached::Outside => {
      all.push(Own::refused(name, whose, path, told!("skill.leads_out")));
      true
    }
    Reached::Here(file) => match read(&file, MOST_LOADED) {
      Some(read) => {
        all.extend(Own::of(name, whose, folder, file, read.map(|(text, _)| text)));
        true
      }
      None => false,
    },
  };
  for place in PLACES {
    look(reach, &base.join(place), &mut |folder, file| {
      let name = folder.file_name().unwrap_or_default().to_string_lossy();
      hear(&name, Some(folder), folder, file)
    });
  }
  look_for_commands(reach, &base.join(COMMANDS), &mut |name, path, file| {
    hear(name, None, path, file);
  });
}

fn look_for_commands(reach: &Reach, place: &Path, hear: &mut dyn FnMut(&str, &Path, Reached)) {
  let mut waiting = VecDeque::from([(place.to_owned(), String::new(), 0)]);
  let (mut folders, mut files) = (MOST_FOLDERS, MOST_FILES);
  while let Some((path, name, depth)) = waiting.pop_front() {
    let folder = match reach(&path) {
      Reached::Here(folder) => folder,
      Reached::Outside if depth > 0 => {
        hear(&name, &path, Reached::Outside);
        continue;
      }
      Reached::Outside | Reached::Nowhere => continue,
    };
    let entries = fs::read_dir(&folder.full).into_iter().flatten().flatten();
    let mut entries: Vec<_> = entries.filter(|entry| !is_hidden(&entry.file_name())).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
      let Ok(kind) = entry.file_type() else { continue };
      let own = Path::new(&entry.file_name())
        .with_extension("")
        .to_string_lossy()
        .into_owned();
      let is_text = entry
        .path()
        .extension()
        .is_some_and(|ending| ending.eq_ignore_ascii_case("md"));
      let below = |own: &str| {
        if name.is_empty() {
          own.to_owned()
        } else {
          format!("{name}:{own}")
        }
      };
      let room = match is_text && !kind.is_dir() {
        true => &mut files,
        false if kind.is_file() || depth == DEEPEST => continue,
        false => &mut folders,
      };
      if *room == 0 {
        tracing::warn!(folder = %place.display(), "not all files were searched for commands: there are too many");
        return;
      }
      *room -= 1;
      match is_text && !kind.is_dir() {
        true => hear(&below(&own), &entry.path(), reach(&entry.path())),
        false => waiting.push_back((entry.path(), below(&entry.file_name().to_string_lossy()), depth + 1)),
      }
    }
  }
}

impl Own {
  fn refused(name: &str, whose: &Whose, path: &Path, why: Told) -> Self {
    Self {
      offered: Offered {
        name: one_line(name, LONGEST_NAME),
        description: String::new(),
        whose: whose.clone(),
        file: plain(path),
        has_commands: false,
        why_not: Some(why),
        is_script: false,
        input: String::new(),
      },
      skill_folder: None,
      file: None,
    }
  }

  fn of(name: &str, whose: &Whose, folder: Option<&Path>, file: Place, text: Result<String, Told>) -> Option<Self> {
    let about = text.and_then(|text| About::read(&text, name, folder.is_some()));
    let About {
      name,
      description,
      has_commands,
      why_not,
    } = match about {
      Ok(about) => about?,
      Err(why) => return Some(Self::refused(name, whose, &file.full, why)),
    };
    Some(Self {
      offered: Offered {
        name: one_line(&name, LONGEST_NAME),
        description: one_line(&description, LONGEST_DESCRIPTION),
        whose: whose.clone(),
        file: plain(&file.full),
        has_commands,
        why_not,
        is_script: false,
        input: String::new(),
      },
      skill_folder: folder.map(Path::to_owned),
      file: Some(file),
    })
  }

  /// It is read anew, for the file can be another one by now. It blocks.
  pub(crate) fn told(&self, message: &str, words_behind_the_name: &str) -> Result<String, Told> {
    let words = words_behind_the_name;
    let Offered {
      name, file, why_not, ..
    } = &self.offered;
    let unusable = |why| told!("command.unusable", name, why);
    if let Some(why) = why_not {
      return Err(unusable(why.clone()));
    }
    let gone = || told!("command.gone", name, file);
    let place = self.file.as_ref().ok_or_else(gone)?;
    let (whole, missing) = read(place, MOST_LOADED).ok_or_else(gone)?.map_err(unusable)?;
    let (_, body) = FrontMatter::split_if_there(&whole).map_err(unusable)?;
    let (what, body) = match &self.skill_folder {
      Some(folder) => {
        let folder = plain(folder);
        let what = format!("The skill `{name}` is in `{folder}`. A relative path in it begins there.");
        (what, with_folder(body, &folder))
      }
      None => (format!("The command `{name}` is in `{file}`."), body.trim().to_owned()),
    };
    let mut about = vec![what, PICKED.to_owned()];
    let put_in = put_in(&body, words);
    let below = match put_in.is_none() && !words.is_empty() {
      true => format!("\n\nWhat the user has written behind the name:\n\n{words}"),
      false => String::new(),
    };
    about.extend((put_in.is_some() && !words.is_empty()).then(|| WORDS_ARE_IN_IT.to_owned()));
    about.extend(has_commands(&body).then(|| NOT_RUN.to_owned()));
    Ok(format!(
      "{message}\n\n{}\n\n<skill>\n{}\n</skill>{}{below}",
      about.join(" "),
      put_in.unwrap_or(body),
      cut_at(missing, place),
    ))
  }
}

struct About {
  name: String,
  description: String,
  has_commands: bool,
  why_not: Option<Told>,
}

impl About {
  fn read(text: &str, by_place: &str, is_skill: bool) -> Result<Option<Self>, Told> {
    let (front, body) = FrontMatter::split_if_there(text)?;
    let is_no = |value: String| ["false", "no", "off", "0"].contains(&&*value.to_lowercase());
    if front.get("user-invocable")?.is_some_and(is_no) {
      return Ok(None);
    }
    let own_name = if is_skill { front.get("name")? } else { None };
    let own_name = own_name.filter(|name| !one_line(name, LONGEST_NAME).is_empty());
    let name = own_name.unwrap_or_else(|| by_place.to_owned());
    let mut lines = body
      .lines()
      .map(|line| line.trim_start_matches(['#', ' ', '\t']).trim_end());
    let first = lines.find(|line| !line.is_empty());
    let no_text = first.is_none().then(|| told!("skill.no_text"));
    Ok(Some(Self {
      why_not: too_long(&name).or(no_text),
      name,
      description: front
        .get("description")?
        .unwrap_or_else(|| first.unwrap_or_default().to_owned()),
      has_commands: has_commands(body),
    }))
  }
}

pub(crate) fn one_line(text: &str, longest: usize) -> String {
  let word = |word: &str| -> String { seen(word).take(longest + 1).collect() };
  let words = text.split_whitespace().map(word).filter(|word| !word.is_empty());
  let line = words.take(longest + 1).collect::<Vec<_>>().join(" ");
  if line.chars().count() <= longest {
    return line;
  }
  let cut: String = line.chars().take(longest - 1).collect();
  // Once more: an emoji of several can be cut in the middle.
  seen(cut.trim_end()).chain(['…']).collect()
}
