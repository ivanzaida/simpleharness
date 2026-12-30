mod claude;
mod codex;
mod dsh;
mod entry;
mod short;
mod yaml;

use std::env;
use std::fs::{self, File};
use std::hash::{BuildHasher, RandomState};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde_json::Value as Json;
use simpleharness_link::import::{Found, Hurdle, Importable, Origin, Program};
use simpleharness_link::server::names_a_secret;
use simpleharness_link::settings::ServerForm;
use simpleharness_link::told;
use simpleharness_link::told::Told;

use crate::agent::ToolAccess;
use crate::mcp::{Server, ServerPlace};
use crate::settings::edit::is_same_name;
use entry::{Draft, Entry, Ready};

/// Claude Code keeps there as well what was typed in each project.
const LARGEST_OF_CLAUDE: u64 = 32 * 1024 * 1024;
const LARGEST: u64 = 4 * 1024 * 1024;
const MOST_SERVERS: usize = 1000;

/// Another one in each runner, so that an id tells nothing of a key in the entry.
static MARKS: LazyLock<RandomState> = LazyLock::new(RandomState::new);

#[derive(Clone, Debug, Default)]
pub struct Others {
  pub claude: Option<PathBuf>,
  pub codex: Option<PathBuf>,
  pub dsh: Option<PathBuf>,
}

impl Others {
  pub fn of_this_person() -> Self {
    let home = env::home_dir();
    let own = home.as_deref().map(Self::in_home).unwrap_or_default();
    let moved = |name: &str| env::var_os(name).filter(|folder| !folder.is_empty()).map(PathBuf::from);
    Self {
      claude: moved("CLAUDE_CONFIG_DIR")
        .map(|folder| claude::file_in(&folder))
        .or(own.claude),
      codex: moved("CODEX_HOME").or(own.codex),
      dsh: moved("DSH_HOME").or(own.dsh),
    }
  }

  pub fn in_home(home: &Path) -> Self {
    Self {
      claude: Some(claude::file_in(home)),
      codex: Some(home.join(".codex")),
      dsh: Some(home.join(".dsh")),
    }
  }

  /// It blocks. The files are only read, and nothing that stands in them is started or asked.
  pub fn look(&self, projects: &[String]) -> Seen {
    let mut seen = Seen::default();
    if let Some(file) = &self.claude {
      claude::look(file, projects, &mut seen);
    }
    if let Some(folder) = &self.codex {
      codex::look(folder, &mut seen);
    }
    if let Some(folder) = &self.dsh {
      dsh::look(folder, &mut seen);
    }
    seen
  }
}

/// It has no `Debug`: the entries hold keys.
#[derive(Default)]
pub struct Seen {
  entries: Vec<Candidate>,
  unread: Vec<Told>,
}

struct Candidate {
  name: String,
  origin: Origin,
  place: String,
  mark: u64,
  ready: Result<Ready, Hurdle>,
}

pub struct Offered {
  pub found: Found,
  form: Option<ServerForm>,
}

impl Seen {
  fn add(&mut self, name: &str, origin: Origin, json: &Json, draft: impl Fn(&Entry) -> Result<Draft, Hurdle>) {
    if self.entries.len() == MOST_SERVERS {
      return;
    }
    let ready = Entry::of(json).and_then(|entry| draft(&entry)?.into_form(name));
    let place = match &ready {
      Ok(ready) => short::of(&ready.form.server.place),
      Err(_) => short::of_unusable(json),
    };
    self.entries.push(Candidate {
      name: name.trim().to_owned(),
      mark: MARKS.hash_one((name, json.to_string(), &origin)),
      place,
      origin,
      ready,
    });
  }

