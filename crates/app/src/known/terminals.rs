use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use futures_util::future::join_all;
use futures_util::stream::FuturesUnordered;
use lurq::core::Signal;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::terminal::{Answer, Runs, Said, Shell, Terminal, TerminalId, Wish};
use simpleharness_link::told;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::signals::{set, until};

use super::connection::{No, also_in_the_next_runner, asking, refusal};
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
    self.starting.get_untracked() > 0 || !self.each().is_empty()
  }

  pub(crate) fn starts(&self) -> Starts {
    self.starting.update(|starting| *starting += 1);
    Starts(self.starting.clone())
  }

  /// Also those that stand in only one of the two while the runner tells of all anew.
  fn each(&self) -> Vec<(ChatId, TerminalId)> {
    let kept = lock(&self.kept);
    let shown = self.all.get_untracked();
    let each = kept.all.iter().chain(shown.iter());
    let each: BTreeSet<_> = each.map(|(chat, terminal)| (*chat, terminal.id)).collect();
    each.into_iter().collect()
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
    let has_changed = change(&mut kept);
    let now = (has_changed && !kept.is_told_anew).then(|| Arc::new(kept.all.clone()));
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
  pub(crate) async fn something_runs_in_a_terminal(&self) -> Result<bool, Refusal> {
    have_all_started(self).await.map_err(No::refusal)?;
    let asked = self.terminals().each().into_iter().map(|(chat, terminal)| async move {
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
    Ok(join_all(asked).await.contains(&true))
  }

  /// No terminal outlives its window. What runs in one goes on as a task. `None` if the runner does not answer in time.
  pub(crate) async fn keeps_working_without_terminals(&self) -> Option<Result<(), Refusal>> {
    let goes = async {
      drop(self.ask(Ask::KeepWorking).await);
      have_all_gone(self, Goes::ToTheTasks).await
    };
    in_time(&self.0.clock, goes).await
  }

  pub(crate) async fn ends_the_terminals_at_rest(&self) -> Result<(), Refusal> {
    let gone = in_time(&self.0.clock, have_all_gone(self, Goes::IfAtRest)).await;
    gone.unwrap_or_else(|| Err(refusal(told!("terminal_of_window.too_slow"))))
  }
}

#[derive(Clone, Copy)]
enum Goes {
  ToTheTasks,
  IfAtRest,
  InAnyCase,
}

impl Goes {
  /// `false` if it has to be asked again.
  async fn now(self, known: &Known, chat: ChatId, terminal: TerminalId) -> Result<bool, No> {
    if let Self::ToTheTasks = self {
      let moves = Wish::ToBackground { terminal, closes: true };
      // Also an ended shell is `Gone` for it, and still stands in the runner.
      if let Answer::InBackground { task: Some(_), .. } = wishes(known, chat, moves).await? {
        return Ok(true);
      }
    }
    let close = Wish::Close {
      terminal,
      even_if_it_runs: matches!(self, Self::InAnyCase),
    };
    let Answer::StillRuns(runs) = wishes(known, chat, close).await? else {
      return Ok(true);
    };
    known.terminals().runs(chat, terminal, runs);
    match self {
      Self::ToTheTasks => Ok(false),
      Self::IfAtRest | Self::InAnyCase => Err(No::Refused(refusal(told!("terminal_of_window.still_runs")))),
    }
  }
}

async fn have_all_gone(known: &Known, goes: Goes) -> Result<(), Refusal> {
  let gone = also_in_the_next_runner(known, || true, || have_gone(known, goes));
  gone.await.unwrap_or(Ok(()))
}

async fn have_all_started(known: &Known) -> Result<(), No> {
  let have_started = until(&known.terminals().starting, |starting| *starting == 0);
  let is_so = in_time(&known.0.clock, have_started).await;
  is_so.ok_or_else(|| No::Refused(refusal(told!("terminal_of_window.not_ready"))))
}

/// The word of the runner counts for each, also for one that opens meanwhile.
async fn have_gone(known: &Known, goes: Goes) -> Result<(), No> {
  let mut gone = BTreeSet::new();
  loop {
    match goes {
      // The limit of the whole counts here, for after that the person can close without an answer.
      Goes::ToTheTasks => until(&known.terminals().starting, |starting| *starting == 0).await,
      Goes::IfAtRest | Goes::InAnyCase => have_all_started(known).await?,
    }
    let mut left = known.terminals().each();
    left.retain(|one| !gone.contains(one));
    if left.is_empty() {
      return Ok(());
    }
    let went = left.into_iter().map(async |(chat, terminal)| {
      let went = goes.now(known, chat, terminal).await;
      ((chat, terminal), went)
    });
    // A refusal does not wait for a chat that never answers.
    let mut went: FuturesUnordered<_> = went.collect();
    while let Some((one, went)) = went.next().await {
      if went? {
        gone.insert(one);
      }
    }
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
      match &answer {
        Answer::Opened(terminal)
        | Answer::InBackground {
          begins: Some(terminal), ..
        } => known.terminals().is_opened(chat, terminal),
        _ => {}
      }
      Ok(answer)
    }
    other => unreachable!("the runner answers what it is asked and not {other:?}"),
  }
}

/// What agents do is stopped by [`Ask::StopAll`], and it leaves the terminals of the person.
pub(super) async fn end_all(known: &Known) -> Result<(), No> {
  have_gone(known, Goes::InAnyCase).await
}
