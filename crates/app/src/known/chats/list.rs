use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::mem;
use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_link::chat::{ChatId, Listed, Now};
use simpleharness_link::messages::Shown;
use simpleharness_ui::signals::set;

use super::{Marked, Unsent};
use crate::known::changing::Changing;
use crate::known::{Draft, Known, OfProject, OpenChat, Written};

const KEPT: usize = 10;

type ToDelete = BTreeSet<ChatId>;

pub enum OfList {
  All(Vec<Shown>),
  One(Shown),
  Gone(ChatId),
}

/// Of a chat that is not open, so nobody can say any more what its draft would start.
struct Left {
  draft: Draft,
  behind_command: Option<OfProject>,
}

impl Left {
  /// The window before this one has saved it, so what had to be hidden in it is.
  fn before(text: String) -> Self {
    Self {
      draft: Draft::new(text, Arc::default()),
      behind_command: None,
    }
  }

  fn written(&self) -> Written {
    Written {
      text: self.draft.text.get_untracked(),
      behind_commands: self.behind_command.iter().cloned().collect(),
    }
  }
}

pub struct List {
  all: HashMap<ChatId, Arc<Shown>>,
  chats: Arc<[Arc<Shown>]>,
  /// Has begun here, but its first message is not taken yet: nobody sees it in a list.
  hidden: BTreeSet<ChatId>,
  /// Is to be deleted, and nobody sees it until the runner says that it is gone. If it cannot be, the next start tries again.
  taken_back: BTreeSet<ChatId>,
  /// The runner can tell of a chat before it says that it has begun. Until then every unknown one is kept back.
  beginning: usize,
  unknown: BTreeSet<ChatId>,
  projects_of_the_lost: Vec<String>,
  new: OpenChat,
  open: HashMap<ChatId, OpenChat>,
  /// The one that was left longest ago comes first.
  left: VecDeque<ChatId>,
  unsent: BTreeMap<ChatId, Left>,
  changing_in_no_box: BTreeMap<ChatId, Vec<Changing>>,
}

fn is_empty(shown: &Shown) -> bool {
  let chat = &shown.chat;
  chat.title.is_empty() && chat.now == Now::Idle && chat.ended.is_none()
}

pub struct Listing {
  open: Vec<(OpenChat, Option<Arc<Shown>>)>,
  chats: Arc<[Arc<Shown>]>,
}

impl Listing {
  pub fn show(self, chats: &Signal<Arc<[Arc<Shown>]>>) {
    for (chat, listed) in self.open {
      if let Some(listed) = &listed {
        set(&chat.project, Some(listed.chat.project.clone()));
      }
      chat.is_listed(listed);
    }
    set(chats, self.chats);
  }
}

impl List {
  pub fn new(new: OpenChat) -> Self {
    Self {
      all: HashMap::new(),
      chats: Arc::default(),
      hidden: BTreeSet::new(),
      taken_back: BTreeSet::new(),
      beginning: 0,
      unknown: BTreeSet::new(),
      projects_of_the_lost: Vec::new(),
      new,
      open: HashMap::new(),
      left: VecDeque::new(),
      unsent: BTreeMap::new(),
      changing_in_no_box: BTreeMap::new(),
    }
  }

  pub fn says(&self) -> Listing {
    let open = self.open.iter();
    let mut open: Vec<_> = open
      .map(|(id, chat)| (chat.clone(), self.all.get(id).cloned()))
      .collect();
    if !open.iter().any(|(chat, _)| *chat == self.new) {
      open.push((self.new.clone(), None));
    }
    Listing {
      open,
      chats: self.chats.clone(),
    }
  }

  fn arrange(&mut self) {
    let unseen = [&self.hidden, &self.taken_back, &self.unknown];
    let is_seen = |(id, _): &(&ChatId, _)| !unseen.iter().any(|unseen| unseen.contains(id));
    let mut chats: Vec<_> = self
      .all
      .iter()
      .filter(is_seen)
      .map(|(_, shown)| shown.clone())
      .collect();
    chats.sort_by_key(|shown| Reverse((shown.chat.written.max(shown.chat.begun), shown.chat.id)));
    self.chats = chats.into();
  }

  pub fn new_chat(&self) -> OpenChat {
    self.new.clone()
  }

