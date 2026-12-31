use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lurq::core::{Memo, Signal};
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Shown;
use simpleharness_link::settings::Settings;
use simpleharness_ui::rows::Mark;
use simpleharness_ui::signals::set;

use crate::apart::Apart;
use crate::known::Known;

pub type Files = Memo<Arc<Filed>>;

/// The project under the pointer, whose chats keep their places.
#[derive(Clone)]
pub struct Pointed(Signal<Option<Arc<str>>>);

impl Pointed {
  pub fn nowhere() -> Self {
    Self(Signal::new(None))
  }

  pub fn at(&self) -> Option<Arc<str>> {
    self.0.get()
  }

  pub fn comes_to(&self, folder: &str) {
    set(&self.0, Some(folder.into()));
  }

  pub fn leaves(&self, folder: &str) {
    if self.0.with_untracked(|at| at.as_deref() == Some(folder)) {
      self.0.set(None);
    }
  }
}

#[derive(Debug, PartialEq)]
pub struct Filed {
  pub projects: Vec<OfProject>,
  chats: HashMap<ChatId, Arc<Shown>>,
}

#[derive(Debug, PartialEq)]
pub struct OfProject {
  pub folder: String,
  pub differs_in: Option<String>,
  pub chats: Arc<[ChatId]>,
  pub archived: Arc<[ChatId]>,
}

impl Filed {
  pub fn of(settings: &Settings, chats: &[Arc<Shown>]) -> Self {
    let mut own: HashMap<&str, [Vec<ChatId>; 2]> = HashMap::new();
    for Shown { chat, .. } in chats.iter().map(|shown| &**shown) {
      own.entry(&chat.project).or_default()[usize::from(chat.put_away)].push(chat.id);
    }
    let apart = Apart::of(&settings.projects);
    let projects = settings.projects.iter().map(|project| {
      let [chats, archived] = own.remove(&*project.folder).unwrap_or_default();
      OfProject {
        folder: project.folder.clone(),
        differs_in: apart.differs_in(&project.folder).map(str::to_owned),
        chats: chats.into(),
        archived: archived.into(),
      }
    });
    Self {
      projects: projects.collect(),
      chats: chats.iter().map(|shown| (shown.chat.id, shown.clone())).collect(),
    }
  }

  pub fn with_the_places_of(mut self, before: &Self, folder: &str) -> Self {
    let was = before.projects.iter().find(|own| own.folder == folder);
    let is = self.projects.iter_mut().find(|own| own.folder == folder);
    if let (Some(was), Some(is)) = (was, is) {
      is.chats = in_the_places_of(&was.chats, &is.chats);
      is.archived = in_the_places_of(&was.archived, &is.archived);
    }
    self
  }

  pub fn chat(&self, id: ChatId) -> Option<&Arc<Shown>> {
    self.chats.get(&id)
  }

  pub fn in_project(&self, folder: &str, is_archive: bool) -> Arc<[ChatId]> {
    let own = self.projects.iter().find(|own| own.folder == folder);
    own.map(|own| own.listed(is_archive).clone()).unwrap_or_default()
  }
}

impl OfProject {
  pub fn listed(&self, is_archive: bool) -> &Arc<[ChatId]> {
    if is_archive { &self.archived } else { &self.chats }
  }
}

fn in_the_places_of(before: &[ChatId], now: &[ChatId]) -> Arc<[ChatId]> {
  let there: HashSet<ChatId> = now.iter().copied().collect();
  let known: HashSet<ChatId> = before.iter().copied().collect();
  let mut places: Vec<ChatId> = before.iter().copied().filter(|chat| there.contains(chat)).collect();
  let mut above = None;
  for chat in now {
    if !known.contains(chat) {
      let at = above.and_then(|above| places.iter().position(|place| *place == above));
      places.insert(at.map_or(0, |at| at + 1), *chat);
    }
    above = Some(*chat);
  }
  places.into()
}

pub fn most_urgent<'c>(known: &Known, chats: impl Iterator<Item = &'c Arc<Shown>>) -> Option<Mark> {
  // A memo follows only what its first run has read, and that may have had no chat to ask `mark` about.
  known.is_away();
  known.remembered().seen.with(|_| ());
  chats.filter_map(|shown| known.mark(shown)).min()
}
