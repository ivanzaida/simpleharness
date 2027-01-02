use std::collections::BTreeMap;
use std::mem;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::join_all;
use lurq::core::Signal;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::terminal::{Answer, Runs, Said, Shell, Terminal, TerminalId, Wish};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::signals::{set, until};

use super::connection::{No, asking};
use super::{Known, lock};

const PATIENCE: Duration = Duration::from_secs(5);

pub type All = Arc<BTreeMap<ChatId, Arc<Terminal>>>;

#[derive(Default)]
struct Kept {
  all: BTreeMap<ChatId, Arc<Terminal>>,
  /// After each new connection the runner tells of all anew, and until it is through, what was there before stays as it is.
  is_told_anew: bool,
  /// The answer that opens one can come after the news that it has closed.
  closed: BTreeMap<ChatId, TerminalId>,
}

pub struct Terminals {
  possible: Signal<bool>,
  all: Signal<All>,
  times_told_anew: Signal<u64>,
  starting: Signal<usize>,
  kept: Mutex<Kept>,
}

impl Default for Terminals {
  fn default() -> Self {
    Self {
      possible: Signal::new(false),
      all: Signal::new(Arc::default()),
      times_told_anew: Signal::new(0),
      starting: Signal::new(0),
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
            is_told_anew: true,
            ..Kept::default()
          };
        }
        (Some(chat), Said::Terminal(terminal)) => _ = kept.all.insert(chat, Arc::from(terminal)),
        (Some(chat), Said::Closed(id)) => {
          if kept.all.get(&chat).is_some_and(|there| there.id == id) {
            kept.all.remove(&chat);
          }
          kept.closed.insert(chat, id);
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

impl Terminals {
  pub(crate) fn are_there(&self) -> bool {
    self.starting.get_untracked() > 0 || self.all.with_untracked(|all| !all.is_empty())
  }

  pub(crate) fn starts(&self) -> Starts {
    self.starting.update(|starting| *starting += 1);
    Starts(self.starting.clone())
  }

  async fn until_all_have_started(&self, clock: &Clock) {
    in_time(clock, until(&self.starting, |starting| *starting == 0)).await;
  }

  fn each(&self) -> impl Iterator<Item = (ChatId, TerminalId)> + use<> {
    let all = self.all.get_untracked();
    let each: Vec<_> = all.iter().map(|(chat, terminal)| (*chat, terminal.id)).collect();
    each.into_iter()
  }

  /// The answer can be here before the news.
  fn is_opened(&self, chat: ChatId, opened: &Terminal) {
    self.changes(|kept| {
      let there = kept.all.get(&chat).map(|there| there.id);
      let is_new = there.max(kept.closed.get(&chat).copied()) < Some(opened.id);
      if is_new {
        kept.all.insert(chat, Arc::new(opened.clone()));
      }
      is_new
    });
  }

  fn runs(&self, chat: ChatId, terminal: TerminalId, runs: Runs) {
    self.changes(|kept| {
      let there = kept.all.get_mut(&chat).filter(|there| there.id == terminal);
      let Some(there) = there.filter(|there| matches!(there.shell, Shell::Works(_))) else {
        return false;
      };
      Arc::make_mut(there).shell = Shell::Works(runs);
      true
    });
  }

  fn changes(&self, change: impl FnOnce(&mut Kept) -> bool) {
    let mut kept = lock(&self.kept);
    let now = (!kept.is_told_anew && change(&mut kept)).then(|| Arc::new(kept.all.clone()));
    drop(kept);
    if let Some(now) = now {
      set(&self.all, now);
    }
  }
}

/// As long as one starts, a closing window waits for it, or its shell would be there without one.
pub(crate) struct Starts(Signal<usize>);

impl Drop for Starts {
  fn drop(&mut self) {
    self.0.update(|starting| *starting -= 1);
  }
}

impl Known {
  pub fn terminals(&self) -> &Terminals {
    &self.0.terminals
  }

  pub(crate) async fn wishes(&self, chat: ChatId, wish: Wish) -> Result<Answer, Refusal> {
    wishes(self, chat, wish).await.map_err(No::refusal)
  }

  /// The runner is asked, for what it has told can be older than what runs by now.
  pub(crate) async fn something_runs_in_a_terminal(&self) -> bool {
    self.terminals().until_all_have_started(&self.0.clock).await;
    let asked = self.terminals().each().map(|(chat, terminal)| async move {
      let says = wishes(self, chat, Wish::SayWhatRuns(terminal));
      let runs = match in_time(&self.0.clock, says).await {
        Some(Ok(Answer::Runs(runs))) => runs,
        Some(Ok(_) | Err(No::Lost(_))) => return false,
        Some(Err(_)) | None => Runs::Unknown,
      };
      let something = runs != Runs::Nothing;
      self.terminals().runs(chat, terminal, runs);
      something
    });
    join_all(asked).await.contains(&true)
  }

  /// No terminal outlives its window. What runs in one goes on as a task.
  pub(crate) async fn leaves_the_terminals(&self) {
    self.terminals().until_all_have_started(&self.0.clock).await;
    let left = self.terminals().each().map(|(chat, terminal)| async move {
      let moves = Wish::ToBackground { terminal, closes: true };
      let close = Wish::Close {
        terminal,
        even_if_it_runs: false,
      };
      if let Ok(Answer::InBackground(None) | Answer::Gone) = wishes(self, chat, moves).await {
        drop(wishes(self, chat, close).await);
      }
    });
    in_time(&self.0.clock, join_all(left)).await;
  }

  /// `false` if something has begun to run in one meanwhile, and that one is still there.
  pub(crate) async fn ends_the_terminals_at_rest(&self) -> bool {
    let ended = self.terminals().each().map(|(chat, terminal)| async move {
      let close = Wish::Close {
        terminal,
        even_if_it_runs: false,
      };
      match in_time(&self.0.clock, wishes(self, chat, close)).await {
        Some(Ok(Answer::StillRuns(runs))) => {
          self.terminals().runs(chat, terminal, runs);
          false
        }
        _ => true,
      }
    });
    !join_all(ended).await.contains(&false)
  }
}

async fn in_time<T>(clock: &Clock, what: impl Future<Output = T>) -> Option<T> {
  tokio::select! {
    biased;
    done = what => Some(done),
    () = clock.after(PATIENCE) => None,
  }
}

async fn wishes(known: &Known, chat: ChatId, wish: Wish) -> Result<Answer, No> {
  match asking(known, Ask::Terminal { chat, wish }).await? {
    Reply::Terminal(answer) => {
      if let Answer::Opened(terminal) = &answer {
        known.terminals().is_opened(chat, terminal);
      }
      Ok(answer)
    }
    other => unreachable!("the runner answers what it is asked and not {other:?}"),
  }
}

/// What agents do is stopped by [`Ask::StopAll`], and it leaves the terminals of the person.
pub(super) async fn end_all(known: &Known) -> Result<(), No> {
  known.terminals().until_all_have_started(&known.0.clock).await;
  let ended = known.terminals().each().map(|(chat, terminal)| {
    let close = Wish::Close {
      terminal,
      even_if_it_runs: true,
    };
    wishes(known, chat, close)
  });
  join_all(ended).await.into_iter().try_for_each(|ended| ended.map(drop))
}
