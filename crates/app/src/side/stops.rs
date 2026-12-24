use std::collections::BTreeMap;
use std::sync::Arc;

use lurq::core::{Ref, Signal};
use simpleharness_link::messages::Ask;
use simpleharness_ui::pane::{Item, Refused};
use simpleharness_ui::step::State;

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::Key;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Work {
  Helper(u32),
  Task(u32),
}

#[derive(Clone)]
struct Stop {
  /// A helper can be given more to do, and a runner that has begun anew counts its tasks from 1 again.
  since: u64,
  refused: Option<Arc<str>>,
}

/// One that the runner has taken stays, for the news that the work is over can come later.
#[derive(Clone, Default)]
pub struct Stops(BTreeMap<Work, Stop>);

impl Stops {
  pub fn of(chat: &OpenChat) -> Signal<Self> {
    chat.own(Key::Entry(0))
  }

  fn stop(&self, work: Work, state: State) -> Option<&Stop> {
    let State::Running { since: now } = state else {
      return None;
    };
    self.0.get(&work).filter(|stop| stop.since == now)
  }

  pub fn is_on_its_way(&self, work: Work, state: State) -> bool {
    self.stop(work, state).is_some_and(|stop| stop.refused.is_none())
  }

  pub fn refused(&self, work: Work, state: State) -> Option<Arc<str>> {
    self.stop(work, state)?.refused.clone()
  }
}

pub fn stop(desk: &Desk, chat: &OpenChat, work: Work, state: State) {
  let (State::Running { since }, Some(number)) = (state, chat.number.get_untracked()) else {
    return;
  };
  let stops = Stops::of(chat);
  if desk.known.is_away() || stops.with_untracked(|stops| stops.is_on_its_way(work, state)) {
    return;
  }
  let says = move |refused| {
    stops.update(|stops| {
      stops.0.insert(work, Stop { since, refused });
    });
  };
  says(None);
  let ask = match work {
    Work::Helper(helper) => Ask::StopHelper { chat: number, helper },
    Work::Task(task) => Ask::StopTask { chat: number, task },
  };
  let known = desk.known.clone();
  desk.spawn(async move {
    if let Err(refusal) = known.ask(ask).await {
      says(Some(refusal.told.sentence.into()));
    }
  });
}

#[derive(Clone, PartialEq)]
pub struct Rows<T> {
  pub shown: Arc<[T]>,
  pub refused: Refused<u32>,
}

pub fn place(state: State) -> u8 {
  match state {
    State::Running { .. } => 0,
    State::Failed { .. } => 1,
    State::Done { .. } | State::Stopped { .. } => 2,
  }
}

/// While nobody has chosen, the one that was shown first stays, wherever it stands by now and also if it is gone.
pub fn chosen<T: Item<Key = u32>>(first: &Ref<Option<u32>>, wanted: Option<u32>, rows: &[T]) -> Option<u32> {
  if wanted.is_some() {
    first.set(None);
    return wanted;
  }
  let shown = first.get().or_else(|| rows.first().map(Item::key));
  first.set(shown);
  shown
}
