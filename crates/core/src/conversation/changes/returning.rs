use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use simpleharness_link::changes::{Returning, Returns, Stays};
use simpleharness_link::question::Who;
use tokio::task::spawn_blocking;

use self::disk::{Disk, Stand};
use super::kept::{Kept, small};
use super::{COUNTING, Count, Files, LARGEST_COUNTED, Pair, Texts, Uncounted, Version, counted};
use crate::conversation::ChatError;
use crate::conversation::shared::Shared;
use crate::conversation::turns;
use crate::store::StoreError;
use crate::tools::change::{FileChange, Meant, Ready};
use crate::tools::text::Text;

pub use self::disk::Reach;

mod disk;

struct Line {
  shown: Returning,
  before_and_after: Option<Pair>,
  returns_in: Option<usize>,
}

struct AllOrNone {
  places: BTreeSet<String>,
  changes: Arc<Vec<FileChange>>,
}

pub(in crate::conversation) struct Plan {
  before: u64,
  reach: Option<Reach>,
  kept: Kept,
  texts: Texts,
  as_they_were: BTreeSet<String>,
  lines: Vec<Line>,
  groups: Vec<AllOrNone>,
}

pub(in crate::conversation) async fn plan(chat: &Shared, before: u64, reach: Option<Reach>) -> Result<Plan, ChatError> {
  let id = chat.chat;
  let read = chat.store.read(move |look| {
    let kept = turns::since(look, id, before)?;
    let texts = turns::texts(look, id, before, &kept)?;
    Ok((kept, texts))
  });
  let (kept, texts) = read.await?;
  let mut plan = Plan {
    before,
    reach,
    kept,
    texts,
    as_they_were: BTreeSet::new(),
    lines: Vec::new(),
    groups: Vec::new(),
  };
  let looked = spawn_blocking(move || {
    plan.look();
    plan
  });
  looked.await.map_err(|error| {
    tracing::error!(%error, chat = id, "the files of a chat cannot be looked at");
    StoreError::Broken.into()
  })
}

impl Plan {
  fn look(&mut self) {
    let disk = Disk::new(self.reach.clone());
    let mut stands = BTreeMap::new();
    for (place, file) in self.kept.by_small_place() {
      let is_there = |was: &Version| self.texts.contains_key(&was.hash);
      let is_kept = file.was.as_ref().is_none_or(is_there) && !self.kept.was_changed_before_kept(file);
      match disk.stand(place, file, is_kept) {
        Stand::AsItWas => _ = self.as_they_were.insert(place.clone()),
        stand => _ = stands.insert(place.clone(), stand),
      }
    }
    let places: BTreeSet<String> = stands.keys().cloned().collect();
    let files = Changing::new(&self.kept, &places);
    for places in files.groups() {
      let stays = |place: &str| match stands.get(place) {
        Some(Stand::Stays(why)) => Some(*why),
        _ => None,
      };
      let does_return = places.iter().all(|place| stays(place).is_none());
      let returns_in = does_return.then_some(self.groups.len());
      for place in &places {
        let Some((first_place, mut shown, before_and_after)) = files.told_at(place) else {
          continue;
        };
        if !does_return {
          let why = stays(place).or_else(|| stays(first_place));
          shown.what = Returns::Stays(why.unwrap_or(Stays::GoesWithAnother));
        }
        self.lines.push(Line {
          shown,
          before_and_after,
          returns_in,
        });
      }
      if does_return {
        let changes = places
          .iter()
          .filter_map(|place| files.change(place, stands.remove(place)?, &self.texts));
        let mut changes: Vec<_> = changes.collect();
        // In this order nothing is lost if the runner ends between two of them.
        changes.sort_by_key(|change| change.after.is_none());
        self.groups.push(AllOrNone {
          changes: Arc::new(changes),
          places,
        });
      }
    }
    let not_kept = self.kept.changed_only_before_kept(&self.as_they_were).map(|path| Line {
      shown: stays(path, Stays::NotKept),
      before_and_after: None,
      returns_in: None,
    });
    self.lines.extend(not_kept);
    self
      .lines
      .sort_by_key(|line| (line.returns_in.is_some(), small(&line.shown.path)));
  }