  pub fn chat(&mut self, id: ChatId, known: &Known) -> OpenChat {
    if let Some(chat) = self.open.get(&id) {
      return chat.clone();
    }
    let chat = OpenChat::new(Arc::downgrade(&known.0), Some(id));
    // Nobody reads these yet, so they can be written here.
    if let Some(listed) = self.all.get(&id) {
      chat.project.set(Some(listed.chat.project.clone()));
      chat.is_listed(Some(listed.clone()));
    }
    if let Some(unsent) = self.unsent.remove(&id) {
      chat.draft.becomes(&unsent.draft);
    }
    chat.goes_on_changing(self.changing_in_no_box.remove(&id).unwrap_or_default());
    self.open.insert(id, chat.clone());
    chat
  }

  /// As one that was left, if nobody has it open.
  pub fn beside(&mut self, id: ChatId, known: &Known) -> OpenChat {
    if !self.open.contains_key(&id) {
      self.left.push_back(id);
    }
    self.chat(id, known)
  }

  pub fn turn(&mut self, from: Option<ChatId>, to: Option<ChatId>) {
    self.left.retain(|id| Some(*id) != to && Some(*id) != from);
    self.left.extend(from.filter(|id| self.open.contains_key(id)));
    while self.left.len() > KEPT {
      let is_done = |id: &ChatId| {
        self.open.get(id).is_none_or(|chat| {
          let is_edited = chat.editing.with_untracked(Option::is_some);
          !is_edited && !chat.sending.get_untracked() && !chat.is_kept_open() && !chat.has_words_of_its_own()
        })
      };
      let Some(at) = self.left.iter().position(is_done) else {
        return;
      };
      let gone = self.left.remove(at).and_then(|id| Some((id, self.open.remove(&id)?)));
      if let Some((id, chat)) = gone.filter(|(_, chat)| !chat.draft.is_empty()) {
        let left = Left {
          behind_command: chat.behind_command(&chat.draft),
          draft: chat.draft.clone(),
        };
        self.unsent.insert(id, left);
      }
    }
  }

  pub fn all_open(&self) -> Vec<OpenChat> {
    self.open.values().cloned().collect()
  }

  pub fn that_change_what_waits(&self) -> Vec<OpenChat> {
    let open = self.open.values();
    open.filter(|chat| chat.changes_what_waits()).cloned().collect()
  }

  pub fn keeps_changing(&mut self, chat: &OpenChat) {
    let changing = chat.changing_from_the_lowest();
    if let Some(id) = chat.number.get_untracked().filter(|_| !changing.is_empty()) {
      self.changing_in_no_box.entry(id).or_default().extend(changing);
    }
  }

  pub fn gone(&self, news: &[OfList]) -> BTreeSet<ChatId> {
    let mut gone = BTreeSet::new();
    for news in news {
      match news {
        OfList::All(all) => {
          let there: BTreeSet<ChatId> = all.iter().map(|shown| shown.chat.id).collect();
          let known = self.all.keys().chain(self.open.keys()).copied();
          gone.extend(known.filter(|id| !there.contains(id)));
        }
        OfList::One(_) => {}
        OfList::Gone(id) => _ = gone.insert(*id),
      }
    }
    gone
  }

  pub fn take(&mut self, news: Vec<OfList>) {
    for id in self.gone(&news) {
      self.forget(id);
    }
    for news in news {
      match news {
        OfList::All(all) => all.into_iter().for_each(|shown| self.put(shown)),
        OfList::One(shown) => self.put(shown),
        OfList::Gone(id) => self.forget(id),
      }
    }
    self.arrange();
  }

  fn put(&mut self, shown: Shown) {
    let id = shown.chat.id;
    let before = self.all.get(&id);
    if before.is_none() && self.beginning > 0 {
      self.unknown.insert(id);
    }
    if before.is_none_or(|before| **before != shown) {
      self.all.insert(id, Arc::new(shown));
    }
  }

  fn forget(&mut self, id: ChatId) {
    self.all.remove(&id);
    self.left.retain(|left| *left != id);
    self.hidden.remove(&id);
    self.taken_back.remove(&id);
    self.unknown.remove(&id);
    self.open.remove(&id);
    self.unsent.remove(&id);
    self.changing_in_no_box.remove(&id);
  }

  pub fn begin(&mut self) {
    self.beginning += 1;
  }

