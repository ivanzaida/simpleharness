use std::collections::{BTreeMap, BTreeSet};
use std::iter::once;
use std::mem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use lurq::core::Effect;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use simpleharness_link::chat::{ChatId, Listed, Now};
use simpleharness_link::messages::{Ask, BehindCommand, With};
use simpleharness_ui::signals::set;
use tokio::sync::Notify;
use tokio_util::task::AbortOnDropHandle;

use crate::known::changing::Changing;
use crate::known::chats::{Marked, Unsent};
use crate::known::connection::{No, asking};
use crate::known::{Inner, Known, OfProject, Seen, WindowPlace, accounts, chats, lock};
use crate::place::{KeptTabs, Page, Place, Tabs};

const PAUSE: Duration = Duration::from_secs(1);
/// The runner takes no more than this.
const ROOM: usize = 64 * 1024;
const CHATS_WITH_TABS: usize = 50;
const USED: usize = 50;
const USED_SKILLS: usize = 20;

#[derive(Default)]
pub struct Saver {
  changed: Arc<Notify>,
  saved: Arc<tokio::sync::Mutex<Kept>>,
  is_leaving: AtomicBool,
  saving: Mutex<Option<AbortOnDropHandle<()>>>,
}

/// What cannot be read of it counts as none, and the rest still counts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
  #[serde(deserialize_with = "or_none")]
  page: Option<Place>,
  #[serde(deserialize_with = "or_none")]
  sidebar: Option<bool>,
  #[serde(deserialize_with = "or_none")]
  details: Option<bool>,
  #[serde(deserialize_with = "or_none")]
  tabs: BTreeMap<ChatId, Tabs>,
  #[serde(deserialize_with = "or_none")]
  tabs_new: Tabs,
  #[serde(deserialize_with = "or_none")]
  window: Option<WindowPlace>,
  #[serde(deserialize_with = "or_none")]
  seen: Option<Seen>,
  #[serde(deserialize_with = "or_none")]
  folded: BTreeSet<String>,
  /// The last one comes first.
  #[serde(deserialize_with = "or_none")]
  used: Vec<With>,
  #[serde(deserialize_with = "or_none")]
  skills_used: Vec<String>,
  #[serde(deserialize_with = "or_none")]
  typed: BTreeMap<String, Vec<String>>,
  #[serde(deserialize_with = "or_none")]
  unsent: BTreeMap<ChatId, String>,
  #[serde(deserialize_with = "or_none")]
  unsent_new: String,
  #[serde(deserialize_with = "or_none")]
  unsent_new_in: Option<String>,
  #[serde(deserialize_with = "or_none")]
  unsent_new_servers: Marked,
  #[serde(deserialize_with = "or_none")]
  changing: BTreeMap<ChatId, Vec<Changing>>,
  #[serde(deserialize_with = "or_none")]
  tried: BTreeSet<String>,
  #[serde(deserialize_with = "or_none")]
  taken_back: BTreeSet<ChatId>,
  /// Here, for what a draft starts can become known later than its text.
  #[serde(skip)]
  behind_commands: Vec<BehindCommand>,
}

enum Longest {
  InChat(ChatId),
  Changed(ChatId),
  New,
}

fn or_none<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(from: D) -> Result<T, D::Error> {
  let value = Value::deserialize(from)?;
  Ok(T::deserialize(value).unwrap_or_default())
}

impl Kept {
  pub fn read(value: Value) -> Self {
    Self::deserialize(value).unwrap_or_default()
  }

  pub fn tried(&self) -> BTreeSet<String> {
    self.tried.clone()
  }

  pub fn taken_back(&self) -> BTreeSet<ChatId> {
    self.taken_back.clone()
  }