  pub async fn shown(self) -> Vec<Returning> {
    let changes = self.groups.iter().flat_map(|group| group.changes.iter().cloned());
    let changes = Arc::new(changes.collect());
    let returning = self.lines.iter().filter(|line| line.returns_in.is_some());
    let wanted: HashSet<_> = returning.filter_map(|line| line.before_and_after.clone()).collect();
    let counts = COUNTING
      .count(wanted.into_iter().collect(), changes, Texts::new())
      .await;
    let shown = self.lines.into_iter().map(|line| {
      let mut shown = line.shown;
      if let Returns::AsItWas(lines) | Returns::To { lines, .. } = &mut shown.what
        && let Some(Count::Known(counted)) = line
          .before_and_after
          .and_then(|before_and_after| counts.get(&before_and_after))
      {
        *lines = Some(*counted);
      }
      shown
    });
    shown.collect()
  }

  pub async fn put(self, chat: &Shared, wanted: &HashSet<String>) -> Result<Put, ChatError> {
    let mut put = Put {
      places: self.as_they_were.clone(),
      ..Put::default()
    };
    let is_wanted = |line: &&Line| wanted.contains(&line.shown.path);
    let staying = self.lines.iter().filter(|line| line.returns_in.is_none());
    put.stay_after_all = staying.filter(is_wanted).map(|line| line.shown.clone()).collect();
    let mut changes = Vec::new();
    for (number, group) in self.groups.iter().enumerate() {
      let lines = self.lines.iter().filter(|line| line.returns_in == Some(number));
      let lines: Vec<_> = lines.collect();
      let why = match lines.iter().all(is_wanted) {
        true => match self.put_group(chat, group, &mut put).await {
          Ok(why) => why,
          Err(error) => {
            put.take_back(chat).await;
            return Err(error);
          }
        },
        false => Some(Stays::GoesWithAnother),
      };
      match why {
        None => {
          put.places.extend(group.places.iter().cloned());
          changes.extend(group.changes.iter().cloned());
        }
        Some(why) => {
          let stay = lines.into_iter().filter(is_wanted);
          let stay = stay.map(|line| stays(&line.shown.path, why));
          put.stay_after_all.extend(stay);
        }
      }
    }
    let (id, before, places) = (chat.chat, self.before, put.places.clone());
    let who = chat
      .store
      .read(move |look| turns::who_changed(look, id, before, &places));
    let who = match who.await {
      Ok(who) => who,
      Err(error) => {
        put.take_back(chat).await;
        return Err(error.into());
      }
    };
    let listed = chat.state().files.clone();
    let mut uncounted = Uncounted::new(&listed, self.kept.reversed(&put.places, &who));
    uncounted.call.clear();
    let changes = Arc::new(changes);
    (_, put.files, put.texts) = counted(chat, &COUNTING, &listed, uncounted, &changes, self.texts).await;
    // Whoever takes back only what was said leaves the project as it is.
    if self.groups.is_empty() || !wanted.is_empty() {
      put.remove_empty(self.kept.new_folders().clone(), self.reach).await;
    }
    Ok(put)
  }

  async fn put_group(&self, chat: &Shared, group: &AllOrNone, put: &mut Put) -> Result<Option<Stays>, ChatError> {
    let last = group
      .places
      .first()
      .and_then(|place| self.kept.by_small_place().get(place));
    let who = Who {
      agent: last.map(|last| last.who.agent.clone()).unwrap_or_default(),
      helper_of: None,
      helper: None,
      script: None,
    };
    let meant = match Meant::new(&who, "going back", &group.changes) {
      Ok(meant) => Arc::new(meant),
      Err(error) => {
        tracing::error!(%error, "no name can be made up");
        return Ok(Some(Stays::CannotBeWritten));
      }
    };
    let note = chat.add_note(meant.clone()).await?;
    put.notes.push(note);
    // Refused if a file is by now another than the plan has found.
    if let Err(why) = make(meant.clone()).await {
      tracing::warn!(why, chat = chat.chat, "a file does not go back with its chat");
      return Ok(Some(self.why_not(group).await));
    }
    put.done.push((note, meant));
    Ok(None)
  }

