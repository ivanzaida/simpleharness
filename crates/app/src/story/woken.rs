use std::sync::Arc;

use simpleharness_link::woken::{self as link, Held, TaskEnd};

use crate::story::steps::tested::tested;
use crate::story::{Happened, Key, Line, OfTask, Outcome, Says, Untold, Woken};

pub fn told(all: &[link::OfTask]) -> Woken {
  Woken {
    tasks: all.iter().map(of_task).collect(),
    untold: None,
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
        tasks: group.iter().map(|untold| of_task(&untold.of)).collect(),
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
