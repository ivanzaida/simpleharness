use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::MAIN_SEPARATOR;

use serde::{Deserialize, Serialize};
use simpleharness_link::changes::Edited;
use simpleharness_link::question::Who;

use super::{Count, File, Step, Version, WithMark};

pub(super) fn small(path: &str) -> String {
  path.to_lowercase()
}

/// Unlike that of a file, for one can have been there before the folder.
pub(super) fn place_of_folder(full: &str) -> String {
  format!("{}{MAIN_SEPARATOR}", small(full))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::conversation) struct Kept {
  by_small_place: BTreeMap<String, KeptFile>,
  /// `None` for a name that a file has left by moving: the one it has got since tells of both.
  #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
  changed_before_kept: BTreeMap<String, Option<String>>,
  #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
  new_folders: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct KeptFile {
  pub was: Option<Version>,
  pub is: Option<Version>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub first_place: Option<String>,
  pub keys: bool,
  #[serde(default)]
  pub changed_by_others_between: bool,
  pub who: Who,
}

fn hash(version: &Option<Version>) -> Option<&str> {
  version.as_ref().map(|version| &*version.hash)
}

impl KeptFile {
  fn versions(&self) -> impl Iterator<Item = &Version> {
    self.was.iter().chain(&self.is)
  }

  pub fn wanted(&self) -> Option<&Version> {
    self.was.as_ref().filter(|was| !self.keys && was.is_small())
  }
}

impl Kept {
  pub(super) fn of(who: &Who, steps: &[Step]) -> Self {
    let files = steps.iter().map(|step| {
      let place = small(step.full());
      let first_place = match (&step.after, &step.before, &step.moved_from) {
        (None, ..) | (Some(_), None, None) => None,
        (.., Some(from)) => Some(small(from)),
        (.., None) => Some(place.clone()),
      };
      let file = KeptFile {
        was: step.before.clone(),
        is: step.after.clone(),
        first_place,
        keys: step.keys,
        changed_by_others_between: false,
        who: who.clone(),
      };
      (place, file)
    });
    Self {
      by_small_place: files.collect(),
      ..Self::default()
    }
  }

  pub fn is_empty(&self) -> bool {
    self.by_small_place.is_empty() && self.changed_before_kept.is_empty() && self.new_folders.is_empty()
  }

  pub(super) fn by_small_place(&self) -> &BTreeMap<String, KeptFile> {
    &self.by_small_place
  }

  pub(super) fn new_folders(&self) -> &BTreeSet<String> {
    &self.new_folders
  }

  pub fn add_new_folders(&mut self, folders: &[String]) {
    self.new_folders.extend(folders.iter().cloned());
  }

  pub(super) fn changed_only_before_kept(&self, as_they_were: &BTreeSet<String>) -> impl Iterator<Item = &String> {
    let since = self.by_small_place.iter();
    let since = since.filter(|(place, _)| !as_they_were.contains(*place));
    let since = since.flat_map(|(_, file)| file.versions());
    let since: HashSet<_> = since.map(|version| small(&version.shown)).collect();
    let before = self.changed_before_kept.iter();
    let only_before = before.filter(move |(name, _)| !since.contains(*name));
    only_before.filter_map(|(_, name)| name.as_ref())
  }

  pub(super) fn was_changed_before_kept(&self, file: &KeptFile) -> bool {
    let mut versions = file.versions();
    versions.any(|version| self.changed_before_kept.contains_key(&small(&version.shown)))
  }

  pub fn add_changed_before_kept(&mut self, Edited { path, from, .. }: Edited) {
    self.changed_before_kept.extend(from.map(|from| (small(&from), None)));
    self.changed_before_kept.insert(small(&path), Some(path));
  }

  pub fn hashes(&self) -> BTreeSet<&str> {
    let wanted = self.by_small_place.values().filter_map(KeptFile::wanted);
    wanted.map(|version| &*version.hash).collect()
  }

  pub fn with_mark(&self, names: &mut WithMark) {
    let files = self.by_small_place.values();
    files
      .flat_map(KeptFile::versions)
      .for_each(|version| names.add(version));
  }

  pub fn who_changed(&self, place: &str) -> Option<&Who> {
    self.by_small_place.get(place).map(|file| &file.who)
  }

  pub fn without(&mut self, places: &BTreeSet<String>) {
    self.by_small_place.retain(|place, _| !places.contains(place));
    for file in self.by_small_place.values_mut() {
      file.first_place.take_if(|place| places.contains(place));
    }
    self
      .new_folders
      .retain(|folder| !places.contains(&place_of_folder(folder)));
  }

  /// A file that has moved has the names of both places.
  pub fn only_named(&self, in_small_letters: &HashSet<String>) -> Self {
    let is_named = |file: &KeptFile| {
      let mut versions = file.versions();
      versions.any(|version| in_small_letters.contains(&small(&version.shown)))
    };
    let named = self.by_small_place.iter().filter(|(_, file)| {
      let first_place = file.first_place.as_ref();
      let there = first_place.and_then(|place| self.by_small_place.get(place));
      is_named(file) || there.is_some_and(is_named)
    });
    Self {
      by_small_place: named.map(|(place, file)| (place.clone(), file.clone())).collect(),
      changed_before_kept: self.changed_before_kept.clone(),
      new_folders: self.new_folders.clone(),
    }
  }

  pub fn then(&mut self, later: &Self) {
    let next = later.by_small_place.iter().map(|(place, new)| {
      let before = self.by_small_place.get(place);
      let on_the_way = [Some(place), new.first_place.as_ref()];
      let on_the_way = on_the_way.into_iter().flatten().collect::<BTreeSet<_>>();
      let file = KeptFile {
        was: before.map_or(&new.was, |before| &before.was).clone(),
        is: new.is.clone(),
        first_place: new.first_place.as_ref().and_then(|place| self.first_place_of(place)),
        keys: new.keys || on_the_way.iter().any(|place| self.has_keys(place)),
        changed_by_others_between: new.changed_by_others_between
          || on_the_way.iter().any(|place| self.is_changed_before(place, later)),
        who: new.who.clone(),
      };
      (place.clone(), file)
    });
    let next: Vec<_> = next.collect();
    self.by_small_place.extend(next);
    self.by_small_place.retain(|_, file| hash(&file.was) != hash(&file.is));
    self.mark_keys(&mut BTreeSet::new());
    self.changed_before_kept.extend(later.changed_before_kept.clone());
    self.new_folders.extend(later.new_folders.clone());
  }

  fn first_place_of(&self, place: &str) -> Option<String> {
    match self.by_small_place.get(place) {
      Some(file) => file.first_place.clone(),
      None => Some(place.to_owned()),
    }
  }

  fn has_keys(&self, place: &str) -> bool {
    self.by_small_place.get(place).is_some_and(|file| file.keys)
  }

  fn is_changed_before(&self, place: &str, later: &Self) -> bool {
    self.by_small_place.get(place).is_some_and(|file| {
      let found = later.by_small_place.get(place);
      file.changed_by_others_between || found.is_some_and(|found| hash(&found.was) != hash(&file.is))
    })
  }

  /// Goes from a turn to the one before it, where a file with keys can have been at another place.
  pub fn mark_keys(&mut self, places_with_keys: &mut BTreeSet<String>) {
    for (place, file) in &self.by_small_place {
      if file.keys || places_with_keys.contains(place) {
        places_with_keys.extend(file.first_place.clone());
        places_with_keys.insert(place.clone());
      }
    }
    for (place, file) in &mut self.by_small_place {
      file.keys |= places_with_keys.contains(place);
    }
  }

  pub(super) fn now_by_first_place(&self, places: &BTreeSet<String>) -> HashMap<&str, &str> {
    let files = self.by_small_place.iter().filter(|(place, _)| places.contains(*place));
    let moved = files.filter_map(|(place, file)| {
      let from = file.first_place.as_ref().filter(|from| places.contains(*from))?;
      let was_there = self.by_small_place.get(from).is_some_and(|file| file.was.is_some());
      was_there.then_some((&**from, &**place))
    });
    moved.collect()
  }

  /// First each of them leaves its place, and then it comes to where it was: two files can have changed theirs. One that has
  /// come out of a file which is there again, and stays, is a new one from now on.
  pub(super) fn reversed(&self, places: &BTreeSet<String>, who: &HashMap<String, Who>) -> Vec<File> {
    let now_at = self.now_by_first_place(places);
    let on_the_way = |place: &str, is: &Version| Version {
      full: format!("|{place}"),
      ..is.clone()
    };
    let step = |place: &str, file: &KeptFile, was, is| File {
      was,
      is,
      keys: file.keys,
      who: who.get(place).unwrap_or(&file.who).clone(),
      lines: Count::Open,
      disk: None,
    };
    let files = || self.by_small_place.iter().filter(|(place, _)| places.contains(*place));
    let leave = files().filter_map(|(place, file)| {
      let is = file.is.as_ref()?;
      let goes_back = file
        .first_place
        .as_ref()
        .is_some_and(|from| now_at.get(&**from) == Some(&&**place));
      let to = goes_back.then(|| on_the_way(place, is));
      Some(step(place, file, Some(is.clone()), to))
    });
    let come = files().filter_map(|(place, file)| {
      let was = file.was.clone()?;
      let from = now_at
        .get(&**place)
        .and_then(|from| Some(on_the_way(from, self.by_small_place.get(*from)?.is.as_ref()?)));
      Some(step(place, file, from, Some(was)))
    });
    let new = || {
      self.by_small_place.iter().filter(|(place, file)| {
        let first_place = file.first_place.as_ref();
        !places.contains(*place) && first_place.is_some_and(|place| places.contains(place))
      })
    };
    let new_leave = new().map(|(place, file)| step(place, file, file.is.clone(), None));
    let new_come = new().map(|(place, file)| step(place, file, None, file.is.clone()));
    leave.chain(new_leave).chain(come).chain(new_come).collect()
  }
}
