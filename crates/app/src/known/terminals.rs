use std::collections::BTreeMap;
use std::mem;
use std::sync::{Arc, Mutex};

use lurq::core::Signal;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::terminal::{Answer, Said, Terminal, Wish};
use simpleharness_ui::signals::set;

use super::{Known, lock};

pub type All = Arc<BTreeMap<ChatId, Arc<Terminal>>>;

#[derive(Default)]
struct Kept {
  all: BTreeMap<ChatId, Arc<Terminal>>,
  /// After each new connection the runner tells of all anew, and until it is through, what was there before stays as it is.
  is_told_anew: bool,
}

pub struct Terminals {
  possible: Signal<bool>,
  all: Signal<All>,
  times_told_anew: Signal<u64>,
  kept: Mutex<Kept>,
}

impl Default for Terminals {
  fn default() -> Self {
    Self {
      possible: Signal::new(false),
      all: Signal::new(Arc::default()),
      times_told_anew: Signal::new(0),
      kept: Mutex::default(),
    }
  }
}

impl Terminals {
  pub fn possible(&self) -> &Signal<bool> {
    &self.possible
  }

  pub fn all(&self) -> &Signal<All> {
    &self.all
  }

  /// A runner that has begun anew counts terminals from 1 again, so their numbers hold only until this changes.
  pub fn times_told_anew(&self) -> &Signal<u64> {
    &self.times_told_anew
  }

  /// What runs in the one of this chat, as the runner counts it.
  pub fn running(&self, chat: ChatId) -> u32 {
    self
      .all
      .with(|all| all.get(&chat).map_or(0, |terminal| terminal.running()))
  }

  /// `are_all` once the runner has told everything that there is.
  pub(super) fn told(&self, news: Vec<(Option<ChatId>, Said)>, are_all: bool) {
    let mut kept = lock(&self.kept);
    let mut possible = None;
    for (chat, said) in news {
      match (chat, said) {
        (_, Said::Possible(is_possible)) => {
          possible = Some(is_possible);
          *kept = Kept {
            all: BTreeMap::new(),
            is_told_anew: true,
          };
        }
        (Some(chat), Said::Terminal(terminal)) => _ = kept.all.insert(chat, Arc::from(terminal)),
        (Some(chat), Said::Closed(id)) => {
          if kept.all.get(&chat).is_some_and(|there| there.id == id) {
            kept.all.remove(&chat);
          }
        }
        (None, Said::Terminal(_) | Said::Closed(_)) => {}
      }
    }
    let was_told_anew = are_all && mem::take(&mut kept.is_told_anew);
    let now = (!kept.is_told_anew).then(|| Arc::new(kept.all.clone()));
    drop(kept);
    if let Some(possible) = possible {
      set(&self.possible, possible);
    }
    if was_told_anew {
      self.times_told_anew.update(|times| *times += 1);
    }
    if let Some(now) = now {
      set(&self.all, now);
    }
  }
}

impl Known {
  pub fn terminals(&self) -> &Terminals {
    &self.0.terminals
  }

  pub(crate) async fn wishes(&self, chat: ChatId, wish: Wish) -> Result<Answer, Refusal> {
    match self.ask(Ask::Terminal { chat, wish }).await? {
      Reply::Terminal(answer) => Ok(answer),
      other => unreachable!("the runner answers what it is asked and not {other:?}"),
    }
  }
}

/// What agents do is stopped by [`Ask::StopAll`], and it leaves the terminals of the person.
pub(super) async fn end_all(known: &Known) -> Result<(), Refusal> {
  let all = known.terminals().all.get_untracked();
  for (chat, terminal) in all.iter().filter(|(_, terminal)| terminal.running() > 0) {
    let close = Wish::Close {
      terminal: terminal.id,
      even_if_it_runs: true,
    };
    known.wishes(*chat, close).await?;
  }
  Ok(())
}
