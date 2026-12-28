use std::sync::Arc;

use simpleharness_link::helper;
use simpleharness_link::turn::Ended;
use simpleharness_link::woken::{self as link, Became, Held, TaskEnd};

use crate::story::steps::tested::tested;
use crate::story::{Happened, HelperEnded, Key, Line, OfHelper, OfTask, Outcome, Says, Untold, Woken, WokenBy};

pub fn told(all: &[Became]) -> Option<Woken> {
  let untold = None;
  (!all.is_empty()).then(|| Woken {
    by: all.iter().filter_map(by).collect(),
    untold,
  })
}

fn by(became: &Became) -> Option<WokenBy> {
  Some(match became {
    Became::Task(of) => WokenBy::Task(of_task(of)),
    Became::Helper(of) => WokenBy::Helper(of_helper(of)),
    Became::Mail(_) | Became::File(_) => return None, // SH69
  })
}

fn of_helper(of: &helper::OfHelper) -> OfHelper {
  let whole = |number: u64| usize::try_from(number).unwrap_or(usize::MAX);
  let how = match (&of.ended, of.stopped_by) {
    (Ended::Done, _) => HelperEnded::Done {
      after: of.worked.unwrap_or_else(|| of.at.saturating_sub(of.begun)),
    },
    (Ended::Failed(failure), _) => HelperEnded::Failed(failure.clone()),
    (Ended::Stopped, None) => HelperEnded::StoppedByYou,
    (Ended::Stopped, Some(_)) => HelperEnded::StoppedWithTheTurn,
    (Ended::Interrupted, _) => HelperEnded::CutOff,
  };
  OfHelper {
    helper: of.helper,
    begun: of.begun,
    name: of.name.as_str().into(),
    agent: of.by.agent.as_str().into(),
    how,
    commits: of.left.as_ref().map_or(0, |left| whole(left.commits.count)),
    not_committed: of.left.as_ref().map_or(0, |left| whole(left.uncommitted.count)),
  }
}

fn of_task(of: &link::OfTask) -> OfTask {
  let happened = match of.ended {
    Some(ended) => has_ended(of, ended),
    None => Happened::Printed {
      line: of.lines.first().cloned().unwrap_or_default(),
      more: of.lines.len().saturating_sub(1) + usize::try_from(of.more_lines).unwrap_or(usize::MAX),
    },
  };
  OfTask {
    task: of.task,
    begun: of.begun,
    command: of.command.as_str().into(),
    happened,
    printed: match of.ended {
      Some(_) => of.printed.as_str().into(),
      None => of.lines.join("\n").into(),
    },
  }
}

fn has_ended(of: &link::OfTask, TaskEnd { code, at, left_running }: TaskEnd) -> Happened {
  let tested = tested(&of.printed);
  let tests_failed = tested.is_some_and(|tested| tested.failed > 0);
  // The number of those that passed says nothing of why it has failed.
  let tested = tested
    .filter(|_| tests_failed || code == 0)
    .map(|tested| tested.outcome());
  let exit = (code != 0 && tested.is_none()).then_some(Outcome::Exit { code });
  let left = left_running.then_some(Outcome::LeavesRunning);
  Happened::Ended {
    result: [tested, exit, left].into_iter().flatten().collect(),
    has_failed: code != 0 || tests_failed,
    after: at.saturating_sub(of.begun),
  }
}

/// All that one press would tell stand together, and under the last of them why nobody has been told.
pub fn lines(untold: &[link::Untold]) -> Vec<Line> {
  let is_together = |one: &link::Untold, next: &link::Untold| {
    let is_enough = |held: &Option<Held>| matches!(held, Some(Held::Enough(_)));
    one.held == next.held && (one.by == next.by || is_enough(&one.held))
  };
  let groups = untold.chunk_by(is_together);
  let line = |group: &[link::Untold]| {
    let last = group.last()?;
    Some(Line {
      key: Key::Untold(group.first()?.number),
      says: Says::Woken(Woken {
        by: group.iter().filter_map(|untold| by(&untold.of)).collect(),
        untold: last.held.clone().map(|held| Untold {
          number: last.number,
          by: last.by.clone(),
          held,
        }),
      }),
    })
  };
  groups.filter_map(line).collect()
}

pub fn keep(before: &[Arc<Line>], now: Vec<Line>) -> Vec<Arc<Line>> {
  let same = |line: Line| {
    let own = before.iter().find(|before| before.key == line.key);
    own
      .filter(|before| ***before == line)
      .cloned()
      .unwrap_or_else(|| Arc::new(line))
  };
  now.into_iter().map(same).collect()
}