  async fn why_not(&self, group: &AllOrNone) -> Stays {
    let (reach, kept, places) = (self.reach.clone(), self.kept.clone(), group.places.clone());
    let look = spawn_blocking(move || {
      let disk = Disk::new(reach);
      let files = places
        .iter()
        .filter_map(|place| Some((place, kept.by_small_place().get(place)?)));
      let mut stays = files.filter_map(|(place, file)| match disk.stand(place, file, true) {
        Stand::Stays(why) => Some(why),
        Stand::AsItWas => Some(Stays::ChangedSince),
        Stand::Returns { .. } => None,
      });
      stays.next()
    });
    look.await.ok().flatten().unwrap_or(Stays::CannotBeWritten)
  }
}

fn stays(path: &str, why: Stays) -> Returning {
  Returning {
    path: path.to_owned(),
    what: Returns::Stays(why),
  }
}

async fn make(meant: Arc<Meant>) -> Result<(), String> {
  let made = spawn_blocking(move || Ready::of(&meant)?.put());
  made.await.unwrap_or_else(|error| Err(error.to_string()))
}

#[derive(Clone, Default)]
pub(in crate::conversation) struct Put {
  pub notes: Vec<u64>,
  pub places: BTreeSet<String>,
  pub files: Files,
  pub texts: Texts,
  pub stay_after_all: Vec<Returning>,
  done: Vec<(u64, Arc<Meant>)>,
  removed: Vec<PathBuf>,
}

impl Put {
  async fn remove_empty(&mut self, folders: BTreeSet<String>, reach: Option<Reach>) {
    if folders.is_empty() {
      return;
    }
    match spawn_blocking(move || Disk::new(reach).remove_empty(&folders)).await {
      Ok(removed) => {
        self.places.extend(removed.places);
        self.removed = removed.folders;
      }
      Err(error) => tracing::error!(%error, "the folders that were made for files cannot be looked at"),
    }
  }

  /// If a file cannot be made as it was before this, the note about it stays, and the next runner tells its chat.
  pub async fn take_back(self, chat: &Shared) {
    let folders = self.removed;
    let made = spawn_blocking(move || folders.iter().rev().try_for_each(fs::create_dir)).await;
    if !matches!(made, Ok(Ok(()))) {
      tracing::error!(
        ?made,
        chat = chat.chat,
        "an empty folder has gone back without its chat"
      );
    }
    let mut over = self.notes;
    for (note, meant) in self.done.into_iter().rev() {
      if let Err(why) = make(Arc::new(meant.reversed())).await {
        tracing::error!(why, chat = chat.chat, "a file has gone back without its chat");
        over.retain(|over| *over != note);
      }
    }
    for note in over {
      chat.forget(note).await;
    }
  }
}

struct Changing<'a> {
  kept: &'a Kept,
  places: &'a BTreeSet<String>,
  now_at: HashMap<&'a str, &'a str>,
}

impl<'a> Changing<'a> {
  fn new(kept: &'a Kept, places: &'a BTreeSet<String>) -> Self {
    let now_at = kept.now_by_first_place(places);
    Self { kept, places, now_at }
  }

  fn groups(&self) -> Vec<BTreeSet<String>> {
    let mut beside: HashMap<&str, Vec<&str>> = HashMap::new();
    for place in self.places {
      let file = self.kept.by_small_place().get(place);
      let from = file.and_then(|file| file.first_place.as_ref());
      if let Some(from) = from.filter(|from| *from != place && self.places.contains(*from)) {
        beside.entry(place).or_default().push(from);
        beside.entry(from).or_default().push(place);
      }
    }
    let mut seen = HashSet::new();
    let groups = self.places.iter().map(|place| {
      let (mut group, mut open) = (BTreeSet::new(), vec![&**place]);
      while let Some(place) = open.pop() {
        if seen.insert(place) {
          group.insert(place.to_owned());
          open.extend(beside.get(place).into_iter().flatten());
        }
      }
      group
    });
    groups.filter(|group| !group.is_empty()).collect()
  }

