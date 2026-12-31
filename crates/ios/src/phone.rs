use std::collections::BTreeMap;
use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_link::approval::Mode;

use crate::made_up::{Answered, Ask, Broke, Chat, Choice, Entry, NO_RELAY, Photo, State, World};
use crate::stubs::Stub;

/// How the iPhone gets to a [`Phone`] and loses it again.
#[derive(Clone)]
pub struct Connection(Arc<Connecting>);

pub struct Connecting {
  pub phone: Signal<Option<Phone>>,
  pub line: Signal<String>,
  pub holds: Signal<usize>,
  pub tries: Signal<Attempt>,
  pub refused: Signal<Option<Refusal>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attempt {
  pub relay: String,
  pub code: String,
  pub is_typed: bool,
}

impl Attempt {
  pub fn is_of(&self, line: &str) -> bool {
    let (relay, code) = parts(line);
    self.is_typed && self.relay == relay && self.code == code
  }
}

fn parts(line: &str) -> (&str, &str) {
  let line = line.trim();
  line.rsplit_once('/').unwrap_or((line, ""))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
  Code,
  Relay(String),
}

impl Default for Connection {
  fn default() -> Self {
    Self::new()
  }
}

impl PartialEq for Connection {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl std::ops::Deref for Connection {
  type Target = Connecting;

  fn deref(&self) -> &Connecting {
    &self.0
  }
}

impl Connection {
  pub fn new() -> Self {
    Self(Arc::new(Connecting {
      phone: Signal::new(None),
      line: Signal::new(String::new()),
      holds: Signal::new(0),
      tries: Signal::new(Attempt::default()),
      refused: Signal::new(None),
    }))
  }

  pub fn connects(&self, world: World) -> Phone {
    let phone = Phone::new(self.clone(), world);
    self.phone.set(Some(phone.clone()));
    phone
  }

  pub fn disconnects(&self) {
    Stub::Disconnect.stands_in();
    self.line.set(String::new());
    self.refused.set(None);
    self.phone.set(None);
  }

  pub fn takes_typed(&self) {
    Stub::TypedCode.stands_in();
    let line = self.line.get_untracked();
    let (relay, code) = parts(&line);
    self.refused.set(None);
    self.tries.set(Attempt {
      relay: relay.to_owned(),
      code: code.to_owned(),
      is_typed: true,
    });
  }

  pub fn takes_scanned(&self, code: &str) {
    Stub::Scan.stands_in();
    self.refused.set(None);
    self.tries.set(Attempt {
      relay: World::read().relay,
      code: code.to_owned(),
      is_typed: false,
    });
  }

  pub fn finishes(&self) -> Result<(), Refusal> {
    Stub::Connect.stands_in();
    let Attempt { relay, code, .. } = self.tries.get_untracked();
    if relay != World::read().relay || code == NO_RELAY {
      return Err(Refusal::Relay(relay));
    }
    let world = World::of(&code).ok_or(Refusal::Code)?;
    self.connects(world).is_loaded.set(false);
    Ok(())
  }
}

/// All that the screens share. Made-up: a runner takes its place.
#[derive(Clone)]
pub struct Phone(Arc<Shared>);

pub struct Shared {
  pub world: World,
  pub connection: Connection,
  pub is_loaded: Signal<bool>,
  pub tells: Signal<bool>,
  pub asks_the_face: Signal<bool>,
  offline_by_computer: BTreeMap<String, Signal<Option<String>>>,
  live_by_chat: BTreeMap<String, Live>,
}

pub struct Live {
  pub title: Signal<String>,
  pub is_listed: Signal<bool>,
  pub is_archived: Signal<bool>,
  pub answered: Signal<usize>,
  pub works: Signal<bool>,
  pub talk: Signal<Vec<Entry>>,
  pub waiting: Signal<Vec<Waiting>>,
  pub choice: Signal<Choice>,
  pub mode: Signal<Mode>,
  pub draft: Draft,
}

/// Not sent yet, and still there when the chat is opened again.
#[derive(Clone)]
pub struct Draft {
  pub text: Signal<String>,
  pub pictures: Signal<Vec<Photo>>,
  pub changes: Signal<Option<Changes>>,
}

/// Which message the draft takes the place of, by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changes {
  Waiting(usize),
  Unread(usize),
  /// All after it goes.
  Read(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
  pub text: String,
  pub pictures: Vec<Photo>,
  pub agent: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
  WantsCommand,
  WantsChange,
  HasQuestion,
  HasPlan,
  AtWork,
  Stopped,
  Broke,
  Answered,
  Quiet,
}

impl Now {
  pub fn needs_the_person(self) -> bool {
    matches!(
      self,
      Self::WantsCommand | Self::WantsChange | Self::HasQuestion | Self::HasPlan
    )
  }
}

impl PartialEq for Phone {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.0, &other.0)
  }
}

