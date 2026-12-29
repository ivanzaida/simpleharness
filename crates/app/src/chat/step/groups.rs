use std::collections::HashSet;
use std::sync::Arc;

use crate::chat::at_work::nothing_runs;
use crate::known::{Fold, OpenChat};
use crate::story::{AtWork, Key, Line, Opens, Says, Step, Told};

pub(crate) fn keep_open(chat: &OpenChat, told: &Told) {
  let before = chat.lines.get_untracked();
  let live = chat.thinking.get_untracked().map(|thought| Key::Entry(thought.first));
  let work = chat.work.get_untracked();
  let live = live.into_iter().chain(running(&work));
  regroup(chat, &before, &told.lines, live);
  if running(&told.work).next().is_none() {
    nothing_runs(chat, None);
  }
  let helpers = chat.helpers.get_untracked();
  if !Arc::ptr_eq(&helpers, &told.helpers) {
    for next in told.helpers.iter() {
      if let Some(old) = helpers.iter().find(|old| old.number == next.number) {
        regroup(chat, &old.lines, &next.lines, running(&old.work));
      }
      if running(&next.work).next().is_none() {
        nothing_runs(chat, Some(next.number));
      }
    }
  }
}

fn running(work: &Option<Arc<AtWork>>) -> impl Iterator<Item = Key> {
  let running = work.iter().flat_map(|work| work.running.iter());
  running.map(|line| line.key)
}

/// `live` are a thought and steps that had no line yet: they can join a group at once.
fn regroup(chat: &OpenChat, old: &Arc<[Arc<Line>]>, new: &Arc<[Arc<Line>]>, live: impl Iterator<Item = Key>) {
  if Arc::ptr_eq(old, new) {
    return;
  }
  let same = |(a, b): &(&Arc<Line>, &Arc<Line>)| Arc::ptr_eq(a, b);
  let start = old.iter().zip(new.iter()).take_while(same).count();
  let (old, new) = (&old[start..], &new[start..]);
  let end = old.iter().rev().zip(new.iter().rev()).take_while(same).count();
  let new = &new[..new.len() - end];
  if !new
    .iter()
    .any(|line| matches!(line.says, Says::Step(_) | Says::Script(_)))
  {
    return;
  }
  let mut keep = HashSet::new();
  keep.extend(live.filter(|key| chat.fold(*key).get_untracked() == Fold::Open));
  collect(chat, &old[..old.len() - end], false, &mut keep);
  if !keep.is_empty() {
    for line in new {
      restore(chat, line, &keep);
    }
  }
}

fn collect(chat: &OpenChat, lines: &[Arc<Line>], in_group: bool, keep: &mut HashSet<Key>) {
  for line in lines {
    if let Says::Script(run) = &line.says {
      collect(chat, &run.steps, false, keep);
    } else if in_group && matches!(line.key, Key::Entry(_)) {
      // A visible file link has no fold of its own when a new subgroup forms around it.
      keep.insert(line.key);
    } else if matches!(line.says, Says::Step(_) | Says::Thought(_)) && chat.fold(line.key).get_untracked() == Fold::Open
    {
      keep.insert(line.key);
      if let Says::Step(Step {
        opens: Opens::Steps(children),
        ..
      }) = &line.says
      {
        collect(chat, children, true, keep);
      }
    }
  }
}

fn restore(chat: &OpenChat, line: &Line, keep: &HashSet<Key>) {
  if let Says::Script(run) = &line.says {
    for step in run.steps.iter() {
      restore(chat, step, keep);
    }
    return;
  }
  let Says::Step(Step {
    opens: Opens::Steps(steps),
    ..
  }) = &line.says
  else {
    return;
  };
  let mut reveal_group = false;
  let mut reveal = |step: &Arc<Line>| {
    let Key::Entry(n) = step.key else { return false };
    // An open summary carries over to its replacement, without unfolding the first tool in it.
    let inside = keep.contains(&step.key) || keep.contains(&Key::Repeated(n));
    reveal_group |= inside || keep.contains(&Key::Several(n));
    inside
  };
  for step in steps.iter() {
    if let Says::Step(Step {
      opens: Opens::Steps(calls),
      ..
    }) = &step.says
    {
      if calls.iter().any(&mut reveal) {
        open(chat, step.key);
      }
    } else {
      reveal(step);
    }
  }
  if reveal_group {
    open(chat, line.key);
  }
}

fn open(chat: &OpenChat, key: Key) {
  let fold = chat.fold(key);
  if fold.get_untracked() != Fold::Open {
    fold.set(Fold::Open);
  }
}