  fn of(known: &Known) -> Self {
    let Known(inner) = known;
    let remembered = &inner.remembered;
    let unsent = chats::unsent(known);
    let chats = inner.chats.get_untracked();
    let there: BTreeSet<ChatId> = chats.iter().map(|shown| shown.chat.id).collect();
    let mut seen = Seen::clone(&remembered.seen.get_untracked());
    let all_before = seen.all_before;
    seen.chats.retain(|id, seen| *seen > all_before && there.contains(id));
    seen.missed.retain(|id, _| there.contains(id));
    let (new, mut tabs) = (
      chats::new_chat(known),
      KeptTabs::clone(&inner.side.kept().get_untracked()),
    );
    for (identity, number) in chats::numbers_by_identity(known) {
      if let Some(own) = tabs.of_new_chats.remove(&identity) {
        tabs.of_chats.insert(number, own);
      }
    }
    tabs.of_chats.retain(|id, _| there.contains(id));
    let behind = |text: String| {
      move |OfProject { project, words }: &OfProject| BehindCommand {
        text: text.clone(),
        project: project.clone(),
        words: words.clone(),
      }
    };
    let mut behind_commands = Vec::new();
    let in_new = unsent.in_new.behind_commands.iter();
    behind_commands.extend(in_new.map(behind("/unsent_new".into())));
    for (id, written) in &unsent.in_begun {
      let own = written.behind_commands.iter();
      behind_commands.extend(own.map(behind(format!("/unsent/{id}"))));
    }
    for (id, all) in &unsent.changing {
      for (at, changing) in all.iter().enumerate() {
        let own = changing.behind_command().into_iter();
        behind_commands.extend(own.map(behind(format!("/changing/{id}/{at}/text"))));
      }
    }
    let in_begun = unsent.in_begun.into_iter().map(|(id, written)| (id, written.text));
    Self {
      behind_commands,
      page: Some(inner.places.now().get_untracked()),
      sidebar: Some(inner.side.sidebar().get_untracked()),
      details: Some(inner.side.details().get_untracked()),
      tabs: tabs.of_chats,
      tabs_new: tabs.of_new_chats.remove(&new.identity).unwrap_or_default(),
      window: remembered.window.get_untracked(),
      seen: Some(seen),
      folded: BTreeSet::clone(&remembered.folded.get_untracked()),
      used: remembered.used.get_untracked().to_vec(),
      skills_used: remembered.files_of_skills_used.get_untracked().to_vec(),
      typed: BTreeMap::clone(&remembered.typed.get_untracked()),
      unsent: in_begun.collect(),
      unsent_new: unsent.in_new.text,
      unsent_new_in: unsent.project_of_new,
      unsent_new_servers: unsent.servers_of_new,
      changing: unsent.changing,
      tried: accounts::tried(known),
      taken_back: chats::taken_back(known),
    }
  }

  fn within(mut self, room: usize) -> Value {
    loop {
      let value = serde_json::to_value(&self).expect("there is nothing in it but texts, numbers and lists");
      let length = value.to_string().len();
      if length < room || !self.leave_out(length - room + 1) {
        return value;
      }
    }
  }

  fn length_of_tabs(&self) -> usize {
    let length = |tabs: &BTreeMap<ChatId, Tabs>, of_new: &Tabs| json!([tabs, of_new]).to_string().len();
    // An empty pane that is open is written with a letter less than one that is closed.
    length(&self.tabs, &self.tabs_new).saturating_sub(length(&BTreeMap::new(), &Tabs::default()))
  }

  fn leave_out_a_tab(&mut self) -> bool {
    self.tabs.pop_first().is_some() || mem::take(&mut self.tabs_new) != Tabs::default()
  }

  fn leave_out(&mut self, too_much: usize) -> bool {
    // They are opened again with a click, while what was written is gone. If they are not enough, it is no use without them.
    if self.tabs.len() > CHATS_WITH_TABS || self.length_of_tabs() >= too_much {
      return self.leave_out_a_tab();
    }
    let unsent = self.unsent.iter().map(|(id, text)| (text.len(), Longest::InChat(*id)));
    let changing = self.changing.iter().map(|(id, all)| {
      let length = all.iter().map(Changing::length).sum();
      (length, Longest::Changed(*id))
    });
    let new = once((self.unsent_new.len(), Longest::New));
    let longest = unsent.chain(changing).chain(new).max_by_key(|(length, _)| *length);
    if let Some((_, longest)) = longest.filter(|(length, _)| *length > 0) {
      match longest {
        Longest::InChat(id) => drop(self.unsent.remove(&id)),
        Longest::Changed(id) => drop(self.changing.remove(&id)),
        Longest::New => self.unsent_new.clear(),
      }
      return true;
    }
    if let Some(seen) = &mut self.seen
      && !seen.chats.is_empty()
    {
      let mut times: Vec<u64> = seen.chats.values().copied().collect();
      times.sort_unstable();
      seen.all_before = times[times.len() / 8];
      let all_before = seen.all_before;
      seen.chats.retain(|_, seen| *seen > all_before);
      return true;
    }
    self.leave_out_a_tab()
      || self.used.pop().is_some()
      || self.skills_used.pop().is_some()
      || self.typed.pop_first().is_some()
      || self.folded.pop_first().is_some()
  }
}