impl std::ops::Deref for Phone {
  type Target = Shared;

  fn deref(&self) -> &Shared {
    &self.0
  }
}

impl Phone {
  fn new(connection: Connection, world: World) -> Self {
    Stub::World.stands_in();
    let computers = world.computers.iter();
    let offline_by_computer =
      computers.map(|computer| (computer.name.clone(), Signal::new(computer.offline_since.clone())));
    let chats = world.projects.iter().flat_map(|project| &project.chats);
    Self(Arc::new(Shared {
      offline_by_computer: offline_by_computer.collect(),
      live_by_chat: chats.map(|chat| (chat.id.clone(), Live::of(&world, chat))).collect(),
      connection,
      is_loaded: Signal::new(true),
      tells: Signal::new(true),
      asks_the_face: Signal::new(true),
      world,
    }))
  }
}

impl Live {
  fn of(world: &World, chat: &Chat) -> Self {
    let used = world.used_last.iter().find(|used| used.agent == chat.agent);
    let choice = Choice {
      model: chat.model.clone(),
      ..used
        .cloned()
        .unwrap_or_else(|| Choice::first_of(world.agent(&chat.agent)))
    };
    Self {
      title: Signal::new(chat.title.clone()),
      is_listed: Signal::new(!chat.is_new),
      is_archived: Signal::new(chat.is_archived),
      answered: Signal::new(0),
      works: Signal::new(chat.state == State::AtWork),
      talk: Signal::new(chat.talk.clone()),
      waiting: Signal::new(Vec::new()),
      choice: Signal::new(choice),
      mode: Signal::new(Mode::default()),
      draft: Draft {
        text: Signal::new(String::new()),
        pictures: Signal::new(Vec::new()),
        changes: Signal::new(None),
      },
    }
  }

  pub fn begins_to_change(&self, which: Changes) {
    let of_the_talk = |number: usize| {
      self.talk.with_untracked(|talk| match &talk[number] {
        Entry::Yours { yours, pictures, .. } => (yours.clone(), pictures.clone()),
        _ => Default::default(),
      })
    };
    let (text, pictures) = match which {
      Changes::Waiting(number) => self
        .waiting
        .with_untracked(|waiting| (waiting[number].text.clone(), waiting[number].pictures.clone())),
      Changes::Unread(number) | Changes::Read(number) => of_the_talk(number),
    };
    self.draft.changes.set(Some(which));
    self.draft.text.set(text);
    self.draft.pictures.set(pictures);
  }

  pub fn stops_changing(&self) {
    self.draft.changes.set(None);
    self.draft.text.set(String::new());
    self.draft.pictures.set(Vec::new());
  }

  /// Does nothing if nothing is written.
  pub fn sends(&self) {
    let Draft {
      text,
      pictures,
      changes,
    } = &self.draft;
    let (text, pictures) = (text.get_untracked().trim().to_owned(), pictures.get_untracked());
    if text.is_empty() && pictures.is_empty() {
      return;
    }
    Stub::Send.stands_in();
    let own = |is_unread| Entry::Yours {
      yours: text.clone(),
      pictures: pictures.clone(),
      is_unread,
    };
    let waits = || Waiting {
      text: text.clone(),
      pictures: pictures.clone(),
      agent: self.choice.get_untracked().agent,
    };
    match changes.get_untracked() {
      Some(Changes::Waiting(number)) => self.waiting.update(|waiting| waiting[number] = waits()),
      Some(Changes::Unread(number)) => self.talk.update(|talk| talk[number] = own(true)),
      Some(Changes::Read(number)) => {
        self.talk.update(|talk| {
          talk.truncate(number);
          talk.push(own(false));
        });
        self.works.set(true);
      }
      None if self.works.get_untracked() => self.waiting.update(|waiting| waiting.push(waits())),
      None => {
        self.talk.update(|talk| {
          talk.retain(|entry| !matches!(entry, Entry::Broke { .. } | Entry::AtWork { .. }));
          talk.push(own(false));
        });
        self.works.set(true);
      }
    }
    self.is_archived.set(false);
    self.stops_changing();
  }

  /// Even at work, for the agent has nothing to do before it.
  pub fn begins_with_the_draft(&self) {
    let Draft { text, pictures, .. } = &self.draft;
    let first = Entry::Yours {
      yours: text.get_untracked().trim().to_owned(),
      pictures: pictures.get_untracked(),
      is_unread: false,
    };
    self.talk.update(|talk| {
      talk.retain(|entry| !matches!(entry, Entry::Yours { .. }));
      talk.insert(0, first);
    });
    self.stops_changing();
  }

