use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use simpleharness_link::question::Who;

use super::{Count, File, Step, Version};

pub(super) fn small(path: &str) -> String {
  path.to_lowercase()
}

/// What our tools have made of files from some point of the chat on, by the place of each in small letters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::conversation) struct Kept {
  files: BTreeMap<String, KeptFile>,
  /// The names of files that were changed before anything of this was kept, by the same in small letters.
  #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
  unknown: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct KeptFile {
  pub was: Option<Version>,
  pub is: Option<Version>,
  /// The place at which the file that is here now was at first: this one, if it has not moved. Without it, it was made
  /// since.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub from: Option<String>,
  pub keys: bool,
  /// Between two of our changes somebody else has changed it, and his work would go with ours.
  #[serde(default)]
  pub by_others: bool,
  pub who: Who,
}

fn hash(version: &Option<Version>) -> Option<&str> {
  version.as_ref().map(|version| &*version.hash)
}

impl KeptFile {
  fn versions(&self) -> impl Iterator<Item = &Version> {
    self.was.iter().chain(&self.is)
  }

  /// Of what was there before, if there may be a text.
  pub fn wanted(&self) -> Option<&Version> {
    self.was.as_ref().filter(|was| !self.keys && was.is_small())
  }
}

impl Kept {
  pub(super) fn of(who: &Who, steps: &[Step]) -> Self {
    let files = steps.iter().map(|step| {
      let place = small(step.full());
      let from = match (&step.after, &step.before, &step.moved_from) {
        (None, ..) | (Some(_), None, None) => None,
        (.., Some(from)) => Some(small(from)),
        (.., None) => Some(place.clone()),
      };
      let file = KeptFile {
        was: step.before.clone(),
        is: step.after.clone(),
        from,
        keys: step.keys,
        by_others: false,
        who: who.clone(),
      };
      (place, file)
    });
    Self {
      files: files.collect(),
      unknown: BTreeMap::new(),
    }
  }

  pub fn is_empty(&self) -> bool {
    self.files.is_empty() && self.unknown.is_empty()
  }

  pub(super) fn files(&self) -> &BTreeMap<String, KeptFile> {
    &self.files
  }

  pub(super) fn unknown(&self) -> impl Iterator<Item = &String> {
    let known = self.files.values().flat_map(KeptFile::versions);
    let known: HashSet<_> = known.map(|version| small(&version.shown)).collect();
    let unknown = self.unknown.iter().filter(move |(name, _)| !known.contains(*name));
    unknown.map(|(_, name)| name)
  }

  pub(super) fn is_unknown(&self, file: &KeptFile) -> bool {
    let mut versions = file.versions();
    versions.any(|version| self.unknown.contains_key(&small(&version.shown)))
  }

  pub fn add_unknown(&mut self, name: String) {
    self.unknown.insert(small(&name), name);
  }

  pub fn hashes(&self) -> BTreeSet<&str> {
    let wanted = self.files.values().filter_map(KeptFile::wanted);
    wanted.map(|version| &*version.hash).collect()
  }

  pub fn who_changed(&self, place: &str) -> Option<&Who> {
    self.files.get(place).map(|file| &file.who)
  }

  pub fn without(&mut self, places: &BTreeSet<String>) {
    self.files.retain(|place, _| !places.contains(place));
  }

  /// `true` if there were others. A file that has moved has the names of both places.
  pub fn keep_named(&mut self, in_small_letters: &HashSet<String>) -> bool {
    let is_named = |file: &KeptFile| {
      let mut versions = file.versions();
      versions.any(|version| in_small_letters.contains(&small(&version.shown)))
    };
    let named = self.files.iter().filter(|(_, file)| {
      let from = file.from.as_ref().and_then(|from| self.files.get(from));
      is_named(file) || from.is_some_and(is_named)
    });
    let named: HashSet<_> = named.map(|(place, _)| place.clone()).collect();
    let before = self.files.len();
    self.files.retain(|place, _| named.contains(place));
    self.files.len() < before
  }

