use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use simpleharness_link::changes::Lines;
use simpleharness_link::helper::Stopper;
use simpleharness_link::messages::With;
use simpleharness_link::turn::{Ended, FailureKind};
use simpleharness_link::worktree::Stand;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::{self, GoesOn};
use simpleharness_ui::signals::set;

use crate::chat::end::again::{free_of_its_agent, is_used_up};
use crate::desk::Desk;
use crate::known::{Known, OpenChat};
use crate::side::stops::{Rows, Stops, Work};
use crate::story::{Asked, Helper, HelperIsAt};

#[derive(Clone, PartialEq)]
pub struct Row {
  pub number: u32,
  pub begun: u64,
  pub stands: Stands,
  name: Arc<str>,
  agent: Arc<str>,
  works_for: Arc<str>,
  lines: Option<Lines>,
  goes_on: Goes,
  awaits_answer: bool,
}

/// The order counts: who needs you comes first, and what is over last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
  WaitsForYou,
  AtLimit { until: Option<u64> },
  WasAtLimit,
  Works { since: u64 },
  LastSeen { after: u64 },
  MakesWorktree,
  WaitsForAgent,
  WaitsForPlace,
  Failed,
  BrokeOff,
  Done { after: u64 },
  Stopped(Option<Stopper>),
}

impl Stands {
  pub fn place(&self) -> u8 {
    match self {
      Self::WaitsForYou => 0,
      Self::AtLimit { .. } | Self::WasAtLimit => 1,
      Self::Works { .. } | Self::LastSeen { .. } | Self::MakesWorktree => 2,
      Self::WaitsForAgent => 3,
      Self::WaitsForPlace => 4,
      Self::Failed | Self::BrokeOff => 5,
      Self::Done { .. } | Self::Stopped(_) => 6,
    }
  }

  pub fn is_over(&self) -> bool {
    !matches!(
      self,
      Self::WaitsForYou
        | Self::Works { .. }
        | Self::LastSeen { .. }
        | Self::MakesWorktree
        | Self::WaitsForAgent
        | Self::WaitsForPlace
    )
  }

  pub fn of(helper: &Helper, asked: &[Arc<Asked>], clock: &Clock) -> Self {
    let waits = || asked.iter().any(|asked| asked.who.helper == Some(helper.number));
    match &helper.is_at {
      HelperIsAt::End { how, by, after } => match how {
        Ended::Done => Self::Done { after: *after },
        Ended::Stopped => Self::Stopped(*by),
        Ended::Interrupted => Self::BrokeOff,
        Ended::Failed(failure) => match failure.kind {
          // Read by the minute only while it can still change what is said.
          FailureKind::AtLimit { until: Some(until) } if until <= clock.now() => Self::WasAtLimit,
          FailureKind::AtLimit { until: Some(until) } if until <= clock.by_the_minute() => Self::WasAtLimit,
          FailureKind::AtLimit { until } => Self::AtLimit { until },
          _ => Self::Failed,
        },
      },
      _ if waits() => Self::WaitsForYou,
      HelperIsAt::Place => Self::WaitsForPlace,
      HelperIsAt::Agent => Self::WaitsForAgent,
      HelperIsAt::Worktree => Self::MakesWorktree,
      HelperIsAt::Work { since } => Self::Works { since: *since },
      HelperIsAt::LastSeen { after } => Self::LastSeen { after: *after },
    }
  }
}

#[derive(Clone, PartialEq)]
enum Goes {
  Nowhere,
  AsBefore,
  With { with: With, account: Arc<str> },
}

impl Goes {
  fn of(known: &Known, helper: &Helper) -> Self {
    let HelperIsAt::End { how, .. } = &helper.is_at else {
      return Self::Nowhere;
    };
    if !helper.can_go_on || *how == Ended::Done {
      return Self::Nowhere;
    }
    let own = With {
      account: helper.by.account.clone(),
      model: helper.by.model.clone(),
      effort: helper.by.effort.clone(),
    };
    let settings = known.settings().get();
    let is_gone = settings.account(&own.account).is_none();
    let needs_another = match how {
      _ if is_gone => true,
      Ended::Failed(failure) => match &failure.kind {
        FailureKind::AtLimit { .. } => is_used_up(known, &own),
        FailureKind::SignedOut | FailureKind::KeyRefused => known.mends(&own.account).is_some(),
        _ => false,
      },
      Ended::Done | Ended::Stopped | Ended::Interrupted => false,
    };
    let other = needs_another.then(|| free_of_its_agent(known, &own, &helper.by.agent));
    let other = other
      .flatten()
      .and_then(|with| Some((settings.account(&with.account)?.name.as_str().into(), with)));
    match other {
      Some((account, with)) => Self::With { with, account },
      None => Self::AsBefore,
    }
  }
}