  /// `None` if it is not there or cannot be read, and the second is told.
  fn text(&mut self, program: Program, file: &Path, largest: u64) -> Option<String> {
    let is_there = match fs::metadata(file) {
      Ok(about) if about.is_file() => about.len() <= largest,
      Ok(_) => false,
      Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => return None,
      Err(_) => false,
    };
    let text = is_there.then(|| {
      let mut text = String::new();
      // It may have grown since.
      let mut file = File::open(file).ok()?.take(largest + 1);
      let read = file.read_to_string(&mut text).ok()?;
      (read as u64 <= largest).then_some(text)
    });
    let text = text.flatten();
    if text.is_none() {
      self.cannot_read(program, file);
    }
    text.map(|text| text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text))
  }

  fn parsed(&mut self, program: Program, file: &Path, parsed: Option<Json>) -> Option<Json> {
    if parsed.is_none() {
      self.cannot_read(program, file);
    }
    parsed
  }

  fn cannot_read(&mut self, program: Program, file: &Path) {
    let file = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let told = told!("import.unread", file, program = program.name());
    if !self.unread.contains(&told) {
      self.unread.push(told);
    }
  }

  /// `opened` are the places of `ours` with what is locked in them.
  pub fn offered(self, ours: &[Server], opened: &[ServerPlace]) -> (Vec<Offered>, Vec<Told>) {
    let mut groups: Vec<(Same, Vec<Candidate>)> = Vec::new();
    let ours_are: Vec<Same> = opened.iter().map(Same::of).collect();
    for candidate in self.entries {
      let same = match &candidate.ready {
        Ok(ready) => Same::of(&ready.as_written),
        Err(hurdle) => Same::Hindered(candidate.name.clone(), candidate.place.clone(), hurdle.clone()),
      };
      if ours_are.contains(&same) {
        continue;
      }
      match groups.iter_mut().find(|(other, _)| *other == same) {
        Some((_, group)) => group.push(candidate),
        None => groups.push((same, vec![candidate])),
      }
    }
    let mut offered: Vec<Offered> = groups.into_iter().filter_map(|(_, group)| offer(group)).collect();
    let names: Vec<String> = offered
      .iter()
      .filter(|one| one.form.is_some())
      .map(|one| one.found.name.clone())
      .collect();
    for one in offered.iter_mut().filter(|one| one.form.is_some()) {
      let name = &one.found.name;
      let is_ours = is_same_name(name, ToolAccess::SERVER) || ours.iter().any(|our| is_same_name(&our.name, name));
      let same = names.iter().filter(|other| is_same_name(other, name)).count();
      if is_ours || same > 1 {
        one.found.hurdle = Some(Hurdle::SameName);
      }
    }
    (offered, self.unread)
  }
}

impl Offered {
  pub fn list(offered: Vec<Self>, unread: Vec<Told>) -> Importable {
    Importable {
      servers: offered.into_iter().map(|one| one.found).collect(),
      unread,
    }
  }

  pub fn into_form(self, ours: &[Server]) -> Option<ServerForm> {
    let mut form = self.form?;
    let is_free =
      |name: &str| !is_same_name(name, ToolAccess::SERVER) && !ours.iter().any(|our| is_same_name(&our.name, name));
    let name = form.server.name.clone();
    let mut numbered = (2..).map(|number| format!("{name} {number}"));
    if !is_free(&name) {
      form.server.name = numbered.find(|name| is_free(name))?;
    }
    Some(form)
  }
}

#[derive(PartialEq)]
enum Same {
  Web(String),
  Program(String, Vec<String>),
  Hindered(String, String, Hurdle),
}

impl Same {
  fn of(place: &ServerPlace) -> Self {
    match place {
      ServerPlace::Web { url, .. } => {
        let mut url = url.clone();
        let path = url.path().trim_end_matches('/').to_owned();
        url.set_path(&path);
        Self::Web(url.into())
      }
      ServerPlace::Program { command, arguments, .. } => Self::Program(command.clone(), arguments.clone()),
    }
  }
}

fn offer(group: Vec<Candidate>) -> Option<Offered> {
  let mut origins: Vec<Origin> = group.iter().map(|one| one.origin.clone()).collect();
  origins.sort();
  origins.dedup();
  let marks: Vec<u64> = group.iter().map(|one| one.mark).collect();
  // One is taken whole: the keys, the folder and the switch of an entry belong together.
  let rank = |one: &Candidate| {
    let server = one.ready.as_ref().ok().map(|ready| &ready.form.server);
    server.map(|server| (server.on, fields(&server.place)))
  };
  let name = group.first()?.name.clone();
  let best = group
    .into_iter()
    .reduce(|best, one| if rank(&one) > rank(&best) { one } else { best })?;
  let hurdle = best.ready.as_ref().err().cloned();
  let form = best.ready.ok().map(|ready| {
    let mut form = ready.form;
    form.server.name.clone_from(&name);
    form
  });
  Some(Offered {
    found: Found {
      id: format!("{:016x}", MARKS.hash_one(marks)),
      name,
      place: best.place,
      origins,
      signs_in_again: form.as_ref().is_some_and(|form| signs_in_again(&form.server.place)),
      hurdle,
    },
    form,
  })
}

fn fields(place: &ServerPlace) -> usize {
  match place {
    ServerPlace::Web { headers, client, .. } => headers.len() + usize::from(client.is_some()),
    ServerPlace::Program { environment, .. } => environment.len(),
  }
}

/// The files do not say it: a sign-in lies with the keys of the other program, which nobody reads.
fn signs_in_again(place: &ServerPlace) -> bool {
  match place {
    ServerPlace::Web { url, headers, .. } => {
      let has_key = headers.iter().any(|field| names_a_secret(&field.name));
      !has_key && !crate::here::is_here(url) && place.marked().is_empty()
    }
    ServerPlace::Program { .. } => false,
  }
}

fn folder_name(folder: &str) -> String {
  let folder = folder.trim_end_matches(['/', '\\']);
  folder.rsplit(['/', '\\']).next().unwrap_or(folder).to_owned()
}