  pub fn has_begun(&mut self, id: ChatId, chat: &OpenChat) -> ToDelete {
    self.hidden.insert(id);
    self.open.insert(id, chat.clone());
    self.begins_no_more()
  }

  /// Only once the next runner has told which chats there are.
  pub fn was_lost(&mut self, project: String) -> ToDelete {
    self.projects_of_the_lost.push(project);
    self.begins_no_more()
  }

  pub fn begins_no_more(&mut self) -> ToDelete {
    self.beginning -= 1;
    let mut nobodys = BTreeSet::new();
    // Until then an unknown one can be that of another message.
    if self.beginning == 0 {
      let mut projects = mem::take(&mut self.projects_of_the_lost);
      nobodys = mem::take(&mut self.unknown);
      nobodys.retain(|id| {
        let shown = self
          .all
          .get(id)
          .filter(|shown| !self.hidden.contains(id) && is_empty(shown));
        let at = shown.and_then(|shown| projects.iter().position(|project| *project == shown.chat.project));
        at.map(|at| projects.swap_remove(at)).is_some()
      });
      self.taken_back.extend(&nobodys);
    }
    self.arrange();
    nobodys
  }

  /// As one that was left: the person can be elsewhere by now.
  pub fn has_begun_from(&mut self, begun: Listed, known: &Known) -> OpenChat {
    let id = begun.id;
    // What the runner has told of it meanwhile is newer.
    if !self.all.contains_key(&id) {
      self.put(Shown {
        chat: begun,
        commands: 0,
      });
    }
    self.unknown.remove(&id);
    self.arrange();
    if !self.open.contains_key(&id) {
      self.left.push_back(id);
    }
    self.chat(id, known)
  }

  pub fn begins_another(&mut self, known: &Known) {
    self.new = OpenChat::new(Arc::downgrade(&known.0), None);
  }

  pub fn is_taken(&mut self, id: ChatId) {
    self.hidden.remove(&id);
    self.arrange();
  }

  /// Not if the person has written in another new chat meanwhile: there is only one, and nothing of either may be lost.
  pub fn take_back(&mut self, chat: &OpenChat) -> bool {
    let is_free = !self.new.sending.get_untracked() && self.new.draft.is_empty();
    if is_free {
      self.new = chat.clone();
    }
    is_free
  }

  pub fn is_new_again(&mut self, id: ChatId) {
    self.open.remove(&id);
    self.left.retain(|left| *left != id);
    self.hidden.remove(&id);
    self.taken_back.insert(id);
  }

  pub fn taken_back(&self) -> BTreeSet<ChatId> {
    self.taken_back.clone()
  }

  pub fn were_taken_back(&mut self, chats: BTreeSet<ChatId>) {
    self.taken_back.extend(chats);
  }

  /// Another window may have shown it meanwhile. If somebody has written in it there, it stays.
  pub fn still_to_delete(&mut self) -> ToDelete {
    self
      .taken_back
      .retain(|id| self.all.get(id).is_some_and(|shown| is_empty(shown)));
    self.arrange();
    self.taken_back()
  }

  pub fn unsent(&self) -> Unsent {
    let open = self.open.iter();
    let open = open.map(|(id, chat)| (*id, chat.written()));
    let kept = self.unsent.iter().map(|(id, left)| (*id, left.written()));
    let begun = open.chain(kept).filter(|(_, written)| !written.text.is_empty());
    let mut changing = self.changing_in_no_box.clone();
    for (id, chat) in &self.open {
      changing.entry(*id).or_default().extend(chat.changing_from_the_lowest());
    }
    changing.retain(|_, own| !own.is_empty());
    let in_new = self.new.written();
    Unsent {
      project_of_new: self.new.project.get_untracked().filter(|_| !in_new.text.is_empty()),
      in_new,
      servers_of_new: Marked::default(),
      in_begun: begun.collect(),
      changing,
    }
  }

  pub fn put_unsent(
    &mut self,
    texts: BTreeMap<ChatId, Written>,
    changing: BTreeMap<ChatId, Vec<Changing>>,
  ) -> OpenChat {
    let is_there = |id: &ChatId| self.all.contains_key(id);
    self.changing_in_no_box = changing.into_iter().filter(|(id, _)| is_there(id)).collect();
    let texts = texts.into_iter().filter(|(id, _)| is_there(id));
    self.unsent = texts.map(|(id, written)| (id, Left::before(written.text))).collect();
    self.new.clone()
  }
}