impl Row {
  pub fn works_since(&self) -> Option<u64> {
    (!self.stands.is_over()).then_some(self.begun)
  }

  pub fn over_since(&self) -> Option<u64> {
    self.stands.is_over().then_some(self.begun)
  }

  pub fn goes_on_with(&self) -> Option<With> {
    match &self.goes_on {
      Goes::With { with, .. } => Some(with.clone()),
      Goes::Nowhere | Goes::AsBefore => None,
    }
  }

  pub fn says(&self, words: &Words, clock: &Clock) -> pane::Helper {
    pane::Helper {
      number: self.number,
      name: self.name.clone(),
      agent: self.agent.clone(),
      worktree: None,
      lines: self.lines,
      stands: match &self.stands {
        Stands::WaitsForYou => pane::Stands::WaitsForYou,
        Stands::AtLimit { until } => {
          let until = until.map(|until| words.until(until, clock.by_the_minute(), &clock.zone()));
          pane::Stands::AtLimit { until }
        }
        Stands::WasAtLimit => pane::Stands::WasAtLimit,
        Stands::Works { since } => pane::Stands::Works { since: *since },
        Stands::LastSeen { after } => pane::Stands::LastSeen { after: *after },
        Stands::MakesWorktree => pane::Stands::MakesWorktree,
        Stands::WaitsForAgent => pane::Stands::WaitsFor(self.works_for.clone()),
        Stands::WaitsForPlace => pane::Stands::WaitsForPlace,
        Stands::Failed => pane::Stands::Failed,
        Stands::BrokeOff => pane::Stands::BrokeOff,
        Stands::Done { after } => pane::Stands::Done { after: Some(*after) },
        Stands::Stopped(None) => pane::Stands::StoppedByYou,
        Stands::Stopped(Some(Stopper::Agent)) => pane::Stands::StoppedBy(self.works_for.clone()),
        Stands::Stopped(Some(Stopper::EndOfTurn)) => pane::Stands::StoppedWithTheTurn,
      },
      goes_on: match &self.goes_on {
        Goes::Nowhere => GoesOn::No,
        Goes::AsBefore => GoesOn::AsBefore,
        Goes::With { account, .. } => GoesOn::WithAccount(account.clone()),
      },
      awaits_answer: self.awaits_answer,
    }
  }
}

/// No memo, for which accounts it looks at depends on how the helpers stand. The first rows come from the effect as well: what is
/// read in `create` is followed by whatever this is shown in.
pub fn followed(ctx: &mut Ctx, desk: &Desk, chat: &OpenChat) -> Signal<Rows<Row>> {
  let shown = ctx.signal(Rows::none());
  ctx.on_effect({
    let (desk, chat, shown) = (desk.clone(), chat.clone(), shown.clone());
    move || set(&shown, rows(&desk, &chat))
  });
  shown
}

fn rows(desk: &Desk, chat: &OpenChat) -> Rows<Row> {
  let stops = Stops::of(chat).get();
  let (helpers, asked) = (chat.helpers.get(), chat.asked.get());
  let is_away = desk.known.is_away();
  let mut rows: Vec<Row> = helpers
    .iter()
    .map(|helper| Row {
      number: helper.number,
      begun: helper.begun,
      stands: Stands::of(helper, &asked, &desk.clock),
      name: helper.name.as_str().into(),
      agent: helper.by.agent.as_str().into(),
      works_for: helper.works_for.as_str().into(),
      lines: match helper.worktree.and_then(|id| desk.known.worktree(id).get()) {
        Some(look) => match &look.stand {
          Stand::There(contents) => contents.lines,
          _ => helper.changed,
        },
        None => helper.changed,
      },
      goes_on: Goes::of(&desk.known, helper),
      awaits_answer: false,
    })
    .collect();
  let stop = |row: &Row| (Work::StopHelper(row.number), row.works_since());
  let go_on = |row: &Row| (Work::LetHelperGoOn(row.number), row.over_since());
  for row in &mut rows {
    let is_on_its_way = [stop(row), go_on(row)]
      .into_iter()
      .any(|(work, begun)| stops.is_on_its_way(work, begun));
    // What a runner had taken went with it.
    row.awaits_answer = is_on_its_way && !is_away;
  }
  rows.sort_by_key(|row| row.stands.place());
  let refused = rows.iter().filter_map(|row| {
    let mut refused = [stop(row), go_on(row)]
      .into_iter()
      .filter_map(|(work, begun)| stops.refused(work, begun));
    Some((row.number, refused.next()?))
  });
  Rows {
    refused: refused.collect(),
    shown: rows.into(),
  }
}
