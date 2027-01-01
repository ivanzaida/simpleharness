use std::sync::Arc;

use simpleharness_link::helper;
use simpleharness_link::mail::{Mail, OfFile};
use simpleharness_link::turn::Ended;
use simpleharness_link::woken::{self as link, Became, Held, TaskEnd};
use simpleharness_ui::explained::Explained;

use crate::story::steps::tested::tested;
use crate::story::{Happened, HelperEnded, Key, Line, OfHelper, OfTask, Outcome, Queued, Says, Untold, Woken, WokenBy};

pub fn told(all: &[Became]) -> Option<Woken> {
  let by: Arc<[WokenBy]> = all.iter().filter_map(by).collect();
  (!by.is_empty()).then_some(Woken {
    by,
    waits_for: None,
    untold: None,
  })
}

impl Woken {
  /// Older versions have written the words of a command only into its call.
  pub fn with_words(&self, of_call: impl Fn(&OfTask) -> Option<Explained>) -> Self {
    let by = self.by.iter().map(|by| match by {
      WokenBy::Task(of) if of.said.is_none() => WokenBy::Task(OfTask {
        said: of_call(of),
        ..of.clone()
      }),
      by => by.clone(),
    });
    Self {
      by: by.collect(),
      waits_for: self.waits_for.clone(),
      untold: self.untold.clone(),
    }
  }
}

fn by(became: &Became) -> Option<WokenBy> {
  Some(match became {
    Became::Task(of) => WokenBy::Task(of_task(of)),
    Became::Helper(of) => WokenBy::Helper(of_helper(of)),
    // The step that has written it says so.
    Became::Mail(of) if of.unread.is_some() => return None,
    Became::Mail(of) => WokenBy::Mail(Mail::clone(of)),
    Became::File(of) => WokenBy::File(OfFile::clone(of)),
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
  let says = of.description.as_deref().filter(|says| !says.trim().is_empty());
  OfTask {
    task: of.task,
    begun: of.begun,
    command: of.command.as_str().into(),
    said: says.map(|says| Explained {
      command: of.command.clone(),
      agent: of.who.agent.clone(),
      says: says.to_owned(),
    }),
    call: of.call.as_str().into(),
    helper: of.who.helper,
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

pub fn queued(untold: &[link::Untold]) -> Vec<Queued> {
  let queued = untold.iter().filter_map(|untold| {
    let mail = untold.of.mail()?;
    let is_queued = mail.unread.is_none() && mail.to.helper().is_none() && untold.held.is_none();
    is_queued.then(|| Queued {
      number: untold.number,
      mail: mail.clone(),
    })
  });
  queued.collect()
}

/// All that one press would tell stand together, and under the last of them why nobody has been told.
pub fn lines(untold: &[link::Untold], of_call: impl Fn(&OfTask) -> Option<Explained>) -> Vec<Line> {
  let is_together = |one: &link::Untold, next: &link::Untold| {
    let is_enough = |held: &Option<Held>| matches!(held, Some(Held::Enough(_)));
    one.held == next.held && (one.by == next.by || is_enough(&one.held))
  };
  let is_line = |untold: &&link::Untold| match &untold.of {
    // As long as nothing holds it, it stands in a row above the message box.
    Became::Mail(of) => of.unread.is_none() && of.to.helper().is_none() && untold.held.is_some(),
    _ => true,
  };
  let untold: Vec<_> = untold.iter().filter(is_line).collect();
  let groups = untold.chunk_by(|one, next| is_together(one, next));
  let line = |group: &[&link::Untold]| {
    let last = group.last()?;
    let is_for_any = group.iter().all(|untold| matches!(untold.of, Became::File(_)));
    let woken = Woken {
      by: group.iter().filter_map(|untold| by(&untold.of)).collect(),
      waits_for: (!is_for_any).then(|| last.by.agent.as_str().into()),
      untold: last.held.clone().map(|held| Untold {
        number: last.number,
        by: last.by.clone(),
        held,
      }),
    };
    Some(Line {
      key: Key::Untold(group.first()?.number),
      says: Says::Woken(woken.with_words(&of_call)),
    })
  };
  groups.filter_map(line).collect()
}

pub fn keep<T: PartialEq>(before: &[Arc<T>], now: Vec<T>) -> Vec<Arc<T>> {
  let same = |new: T| {
    let own = before.iter().find(|before| ***before == new);
    own.cloned().unwrap_or_else(|| Arc::new(new))
  };
  now.into_iter().map(same).collect()
}