  fn moved_to(&self, place: &str) -> Option<&'a str> {
    self.now_at.get(place).copied().filter(|now| *now != place)
  }

  /// A file that has come over another one does not count: that one is shown with new contents, and this one as deleted.
  fn has_moved_from(&self, place: &str) -> Option<&'a str> {
    let file = self.kept.by_small_place().get(place)?;
    let from = file.first_place.as_deref()?;
    let is_free = file.was.is_none() || self.moved_to(place).is_some();
    (is_free && self.moved_to(from) == Some(place)).then_some(from)
  }

  fn told_at(&self, place: &'a str) -> Option<(&'a str, Returning, Option<Pair>)> {
    let file = self.kept.by_small_place().get(place)?;
    let is_told_elsewhere = self
      .moved_to(place)
      .is_some_and(|now| self.has_moved_from(now).is_some());
    let before_and_after = |was: &Version, is: &Version| {
      let is_short = is.bytes <= LARGEST_COUNTED;
      is_short.then(|| [Some(was.hash.clone()), Some(is.hash.clone())])
    };
    let (first_place, what, before_and_after) = match (&file.was, &file.is) {
      (_, Some(is)) if let Some(from) = self.has_moved_from(place) => {
        let was = self.kept.by_small_place().get(from)?.was.as_ref()?;
        let path = was.shown.clone();
        (from, Returns::To { path, lines: None }, before_and_after(was, is))
      }
      (_, None) if is_told_elsewhere => return None,
      (_, None) => (place, Returns::ComesBack, None),
      (None, Some(_)) => (place, Returns::IsDeleted, None),
      (Some(_), Some(_)) if is_told_elsewhere => (place, Returns::IsDeleted, None),
      (Some(was), Some(is)) => (place, Returns::AsItWas(None), before_and_after(was, is)),
    };
    let path = file.is.as_ref().or(file.was.as_ref())?.shown.clone();
    Some((first_place, Returning { path, what }, before_and_after))
  }

  fn change(&self, at: &str, stand: Stand, texts: &Texts) -> Option<FileChange> {
    let Stand::Returns { place, now: before } = stand else {
      return None;
    };
    let was = self.kept.by_small_place().get(at)?.was.as_ref();
    let after = was.and_then(|was| {
      Some(Text {
        whole: texts.get(&was.hash)?.to_string(),
        hash: was.hash.clone(),
      })
    });
    let now = self
      .moved_to(at)
      .and_then(|now| self.kept.by_small_place().get(now)?.is.as_ref());
    Some(FileChange {
      place,
      before,
      after,
      moved_from: now.map(|now| (&now.full).into()),
      has_secret: false,
    })
  }
}

#[cfg(test)]
mod tests {
  use super::super::tests::{Disk, any_call, differs, first, random, tell_what_differs, who};
  use super::super::{done, steps};
  use super::*;

  #[track_caller]
  fn knows_what_differs(kept: &Kept, then: &Disk, now: &Disk) {
    for file in kept.by_small_place().values() {
      let place = &file.is.as_ref().or(file.was.as_ref()).unwrap().shown;
      assert!(!file.changed_by_others_between);
      assert!(!differs(place, &file.was, then) && !differs(place, &file.is, now));
    }
    let differ = |place: &&&str| then.get(**place) != now.get(**place);
    let places: BTreeSet<_> = then.keys().chain(now.keys()).filter(differ).collect();
    assert_eq!(kept.by_small_place().len(), places.len(), "{kept:?}");
  }

  #[test]
  fn going_back_leads_to_where_a_turn_began_whatever_happened() {
    let mut below = random();
    let codex = who("Codex");
    for _ in 0..3000 {
      let (mut disk, mut files) = (first(), Files::default());
      let mut turn = || {
        let (begun, mut kept) = (disk.clone(), Kept::default());
        for _ in 0..below(6) {
          let steps = steps(&files, &any_call(&mut below, &mut disk));
          files = files.after(&done(&codex, &steps));
          kept.then(&Kept::of(&codex, &steps));
        }
        (begun, kept)
      };
      let [(_, mut all), (then, mut kept), (_, last)] = [turn(), turn(), turn()];
      kept.then(&last);
      knows_what_differs(&kept, &then, &disk);

      let places = kept.by_small_place().keys().cloned();
      let (undone, places): (BTreeSet<_>, BTreeSet<_>) = places.partition(|_| below(4) == 0);
      let groups = Changing::new(&kept, &places).groups();
      let some = groups.into_iter().filter(|_| below(3) > 0);
      let some: BTreeSet<String> = some.flatten().chain(undone).collect();
      let files = files.after(&kept.reversed(&some, &HashMap::new()));
      for place in &some {
        let name = &place[place.len() - 1..];
        disk.retain(|place, _| *place != name);
        disk.extend(then.iter().filter(|(place, _)| **place == name));
      }
      tell_what_differs(&files, &first(), &disk);
      kept.without(&some);
      all.then(&kept);
      knows_what_differs(&all, &first(), &disk);
    }
  }
}
