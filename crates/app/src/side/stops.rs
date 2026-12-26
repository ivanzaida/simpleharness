use std::collections::BTreeMap;
use std::sync::Arc;

use lurq::core::{Ref, Signal};
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Ask;
use simpleharness_link::told::Told;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::WhyNotStopped;

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::Key;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Work {
  StopHelper(u32),
  LetHelperGoOn(u32),
  StopTask(u32),
}

#[derive(Clone)]
struct Asked {
  /// A helper can be given more to do, and a runner that has begun anew counts its tasks from 1 again.
  begun: u64,
  refused: Option<Told>,
}

/// One that the runner has taken stays, for the news of what became of it can come later. `begun` is `None` where there is nothing
/// of the kind to be done any more.
#[derive(Clone, Default)]
pub struct Stops(BTreeMap<Work, Asked>);

impl Stops {
  pub fn of(chat: &OpenChat) -> Signal<Self> {
    chat.own(Key::Entry(0))
  }

  fn asked(&self, work: Work, begun: Option<u64>) -> Option<&Asked> {
    self.0.get(&work).filter(|asked| Some(asked.begun) == begun)
  }

  pub fn is_on_its_way(&self, work: Work, begun: Option<u64>) -> bool {
    self.asked(work, begun).is_some_and(|asked| asked.refused.is_none())
  }

  pub fn refused(&self, work: Work, begun: Option<u64>) -> Option<Told> {
    self.asked(work, begun)?.refused.clone()
  }
}

pub fn asks(desk: &Desk, chat: &OpenChat, work: Work, begun: Option<u64>, ask: impl FnOnce(ChatId) -> Ask) {
  let (Some(since), Some(number)) = (begun, chat.number.get_untracked()) else {
    return;
  };
  let stops = Stops::of(chat);
  if desk.known.is_away() || stops.with_untracked(|stops| stops.is_on_its_way(work, begun)) {
    return;
  }
  let says = move |refused| {
    stops.update(|stops| {
      stops.0.insert(work, Asked { begun: since, refused });
    });
  };
  says(None);
  let (known, ask) = (desk.known.clone(), ask(number));
  desk.spawn(async move {
    if let Err(refusal) = known.ask(ask).await {
      says(Some(refusal.told));
    }
  });
}

#[derive(Clone, PartialEq)]
pub struct Rows<T> {
  pub shown: Arc<[T]>,
  pub refused: Arc<[(u32, Told)]>,
}

impl<T> Rows<T> {
  pub fn none() -> Self {
    Self {
      shown: [].into(),
      refused: Arc::default(),
    }
  }

  pub fn says_why(&self, words: &Words) -> WhyNotStopped<u32> {
    let refused = self.refused.iter();
    refused.map(|(number, told)| (*number, words.told(told))).collect()
  }
}

/// While nobody has chosen, the one that was shown first stays, wherever it stands by now and also if it is gone.
pub fn chosen(first: &Ref<Option<u32>>, wanted: Option<u32>, now_first: Option<u32>) -> Option<u32> {
  if wanted.is_some() {
    first.set(None);
    return wanted;
  }
  let shown = first.get().or(now_first);
  first.set(shown);
  shown
}