/// Before anybody sees the page.
pub fn begin(known: &Known, kept: Kept) {
  let Known(inner) = known;
  let remembered = &inner.remembered;
  let read = kept.clone();
  // The window can have been moved before the runner was there.
  if kept.window.is_some() && remembered.window.with_untracked(Option::is_none) {
    remembered.window.set(kept.window);
  }
  // With nothing remembered, what there is was seen: else every chat would have a dot.
  let last_changed = || {
    let chats = inner.chats.get_untracked();
    chats.iter().map(|shown| shown.chat.changed).max()
  };
  let seen = kept.seen.unwrap_or_else(|| Seen {
    all_before: last_changed().unwrap_or_default(),
    ..Seen::default()
  });
  set(&remembered.seen, Arc::new(seen));
  set(&remembered.folded, Arc::new(kept.folded));
  set(&remembered.used, kept.used.into());
  set(&remembered.files_of_skills_used, kept.skills_used.into());
  set(&remembered.typed, Arc::new(kept.typed));
  let unsent = Unsent {
    in_new: kept.unsent_new.into(),
    project_of_new: kept.unsent_new_in,
    servers_of_new: kept.unsent_new_servers,
    in_begun: kept.unsent.into_iter().map(|(id, text)| (id, text.into())).collect(),
    changing: kept.changing,
  };
  chats::write_unsent(known, unsent);

  let is_there = |page: &Place| is_there(known, page);
  if let Some(page) = kept.page.filter(is_there) {
    inner.places.becomes(&Place::NewChat { project: None }, &page);
  }
  // The page of the first project can have a draft of another one.
  chats::show_again(known);
  set(inner.side.sidebar(), kept.sidebar.unwrap_or(true));
  set(inner.side.details(), kept.details.unwrap_or(true));
  let tabs = KeptTabs {
    of_chats: kept.tabs,
    of_new_chats: [(chats::new_chat(known).identity, kept.tabs_new)].into(),
  };
  inner.side.put(inner.shown.get_untracked().here(), tabs);
  set(&remembered.is_read, true);

  let saver = &inner.line.saver;
  if let Ok(mut saved) = saver.saved.try_lock() {
    *saved = read;
  }
  lock(&inner.rules).push(watch(known));
  let saving = inner.runtime.spawn(keep_saving(known, saver.changed.clone()));
  *lock(&saver.saving) = Some(AbortOnDropHandle::new(saving));
}

pub fn is_there(known: &Known, page: &Place) -> bool {
  let settings = known.0.settings.get_untracked();
  let has_project = |folder: &str| settings.project(folder).is_some();
  match page {
    Place::Chat(id) => known.0.chats.with_untracked(|chats| {
      let own = chats.iter().find(|shown| shown.chat.id == *id);
      own.is_some_and(|own| has_project(&own.chat.project))
    }),
    Place::NewChat { project } => project.as_deref().is_none_or(has_project),
    Place::Settings(Page::Project(project)) => has_project(project),
    Place::Settings(Page::General | Page::Agents | Page::Usage | Page::Servers) => true,
    Place::Settings(Page::Devices) => known.elsewhere().is_none(),
  }
}

/// For what no signal shows. What is in a signal is noticed by itself.
pub fn changed(known: &Known) {
  let saver = &known.0.line.saver;
  if saver.is_leaving.load(Ordering::Relaxed) {
    known.spawn(save_now(Arc::downgrade(&known.0)));
  } else {
    saver.changed.notify_one();
  }
}