  /// The numbers of those behind it change, so none of them can go on being changed.
  pub fn leaves_out(&self, number: usize) -> Option<Waiting> {
    if let Some(Changes::Waiting(_)) = self.draft.changes.get_untracked() {
      self.stops_changing();
    }
    let mut left_out = None;
    self.waiting.update(|waiting| left_out = Some(waiting.remove(number)));
    left_out
  }

  pub fn takes_back(&self, unread: usize) {
    if let Some(Changes::Unread(_)) = self.draft.changes.get_untracked() {
      self.stops_changing();
    }
    self.talk.update(|talk| {
      talk.remove(unread);
    });
  }

  pub fn steers(&self, number: usize) {
    if let Some(Waiting { text, pictures, .. }) = self.leaves_out(number) {
      self.talk.update(|talk| {
        talk.push(Entry::Yours {
          yours: text,
          pictures,
          is_unread: true,
        });
      });
    }
  }

  pub fn is_broken_off(&self) -> Option<Broke> {
    let last = self.talk.with(|talk| talk.last().cloned());
    match last {
      Some(Entry::Broke { broke }) if !self.works.get() => Some(broke),
      _ => None,
    }
  }
}

impl Shared {
  #[track_caller]
  pub fn live(&self, chat: &str) -> &Live {
    &self.live_by_chat[chat]
  }

  /// Says why the name was refused. An empty one changes nothing.
  pub fn rename(&self, chat: &str, name: &str) -> Result<(), String> {
    let (name, refuses) = (name.trim(), &self.world.refuses_names);
    if name.chars().count() > refuses.longer_than {
      return Err(refuses.says.clone());
    }
    if !name.is_empty() {
      self.live(chat).title.set(name.to_owned());
    }
    Ok(())
  }

  pub fn now(&self, chat: &Chat) -> Now {
    let live = self.live(&chat.id);
    let answered = live.answered.get();
    if live.works.get() {
      return match chat.asks.get(answered) {
        Some(Ask::Command { .. }) => Now::WantsCommand,
        Some(Ask::Change { .. }) => Now::WantsChange,
        Some(Ask::Questions(_)) => Now::HasQuestion,
        Some(Ask::Plan { .. }) => Now::HasPlan,
        None => Now::AtWork,
      };
    }
    match (live.is_broken_off(), chat.state) {
      (Some(Broke::Stopped), _) => Now::Stopped,
      (Some(_), _) => Now::Broke,
      (None, State::Answered) => Now::Answered,
      (None, State::AtWork | State::Quiet) => Now::Quiet,
    }
  }

  #[track_caller]
  pub fn offline_since(&self, computer: &str) -> Option<String> {
    self.offline_by_computer[computer].get()
  }

  pub fn finds(&self, computer: &str) {
    Stub::TryAgain.stands_in();
    self.offline_by_computer[computer].set(None);
  }

  pub fn answers(&self, chat: &Chat, answers: Option<Vec<Answered>>) {
    let live = self.live(&chat.id);
    let is_the_last = live.answered.get_untracked() + 1 == chat.asks.len();
    live.talk.update(|talk| {
      talk.extend(answers.map(|answers| Entry::Answers { answers }));
      if is_the_last {
        talk.extend(chat.then.iter().cloned());
      }
    });
    live.answered.update(|answered| *answered += 1);
  }

  /// Whatever it asked is settled with it.
  pub fn stops(&self, chat: &Chat) {
    Stub::Stop.stands_in();
    let live = self.live(&chat.id);
    live.answered.set(chat.asks.len());
    live.works.set(false);
    live
      .talk
      .update(|talk| talk.push(Entry::Broke { broke: Broke::Stopped }));
  }

  pub fn goes_on(&self, chat: &Chat) {
    Stub::GoOn.stands_in();
    let live = self.live(&chat.id);
    live.talk.update(|talk| {
      talk.pop();
      if !talk.iter().any(|entry| matches!(entry, Entry::AtWork { .. })) {
        talk.extend(chat.then.iter().cloned());
      }
    });
    live.works.set(true);
  }

  /// No computer of a project without one that is online can begin a chat.
  pub fn first_online(&self, project: &str) -> Option<String> {
    let folders = self.world.project(project).into_iter().flat_map(|project| &project.on);
    let mut computers = folders.map(|folder| &folder.computer);
    computers
      .find(|computer| self.offline_since(computer).is_none())
      .cloned()
  }
}
