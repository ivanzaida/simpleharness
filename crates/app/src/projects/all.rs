use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;

use simpleharness_link::project::{OnComputer, as_one};
use simpleharness_link::visible::written_out;

use crate::apart::Apart;
use crate::desk::Desk;
use crate::way::Computer;

/// One for each repository, in however many folders of however many computers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
  /// The folder on this computer, else that on the first that has it, with the computer.
  pub id: Arc<str>,
  /// As on the disk.
  pub name: Arc<str>,
  pub differs_in: Option<Arc<str>>,
  /// Never empty. This computer is the first.
  pub places: Arc<[ProjectAt]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectAt {
  pub on: Computer,
  pub folder: Arc<str>,
}

impl Project {
  pub fn first(&self) -> &ProjectAt {
    &self.places[0]
  }

  pub fn on(&self, computer: Computer) -> Option<&ProjectAt> {
    self.places.iter().find(|place| place.on == computer)
  }

  pub fn is_at(&self, on: Computer, folder: &str) -> bool {
    self.on(on).is_some_and(|place| &*place.folder == folder)
  }

  /// Written out, and told apart from others of this name.
  pub fn says(&self) -> String {
    match &self.differs_in {
      Some(folder) => written_out(&format!("{} · {folder}", self.name)).into_owned(),
      None => written_out(&self.name).into_owned(),
    }
  }
}

pub fn id_of(desk: &Desk, folder: &str) -> Arc<str> {
  match &desk.device {
    Some(device) => format!("{device}:{folder}").into(),
    None => folder.into(),
  }
}

/// That of the project which has this folder.
pub fn id_in_list(desk: &Desk, folder: &str) -> Arc<str> {
  let projects = of_all(&desk.all());
  let project = projects.iter().find(|own| own.is_at(desk.computer, folder));
  project.map_or_else(|| id_of(desk, folder), |project| project.id.clone())
}

pub fn of_all(desks: &[Desk]) -> Vec<Project> {
  let places = desks.iter().enumerate().flat_map(|(at, desk)| {
    // Of this computer nothing is shown before all is known.
    let is_shown = desk.computer != Computer::THIS || desk.known.has_begun().get();
    let projects = desk.known.projects().into_iter().filter(move |_| is_shown);
    projects.map(move |project| OnComputer {
      computer: at,
      folder: project.folder,
      origin: project.origin,
    })
  });
  let projects = as_one(places.collect::<Vec<_>>());
  let mut folders: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
  for project in &projects {
    let first = &project.places[0];
    folders.entry(first.computer).or_default().push(&first.folder);
  }
  let apart: BTreeMap<usize, Apart<'_>> = folders
    .into_iter()
    .map(|(computer, folders)| (computer, Apart::among(folders)))
    .collect();
  let projects = projects.iter().map(|project| {
    let first = &project.places[0];
    let differs_in = apart
      .get(&first.computer)
      .and_then(|apart| apart.differs_in(&first.folder));
    Project {
      id: id_of(&desks[first.computer], &first.folder),
      name: project.name.as_str().into(),
      differs_in: differs_in.map(Arc::from),
      places: project
        .places
        .iter()
        .map(|place| ProjectAt {
          on: desks[place.computer].computer,
          folder: place.folder.as_str().into(),
        })
        .collect(),
    }
  });
  projects.collect()
}

/// Where a new chat in it begins: on the computer that was used last in it, also if that is offline now.
pub fn used_last(desks: &[Desk], project: &Project) -> Option<(Desk, Arc<str>)> {
  let places = project.places.iter().filter_map(|place| {
    let desk = desks.iter().find(|desk| desk.computer == place.on)?;
    let changed = desk.known.chats().with_untracked(|chats| {
      let own = chats.iter().filter(|shown| *shown.chat.project == *place.folder);
      own.map(|shown| shown.chat.changed).max()
    });
    // Nothing can be written for one that was never there since the window began.
    let was_there = desk.known.has_begun().get_untracked();
    Some((was_there, changed, desk.clone(), place.folder.clone()))
  });
  let last = places
    .enumerate()
    .max_by_key(|(at, (was_there, changed, ..))| (*was_there, *changed, Reverse(*at)));
  last.map(|(_, (.., desk, folder))| (desk, folder))
}