fn watch(known: &Known) -> Effect {
  let known = Arc::downgrade(&known.0);
  Effect::new(move || {
    let Some(inner) = known.upgrade() else {
      return;
    };
    inner.places.now().with(|_| ());
    inner.side.sidebar().get();
    inner.side.details().get();
    inner.side.kept().with(|_| ());
    let remembered = &inner.remembered;
    remembered.window.get();
    remembered.seen.with(|_| ());
    remembered.folded.with(|_| ());
    remembered.used.with(|_| ());
    remembered.files_of_skills_used.with(|_| ());
    remembered.typed.with(|_| ());
    let shown = inner.shown.get();
    shown.draft.text.with(|_| ());
    shown.chosen_servers.with(|_| ());
    shown.in_box().text.with(|_| ());
    inner.line.saver.changed.notify_one();
  })
}

fn keep_saving(known: &Known, changed: Arc<Notify>) -> impl Future<Output = ()> + Send + use<> {
  let clock = known.0.clock.clone();
  let known = Arc::downgrade(&known.0);
  async move {
    loop {
      changed.notified().await;
      clock.gather().await;
      save_now(known.clone()).await;
      clock.after(PAUSE).await;
    }
  }
}

pub async fn save(known: &Known) {
  known.0.line.saver.is_leaving.store(true, Ordering::Relaxed);
  save_now(Arc::downgrade(&known.0)).await;
}

async fn save_now(known: Weak<Inner>) {
  let Some(saved) = known.upgrade().map(|inner| inner.line.saver.saved.clone()) else {
    return;
  };
  // One after the other, or the older one could come last.
  let mut saved = saved.lock().await;
  let Some(known) = known.upgrade().map(Known) else {
    return;
  };
  // What another computer remembers is how the windows there were left.
  if !known.0.remembered.is_read.get_untracked() || known.elsewhere().is_some() {
    return;
  }
  chats::ask_what_may_be_started(&known);
  let kept = Kept::of(&known);
  if *saved == kept {
    return;
  }
  let remember = Ask::Remember {
    value: kept.clone().within(ROOM),
    behind_commands: kept.behind_commands.clone(),
  };
  let asked = asking(&known, remember);
  drop(known);
  match asked.await {
    Ok(_) => *saved = kept,
    Err(No::Lost(_)) => {}
    Err(no) => tracing::warn!("what is remembered was not saved: {}", no.refusal().told),
  }
}

pub fn sees(known: &Known, chat: &Listed) {
  let seen = &known.0.remembered.seen;
  // A turn that breaks off with its runner leaves `changed` as it was, and nobody has seen that end yet.
  let so_far = match chat.now {
    Now::Idle => chat.changed,
    Now::Working | Now::Waiting => chat.changed.saturating_sub(1),
  };
  let is_older = |seen: &Arc<Seen>| seen.chats.get(&chat.id).is_none_or(|seen| *seen < so_far);
  if seen.with_untracked(is_older) {
    seen.update(|seen| {
      let own = Arc::make_mut(seen).chats.entry(chat.id).or_default();
      *own = so_far.max(*own);
    });
  }
  if let Some(missed) = chat.missed
    && seen.with_untracked(|seen| !seen.knows_what_was_missed(chat))
  {
    seen.update(|seen| _ = Arc::make_mut(seen).missed.insert(chat.id, missed));
  }
}

pub fn uses(known: &Known, with: With) {
  let with = known.with_default(with);
  known.0.remembered.used.update(|used| {
    let is_other = |other: &&With| (&other.account, &other.model) != (&with.account, &with.model);
    let others = used.iter().filter(is_other).cloned();
    *used = [with.clone()].into_iter().chain(others).take(USED).collect();
  });
}

pub fn uses_skill(known: &Known, file: String) {
  known.0.remembered.files_of_skills_used.update(|used| {
    let others = used.iter().filter(|other| **other != file).cloned();
    *used = [file.clone()].into_iter().chain(others).take(USED_SKILLS).collect();
  });
}
