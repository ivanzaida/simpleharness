use std::collections::HashMap;

use simpleharness_link::project::name_of;
use simpleharness_link::settings::Project;
use simpleharness_ui::words::split_path;

pub struct Apart<'p>(HashMap<&'p str, String>);

impl<'p> Apart<'p> {
  pub fn of(projects: &'p [Project]) -> Self {
    Self::among(projects.iter().map(|project| &*project.folder))
  }

  pub fn among(folders: impl IntoIterator<Item = &'p str>) -> Self {
    let mut named: HashMap<&str, Vec<&str>> = HashMap::new();
    for folder in folders {
      named.entry(name_of(folder)).or_default().push(folder);
    }
    let mut apart = HashMap::new();
    for folders in named.into_values().filter(|folders| folders.len() > 1) {
      let all: Vec<_> = folders.iter().map(|folder| above(folder)).collect();
      let own: Vec<_> = all.iter().map(|own| up_to_the_difference(own, &all)).collect();
      for (folder, up_to) in folders.into_iter().zip(&own) {
        let Some(nearest) = up_to.last() else {
          continue;
        };
        let alike = own.iter().filter(|other| other.last() == Some(nearest)).count();
        let slash = if folder.contains('\\') { "\\" } else { "/" };
        let says = match alike {
          1 => (*nearest).to_owned(),
          // Each differs from another one there, but not these two from each other.
          _ => up_to.iter().rev().copied().collect::<Vec<_>>().join(slash),
        };
        apart.insert(folder, says);
      }
    }
    Self(apart)
  }

  pub fn differs_in(&self, project: &str) -> Option<&str> {
    self.0.get(project).map(String::as_str)
  }

  pub fn name(&self, project: &str) -> String {
    let name = split_path(project).0;
    match self.differs_in(project) {
      Some(folder) => format!("{name} · {folder}"),
      None => name.to_owned(),
    }
  }
}

fn above(folder: &str) -> Vec<&str> {
  let parts = folder.split(['/', '\\']).filter(|part| !part.is_empty());
  let mut above: Vec<&str> = parts.rev().skip(1).collect();
  if folder.starts_with('/') {
    above.push("/");
  }
  above
}

fn up_to_the_difference<'a, 'p>(own: &'a [&'p str], all: &[Vec<&'p str>]) -> &'a [&'p str] {
  let is_own = |most: &usize| all.iter().filter(|other| other.starts_with(&own[..*most])).count() == 1;
  let most = (1..=own.len()).find(is_own).unwrap_or(own.len());
  &own[..most]
}