  pub fn then(&mut self, later: &Self) {
    let next = later.files.iter().map(|(place, new)| {
      let before = self.files.get(place);
      let on_the_way = [Some(place), new.from.as_ref()];
      let on_the_way = on_the_way.into_iter().flatten().collect::<BTreeSet<_>>();
      let file = KeptFile {
        was: before.map_or(&new.was, |before| &before.was).clone(),
        is: new.is.clone(),
        from: new.from.as_ref().and_then(|from| self.first_place_of(from)),
        keys: new.keys || on_the_way.iter().any(|place| self.has_keys(place)),
        by_others: new.by_others || on_the_way.iter().any(|place| self.is_changed_before(place, later)),
        who: new.who.clone(),
      };
      (place.clone(), file)
    });
    let next: Vec<_> = next.collect();
    self.files.extend(next);
    self.files.retain(|_, file| hash(&file.was) != hash(&file.is));
    self.mark_keys(&mut BTreeSet::new());
    let unknown = later.unknown.iter();
    self
      .unknown
      .extend(unknown.map(|(place, name)| (place.clone(), name.clone())));
  }

  fn first_place_of(&self, place: &str) -> Option<String> {
    match self.files.get(place) {
      Some(file) => file.from.clone(),
      None => Some(place.to_owned()),
    }
  }

  fn has_keys(&self, place: &str) -> bool {
    self.files.get(place).is_some_and(|file| file.keys)
  }

  fn is_changed_before(&self, place: &str, later: &Self) -> bool {
    self.files.get(place).is_some_and(|file| {
      let found = later.files.get(place);
      file.by_others || found.is_some_and(|found| hash(&found.was) != hash(&file.is))
    })
  }

  /// `places` are those where a file with keys was after this, and then also those where it was before. `true` if one of
  /// these files was not known to have any.
  pub fn mark_keys(&mut self, places: &mut BTreeSet<String>) -> bool {
    for (place, file) in &self.files {
      if file.keys || places.contains(place) {
        places.extend(file.from.clone());
        places.insert(place.clone());
      }
    }
    let files = self.files.iter_mut();
    let new = files.filter(|(place, file)| !file.keys && places.contains(*place));
    new.map(|(_, file)| file.keys = true).count() > 0
  }

  /// Where each file is now that was at one of these places at first, by that place.
  pub(super) fn whereabouts(&self, places: &BTreeSet<String>) -> HashMap<&str, &str> {
    let files = self.files.iter().filter(|(place, _)| places.contains(*place));
    let moved = files.filter_map(|(place, file)| {
      let from = file.from.as_ref().filter(|from| places.contains(*from))?;
      let was_there = self.files.get(from).is_some_and(|file| file.was.is_some());
      was_there.then_some((&**from, &**place))
    });
    moved.collect()
  }

  /// First each of them leaves its place, and then it comes to where it was: two files can have changed theirs.
  pub(super) fn reversed(&self, places: &BTreeSet<String>, who: &HashMap<String, Who>) -> Vec<File> {
    let now_at = self.whereabouts(places);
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
    };
    let files = || self.files.iter().filter(|(place, _)| places.contains(*place));
    let leave = files().filter_map(|(place, file)| {
      let is = file.is.as_ref()?;
      let goes_back = file
        .from
        .as_ref()
        .is_some_and(|from| now_at.get(&**from) == Some(&&**place));
      let to = goes_back.then(|| on_the_way(place, is));
      Some(step(place, file, Some(is.clone()), to))
    });
    let come = files().filter_map(|(place, file)| {
      let was = file.was.clone()?;
      let from = now_at
        .get(&**place)
        .and_then(|from| Some(on_the_way(from, self.files.get(*from)?.is.as_ref()?)));
      Some(step(place, file, from, Some(was)))
    });
    leave.chain(come).collect()
  }
}
