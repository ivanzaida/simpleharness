use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_link::messages::Shown;
use simpleharness_ui::rows::Mark;

use crate::computers::ChatAt;
use crate::desk::Desk;
use crate::projects::all::{Project, ProjectAt};
use crate::way::{Computer, Stop};

pub type Files = Signal<Arc<Filed>>;

#[derive(Debug, Default, PartialEq)]
pub struct Filed {
  pub projects: Vec<OfProject>,
  chats: HashMap<ChatAt, FiledChat>,
  /// In no project until the pointer leaves the list, for each would move what is below it.
  held_back: HashSet<ChatAt>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FiledChat {
  pub shown: Arc<Shown>,
  pub mark: Option<Mark>,
}

#[derive(Debug, PartialEq)]
pub struct OfProject {
  pub project: Project,
  pub chats: Arc<[ChatAt]>,
  pub archived: Arc<[ChatAt]>,
}

/// Each in the order in which its computer has them.
type Lists = [VecDeque<(u64, ChatAt)>; 2];

impl Filed {
  pub fn of(projects: &[Project], desks: &[Desk]) -> Self {
    let (mut own, mut chats) = (HashMap::<(Computer, Arc<str>), Lists>::new(), HashMap::new());
    for desk in desks {
      let all = desk.known.chats().get();
      for shown in all.iter() {
        let chat = &shown.chat;
        let at = ChatAt {
          on: desk.computer,
          chat: chat.id,
        };
        let lists = own.entry((at.on, chat.project.as_str().into())).or_default();
        lists[usize::from(chat.put_away)].push_back((chat.changed, at));
        let mark = desk.known.mark(shown);
        let shown = shown.clone();
        chats.insert(at, FiledChat { shown, mark });
      }
    }
    let projects = projects.iter().map(|project| {
      let of = |place: &ProjectAt| own.remove(&(place.on, place.folder.clone())).unwrap_or_default();
      let (chats, archived) = project
        .places
        .iter()
        .map(of)
        .map(|[chats, archived]| (chats, archived))
        .unzip();
      OfProject {
        project: project.clone(),
        chats: by_the_last_change(chats),
        archived: by_the_last_change(archived),
      }
    });
    Self {
      projects: projects.collect(),
      chats,
      held_back: HashSet::new(),
    }
  }

  pub fn with_the_places_of(mut self, before: &Self, open: &Stop) -> Self {
    let is_new = |chat: &ChatAt| !before.chats.contains_key(chat) || before.held_back.contains(chat);
    let held_back = self.chats.keys().filter(|chat| is_new(chat) && chat.place() != *open);
    self.held_back = held_back.copied().collect();
    for is in &mut self.projects {
      let Some(was) = before.projects.iter().find(|own| own.project.id == is.project.id) else {
        continue;
      };
      is.chats = in_the_places_of(&was.chats, &is.chats, &self.held_back);
      is.archived = in_the_places_of(&was.archived, &is.archived, &self.held_back);
    }
    self
  }

  pub fn chat(&self, at: ChatAt) -> Option<&FiledChat> {
    self.chats.get(&at)
  }

  pub fn project(&self, id: &str) -> Option<&OfProject> {
    self.projects.iter().find(|own| &*own.project.id == id)
  }

  /// By its id.
  pub fn project_of(&self, at: ChatAt) -> Option<&Arc<str>> {
    let folder = &self.chat(at)?.shown.chat.project;
    let own = self.projects.iter().find(|own| own.project.is_at(at.on, folder));
    own.map(|own| &own.project.id)
  }

  pub fn in_project(&self, id: &str, is_archive: bool) -> Arc<[ChatAt]> {
    let own = self.project(id);
    own.map(|own| own.listed(is_archive).clone()).unwrap_or_default()
  }

  pub fn most_urgent(&self, chats: impl IntoIterator<Item = ChatAt>) -> Option<Mark> {
    chats.into_iter().filter_map(|at| self.chat(at)?.mark).min()
  }
}

impl OfProject {
  pub fn listed(&self, is_archive: bool) -> &Arc<[ChatAt]> {
    if is_archive { &self.archived } else { &self.chats }
  }
}

fn by_the_last_change(mut lists: Vec<VecDeque<(u64, ChatAt)>>) -> Arc<[ChatAt]> {
  let mut all = Vec::with_capacity(lists.iter().map(VecDeque::len).sum());
  // The first of those that are as old, which is this computer.
  let next = |lists: &[VecDeque<(u64, ChatAt)>]| {
    let first = lists.iter().enumerate().rev();
    let first = first.filter_map(|(at, list)| Some((list.front()?.0, at)));
    first.max_by_key(|(changed, _)| *changed).map(|(_, at)| at)
  };
  while let Some(at) = next(&lists) {
    all.extend(lists[at].pop_front().map(|(_, chat)| chat));
  }
  all.into()
}

fn in_the_places_of(before: &[ChatAt], now: &[ChatAt], held_back: &HashSet<ChatAt>) -> Arc<[ChatAt]> {
  let order: BTreeMap<ChatAt, usize> = now.iter().enumerate().map(|(place, chat)| (*chat, place)).collect();
  let known: HashSet<ChatAt> = before.iter().copied().collect();
  let mut places: Vec<ChatAt> = before.iter().copied().filter(|chat| order.contains_key(chat)).collect();
  for chat in now {
    if !known.contains(chat) && !held_back.contains(chat) {
      let below = places.iter().position(|other| order[other] > order[chat]);
      places.insert(below.unwrap_or(places.len()), *chat);
    }
  }
  places.into()
}
