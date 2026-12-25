use std::collections::HashMap;
use std::sync::Arc;

use lurq::core::Memo;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Shown;
use simpleharness_link::settings::Settings;
use simpleharness_ui::rows::Mark;

use crate::apart::Apart;
use crate::known::Known;

pub type Files = Memo<Arc<Filed>>;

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

pub fn most_urgent<'c>(known: &Known, chats: impl Iterator<Item = &'c Arc<Shown>>) -> Option<Mark> {
  // A memo follows only what its first run has read, and that may have had no chat to ask `mark` about.
  known.is_away();
  known.remembered().seen.with(|_| ());
  chats.filter_map(|shown| known.mark(shown)).min()
}
