use std::collections::BTreeMap;
use std::sync::Arc;

use lurq::core::Signal;

use crate::made_up::{Ask, Chat, State, World};
use crate::stubs::Stub;

/// All that the screens share. Made-up: a runner takes its place.
#[derive(Clone)]
pub struct Phone(Arc<Shared>);

pub struct Shared {
  pub world: World,
  pub is_connected: Signal<bool>,
  live_by_chat: BTreeMap<String, Live>,
}

pub struct Live {
  pub title: Signal<String>,
  pub is_listed: Signal<bool>,
  pub is_archived: Signal<bool>,
  pub answered: Signal<usize>,
  pub works: Signal<bool>,
  pub sent: Signal<Vec<Sent>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sent {
  pub text: String,
  pub has_picture: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
  WantsCommand,
  WantsChange,
  HasQuestion,
  HasPlan,
  AtWork,
  Stopped,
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

impl Default for Phone {
  fn default() -> Self {
    Self::new()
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
  pub fn new() -> Self {
    Stub::World.stands_in();
    let world = World::read();
    let chats = world.projects.iter().flat_map(|project| &project.chats);
    let live = |chat: &Chat| Live {
      title: Signal::new(chat.title.clone()),
      is_listed: Signal::new(!chat.is_new),
      is_archived: Signal::new(false),
      answered: Signal::new(0),
      works: Signal::new(chat.state == State::AtWork),
      sent: Signal::new(Vec::new()),
    };
    Self(Arc::new(Shared {
      live_by_chat: chats.map(|chat| (chat.id.clone(), live(chat))).collect(),
      is_connected: Signal::new(false),
      world,
    }))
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
    match (chat.asks.get(live.answered.get()), live.works.get(), chat.state) {
      (_, false, State::AtWork) => Now::Stopped,
      (Some(Ask::Command { .. }), ..) => Now::WantsCommand,
      (Some(Ask::Change { .. }), ..) => Now::WantsChange,
      (Some(Ask::Question { .. }), ..) => Now::HasQuestion,
      (Some(Ask::Plan { .. }), ..) => Now::HasPlan,
      (None, true, _) => Now::AtWork,
      (None, false, State::Answered) => Now::Answered,
      (None, false, State::Quiet) => Now::Quiet,
    }
  }
}
